#!/bin/sh
# SMD-1 rights audit (v1.1 -> v1.2). Usage: sh run_audit.sh V11_DIR WORK_DIR
# Downloads three pinned public metadata sources, scans every document, writes
# WORK_DIR/out/{quarantine,relabel,jaune}-v1.2.tsv and the stratified sample.
# TEST documents are only matched by rules: no TEST text or snippet is written.
set -eu
V11=$1; W=$2; H=$(dirname "$0")
mkdir -p "$W/out" "$W/arxivmeta" "$W/pgmeta"
ARXIV_REV=c428226b689a0e17db2cd55265133b9eca15d97f   # librarian-bots/arxiv-metadata-snapshot
PG_REV=61b2a2296f8a8a8b6f98f89f76f83b4badfadd81      # LeData/media-metadata-gutenberg-books
for i in 00 01 02 03 04 05 06 07 08 09 10; do
  f=train-000$i-of-00011.parquet
  [ -s "$W/arxivmeta/$f" ] || curl -sSfL --retry 8 --retry-delay 10 -o "$W/arxivmeta/$f" \
    "https://huggingface.co/datasets/librarian-bots/arxiv-metadata-snapshot/resolve/$ARXIV_REV/data/$f"
done
[ -s "$W/pgmeta/pg.parquet" ] || curl -sSfL --retry 8 -o "$W/pgmeta/pg.parquet" \
  "https://huggingface.co/datasets/LeData/media-metadata-gutenberg-books/resolve/$PG_REV/data/train-00000-of-00001.parquet"
python3 -I "$H/arxiv_check.py" "$V11/provenance.jsonl.gz" "$W/arxivmeta" "$W/out/arxiv-check.json"
python3 -I "$H/pg_check.py" "$V11/provenance.jsonl.gz" "$W/pgmeta/pg.parquet" "$W/out/pg-check.json"
python3 -I "$H/pg_refine.py" "$W/out/pg-check.json" "$W/pgmeta/pg.parquet"
python3 -I "$H/cc_meta.py" "$V11/provenance.jsonl.gz" "$W/out/cc-meta.json"
python3 -I "$H/marker_scan.py" "$V11" "$W/out/markers.jsonl.gz"
python3 -I "$H/classify.py" "$V11" "$W"
python3 -I "$H/relabel.py" "$V11" "$W"
python3 -I "$H/sample.py" "$V11" "$W"
