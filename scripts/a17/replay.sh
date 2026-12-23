#!/usr/bin/env bash
# Manual, bounded CPU replay. Run with an admitted toolchain and a private input.
set -euo pipefail
umask 077
if [[ $# != 3 ]]; then echo 'Expected TRAIN.tsv A16_WEIGHTS NEW_DIRECTORY' >&2;exit 64;fi
src=$(cd "$(dirname "$0")" && pwd -P)
check(){
    test ! -L "$1" && test -f "$1" && test "$(sha256sum <"$1" | cut -d' ' -f1)" = "$2"
}
verify(){
    check "$1" eb6df828ae9352e7ec960ef33b0909607f9b465ccffbab1e3cdddd3666ce9a9b || return 1
    test -d "$2" && test ! -L "$2" || return 1
    check "$2/reason.bin" d577db575cacf88202f7a688de5e6128a7202e45dcd5117f1158d91acb2eed89 || return 1
    check "$2/editor.bin" 0bd79dfd8858165c1708e9f2f3f9029e2058f882bcc80208e1cf2b436a386e2e || return 1
    check "$2/judge.bin" 4b32ec8198b1aa185f00d7bf515a53bdbd777627503f3de77bdce6d42847b9ff || return 1
    check "$2/spans.bin" 857e3d843c5ed4bc555f2c2fe31fd8271a85533372827906a808677aaaa9c7aa || return 1
    check "$2/anchors.bin" 63c6d050780a053aa6a44623ba666c59346b7848a8d3aa9628d8567829ae51da || return 1
    check "$2/discourse.bin" 720f9427024921a29dc670e19a97efb8a771dab710f55444cb5243d60d44ca3a || return 1
}
verify "$1" "$2"
[[ ! -e "$3" && ! -L "$3" ]] || exit 66
[[ $(rustc --version) == "rustc 1.89.0 "* ]] || exit 65
mkdir -- "$3"
out=$(cd "$3" && pwd -P)
rustc -Vv >"$out/compiler.txt"
timeout -k 10s 120s rustc --edition 2021 -O -D warnings "$src/train.rs" -o "$out/fit"
ulimit -v 2097152
ulimit -t 600
for f in spans.bin anchors.bin discourse.bin judge.bin editor.bin reason.bin;do cp -- "$2/$f" "$out/$f";done
verify "$1" "$out"
timeout -k 10s 600s nice -n 10 "$out/fit" "$1" "$out" "$out/align.bin" >"$out/train.log"
verify "$1" "$out"
check "$out/align.bin" d2e8937ed564d4d24133a9ae5ab3be5faf72945c9fceb8b50a251398f1f957b5
(cd "$out" && sha256sum spans.bin anchors.bin discourse.bin judge.bin editor.bin reason.bin align.bin train.log compiler.txt >COMPLETE)
