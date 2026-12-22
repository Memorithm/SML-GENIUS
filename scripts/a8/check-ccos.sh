#!/usr/bin/env bash
# Check the sparse projection against ordinary CCOS BM25 indexing.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
base=$(dirname "$0")
bash "$base/../a7/build-ccos.sh" "$1" "$tmp/full"
bash "$base/build-ccos.sh" "$1" "$tmp/projected"
for query in 'été orbit' 'orbit' 'absent' 'été été' ; do
    printf '%s\n' "$query" 'été été soleil' 'orbit earth' 'water' 'été orbit' | "$tmp/full" >>"$tmp/ref"
    printf '.\n' >>"$tmp/ref"
    printf '4\t8\t%s\n' "$query"
    if [[ "$query" == *été* ]]; then printf 'été 0 3 2 3 2 1\n'; fi
    if [[ "$query" == *orbit* ]]; then printf 'orbit 1 2 1 3 2 1\n'; fi
    printf '\n'
done | "$tmp/projected" >"$tmp/results"
cmp "$tmp/results" "$tmp/ref"
echo 'CCOS projection matches full index'
