#!/usr/bin/env bash
# Offline joint decoder fit. Requires an admitted private workstation.
set -euo pipefail
umask 077
if [[ $# != 2 ]]; then echo 'Expected TRAIN_DEV.tsv and NEW_OUTPUT_DIRECTORY' >&2; exit 64; fi
src=$(cd "$(dirname "$0")" && pwd -P)
check() {
    test -f "$1" && test ! -L "$1" && test "$(sha256sum < "$1" | cut -d' ' -f1)" = "$2"
}
verify_input() {
    check "$1" dfb87d2020ebb29fadf465e60c2e7030acc1217878e5b1a78ccb74e21690dce8 || return 1
}
verify_input "$1"
mkdir -- "$2"
out=$(cd "$2" && pwd -P)
rustc -Vv >"$out/compiler.txt"
for name in train calibrate learn; do
    timeout -k 10s 120s rustc --edition 2021 -O -D warnings "$src/$name.rs" -o "$out/$name"
done
ulimit -v 2097152
ulimit -t 900
timeout -k 10s 900s nice -n 10 "$out/train" "$1" "$out/spans.bin" >"$out/train.log"
timeout -k 10s 300s nice -n 10 "$out/calibrate" "$1" "$out/anchors.bin" >"$out/calibrate.log"
timeout -k 10s 60s "$out/learn" "$src/discourse.txt" "$out/discourse.bin" >"$out/learn.log"
verify_input "$1"
check "$out/spans.bin" 857e3d843c5ed4bc555f2c2fe31fd8271a85533372827906a808677aaaa9c7aa
check "$out/anchors.bin" 63c6d050780a053aa6a44623ba666c59346b7848a8d3aa9628d8567829ae51da
check "$out/discourse.bin" 720f9427024921a29dc670e19a97efb8a771dab710f55444cb5243d60d44ca3a
(cd "$out" && sha256sum spans.bin anchors.bin discourse.bin train.log calibrate.log learn.log compiler.txt >COMPLETE)
