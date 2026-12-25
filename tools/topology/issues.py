"""Problèmes détectés, suggestions de correction et suggestions de liaisons
(où brancher un module ou une couche isolés)."""

import collections
import os
import re

SEVERITIES = ["critique", "élevé", "moyen", "faible", "info"]
COMMON_WORDS = {"sml", "core", "mod", "lib", "src", "rs", "the", "of", "v1", "v2", "bin", "main", "test", "tests", "and"}


def words(name):
    return {w for w in re.split(r"[^a-z0-9]+", name.lower()) if w and w not in COMMON_WORDS and len(w) > 1}


def _ident(crate):
    return crate.replace("-", "_")


def _fn_items(node):
    fns = [i.split(" ", 1)[1] for i in node.get("items", []) if i.startswith("fn ")]
    types = [i.split(" ", 1)[1] for i in node.get("items", []) if not i.startswith("fn ")]
    return fns, types


class Linker:
    """Propose des points de raccordement pour un module isolé."""

    def __init__(self, data, act):
        self.nodes = {n["id"]: n for n in data["nodes"]}
        self.targets = {t["id"]: t for t in data["targets"]}
        self.uses = collections.defaultdict(set)
        for a, b, _ in data["edges"]:
            self.uses[a].add(b)
        for t in data["targets"]:
            self.uses[t["id"]] |= set(t["uses"])
        self.hosts = [t["id"] for t in data["targets"] if t["kind"] in ("bin", "example") and t["status"] in ("produit", "workflow")]
        self.hosts += [n["id"] for n in data["nodes"] if n["status"] == "produit"]
        self.co = collections.Counter()
        for (a, b), n in act["cochange"].items():
            self.co[(a, b)] = n
            self.co[(b, a)] = n

    def label(self, hid):
        if hid in self.targets:
            t = self.targets[hid]
            return f"{t['kind']} `{t['name']}`", t["path"]
        n = self.nodes[hid]
        return f"module `{hid}`", n["path"]

    def suggest(self, mid, k=2):
        m = self.nodes[mid]
        mu = self.uses[mid]
        mw = words(m["name"])
        out = []
        # Un hôte dont le module dépend déjà (même indirectement) créerait un
        # cycle : on l'écarte.
        deps, stack = set(), list(mu)
        while stack:
            x = stack.pop()
            if x not in deps:
                deps.add(x)
                stack.extend(self.uses[x])
        for hid in self.hosts:
            if hid == mid or hid in deps:
                continue
            reasons, score = [], 0.0
            hu = self.uses[hid]
            if mu:
                shared = mu & hu
                if shared:
                    score += 2.0 * len(shared) / len(mu)
                    reasons.append(f"utilise déjà {len(shared)} des {len(mu)} modules dont il dépend")
            co = self.co.get((mid, hid), 0)
            if co:
                score += min(3.0, 1.0 * co)
                reasons.append(f"modifié avec lui dans {co} commit{'s' if co > 1 else ''}")
            hname = self.targets[hid]["name"] if hid in self.targets else self.nodes[hid]["name"]
            common = mw & words(hname)
            if common:
                score += 2.0 * len(common) / max(1, len(mw))
                reasons.append("nom proche (" + ", ".join(sorted(common)) + ")")
            hcrate = self.targets[hid]["crate"] if hid in self.targets else self.nodes[hid]["crate"]
            if hcrate == m["crate"] and score > 0:
                score += 0.3
            if hid in self.nodes:
                score *= 0.7  # un point d'entrée lancé vaut mieux qu'un module intermédiaire
            if score >= 0.8:
                out.append((round(score, 2), hid, reasons))
        out.sort(key=lambda x: (-x[0], x[1]))
        result = []
        fns, types = _fn_items(m)
        crate_path = _ident(m["crate"])
        for score, hid, reasons in out[:k]:
            label, path = self.label(hid)
            hcrate = self.targets[hid]["crate"] if hid in self.targets else self.nodes[hid]["crate"]
            prefix = "crate" if (hcrate == m["crate"] and hid in self.nodes) else crate_path
            items = (fns[:2] + types[:1]) or ["…"]
            code = f"use {prefix}::{m['name']}::{{{', '.join(items)}}};"
            result.append({"host": hid, "label": label, "path": path, "score": score, "reasons": reasons, "code": code})
        return result


def build(data, act, layers_info, config, overlays, root):
    issues = []
    accepted = config.get("accepted", {})
    recent = act["recent"]
    linker = Linker(data, act)
    nodes = {n["id"]: n for n in data["nodes"]}

    def add(key, severity, category, title, detail, fix, path=None, line=None, node=None, links=None, active=0):
        issue = {
            "key": key, "severity": severity, "category": category, "title": title, "detail": detail, "fix": fix,
            "path": path, "line": line, "node": node, "links": links or [], "recent": active,
        }
        if key in accepted:
            issue["accepted"] = accepted[key]
        issues.append(issue)

    # 1. Références CI cassées : un job qui passe sans rien tester.
    for wf in data["workflows"]:
        for ref in wf["broken"]:
            kind, name = ref.split(":", 1)
            add(f"ci_ref:{wf['id']}:{ref}", "critique", "CI cassée",
                f"Le workflow {wf['id']} lance un {kind} « {name} » qui n'existe pas",
                "La commande échoue, ou ne lance plus ce qui était prévu.",
                f"Corriger le nom dans `.github/workflows/{wf['id']}` (cibles proches : voir l'onglet Code) ou supprimer l'étape.",
                path=f".github/workflows/{wf['id']}")
    for f in data["empty_filters"]:
        add(f"ci_filter:{f['workflow']}:{f['package']}:{f['filter']}", "critique", "CI cassée",
            f"`cargo test -p {f['package']} {f['filter']}` ne correspond à aucun test",
            f"Dans {f['workflow']}, ce filtre ne sélectionne aucun test : le job réussit sans rien exécuter.",
            "Corriger le filtre pour qu'il désigne un test existant, ou supprimer l'étape.",
            path=f".github/workflows/{f['workflow']}", line=f["line"])
    for r in data["research"]["missing"]:
        add(f"ci_research:{r}", "critique", "CI cassée", f"Fichier de recherche absent : {r}",
            "Un workflow compile ce fichier, qui n'existe plus.", "Restaurer le fichier ou retirer l'étape du workflow.", path=r)
    for p in data["missing_products"]:
        add(f"product:{p}", "critique", "Point d'entrée", f"Point d'entrée produit introuvable : {p}",
            "Il est déclaré dans `tools/topology/config.json` mais n'existe plus dans le workspace.",
            "Mettre à jour `product_entries` dans la configuration.")

    # 2. Modules sans consommateur ou isolés.
    for n in data["nodes"]:
        st, nid = n["status"], n["id"]
        act_n = recent.get(nid, 0)
        crate_lib = next((c["lib"] for c in data["crates"] if c["id"] == n["crate"]), None)
        if st == "orphelin":
            links = linker.suggest(nid)
            fix = (f"Le brancher (voir les liaisons proposées) ou retirer `mod {n['name']};` de `{crate_lib}` "
                   f"(ligne {n['decl_line']}) et ses {n['files']} fichier(s), {n['loc']} lignes.")
            add(f"orphelin:{nid}", "élevé", "Module orphelin", f"{nid} n'a aucun consommateur",
                f"Ni module, ni bin, ni test ne l'utilise ({n['loc']} lignes).", fix,
                path=n["path"], node=nid, links=links, active=act_n)
        elif st in ("test_seul", "test_ci", "lib_seul"):
            links = linker.suggest(nid)
            who = "des tests" if st != "lib_seul" else "des modules eux-mêmes non atteints"
            sev = "élevé" if act_n else "moyen"
            fix = ("Ajouter un point d'entrée qui l'utilise (bin ou exemple lancé par un workflow), avec un test côté modèle "
                   "chemin désactivé/activé ; sinon le déclarer banc d'essai dans l'allowlist.")
            add(f"ilot:{nid}", sev, "Îlot non raccordé" if st != "lib_seul" else "Module non atteint",
                f"{nid} n'est atteint que par {who}",
                (f"Modifié {act_n} fois ces {act['days']} derniers jours sans raccord au modèle. " if act_n else "")
                + f"Consommateurs : {', '.join((n['in_test'] or n['in_lib'] + n['in_x'])[:4]) or 'tests unitaires'}.",
                fix, path=n["path"], node=nid, links=links, active=act_n)
        if n["loc"] > config.get("giant_module_loc", 8000):
            add(f"geant:{nid}", "faible", "Module géant", f"{nid} : {n['loc']} lignes",
                "Un module de cette taille concentre plusieurs responsabilités et ralentit la compilation.",
                "Le découper par responsabilité en sous-modules.", path=n["path"], node=nid, active=act_n)

    # 3. Bins et exemples jamais lancés.
    for t in data["targets"]:
        if t["kind"] in ("bin", "example") and t["status"] == "jamais_lance":
            cmd = f"cargo run -p {t['crate']} --{t['kind']} {t['name']} -- --help"
            add(f"jamais_lance:{t['id']}", "faible", "Jamais lancé", f"{t['kind']} {t['name']} ({t['crate']}) n'est lancé par aucun workflow",
                "Aucun workflow SML, RemoteOps ou scirust ne l'exécute : il peut casser sans que personne ne le voie.",
                f"Ajouter au moins un essai de fumée (`{cmd}`) dans un workflow, ou le retirer s'il est obsolète.",
                path=t["path"], node=t["id"], active=recent.get(t["id"], 0))

    # 4. Cycles.
    edge_n = {(a, b): n for a, b, n in data["edges"]}
    for comp in data["sccs"]:
        inner = sorted(((edge_n[(a, b)], a, b) for a in comp for b in comp if (a, b) in edge_n))
        weakest = inner[0] if inner else None
        add("cycle:" + "|".join(comp), "moyen", "Cycle", "Dépendance circulaire : " + " ⇄ ".join(c.split("::")[-1] for c in comp),
            f"{len(comp)} modules dépendent les uns des autres ({comp[0].split('::')[0]}).",
            (f"Couper la dépendance la plus faible : {weakest[1]} → {weakest[2]} ({weakest[0]} référence(s)), "
             "en déplaçant les éléments partagés dans un module commun.") if weakest else "Extraire les éléments partagés.",
            path=nodes[comp[0]]["path"], node=comp[0])

    # 5. Dépendances déclarées mais inutilisées.
    for c in data["crates"]:
        for dep in c["deps_unused"]:
            add(f"dep:{c['id']}:{dep}", "faible", "Dépendance inutile", f"{c['id']} déclare {dep} sans l'utiliser",
                "Aucun `use` ni chemin ne la référence.", f"Retirer `{dep}` de `{c['manifest']}`.", path=c["manifest"])
        for dep in c["deps_test_only"]:
            add(f"dep_test:{c['id']}:{dep}", "moyen", "Dépendance de test seulement",
                f"{c['id']} dépend de {dep}, mais seuls ses tests ou exemples l'utilisent",
                f"Le code de `src/` n'appelle jamais {dep} : la liaison annoncée par Cargo.toml n'existe que dans les tests.",
                f"Brancher {dep} dans le code de {c['id']} si la liaison est voulue, sinon la passer en `[dev-dependencies]` dans `{c['manifest']}`.",
                path=c["manifest"])

    # 6. Documents qui citent des fichiers disparus.
    for d in data["docs"]:
        missing = [p for p in d["cited"] if not os.path.exists(os.path.join(root, p))]
        if missing:
            add(f"doc:{d['path']}", "faible", "Doc périmée", f"{d['path']} cite {len(missing)} fichier(s) disparu(s)",
                "Chemins introuvables : " + ", ".join(missing[:5]) + ("…" if len(missing) > 5 else ""),
                "Mettre à jour les chemins ou marquer le document comme historique.", path=d["path"])

    # 7. Couches non raccordées.
    for layer in layers_info["layers"]:
        mods = [c for c in layer["code"] if c in nodes]
        isolated = [c for c in mods if nodes[c]["status"] in ("test_ci", "test_seul", "lib_seul", "orphelin")]
        if layer["state"] in ("tests", "non_atteint") and isolated:
            links = []
            for c in isolated[:2]:
                links += linker.suggest(c, k=1)
            sev = "élevé" if layer["recent"] else "moyen"
            add(f"couche:{layer['id']}", sev, "Couche non raccordée", f"Couche {layer['id']} : code présent, aucun chemin vers le modèle",
                f"Code : {', '.join(layer['code'][:4])}. État : {'tests seulement' if layer['state'] == 'tests' else 'non atteint'}.",
                "La raccorder à un point d'entrée lancé (voir les liaisons proposées) ou la clore comme rejetée dans sa doc.",
                path=nodes[mods[0]]["path"] if mods else None, node=mods[0] if mods else None, links=links, active=layer["recent"])

    # 8. Couches détaillées (cartes déclarées, instantanés) devenues fausses.
    issues += overlays.get("issues", [])
    for i in issues:
        if i["key"] in accepted:
            i["accepted"] = accepted[i["key"]]

    if data["research"]["unreferenced"]:
        add("recherche:non_referencee", "info", "Recherche", f"{len(data['research']['unreferenced'])} fichiers de `research/` ne sont compilés par aucun workflow",
            "Ils ne sont vérifiés par rien.", "Les compiler dans un workflow ou les archiver.")

    order = {s: i for i, s in enumerate(SEVERITIES)}
    issues.sort(key=lambda i: (bool(i.get("accepted")), order[i["severity"]], -i["recent"], i["category"], i["key"]))
    return issues


def global_prompt(head, issues, diff, layers_info, repo):
    """Un seul prompt, prêt à coller dans un agent de code, qui décrit le
    travail de raccordement à faire."""
    live = [i for i in issues if not i.get("accepted")]
    by = collections.defaultdict(list)
    for i in live:
        by[i["severity"]].append(i)
    lines = [
        f"Tu travailles sur le dépôt {repo}, branche main, commit {head['short']} ({head['date']}).",
        "Lis d'abord AGENTS.md et respecte ses règles : chaque raccord nomme son point d'entrée SML-GENIUS, "
        "ajoute un test côté modèle chemin désactivé/activé avec les mêmes entrées et le même budget, "
        "et passe les garde-fous locaux (fmt, clippy -D warnings, tests du workspace). N'entraîne rien et "
        "n'ouvre aucun jeu TEST scellé.",
        "",
        "Objectif : corriger les manques de connexion relevés par l'analyse topologique "
        "(`python3 tools/topology/sml_topology.py build`). Travaille par lots, une PR par lot, dans cet ordre :",
        "",
    ]
    if diff and diff.get("new"):
        lines.append("Lot 0 — régressions introduites par la dernière fusion :")
        for i in diff["new"][:12]:
            lines.append(f"- {i['title']}. {i['fix']}")
        lines.append("")
    sections = [
        ("critique", "Lot 1 — CI qui passe sans rien vérifier"),
        ("élevé", "Lot 2 — modules orphelins, travail récent non raccordé, cartes devenues fausses"),
        ("moyen", "Lot 3 — îlots atteints seulement par des tests, couches non raccordées, cycles"),
    ]
    for sev, title in sections:
        if not by[sev]:
            continue
        lines.append(title + " :")
        for i in by[sev][:25]:
            where = f" (`{i['path']}`" + (f" ligne {i['line']}" if i.get("line") else "") + ")" if i.get("path") else ""
            lines.append(f"- {i['title']}{where}. {i['fix']}")
            for link in i["links"][:1]:
                lines.append(f"  Raccord proposé : {link['label']} (`{link['path']}`) — {'; '.join(link['reasons'])}. Point de départ : `{link['code']}`")
        if len(by[sev]) > 25:
            lines.append(f"- … et {len(by[sev]) - 25} autres de même gravité (voir la page).")
        lines.append("")
    low = by["faible"]
    if low:
        cats = collections.Counter(i["category"] for i in low)
        lines.append("Lot 4 — hygiène (faible gravité) : " + ", ".join(f"{n} × {c}" for c, n in cats.most_common()) + ". "
                     "Pour les bins jamais lancés, ajouter un essai de fumée `--help` dans un workflow existant ou les retirer.")
        lines.append("")
    lines += [
        "Quand un élément doit rester tel quel (banc d'essai volontaire, archive), ajoute sa clé avec une raison dans "
        "`accepted` de `tools/topology/config.json` au lieu de le corriger.",
        "À la fin de chaque lot, relance l'analyse et vérifie que les éléments traités ont disparu sans en créer de nouveaux.",
    ]
    return "\n".join(lines)
