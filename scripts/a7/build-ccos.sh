#!/usr/bin/env bash
# Research only. Supply your own licensed Memorithm/CCOS-core
# fd17a2697a3b32ae52f948e03b3affeac5bc2715 src/retrieval.rs.
# PolyForm Noncommercial 1.0.0. No upstream code is bundled here.
set -euo pipefail
src=${1:?expected retrieval.rs}
out=${2:?expected output binary}
test "$(git hash-object --no-filters "$src")" = 9019c64d400811ee800990bd7b9454cedc5e92cc
{
  echo 'use std::collections::BTreeMap;'
  # Scored (omit serde derives), rank_truncate, BM25 tokenizer and index.
  sed -n '105,111p;157,166p;238,356p' "$src" | sed 's/, Serialize, Deserialize//'
  cat "$(dirname "$0")/worker.rs"
} | rustc --edition 2021 -O -o "$out" -
