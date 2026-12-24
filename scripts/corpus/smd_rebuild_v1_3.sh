#!/bin/sh
# Rebuild SMD-1 v1.3 from the pinned public sources and verify every pin.
#
#   sh scripts/corpus/smd_rebuild_v1_3.sh OUT_ROOT
#
# OUT_ROOT/v1.1  smd_v1_build.py output (pinned Hugging Face revisions, needs network)
# OUT_ROOT/v1.2  v1.1 minus the rights quarantine (docs/corpus/smd1/quarantine-v1.2.tsv.gz)
# OUT_ROOT/v1.3  v1.2 minus DEV/TEST documents already seen by SML (seen-remove-v1.3.tsv.gz)
# OUT_ROOT/SEEN-v1.3.tsv, OUT_ROOT/REBUILD_COMPLETE
#
# Stops at the first manifest whose SHA-256 differs from the published one. TEST stays
# evaluator-only: it is written under */evaluator-only-test and never listed in a manifest.
# Requirements: those of smd_v1_build.py (Python >= 3.11, numpy, pyarrow, curl, huggingface.co).
set -eu
OUT=$1
HERE=$(cd "$(dirname "$0")" && pwd)
LISTS="$HERE/../../docs/corpus/smd1"
V11_SHA=2b19da964706633235eb3dcfd7323cba38792109b1e1917008c216f9359ab75b
V12_SHA=db141e6a51efaff320c6c63f08664d818d733970d6c3d1211bc1649d133a4ec5
V13_SHA=21f180c202ebbb2164e330dd9535312be28efacbc2d93b5870c393b9bd9bf944
V13_064=74be0ce8b40489cb58a199944bf0cfcc1a873ecff8db08b01cf3b6d886fc79a7
V13_512=e48a3a59367bd5cf879049be1938c35cb16f6e20ff939f32540e2c59dc8f0c49
V13_1G=cd813961307766d86863c4e07457c3413e391efcb62615c116ee82d7ec6715d0
V13_POLICY=d590a0faeef5da9c1469636891a920516209dda5e367f8f5117fc249e681822b
SEEN_SHA=ff7a8cc29c56561cb172c938721983622703b71b00713fb89327920c173f8b57
pin() { # file expected label
  got=$(sha256sum "$1" | cut -d ' ' -f 1)
  if [ "$got" != "$2" ]; then echo "SMD1_REBUILD_PIN_MISMATCH $3 got=$got want=$2"; exit 1; fi
  echo "SMD1_REBUILD_PIN_OK $3 $got"
}
if [ -s "$OUT/REBUILD_COMPLETE" ]; then
  pin "$OUT/v1.3/native-manifest.tsv" "$V13_SHA" v1.3
  echo "SMD1_REBUILD_REUSED $OUT"; exit 0
fi
mkdir -p "$OUT"
if [ ! -s "$OUT/v1.1/native-manifest.tsv" ]; then
  rm -rf "$OUT/v1.1"
  python3 -I "$HERE/smd_v1_build.py" "$OUT/v1.1"
fi
pin "$OUT/v1.1/native-manifest.tsv" "$V11_SHA" v1.1
rm -rf "$OUT/v1.2" "$OUT/v1.3"
python3 -I "$HERE/rights/smd_v1_2_apply.py" "$OUT/v1.1" "$OUT/v1.2" \
  "$LISTS/quarantine-v1.2.tsv.gz" "$LISTS/relabel-v1.2.tsv"
pin "$OUT/v1.2/native-manifest.tsv" "$V12_SHA" v1.2
empty="$OUT/empty-relabel.tsv"
printf 'doc_id\trole\tsource\tancien\tnouveau\tpreuve\n' > "$empty"
python3 -I "$HERE/rights/smd_v1_2_apply.py" "$OUT/v1.2" "$OUT/v1.3" \
  "$LISTS/seen-remove-v1.3.tsv.gz" "$empty" v1.3
pin "$OUT/v1.3/native-manifest.tsv" "$V13_SHA" v1.3
pin "$OUT/v1.3/native-manifest-064mib.tsv" "$V13_064" v1.3-064mib
pin "$OUT/v1.3/native-manifest-512mib.tsv" "$V13_512" v1.3-512mib
pin "$OUT/v1.3/native-manifest-1gib.tsv" "$V13_1G" v1.3-1gib
pin "$OUT/v1.3/cohort/POLICY.txt" "$V13_POLICY" v1.3-policy
gzip -dc "$LISTS/SEEN-v1.3.tsv.gz" > "$OUT/SEEN-v1.3.tsv"
pin "$OUT/SEEN-v1.3.tsv" "$SEEN_SHA" SEEN-v1.3
printf 'SMD1_REBUILD_V1\t%s\t%s\n' "$V13_SHA" "$SEEN_SHA" > "$OUT/REBUILD_COMPLETE"
echo "SMD1_REBUILD_DONE $OUT"
