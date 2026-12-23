#!/usr/bin/env bash
# Offline synthetic fit. Existing model weights are copied and checked, never trained.
set -euo pipefail
umask 077
[[ $# == 2 ]] || { echo 'Expected A17_WEIGHTS NEW_PRIVATE_DIRECTORY' >&2; exit 64; }
src=$(cd "$(dirname "$0")" && pwd -P)
check() {
    [[ ! -L "$1" && -f "$1" && $(sha256sum <"$1" | cut -d' ' -f1) == "$2" ]]
}
verify() {
    [[ -d "$1" && ! -L "$1" ]]
    check "$1/spans.bin" 857e3d843c5ed4bc555f2c2fe31fd8271a85533372827906a808677aaaa9c7aa
    check "$1/anchors.bin" 63c6d050780a053aa6a44623ba666c59346b7848a8d3aa9628d8567829ae51da
    check "$1/discourse.bin" 720f9427024921a29dc670e19a97efb8a771dab710f55444cb5243d60d44ca3a
    check "$1/judge.bin" 4b32ec8198b1aa185f00d7bf515a53bdbd777627503f3de77bdce6d42847b9ff
    check "$1/editor.bin" 0bd79dfd8858165c1708e9f2f3f9029e2058f882bcc80208e1cf2b436a386e2e
    check "$1/reason.bin" d577db575cacf88202f7a688de5e6128a7202e45dcd5117f1158d91acb2eed89
    check "$1/align.bin" d2e8937ed564d4d24133a9ae5ab3be5faf72945c9fceb8b50a251398f1f957b5
}
verify "$1"
[[ ! -e "$2" && ! -L "$2" ]] || exit 66
[[ $(rustc --version) == "rustc 1.89.0 "* ]] || exit 65
mkdir -- "$2"
out=$(cd "$2" && pwd -P)
for f in spans anchors discourse judge editor reason align; do cp -- "$1/$f.bin" "$out/"; done
verify "$out"
cd "$out"
rustc -Vv > compiler.txt
ulimit -t 120
timeout -k 5s 120s rustc --edition 2021 -O -D warnings "$src/train.rs" -o fit
ulimit -v 1048576
timeout -k 5s 60s nice -n 10 ./fit >train.log
verify .
check plan.bin 701b6e4a4adf5d310b457d6c3c5903b35b0f7b4474811883420969fe97e63d22
sha256sum spans.bin anchors.bin discourse.bin judge.bin editor.bin reason.bin align.bin plan.bin train.log compiler.txt >COMPLETE
