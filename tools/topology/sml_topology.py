#!/usr/bin/env python3
"""Analyse topologique vivante de SML-GENIUS.

    python3 tools/topology/sml_topology.py build [--out target/topology]
        [--base REV] [--history-weeks 12] [--external RemoteOps=../RemoteOps ...]
    python3 tools/topology/sml_topology.py comment --report target/topology/report.json

`build` lit la copie de travail (et, pour la différence et l'historique, des
révisions antérieures via `git archive`), puis écrit :

* `sml-genius-structure.html` : page autonome (hors ligne) à ouvrir dans un
  navigateur ;
* `report.json` : toutes les données ;
* `report.md` : bilan de la dernière fusion (résumé de job, commentaire de PR) ;
* `prompt.md` : un prompt global décrivant le travail de raccordement à faire.

`comment` publie `report.md` sur la PR fusionnée si elle introduit ou résout
des problèmes (jeton `GITHUB_TOKEN`, dépôt `GITHUB_REPOSITORY`).
"""

import argparse
import datetime
import json
import os
import re
import sys
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import analyze  # noqa: E402
import extract  # noqa: E402
import history  # noqa: E402
import issues as issues_mod  # noqa: E402
import layers as layers_mod  # noqa: E402
import overlays as overlays_mod  # noqa: E402
import render  # noqa: E402

EXTERNAL_SNAPSHOT = os.path.join(HERE, "data", "external_launchers.json")


def load_config():
    with open(os.path.join(HERE, "config.json"), encoding="utf-8") as handle:
        return json.load(handle)


def load_external():
    if os.path.exists(EXTERNAL_SNAPSHOT):
        with open(EXTERNAL_SNAPSHOT, encoding="utf-8") as handle:
            return json.load(handle)
    return {"hits": {}, "repos": {}}


def pipeline(root, external, config, commits, full=True):
    raw = extract.extract(root)
    data = analyze.analyze(raw, external, config)
    idx = analyze.file_to_node(data)
    act = history.activity(commits, idx, analyze.node_of, days=config.get("activity_days", 30))
    lay = layers_mod.discover(raw, data, act)
    ov = overlays_mod.load(root, HERE, data) if full else {"maps": [], "snapshots": [], "issues": []}
    found = issues_mod.build(data, act, lay, config, ov, root)
    return {"raw": raw, "data": data, "act": act, "layers": lay, "overlays": ov, "issues": found,
            "metrics": analyze.metrics(data, found)}


def at_revision(root, rev, external, config, commits, full=True):
    tmp = history.checkout(root, rev)
    try:
        return pipeline(tmp, external, config, commits, full=full)
    finally:
        history.cleanup(tmp)


def pr_number(subject):
    m = re.search(r"\(#(\d+)\)\s*$", subject or "")
    return int(m.group(1)) if m else None


def build(args):
    root = os.path.abspath(args.root)
    config = load_config()
    external = load_external()
    if args.external:
        repos = dict(item.split("=", 1) for item in args.external)
        raw_targets = extract.extract(root)["targets"]
        external = extract.scan_external(repos, raw_targets)
        external["generated_at"] = datetime.date.today().isoformat()
        os.makedirs(os.path.dirname(EXTERNAL_SNAPSHOT), exist_ok=True)
        with open(EXTERNAL_SNAPSHOT, "w", encoding="utf-8") as handle:
            json.dump(external, handle, indent=1, ensure_ascii=False)
            handle.write("\n")
        print(f"lanceurs externes : {len(external['hits'])} cibles ({', '.join(repos)})", file=sys.stderr)

    head = history.commit_info(root, "HEAD")
    head["pr"] = pr_number(head["subject"])
    commits = history.log_files(root)
    cur = pipeline(root, external, config, commits)
    print(f"tête {head['short']} : {cur['metrics']['modules']} modules, {len(cur['issues'])} problèmes", file=sys.stderr)

    base_rev = args.base
    if base_rev is None and len(commits) > 1:
        base_rev = commits[1]["sha"]
    diff = None
    if base_rev and not re.fullmatch(r"0+", base_rev):
        try:
            base = at_revision(root, base_rev, external, config, commits)
            info = history.commit_info(root, base_rev)
            diff = {"base": info, **history.issue_diff(base["issues"], cur["issues"]),
                    **history.structure_diff(base["data"], cur["data"]), "base_metrics": base["metrics"]}
            print(f"base {info['short']} : {len(diff['new'])} nouveaux, {len(diff['resolved'])} résolus", file=sys.stderr)
        except Exception as err:  # noqa: BLE001 - une base illisible ne bloque pas le rapport
            print(f"base {base_rev} illisible : {err}", file=sys.stderr)

    series = []
    if args.history_weeks:
        for c in history.sample_revisions(commits, args.history_weeks):
            try:
                snap = at_revision(root, c["sha"], external, config, commits, full=False)
            except Exception as err:  # noqa: BLE001
                print(f"historique {c['sha'][:7]} ignoré : {err}", file=sys.stderr)
                continue
            series.append({"sha": c["sha"][:7], "date": c["date"], "subject": c["subject"], "metrics": snap["metrics"],
                           "keys": sorted(i["key"] for i in snap["issues"] if not i.get("accepted"))})
            print(f"historique {c['date']} {c['sha'][:7]}", file=sys.stderr)
    series.append({"sha": head["short"], "date": head["date"], "subject": head["subject"], "metrics": cur["metrics"],
                   "keys": sorted(i["key"] for i in cur["issues"] if not i.get("accepted"))})
    for issue in cur["issues"]:
        since = head["date"]
        for point in reversed(series):
            if issue["key"] in point["keys"]:
                since = point["date"]
            else:
                break
        issue["since"] = since
        issue["new"] = bool(diff and any(n["key"] == issue["key"] for n in diff["new"]))
    for point in series:
        point["issues"] = len(point.pop("keys"))

    prompt = issues_mod.global_prompt(head, cur["issues"], diff, cur["layers"], config["repo"])
    report = {
        "generated_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%MZ"),
        "repo": config["repo"], "head": head, "metrics": cur["metrics"], "issues": cur["issues"], "diff": diff,
        "history": series, "layers": cur["layers"], "maps": cur["overlays"]["maps"],
        "snapshots": cur["overlays"]["snapshots"], "external": {"repos": external.get("repos", {}), "generated_at": external.get("generated_at")},
        "activity": {"since": cur["act"]["since"], "days": cur["act"]["days"], "recent": cur["act"]["recent"]},
        "graph": {k: cur["data"][k] for k in ("nodes", "edges", "targets", "crates", "sccs", "workflows", "research")},
        "statuses": analyze.STATUS_LABEL, "prompt": prompt,
    }
    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "report.json"), "w", encoding="utf-8") as handle:
        json.dump(report, handle, ensure_ascii=False)
    with open(os.path.join(args.out, "report.md"), "w", encoding="utf-8") as handle:
        handle.write(render.markdown(report))
    with open(os.path.join(args.out, "prompt.md"), "w", encoding="utf-8") as handle:
        handle.write(prompt + "\n")
    html_path = os.path.join(args.out, "sml-genius-structure.html")
    with open(html_path, "w", encoding="utf-8") as handle:
        handle.write(render.html(report, HERE))
    print(html_path)
    return report


def api(method, url, token, body=None):
    req = urllib.request.Request(url, method=method, data=json.dumps(body).encode() if body is not None else None)
    req.add_header("Authorization", f"Bearer {token}")
    req.add_header("Accept", "application/vnd.github+json")
    req.add_header("User-Agent", "sml-topology")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read() or b"null")


def comment(args):
    report = json.load(open(args.report, encoding="utf-8"))
    diff = report.get("diff") or {}
    if not args.always and not (diff.get("new") or diff.get("resolved")):
        print("aucun problème introduit ni résolu : pas de commentaire")
        return
    token, repo = os.environ.get("GITHUB_TOKEN"), os.environ.get("GITHUB_REPOSITORY", report["repo"])
    if not token:
        print("GITHUB_TOKEN absent : pas de commentaire", file=sys.stderr)
        return
    sha = report["head"]["sha"]
    try:
        prs = api("GET", f"https://api.github.com/repos/{repo}/commits/{sha}/pulls", token)
    except urllib.error.URLError as err:
        print(f"API GitHub injoignable : {err}", file=sys.stderr)
        return
    if not prs:
        print("aucune PR associée à ce commit")
        return
    number = prs[0]["number"]
    marker = f"<!-- sml-topology:{sha} -->"
    existing = api("GET", f"https://api.github.com/repos/{repo}/issues/{number}/comments?per_page=100", token)
    if any(marker in (c.get("body") or "") for c in existing):
        print("commentaire déjà publié")
        return
    body = marker + "\n" + open(os.path.join(os.path.dirname(args.report), "report.md"), encoding="utf-8").read()
    if args.run_url:
        body += f"\n\nPage complète (onglets, liaisons proposées, prompt global) : artefact `sml-genius-structure` du [run]({args.run_url})."
    api("POST", f"https://api.github.com/repos/{repo}/issues/{number}/comments", token, {"body": body})
    print(f"commentaire publié sur #{number}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="analyser le dépôt et écrire la page")
    b.add_argument("--root", default=".")
    b.add_argument("--out", default="target/topology")
    b.add_argument("--base", default=None, help="révision de comparaison (défaut : commit précédent de main)")
    b.add_argument("--history-weeks", type=int, default=12, help="semaines d'historique échantillonnées (0 : aucune)")
    b.add_argument("--external", action="append", metavar="NOM=CHEMIN",
                   help="dépôt voisin à scanner (RemoteOps, scirust) ; met à jour data/external_launchers.json")
    c = sub.add_parser("comment", help="commenter la PR fusionnée")
    c.add_argument("--report", default="target/topology/report.json")
    c.add_argument("--run-url", default=None)
    c.add_argument("--always", action="store_true")
    args = parser.parse_args(argv)
    if args.cmd == "build":
        build(args)
    else:
        comment(args)


if __name__ == "__main__":
    main()
