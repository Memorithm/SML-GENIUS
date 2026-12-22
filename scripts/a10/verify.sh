#!/usr/bin/env bash
# Synthetic documents. Check shard additivity and reject damaged streams.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
rustc --edition 2021 -O -C overflow-checks=yes scripts/a10/pretrain.rs -o "$tmp/t"
rustc --edition 2021 -O scripts/a10/retention.rs -o "$tmp/r"
printf '\x0c\x00\x00\x00green valley' > "$tmp/x"
printf '\x0b\x00\x00\x00blue valley' > "$tmp/y"
printf '\0\0\0\0' > "$tmp/end"
for i in x y; do cat "$tmp/$i" "$tmp/end" | "$tmp/t" fit > "$tmp/$i.part"; done
cat "$tmp/x.part" "$tmp/y.part" | "$tmp/t" reduce 2 > "$tmp/pair"
cat "$tmp/x" "$tmp/y" "$tmp/end" | "$tmp/t" fit | "$tmp/t" reduce 1 > "$tmp/joint"
cmp "$tmp/pair" "$tmp/joint"
"$tmp/r" "$tmp/pair" "$tmp/joint" "$tmp/x" "$tmp/y"
if "$tmp/t" fit < "$tmp/x" > /dev/null; then exit 1;fi
if "$tmp/t" reduce 1 < "$tmp/y" > /dev/null; then exit 1;fi
echo 'A10 shard checks passed'
