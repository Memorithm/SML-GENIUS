#!/usr/bin/env bash
# Offline CPU training of the A12 sentence selector. See docs/SML-TUTOR-A12.md.
set -euo pipefail
umask 077
if [[ $# != 3 ]]; then echo 'Expected pointer.bin train-dev.tsv NEW_OUTPUT_DIRECTORY' >&2; exit 64; fi
src=$(cd "$(dirname "$0")" && pwd -P)
check() {
    [[ -f $1 && ! -L $1 ]] && [[ $(sha256sum < "$1" | cut -d' ' -f1) == "$2" ]]
}
verify() {
    check "$1" 4a3d9d02025b7c6e7873fd1677215528a97d05b1c3fd0761fbbed7b79773acbf || return 1
    check "$2" f66fb8d492dabac82815c9d5207731d4ddaa2f4c211871e4ecb4ba31fbc64b56 || return 1
}
verify "$1" "$2"
mkdir -- "$3"
rustc -Vv >"$3/compiler.txt"
timeout -k 10s 120s rustc --edition 2021 -D warnings -O "$src/train.rs" -o "$3/train"
ulimit -v 2097152
ulimit -t 600
timeout -k 10s 600s nice -n 10 "$3/train" "$1" "$2" "$3/selector.bin" >"$3/train.log"
verify "$1" "$2"
check "$3/selector.bin" 7d26443fa73d6f55a9039a655d97ec9c8b4f501754aa16551d9253a1b39a730b
(cd "$3" && sha256sum selector.bin train.log compiler.txt >COMPLETE)
