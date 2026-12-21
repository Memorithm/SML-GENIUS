#!/usr/bin/env bash
# Run in a private working directory. Supply the executable and the corpus stems.
# Expected models from the independently reproduced, fixed two-language TRAIN split.
set -euo pipefail
umask 077
engine=$1
protocol=$(cd "$(dirname "$0")" && pwd)
[[ $# -ge 2 ]] || { echo "expected engine and datasets" >&2; exit 1; }
shift
base=ed1d70c093baa6ce749b9d7e550d3dab219d492ef955539833d6f1dbbee763bb
trial=ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7
for stem in "$@"; do
  echo "predict $stem"
  matched=""
  route=""
  for mode in off observe apply blind shuffle; do
    file=trial.bin pin=$trial
    if [[ $mode == off ]]; then file=base.bin pin=$base; fi
    receipt=$("$engine" predict "$mode" "$file" "$pin" "$stem.input" "$stem.$mode")
    echo "$receipt"
    # Enforce paired routes for unmodified text and equal work in the two
    # POSIT arms. Negative controls deliberately change the premise.
    if [[ $mode == off ]]; then
      route=${receipt#* routes=}
      route=${route%% *}
      [[ $route =~ ^[0-9a-f]{64}$ ]]
    elif [[ $mode == observe || $mode == apply ]]; then
      [[ $receipt == *" routes=$route "* ]]
      work=${receipt#* terms=}
      work=${work%% *}
      [[ $work =~ ^[1-9][0-9]*$ ]]
      if [[ $mode == observe ]]; then matched=$work; else [[ $matched == "$work" ]]; fi
    fi
  done
  cmp "$stem.off" "$stem.observe"
done
# Only after every prediction is frozen may this script read evaluation labels.
sha256sum --strict --check "$protocol/corpora.sha256"
for stem in "$@"; do
  echo "score $stem"
  command=score
  if [[ $stem == hans-* ]]; then command=score-binary; fi
  "$engine" "$command" "$stem" "$stem".{off,observe,apply,blind,shuffle}
done
