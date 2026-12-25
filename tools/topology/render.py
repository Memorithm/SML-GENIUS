"""Rendu : page HTML autonome et bilan Markdown."""

import json
import os

LIBS = ["cytoscape.min.js", "layout-base.js", "cose-base.js", "cytoscape-fcose.js"]
SEV_ICON = {"critique": "🟥", "élevé": "🟧", "moyen": "🟨", "faible": "⬜", "info": "ℹ️"}
METRIC_LABEL = [
    ("critique", "problèmes critiques"), ("eleve", "problèmes élevés"), ("orphelins", "modules orphelins"),
    ("tests_seuls", "modules atteints seulement par des tests"), ("jamais_lances", "bins et exemples jamais lancés"),
    ("cycles", "cycles"), ("modules", "modules"),
]


def _link(repo, sha, path, line=None):
    if not path:
        return ""
    url = f"https://github.com/{repo}/blob/{sha}/{path}" + (f"#L{line}" if line else "")
    return f"[`{path}{':' + str(line) if line else ''}`]({url})"


def markdown(r):
    head, diff, m = r["head"], r.get("diff") or {}, r["metrics"]
    pr = f" (PR #{head['pr']})" if head.get("pr") else ""
    out = [f"## Analyse topologique — {head['short']}{pr}", ""]
    new, resolved = diff.get("new", []), diff.get("resolved", [])
    if diff:
        base = diff["base"]["short"]
        if new or resolved:
            out.append(f"Par rapport à `{base}` : **{len(new)} problème(s) introduit(s)**, {len(resolved)} résolu(s).")
        else:
            out.append(f"Par rapport à `{base}` : aucun problème introduit ni résolu.")
        out.append("")
    if new:
        out.append("### Introduits par cette fusion")
        for i in new[:20]:
            out.append(f"- {SEV_ICON[i['severity']]} **{i['title']}** — {i['fix']} {_link(r['repo'], head['sha'], i.get('path'), i.get('line'))}")
            for link in i.get("links", [])[:1]:
                out.append(f"  - Raccord proposé : {link['label']} — {'; '.join(link['reasons'])}")
        if len(new) > 20:
            out.append(f"- … et {len(new) - 20} autres")
        out.append("")
    if resolved:
        out.append("### Résolus")
        for i in resolved[:15]:
            out.append(f"- ✅ {i['title']}")
        out.append("")
    if diff:
        parts = []
        for key, label in (("modules_added", "modules ajoutés"), ("modules_removed", "modules retirés"),
                           ("targets_added", "cibles ajoutées"), ("flags_added", "drapeaux ajoutés")):
            if diff.get(key):
                parts.append(f"{len(diff[key])} {label}")
        better = [c for c in diff.get("status_changes", []) if c["better"]]
        worse = [c for c in diff.get("status_changes", []) if not c["better"]]
        if better:
            parts.append(f"{len(better)} module(s) mieux raccordé(s)")
        if worse:
            parts.append(f"{len(worse)} module(s) moins bien raccordé(s)")
        if parts:
            out += ["Structure : " + ", ".join(parts) + ".", ""]
    bm = diff.get("base_metrics", {})
    out.append("| Indicateur | Valeur | Écart |")
    out.append("|---|---:|---:|")
    for key, label in METRIC_LABEL:
        delta = m[key] - bm[key] if key in bm else None
        out.append(f"| {label} | {m[key]} | {'' if delta is None else ('+' if delta > 0 else '') + str(delta) if delta else '='} |")
    out.append("")
    live = [i for i in r["issues"] if not i.get("accepted") and i["severity"] in ("critique", "élevé")]
    if live:
        out.append("<details><summary>Problèmes critiques et élevés en cours</summary>\n")
        for i in live[:30]:
            out.append(f"- {SEV_ICON[i['severity']]} {i['title']} (depuis {i.get('since', '?')})")
        out.append("\n</details>")
    return "\n".join(out) + "\n"


def html(report, here):
    site = os.path.join(here, "site")
    with open(os.path.join(site, "template.html"), encoding="utf-8") as handle:
        page = handle.read()
    libs = []
    for lib in LIBS:
        with open(os.path.join(here, "vendor", lib), encoding="utf-8") as handle:
            libs.append("<script>\n" + handle.read().replace("</script", "<\\/script") + "\n</script>")
    scripts = []
    for name in ("app.js", "code.js", "r3.js"):
        with open(os.path.join(site, name), encoding="utf-8") as handle:
            scripts.append("<script>\n" + handle.read() + "\n</script>")
    data = json.dumps(report, ensure_ascii=False, separators=(",", ":")).replace("</", "<\\/")
    page = page.replace("<!--LIBS-->", "\n".join(libs))
    page = page.replace("<!--DATA-->", f"<script>window.TOPO={data};</script>")
    page = page.replace("<!--APP-->", "\n".join(scripts))
    page = page.replace("__TITLE__", f"Structure de SML-GENIUS — {report['head']['short']}")
    return page
