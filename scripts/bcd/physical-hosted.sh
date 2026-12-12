#!/usr/bin/env bash
# SML-BCD physical panel hosted smoke: run and audit. Usage: physical-hosted.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_physical to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/process-resource.txt" timeout 480s target/release/examples/boolean_causal_physical > "$out/pairs.csv"
test "$(wc -l < "$out/pairs.csv")" -eq 673
cat "$out/pairs.csv"
cat "$out/process-resource.txt"
