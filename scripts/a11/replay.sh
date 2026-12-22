#!/usr/bin/env bash
# CPU-only, offline, after admission by the host. Not a deployment script.
set -euo pipefail
umask 077
if [[ $# != 2 ]]; then echo 'Expected private input directory and NEW output directory' >&2; exit 64; fi
src=$(cd "$(dirname "$0")" && pwd -P)
data=$(cd "$1" && pwd -P)
mkdir -- "$2"
out=$(cd "$2" && pwd -P)
check() {
  test -f "$1" && test ! -L "$1" && test "$(sha256sum < "$1" | cut -d' ' -f1)" = "$2"
}
verify() {
  check "$data/extract.tsv" d9570cdda3e53aa113861091b4a3b587118873853c00e532e8f49dea4dc959f2 || return 1
  check "$data/FR.train" f2f56fab5293919ecbff2fdf314ed798fa84ca77972debc3d1afd6db39c69634 || return 1
  check "$data/EN.train" d59fd352bd8c321e5d30af99d48aeb006105aff55966052d7f7da6ebd203f350 || return 1
}
verify
rustc -Vv >"$out/compiler.txt"
for tool in train consolidate; do
  timeout -k 10s 120s rustc --edition 2021 -D warnings -O "$src/$tool.rs" -o "$out/$tool"
done
cd "$out"
ulimit -v 2097152
ulimit -t 1800
timeout -k 10s 1200s nice -n 10 ./train "$data/extract.tsv" fit >fit.log
check fit/pointer.bin 4a3d9d02025b7c6e7873fd1677215528a97d05b1c3fd0761fbbed7b79773acbf
LC_ALL=C awk -F '\t' '$2 != "X"' "$data/extract.tsv" >train-dev.tsv
check train-dev.tsv f66fb8d492dabac82815c9d5207731d4ddaa2f4c211871e4ecb4ba31fbc64b56
timeout -k 10s 1200s nice -n 10 ./consolidate fit/pointer.bin train-dev.tsv "$data/FR.train" "$data/EN.train" quarantine >auto.log
verify
sha256sum fit/pointer.bin fit.log auto.log compiler.txt >COMPLETE
