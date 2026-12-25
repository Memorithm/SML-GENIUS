"""Recensement automatique des couches du dépôt (A27, R3, NIR-02, CSL-1,
SMD-1, BCD-14…) à partir des noms : drapeaux de ligne de commande, fichiers
de code, documents et workflows. Aucune liste figée : une nouvelle couche
(A28, R4…) apparaît dès qu'un nom la porte."""

import collections
import os
import re

# Préfixes qui désignent des unités, formats ou versions, pas des couches.
STOP = {
    "f", "u", "i", "v", "x", "q", "k", "w", "b", "l", "n", "m", "t", "s", "o", "y", "z", "j",
    "sha", "utf", "bf", "fp", "md", "int", "uint", "arm", "win", "py", "gpt", "qwen", "llama", "mxfp",
    "nf", "iq", "pr", "top", "lr", "smollm", "ipv", "x86", "aarch", "cuda", "sm", "log", "base64", "rfc",
    "iso", "ed", "crc", "mix", "u8", "rust", "edition", "phi", "gemma", "mistral", "dim", "tmp",
}
WORD = re.compile(r"^([a-zA-Z]{1,5})(\d{1,3})([a-z]{0,2})$")
NUM = re.compile(r"^(\d{1,3})([a-z]{0,2})$")
PREFIX = re.compile(r"^[A-Za-z]{1,5}$")


def layer_id(prefix, number, suffix):
    prefix = prefix.upper()
    n = int(number)
    return (f"{prefix}{n}{suffix}" if len(prefix) == 1 else f"{prefix}-{n}{suffix}"), prefix, n


def tokens(name):
    words = [w for w in re.split(r"[-_./\s]+", name) if w]
    out = set()
    for i, w in enumerate(words):
        m = WORD.match(w)
        if m and m.group(1).lower() not in STOP:
            out.add(layer_id(*m.groups()))
            continue
        if NUM.match(w) and i > 0 and PREFIX.match(words[i - 1]) and words[i - 1].lower() not in STOP:
            n = NUM.match(w)
            if len(words[i - 1]) >= 2 or words[i - 1].isupper():
                out.add(layer_id(words[i - 1], n.group(1), n.group(2)))
    return out


def discover(raw, data, act):
    by = collections.defaultdict(lambda: {"flags": [], "code": [], "docs": [], "workflows": [], "files": []})
    tstatus = {t["id"]: t for t in data["targets"]}
    nstatus = {n["id"]: n for n in data["nodes"]}

    for t in data["targets"]:
        for flag in t["flags"]:
            for lid, fam, num in tokens(flag[2:]):
                by[(lid, fam, num)]["flags"].append({"target": t["id"], "flag": flag})
        for f in t["files"]:
            for key in tokens(os.path.basename(f)[:-3]):
                by[key]["code"].append(t["id"])
                by[key]["files"].append(f)
        for key in tokens(t["name"]):
            by[key]["code"].append(t["id"])
            by[key]["files"].append(t["path"])
    for cname, crate in raw["crates"].items():
        for mname, mod in crate["mods"].items():
            nid = f"{cname}::{mname}"
            names = {mname} | {os.path.basename(f)[:-3] for f in mod["all_files"]}
            for nm in names:
                for key in tokens(nm):
                    by[key]["code"].append(nid)
                    by[key]["files"].append(mod["path"])
    for d in raw["docs"]:
        for key in tokens(os.path.basename(d["path"])[:-3]):
            by[key]["docs"].append(d["path"])
    for w in raw["workflows"]:
        for key in tokens(w.rsplit(".", 1)[0]):
            by[key]["workflows"].append(w)

    rank = {"produit": 0, "workflow": 1, "jamais_lance": 3, "bin_hors_ci": 3, "test_ci": 4, "test_seul": 5, "lib_seul": 6, "orphelin": 7}
    layers = []
    for (lid, fam, num), r in by.items():
        code = sorted(set(r["code"]))
        statuses = []
        for c in code:
            if c in nstatus:
                statuses.append(nstatus[c]["status"])
            elif c in tstatus:
                statuses.append(tstatus[c]["status"])
        flag_live = [f for f in r["flags"] if tstatus[f["target"]]["status"] in ("produit", "workflow")]
        best = min((rank.get(s, 9) for s in statuses), default=9)
        if flag_live or best <= 1:
            state = "en_service"
        elif r["flags"] or best == 3:
            state = "lancable"
        elif best in (4, 5):
            state = "tests"
        elif code:
            state = "non_atteint"
        else:
            state = "doc"
        last = max([act["last"].get(c, "") for c in code] + [""])
        recent = sum(act["recent"].get(c, 0) for c in code)
        layers.append({
            "id": lid, "family": fam, "num": num, "state": state,
            "flags": sorted({f"{f['target'].split(':')[-1]} {f['flag']}" for f in r["flags"]}),
            "code": code, "docs": sorted(set(r["docs"])), "workflows": sorted(set(r["workflows"])),
            "last": last, "recent": recent,
        })
    fam_members = collections.defaultdict(list)
    for layer in layers:
        fam_members[layer["family"]].append(layer)
    families = []
    for fam, members in fam_members.items():
        substantive = [m for m in members if m["code"] or m["flags"]]
        if len(members) < 2 and not any(m["flags"] or m["docs"] or m["workflows"] for m in members):
            continue
        if not substantive and len(members) < 3:
            continue
        members.sort(key=lambda m: (m["num"], m["id"]))
        states = collections.Counter(m["state"] for m in members)
        live = [m for m in members if m["state"] == "en_service"]
        families.append({
            "family": fam, "members": [m["id"] for m in members], "states": dict(states),
            "latest": members[-1]["id"], "latest_live": live[-1]["id"] if live else None,
            "last": max(m["last"] for m in members), "recent": sum(m["recent"] for m in members),
            "size": sum(len(m["code"]) + len(m["docs"]) for m in members),
        })
    keep = {f["family"] for f in families}
    families.sort(key=lambda f: (-f["recent"], -f["size"]))
    layers = sorted((m for m in layers if m["family"] in keep), key=lambda m: (m["family"], m["num"], m["id"]))
    return {"families": families, "layers": layers}
