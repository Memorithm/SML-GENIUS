#!/usr/bin/env python3
"""Near-duplicate check of SMD-1 DEV/TEST documents against historical SML exposure (SEEN).

    python3 -I seen_neardup.py SMD_DIR RUST_SHARDS_DIR CC_SUBSET_100_1.parquet OUT_DIR

Complements seen_overlap.py (identity, exact content, family and author keys), which cannot see a
modified fork under another owner or a re-OCRed newspaper issue. For each DEV/TEST document of the
code-* and commoncorpus-fr sources, its distinct long lines (whitespace-collapsed, >= 40 chars for
code, >= 60 for text) are matched against every SEEN file; containment = largest share of the
document's long lines found in ONE SEEN file. A document with containment >= 0.5 over >= 8 lines is
a near duplicate. Same SEEN sources and cc-s1b replay as seen_overlap.py.
Output: neardup.tsv (doc_id, role, source, long_lines, best_containment, seen_source) and a summary;
TEST text is read only to hash it, nothing from it is printed.
"""
import collections, glob, gzip, hashlib, json, re, sys
from pathlib import Path
import pyarrow.parquet as pq

SMD, RUST, CCP, OUT = (Path(a) for a in sys.argv[1:5])
WS = re.compile(r"\s+")
prov = {}
for line in gzip.open(SMD / "provenance.jsonl.gz", "rt"):
    d = json.loads(line); prov[d["doc_id"]] = d
kept = set()
for role in ("DEV", "TEST"):
    for line in (SMD / "cohort" / f"{role}.tsv").read_text().splitlines()[2:]:
        kept.add(line.split("\t", 1)[0])
def lines(text, minlen):
    out = set()
    for l in text.splitlines():
        l = WS.sub(" ", l).strip()
        if len(l) >= minlen and sum(c.isalnum() for c in l) >= minlen // 2: out.add(l)
    return out
index = {"code": collections.defaultdict(list), "text": collections.defaultdict(list)}
nlines = {}
for doc in sorted(kept):
    d = prov[doc]
    kind = "code" if d["source"].startswith("code-") else "text" if d["source"] == "commoncorpus-fr" else None
    if not kind: continue
    sub = "data/dev" if d["role"] == "DEV" else "evaluator-only-test/docs"
    ls = lines((SMD / sub / f"{doc}.txt").read_text(encoding="utf-8", errors="replace"), 40 if kind == "code" else 60)
    nlines[doc] = len(ls)
    for l in ls: index[kind][l].append(doc)
best = collections.defaultdict(lambda: (0.0, ""))
def scan(kind, text, src):
    ix = index[kind]; c = collections.Counter()
    for l in lines(text, 40 if kind == "code" else 60):
        for doc in ix.get(l, ()): c[doc] += 1
    for doc, n in c.items():
        r = n / nlines[doc]
        if r > best[doc][0]: best[doc] = (r, src)
for f in sorted(glob.glob(str(RUST / "*.parquet"))):
    for bt in pq.ParquetFile(f).iter_batches(columns=["text"], batch_size=20000):
        for t in bt.column(0).to_pylist(): scan("code", t or "", "rust-thor")
seen_sha, payload = set(), 0
LIC = {"public domain", "public-domain", "public domain mark", "pdm", "pdm-1.0", "public domain (us)", "public domain us",
       "cc0", "cc0-1.0", "cc0 1.0", "cc-0", "creative commons zero", "cc-by", "cc by", "cc-by-4.0", "cc-by 4.0",
       "cc by 4.0", "cc-by-3.0", "cc-by 3.0", "cc by 3.0"}
done = False
for bt in pq.ParquetFile(CCP).iter_batches(columns=["identifier", "license", "text"], batch_size=5000):
    for ident, l, t in zip(*(bt.column(i).to_pylist() for i in range(3))):
        if payload >= 524288000: done = True; break
        if (l or "").strip().lower() not in LIC or not (ident or "").strip(): continue
        tb = (t or "").encode()
        if not (128 <= len(tb) <= 8 * 1024 * 1024): continue
        s = hashlib.sha256(tb).hexdigest()
        if s in seen_sha: continue
        seen_sha.add(s); payload += len(tb)
        scan("text", t, "cc-s1b")
    if done: break
OUT.mkdir(parents=True, exist_ok=True)
flag = {doc for doc, (r, _) in best.items() if r >= 0.5 and nlines[doc] >= 8}
with open(OUT / "neardup.tsv", "w") as fo:
    fo.write("doc_id\trole\tsource\tlong_lines\tbest_containment\tseen_source\tnear_duplicate\n")
    for doc in sorted(nlines):
        r, src = best[doc]
        fo.write(f"{doc}\t{prov[doc]['role']}\t{prov[doc]['source']}\t{nlines[doc]}\t{r:.3f}\t{src}\t{int(doc in flag)}\n")
hist = collections.Counter()
for doc in nlines:
    r = best[doc][0]
    hist[(prov[doc]["role"], prov[doc]["source"], "0" if r == 0 else "<0.2" if r < .2 else "<0.5" if r < .5 else ">=0.5")] += 1
summary = {"checked_docs": len(nlines), "cc_s1b_payload": payload,
           "near_duplicates": collections.Counter(prov[x]["role"] + "|" + prov[x]["source"] for x in flag),
           "containment_histogram": {"|".join(k): v for k, v in sorted(hist.items())}}
(OUT / "neardup-summary.json").write_text(json.dumps(summary, indent=1) + "\n")
print(json.dumps(summary, indent=1))
