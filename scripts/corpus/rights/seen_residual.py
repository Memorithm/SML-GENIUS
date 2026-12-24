#!/usr/bin/env python3
"""Residual SEEN check of SMD-1 DEV/TEST against corpora that exist only on the training host.

    python3 -I seen_residual.py SMD_DIR OUT_DIR LABEL=PATH [LABEL=PATH ...]

Each PATH is a file or a directory (walked recursively; regular files only, symlinks refused).
Every DEV/TEST document of SMD_DIR is compared with every source, whatever its own SMD source:
  exact     the document's SHA-256 equals a source file's SHA-256, or its whitespace-normalised
            text occurs as one source line block (same normalised SHA-256);
  lines     share of the document's distinct long lines (whitespace-collapsed, >= 60 chars,
            >= 30 alphanumeric) found anywhere in the source (union, conservative).
A document is a residual collision when exact, or lines >= 0.5 over >= 8 long lines.
Output: residual.tsv (doc_id, role, source, long_lines, label, containment, exact) for documents
with any shared line, and residual-summary.json. Prints SMD1_SEEN_RESIDUAL verdict=CLEAN|FOUND.
TEST text is read only to hash it; nothing from it is written.
"""
import collections, gzip, hashlib, json, os, re, stat, sys
from pathlib import Path

SMD, OUT = Path(sys.argv[1]), Path(sys.argv[2])
SOURCES = [a.split("=", 1) for a in sys.argv[3:]]
WS = re.compile(r"\s+")
def norm_line(l):
    l = WS.sub(" ", l).strip()
    return l if len(l) >= 60 and sum(c.isalnum() for c in l) >= 30 else None
prov = {}
for line in gzip.open(SMD / "provenance.jsonl.gz", "rt"):
    d = json.loads(line); prov[d["doc_id"]] = d
docs = []
for role in ("DEV", "TEST"):
    for line in (SMD / "cohort" / f"{role}.tsv").read_text().splitlines()[2:]:
        docs.append(line.split("\t", 1)[0])
index, nlines, by_sha, by_norm = collections.defaultdict(list), {}, {}, {}
for doc in docs:
    sub = "data/dev" if prov[doc]["role"] == "DEV" else "evaluator-only-test/docs"
    raw = (SMD / sub / f"{doc}.txt").read_bytes()
    by_sha[hashlib.sha256(raw).hexdigest()] = doc
    text = raw.decode("utf-8", errors="replace")
    by_norm[hashlib.sha256(WS.sub(" ", text).strip().encode()).hexdigest()] = doc
    ls = {n for n in map(norm_line, text.splitlines()) if n}
    nlines[doc] = len(ls)
    for l in ls: index[l].append(doc)
def files(path):
    p = Path(path)
    st = os.lstat(p)
    if stat.S_ISLNK(st.st_mode): raise SystemExit(f"symlink refused: {p}")
    if stat.S_ISREG(st.st_mode): yield p; return
    for root, dirs, names in os.walk(p, followlinks=False):
        dirs.sort()
        for n in sorted(names):
            q = Path(root) / n
            if stat.S_ISREG(os.lstat(q).st_mode): yield q
found = collections.defaultdict(lambda: collections.defaultdict(set))
exact = collections.defaultdict(set)
read = collections.Counter()
for label, path in SOURCES:
    for f in files(path):
        h = hashlib.sha256()
        block = []
        with open(f, "rb") as fh:
            for raw in fh:
                h.update(raw); read[label] += len(raw)
                t = raw.decode("utf-8", errors="replace")
                n = norm_line(t)
                if n and n in index:
                    for doc in index[n]: found[doc][label].add(n)
                if len(block) < 4096: block.append(t)
        if h.hexdigest() in by_sha: exact[by_sha[h.hexdigest()]].add(label)
        whole = hashlib.sha256(WS.sub(" ", "".join(block)).strip().encode()).hexdigest()
        if whole in by_norm: exact[by_norm[whole]].add(label)
OUT.mkdir(parents=True, exist_ok=True)
hits = set()
with open(OUT / "residual.tsv", "w") as fo:
    fo.write("doc_id\trole\tsource\tlong_lines\tlabel\tcontainment\texact\n")
    for doc in sorted(set(found) | set(exact)):
        for label in sorted(set(found[doc]) | exact[doc]):
            r = len(found[doc][label]) / nlines[doc] if nlines[doc] else 0.0
            bad = label in exact[doc] or (r >= 0.5 and nlines[doc] >= 8)
            if bad: hits.add(doc)
            fo.write(f"{doc}\t{prov[doc]['role']}\t{prov[doc]['source']}\t{nlines[doc]}\t{label}\t{r:.3f}\t{int(label in exact[doc])}\n")
summary = {"documents_checked": len(docs), "bytes_read": dict(read),
           "collisions": collections.Counter(prov[d]["role"] + "|" + prov[d]["source"] for d in hits),
           "documents_with_any_shared_line": len(set(found) | set(exact))}
(OUT / "residual-summary.json").write_text(json.dumps(summary, indent=1) + "\n")
print(json.dumps(summary, indent=1))
print(f"SMD1_SEEN_RESIDUAL verdict={'FOUND' if hits else 'CLEAN'} collisions={len(hits)}")
