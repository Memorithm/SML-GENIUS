#!/usr/bin/env bash
# Post-hoc diagnostic on the frozen trial. Swap only the two entire pages.
# No relabelling or training. Requires a successful replay.sh in this directory.
set -euo pipefail
umask 077
engine=$1
protocol=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
pin=03b93aef40943b2eb06fd67e1760b712f6cf518b651c75536317c433a36a6248
sha256sum --quiet --strict --check "$protocol/corpora.sha256"
{
  head -c 16 trial.bin
  tail -c 1052704 trial.bin
  dd if=trial.bin bs=16 skip=1 count=65794 status=none
} >"$scratch/reversed.bin"
stems=(held-en held-fr xnli-en xnli-fr snli)
for stem in "${stems[@]}"; do
  out="$scratch/$stem.reversed"
  forward=$("$engine" predict apply trial.bin ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7 "$stem.input" "$scratch/$stem.forward")
  cmp "$stem.apply" "$scratch/$stem.forward"
  reversed=$("$engine" predict apply "$scratch/reversed.bin" "$pin" "$stem.input" "$out")
  # Route sequence, page counts and total XORs must match.
  work=${forward#* pages=}
  work=${work%% prediction=*}
  [[ $reversed == *" pages=$work prediction="* ]]
  echo "reversed stem=$stem $reversed"
done
for stem in "${stems[@]}"; do
  scores=$("$engine" score "$stem" "$stem.off" "$stem.observe" "$scratch/$stem.reversed" "$stem.blind" "$stem.shuffle")
  echo "reversed vs off stem=$stem $(grep '^arm=apply ' <<<"$scores")"
done
