"""Git : activité récente, co-modifications, échantillons d'historique et
différence entre deux révisions."""

import collections
import datetime
import io
import os
import subprocess
import tarfile
import tempfile


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root, text=True, stderr=subprocess.DEVNULL)


def commit_info(root, rev="HEAD"):
    try:
        sha, date, subject = git(root, "log", "-1", "--format=%H%x1f%cs%x1f%s", rev).strip().split("\x1f", 2)
        return {"sha": sha, "short": sha[:7], "date": date, "subject": subject}
    except (OSError, subprocess.CalledProcessError, ValueError):
        return {"sha": None, "short": "inconnu", "date": datetime.date.today().isoformat(), "subject": ""}


def log_files(root, rev="HEAD", limit=3000):
    """Liste des commits (premier parent) avec leurs fichiers."""
    try:
        out = git(root, "log", "--first-parent", f"-n{limit}", "--format=@%H\x1f%cs\x1f%s", "--name-only", rev)
    except (OSError, subprocess.CalledProcessError):
        return []
    commits, cur = [], None
    for line in out.splitlines():
        if line.startswith("@"):
            sha, date, subject = line[1:].split("\x1f", 2)
            cur = {"sha": sha, "date": date, "subject": subject, "files": []}
            commits.append(cur)
        elif line.strip() and cur is not None:
            cur["files"].append(line.strip())
    return commits


def activity(commits, idx, node_of, days=30, today=None):
    """Commits récents par nœud, date de dernière modification et
    co-modifications entre nœuds (pour proposer des liaisons)."""
    today = today or (datetime.date.fromisoformat(commits[0]["date"]) if commits else datetime.date.today())
    since = (today - datetime.timedelta(days=days)).isoformat()
    recent = collections.Counter()
    last = {}
    cochange = collections.Counter()
    for c in commits:
        touched = {n for n in (node_of(f, idx) for f in c["files"]) if n}
        for n in touched:
            last.setdefault(n, c["date"])
            # Un commit de masse (formatage, renommage) ne dit rien du travail
            # en cours sur un module.
            if c["date"] >= since and len(touched) <= 40:
                recent[n] += 1
        if 1 < len(touched) <= 25:
            ordered = sorted(touched)
            for i, a in enumerate(ordered):
                for b in ordered[i + 1:]:
                    cochange[(a, b)] += 1
    return {"since": since, "days": days, "recent": dict(recent), "last": last, "cochange": cochange}


def sample_revisions(commits, weeks):
    """Un commit par semaine (le dernier de chaque semaine), du plus ancien au
    plus récent, sans la tête."""
    if not commits:
        return []
    head_date = datetime.date.fromisoformat(commits[0]["date"])
    picked, seen = [], set()
    for c in commits[1:]:
        d = datetime.date.fromisoformat(c["date"])
        week = (head_date - d).days // 7
        if week >= weeks:
            break
        if week in seen:
            continue
        seen.add(week)
        picked.append(c)
    return list(reversed(picked))


def checkout(root, rev):
    """Copie de travail d'une révision dans un dossier temporaire."""
    tmp = tempfile.mkdtemp(prefix="sml-topology-")
    data = subprocess.check_output(["git", "archive", "--format=tar", rev], cwd=root)
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        try:
            tar.extractall(tmp, filter="data")
        except TypeError:
            tar.extractall(tmp)
    return tmp


def issue_diff(base_issues, head_issues):
    b = {i["key"]: i for i in base_issues if not i.get("accepted")}
    h = {i["key"]: i for i in head_issues if not i.get("accepted")}
    return {
        "new": [h[k] for k in h if k not in b],
        "resolved": [b[k] for k in b if k not in h],
    }


def structure_diff(base, head):
    bn = {n["id"]: n for n in base["nodes"]}
    hn = {n["id"]: n for n in head["nodes"]}
    bt = {t["id"]: t for t in base["targets"]}
    ht = {t["id"]: t for t in head["targets"]}
    rank = {s: i for i, s in enumerate(["produit", "workflow", "bin_hors_ci", "test_ci", "test_seul", "lib_seul", "orphelin"])}
    changes = []
    for k in sorted(set(bn) & set(hn)):
        a, b = bn[k]["status"], hn[k]["status"]
        if a != b:
            changes.append({"id": k, "from": a, "to": b, "better": rank[b] < rank[a]})
    bf = {(t["id"], f) for t in base["targets"] for f in t.get("flags", [])}
    hf = {(t["id"], f) for t in head["targets"] for f in t.get("flags", [])}
    return {
        "modules_added": sorted(set(hn) - set(bn)),
        "modules_removed": sorted(set(bn) - set(hn)),
        "targets_added": sorted(set(ht) - set(bt)),
        "targets_removed": sorted(set(bt) - set(ht)),
        "flags_added": sorted(f"{t.split(':')[-1]} {f}" for t, f in hf - bf),
        "flags_removed": sorted(f"{t.split(':')[-1]} {f}" for t, f in bf - hf),
        "status_changes": changes,
        "loc_delta": sum(n["loc"] for n in hn.values()) - sum(n["loc"] for n in bn.values()),
    }


def cleanup(path):
    if path and path.startswith(tempfile.gettempdir()) and os.path.isdir(path):
        subprocess.call(["rm", "-rf", path])
