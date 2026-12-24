#!/usr/bin/env python3
"""Split the SMD-1 DEV rows into read-only evaluation panels, one per source.

    python3 -I scripts/corpus/smd_dev_panels.py SMD_DIR OUT_DIR

Each panel is a DEV-only native manifest (same header and rows as SMD_DIR/native-manifest.tsv),
scorable with `sml-next-byte-eval --mode synthetic --data-root SMD_DIR/data --manifest PANEL
--q4 weights.q4 --pages 48829 --factorization msb --arms q4 --no-top1`. TEST is never listed.
OUT_DIR/panels.tsv lists panel, language, documents, bytes and manifest SHA-256. Panels partition
DEV, and Q4 losses are summed per document, so whole-DEV and per-language BPC are exact sums of
panel bits over panel bytes (no need to score a document twice).
"""
import collections, gzip, hashlib, json, sys
from pathlib import Path

smd, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
prov = {}
for line in gzip.open(smd / "provenance.jsonl.gz", "rt"):
    d = json.loads(line)
    prov[d["doc_id"]] = d
header, *rows = (smd / "native-manifest.tsv").read_text().splitlines()
panels = collections.defaultdict(list)
langs = collections.defaultdict(set)
for row in rows:
    role, path = row.split("\t", 2)[:2]
    if role != "DEV":
        continue
    d = prov[Path(path).stem]
    panels[d["source"]].append(row)
    langs[d["source"]].add(d["lang"])
with open(out / "panels.tsv", "w") as index:
    index.write("panel\tlang\tdocuments\tbytes\tmanifest_sha256\n")
    for name in sorted(panels):
        body = "\n".join([header, *panels[name]]) + "\n"
        (out / f"dev-{name}.tsv").write_text(body)
        size = sum(int(r.split("\t")[2]) for r in panels[name])
        lang = "+".join(sorted(langs[name]))
        index.write(f"{name}\t{lang}\t{len(panels[name])}\t{size}\t{hashlib.sha256(body.encode()).hexdigest()}\n")
print((out / "panels.tsv").read_text(), end="")
