#!/usr/bin/env bash
# Manual, bounded CPU replay. Run with an admitted toolchain and a private input.
set -euo pipefail
umask 077
if [[ $# != 3 ]]; then echo 'Expected TRAIN.tsv A13_WEIGHTS NEW_DIRECTORY' >&2;exit 64;fi
src=$(cd "$(dirname "$0")" && pwd -P)
check(){
    test ! -L "$1" && test -f "$1" && test "$(sha256sum <"$1" | cut -d' ' -f1)" = "$2"
}
verify(){
    check "$1" 337c9c740d2e4081b2ec66a90302d6f3d418d18b2c81023d2cef45d0b703e35f || return 1
    test -d "$2" && test ! -L "$2" || return 1
    check "$2/spans.bin" 857e3d843c5ed4bc555f2c2fe31fd8271a85533372827906a808677aaaa9c7aa || return 1
    check "$2/anchors.bin" 63c6d050780a053aa6a44623ba666c59346b7848a8d3aa9628d8567829ae51da || return 1
    check "$2/discourse.bin" 720f9427024921a29dc670e19a97efb8a771dab710f55444cb5243d60d44ca3a || return 1
}
verify "$1" "$2"
mkdir -- "$3"
out=$(cd "$3" && pwd -P)
rustc -Vv >"$out/compiler.txt"
timeout -k 10s 120s rustc --edition 2021 -O -D warnings "$src/train.rs" -o "$out/fit"
ulimit -v 2097152
ulimit -t 600
for f in spans.bin anchors.bin discourse.bin;do cp -- "$2/$f" "$out/$f";done
verify "$1" "$out"
timeout -k 10s 600s nice -n 10 "$out/fit" "$1" "$out" "$out/judge.bin" >"$out/train.log"
verify "$1" "$out"
check "$out/judge.bin" 4b32ec8198b1aa185f00d7bf515a53bdbd777627503f3de77bdce6d42847b9ff
(cd "$out" && sha256sum spans.bin anchors.bin discourse.bin judge.bin train.log compiler.txt >COMPLETE)
