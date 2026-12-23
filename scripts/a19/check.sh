#!/usr/bin/env bash
# Local synthetic smoke test. Inputs and runtime must be trusted by the caller.
set -euo pipefail
umask 077
[[ $# == 3 ]] || exit 64
suite=$(cd "$(dirname "$0")" && pwd -P)
bin=$(realpath -e -- "$1")
lab=$(cd "$2" && pwd -P)
[[ -f $bin && -x $bin && -x $lab/a9/ccos ]] || exit 65
mkdir -m 700 -- "$3"
out=$(cd "$3" && pwd -P)
cd "$lab"
args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin a18/weights 1024)
for mode in a18 a19-recap a19-forms a19; do
    "$bin" "--$mode-chat" "${args[@]}" "$out/session-$mode" <"$suite/receipts.in" >"$out/$mode.out"
    cmp "$suite/$mode.expected" "$out/$mode.out"
    echo "$mode OK"
done
(cd "$out" && sha256sum a18.out a19-recap.out a19-forms.out a19.out >COMPLETE)
