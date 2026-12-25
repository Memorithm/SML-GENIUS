"""Couches détaillées optionnelles :

* cartes d'architecture déclarées (`overlays/*.json`) : boîtes et flèches
  dessinées à la main pour une couche (A27 aujourd'hui), dont chaque
  affirmation porte une preuve vérifiée contre le code à chaque analyse ;
* instantanés mesurés (`snapshots/*.json.gz`), par exemple les activations
  d'un checkpoint R3, avec les empreintes des fichiers source dont ils
  dépendent : si le code change, l'instantané est signalé périmé.
"""

import glob
import gzip
import hashlib
import json
import os
import re


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _find(root, rel, pattern):
    path = os.path.join(root, rel)
    if not os.path.exists(path):
        return None, "fichier absent"
    text = open(path, encoding="utf-8", errors="replace").read()
    m = re.search(pattern, text, re.M)
    if not m:
        return None, "motif introuvable"
    return text[: m.start()].count("\n") + 1, None


def check(root, ev, data):
    """Vérifie une preuve ; renvoie un dict {ok, why, path, line, text}."""
    nodes = {n["id"]: n for n in data["nodes"]}
    if "pattern" in ev:
        line, err = _find(root, ev["file"], ev["pattern"])
        return {"ok": line is not None, "why": err, "path": ev["file"], "line": line, "text": f"`{ev['pattern']}` présent"}
    if "absent" in ev:
        files = sorted(glob.glob(os.path.join(root, ev["file"]), recursive=True)) if any(c in ev["file"] for c in "*?") else [os.path.join(root, ev["file"])]
        for f in files:
            if not os.path.exists(f):
                continue
            text = open(f, encoding="utf-8", errors="replace").read()
            m = re.search(ev["absent"], text, re.M)
            if m:
                rel = os.path.relpath(f, root)
                return {"ok": False, "why": "le motif est apparu", "path": rel, "line": text[: m.start()].count("\n") + 1,
                        "text": f"`{ev['absent']}` absent"}
        return {"ok": True, "why": None, "path": ev["file"], "line": None, "text": f"`{ev['absent']}` absent"}
    if "module" in ev:
        n = nodes.get(ev["module"])
        if not n:
            return {"ok": False, "why": "module disparu", "path": None, "line": None, "text": f"{ev['module']} existe"}
        ok = n["status"] in ev["status"]
        return {"ok": ok, "why": None if ok else f"statut devenu « {n['status']} »", "path": n["path"], "line": None,
                "text": f"{ev['module']} : {' ou '.join(ev['status'])}"}
    if "flag" in ev:
        owners = [t["name"] for t in data["targets"] if ev["flag"] in t["flags"]]
        return {"ok": bool(owners), "why": None if owners else "drapeau disparu", "path": None, "line": None,
                "text": f"drapeau {ev['flag']} ({', '.join(owners) or 'aucun bin'})"}
    return {"ok": False, "why": "preuve inconnue", "path": None, "line": None, "text": json.dumps(ev)}


def load(root, here, data):
    maps, snaps, issues = [], [], []
    for path in sorted(glob.glob(os.path.join(here, "overlays", "*.json"))):
        spec = json.load(open(path, encoding="utf-8"))
        rel_spec = os.path.relpath(path, root)
        stale = 0
        for kind in ("nodes", "edges", "notes"):
            for item in spec.get(kind, []):
                results = [check(root, ev, data) for ev in item.get("evidence", [])]
                item["checks"] = results
                ok = all(r["ok"] for r in results) if results else None
                item["verified"] = ok
                if ok is False:
                    stale += 1
                    missing = item.get("kind") == "missing" or kind == "notes"
                    name = item.get("title") or item.get("label") or item.get("id") or f"{item.get('from')} → {item.get('to')}"
                    bad = next(r for r in results if not r["ok"])
                    issues.append({
                        "key": f"carte:{spec['id']}:{kind}:{item.get('id') or item.get('from', '') + '>' + item.get('to', '')}",
                        "severity": "info" if missing else "élevé",
                        "category": "Liaison peut-être réalisée" if missing else "Carte périmée",
                        "title": (f"Carte {spec['title']} : la liaison manquante « {name} » semble réalisée" if missing
                                  else f"Carte {spec['title']} : « {name} » ne tient plus"),
                        "detail": f"Preuve {bad['text']} : {bad['why']}" + (f" ({bad['path']}:{bad['line']})" if bad.get("line") else ""),
                        "fix": (f"Vérifier le raccord puis passer cet élément en connexion active dans `{rel_spec}`." if missing
                                else f"Relire le code et mettre à jour `{rel_spec}` (boîte, flèche ou preuve)."),
                        "path": bad.get("path") or rel_spec, "line": bad.get("line"), "node": None, "links": [], "recent": 0,
                    })
        spec["file"] = rel_spec
        spec["stale"] = stale
        maps.append(spec)
    for path in sorted(glob.glob(os.path.join(here, "snapshots", "*.json.gz"))):
        with gzip.open(path, "rt", encoding="utf-8") as handle:
            snap = json.load(handle)
        prov = snap.get("provenance", {})
        changed = []
        for rel, digest in prov.get("sources", {}).items():
            full = os.path.join(root, rel)
            if not os.path.exists(full) or sha256(full) != digest:
                changed.append(rel)
        snap["file"] = os.path.relpath(path, root)
        snap["changed_sources"] = changed
        if changed:
            issues.append({
                "key": f"instantane:{os.path.basename(path)}", "severity": "faible", "category": "Instantané périmé",
                "title": f"Instantané « {snap.get('title', os.path.basename(path))} » : le code mesuré a changé",
                "detail": "Fichiers modifiés depuis la mesure : " + ", ".join(changed),
                "fix": prov.get("refresh", "Régénérer l'instantané avec le script indiqué dans sa provenance."),
                "path": changed[0], "line": None, "node": None, "links": [], "recent": 0,
            })
        snaps.append(snap)
    return {"maps": maps, "snapshots": snaps, "issues": issues}
