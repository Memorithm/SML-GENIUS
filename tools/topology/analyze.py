"""Graphe des modules, statut d'atteignabilité de chaque module, cycles et
indicateurs, à partir du dictionnaire brut d'`extract.py`."""

import collections
import os
import re

STATUS_ORDER = ["produit", "workflow", "bin_hors_ci", "test_ci", "test_seul", "lib_seul", "orphelin"]
STATUS_LABEL = {
    "produit": "atteint par un point d'entrée produit",
    "workflow": "atteint par un bin lancé en CI ou par RemoteOps/scirust",
    "bin_hors_ci": "atteint par un bin ou exemple jamais lancé",
    "test_ci": "atteint seulement par des tests lancés en CI",
    "test_seul": "atteint seulement par des tests",
    "lib_seul": "utilisé seulement par d'autres modules non atteints",
    "orphelin": "aucun consommateur",
}


def _filter_matches(filt, names):
    if any(filt in cand for cand in names):
        return True
    segs = filt.split("::")
    if len(segs) > 1:
        last = segs[-1]
        mods = {c.split("::")[0] for c in names}
        return any(last in c.split("::")[-1] for c in names) and all(s in mods or s == "tests" for s in segs[:-1][:1])
    return False


def tarjan(nodes, adj):
    index, low, on, stack, out = {}, {}, set(), [], []
    counter = [0]
    for start in nodes:
        if start in index:
            continue
        work = [(start, iter(sorted(adj[start])))]
        index[start] = low[start] = counter[0]
        counter[0] += 1
        stack.append(start)
        on.add(start)
        while work:
            v, it = work[-1]
            advanced = False
            for w in it:
                if w not in index:
                    index[w] = low[w] = counter[0]
                    counter[0] += 1
                    stack.append(w)
                    on.add(w)
                    work.append((w, iter(sorted(adj[w]))))
                    advanced = True
                    break
                if w in on:
                    low[v] = min(low[v], index[w])
            if advanced:
                continue
            work.pop()
            if work:
                low[work[-1][0]] = min(low[work[-1][0]], low[v])
            if low[v] == index[v]:
                comp = []
                while True:
                    w = stack.pop()
                    on.discard(w)
                    comp.append(w)
                    if w == v:
                        break
                if len(comp) > 1:
                    out.append(sorted(comp))
    return sorted(out)


def analyze(raw, external, config):
    crates, targets, workflows, scripts = raw["crates"], raw["targets"], raw["workflows"], raw["scripts"]
    ext_hits = external.get("hits", {}) if external else {}

    wf_mod = collections.defaultdict(set)
    whole_tests = collections.defaultdict(set)
    empty_filters = []
    for fname, wf in workflows.items():
        for f in wf["filters"]:
            pkg, filt = f["package"], f["filter"]
            if filt is None:
                for cname in crates if pkg == "*" else [pkg]:
                    whole_tests[cname].add(fname)
                continue
            if pkg not in crates:
                continue
            names = raw["test_names"].get(pkg, [])
            if not _filter_matches(filt, names):
                empty_filters.append({"workflow": fname, "package": pkg, "filter": filt, "line": f["line"]})
                continue
            hit_mods = {c.split("::")[0] for c in names if filt in c} | {filt.split("::")[0]}
            for mod in hit_mods & set(crates[pkg]["mods"]):
                wf_mod[(pkg, mod)].add(fname)

    wf_tgt = collections.defaultdict(set)
    for fname, wf in workflows.items():
        for t in wf["targets"]:
            wf_tgt[t].add(fname)
        for sp in wf["scripts"]:
            for hit in scripts.get(sp, []):
                wf_tgt[hit].add(fname)
    # Appels de workflows réutilisables : la cible appelée hérite.
    nodes = {}
    edges = {}
    for cname, crate in crates.items():
        for mname, mod in crate["mods"].items():
            nid = f"{cname}::{mname}"
            nodes[nid] = {
                "id": nid, "crate": cname, "name": mname, "loc": mod["loc"], "files": mod["files"],
                "path": mod["path"], "decl_line": mod["line"], "pub": mod["pub"], "reexp": mod["reexported"],
                "items": mod["items"], "in_lib": [], "in_x": [], "in_bin": [], "in_ex": [], "in_test": [],
                "wf": sorted(wf_mod.get((cname, mname), [])),
            }
    for cname, crate in crates.items():
        for mname, mod in crate["mods"].items():
            src = f"{cname}::{mname}"
            for used, n in mod["uses"].items():
                dst = f"{cname}::{used}"
                edges[(src, dst)] = n
                nodes[dst]["in_lib"].append(src)
            for other, used_map in mod.get("xuses", {}).items():
                for used, n in used_map.items():
                    dst = f"{other}::{used}"
                    edges[(src, dst)] = n
                    nodes[dst]["in_x"].append(src)

    key = {"bin": "in_bin", "example": "in_ex", "test": "in_test", "bench": "in_test"}
    tnodes = []
    for t in targets:
        tid = f"{t['kind']}:{t['crate']}:{t['name']}"
        short = f"{t['kind']}:{t['name']}"
        tn = {
            "id": tid, "crate": t["crate"], "kind": t["kind"], "name": t["name"], "loc": t["loc"], "path": t["path"],
            "files": t["files"], "flags": t["flags"], "wf": sorted(wf_tgt.get(short, [])), "ext": ext_hits.get(short, []),
            "uses": [f"{c}::{m}" for c, ms in t["uses"].items() for m in ms],
        }
        if t["kind"] in ("test", "bench") and not tn["wf"] and t["kind"] == "test":
            tn["wf"] = sorted(whole_tests.get(t["crate"], []))
        tnodes.append(tn)
        for m in tn["uses"]:
            nodes[m][key[t["kind"]]].append(tid)

    adj = collections.defaultdict(set)
    for (a, b) in edges:
        adj[a].add(b)

    def closure(starts):
        seen, stack = set(), list(starts)
        while stack:
            x = stack.pop()
            if x in seen:
                continue
            seen.add(x)
            stack.extend(adj[x])
        return seen

    tmap = {t["id"]: t for t in tnodes}
    product_ids = [p for p in config.get("product_entries", []) if p in tmap]
    missing_products = [p for p in config.get("product_entries", []) if p not in tmap]
    prod = closure(m for p in product_ids for m in tmap[p]["uses"])
    wired = closure(m for t in tnodes if (t["wf"] or t["ext"]) and t["kind"] in ("bin", "example") for m in t["uses"])
    ci_tested = closure(
        [f"{c}::{m}" for (c, m) in wf_mod if f"{c}::{m}" in nodes]
        + [m for t in tnodes if t["wf"] and t["kind"] in ("test", "bench") for m in t["uses"]]
    )
    binany = closure(m for t in tnodes if t["kind"] in ("bin", "example") for m in t["uses"])
    testany = closure(m for t in tnodes if t["kind"] in ("test", "bench") for m in t["uses"])
    libref = {b for (_, b) in edges}
    fan_out = collections.Counter(a for (a, _) in edges)
    for nid, n in nodes.items():
        if nid in prod:
            s = "produit"
        elif nid in wired:
            s = "workflow"
        elif nid in binany:
            s = "bin_hors_ci"
        elif nid in ci_tested:
            s = "test_ci"
        elif nid in testany:
            s = "test_seul"
        elif nid in libref:
            s = "lib_seul"
        else:
            s = "orphelin"
        n["status"] = s
        n["fan_in"] = len(set(n["in_lib"] + n["in_x"]))
        n["fan_out"] = fan_out[nid]

    for t in tnodes:
        if t["kind"] in ("test", "bench"):
            t["status"] = "test_ci" if t["wf"] else "test_seul"
        elif t["id"] in product_ids:
            t["status"] = "produit"
        elif t["wf"] or t["ext"]:
            t["status"] = "workflow"
        else:
            t["status"] = "jamais_lance"

    sccs = tarjan(sorted(nodes), adj)

    crate_rows = []
    for cname, crate in crates.items():
        tl = [t for t in tnodes if t["crate"] == cname]
        st = collections.Counter(nodes[f"{cname}::{m}"]["status"] for m in crate["mods"])
        crate_rows.append({
            "id": cname, "deps": crate["deps"], "dev_deps": crate["dev_deps"], "ext": crate["ext"],
            "deps_unused": sorted(set(crate["deps"]) - set(crate["deps_any"])),
            "deps_test_only": sorted(set(crate["deps_any"]) - set(crate["deps_used"])), "manifest": crate["manifest"],
            "mods": len(crate["mods"]), "loc_lib": sum(m["loc"] for m in crate["mods"].values()),
            "loc_targets": sum(t["loc"] for t in tl), "bins": sum(t["kind"] == "bin" for t in tl),
            "examples": sum(t["kind"] == "example" for t in tl), "tests": sum(t["kind"] in ("test", "bench") for t in tl),
            "status": dict(st), "lib": crate["lib"],
        })

    wf_rows = []
    for fname, wf in workflows.items():
        wf_rows.append({
            "id": fname, "targets": sorted(set(wf["targets"]) | {h for sp in wf["scripts"] for h in scripts.get(sp, [])}),
            "mods": sorted(f"{c}::{m}" for (c, m), fs in wf_mod.items() if fname in fs), "research": wf["research"],
            "calls": wf["calls"], "selfhosted": wf["selfhosted"], "pr": wf["pr"], "push": wf["push"],
            "dispatch": wf["dispatch"], "schedule": wf["schedule"], "broken": wf["broken"],
        })
    wf_research = {r for wf in workflows.values() for r in wf["research"]}

    return {
        "nodes": sorted(nodes.values(), key=lambda n: n["id"]),
        "edges": sorted([a, b, n] for (a, b), n in edges.items()),
        "targets": tnodes,
        "crates": crate_rows,
        "sccs": sccs,
        "workflows": wf_rows,
        "empty_filters": empty_filters,
        "missing_products": missing_products,
        "research": {
            "files": len(raw["research_files"]),
            "unreferenced": [p for p in raw["research_files"] if p not in wf_research],
            "missing": sorted(r for r in wf_research if r not in raw["research_files"]),
        },
        "docs": raw["docs"],
    }


def metrics(data, issues):
    st = collections.Counter(n["status"] for n in data["nodes"])
    sev = collections.Counter(i["severity"] for i in issues if not i.get("accepted"))
    return {
        "crates": len(data["crates"]),
        "modules": len(data["nodes"]),
        "loc": sum(c["loc_lib"] + c["loc_targets"] for c in data["crates"]),
        "bins": sum(1 for t in data["targets"] if t["kind"] in ("bin", "example")),
        "workflows": len(data["workflows"]),
        "orphelins": st.get("orphelin", 0),
        "tests_seuls": st.get("test_seul", 0) + st.get("test_ci", 0),
        "non_atteints": st.get("lib_seul", 0) + st.get("orphelin", 0),
        "jamais_lances": sum(1 for t in data["targets"] if t["kind"] in ("bin", "example") and t["status"] == "jamais_lance"),
        "cycles": len(data["sccs"]),
        "critique": sev.get("critique", 0),
        "eleve": sev.get("élevé", 0),
        "moyen": sev.get("moyen", 0),
        "faible": sev.get("faible", 0),
        "statuts": dict(st),
    }


def file_to_node(data):
    """Index chemin de fichier -> identifiant de module ou de cible."""
    idx = {}
    for t in data["targets"]:
        for f in t["files"]:
            idx.setdefault(f, t["id"])
    for n in data["nodes"]:
        base = n["path"]
        idx[base] = n["id"]
        folder = re.sub(r"\.rs$", "", base)
        if os.path.basename(base) == "mod.rs":
            folder = os.path.dirname(base)
        idx[folder + "/"] = n["id"]
    return idx


def node_of(path, idx):
    if path in idx:
        return idx[path]
    parts = path.split("/")
    for i in range(len(parts) - 1, 0, -1):
        hit = idx.get("/".join(parts[:i]) + "/")
        if hit:
            return hit
    return None
