#!/usr/bin/env bash
# Synthetic check on a trusted Linux x86_64 research image. No personal data.
# Usage: check.sh SML_TUTOR_A5 A26_IMAGE EPISODIC_IMAGE NEW_DIR
set -euo pipefail
umask 077
[[ $# == 4 ]] || exit 64
bin=$(realpath -e -- "$1")
image=$(realpath -e -- "$2")
lessons=$(realpath -e -- "$3")
root=$(cd "$(dirname "$0")" && pwd -P)
pin=cb9b166582eb6c994146be2ae3e371eb1a3069aa62587f5c396527bfa207b8f1
taught=c91f3909b95c6e10a6dbd98d1bcbd52361726eb9865129367ab07f314999159d
[[ -x $bin && $(sha256sum <"$image") == "$pin  -" && $(sha256sum <"$lessons") == "$taught  -" ]] || exit 65
mkdir -m 700 -- "$4"
cd "$4"
# Path off: the A26 reader keeps its frozen answers.
bash "$root/../a26/check.sh" "$bin" "$image" off >off.txt
python3 -I "$root/cases.py" cases
read_with() { # ARM SET OUTPUT
    case $1 in
    off) "$bin" --a26-read "$image" "$pin" epa 2 1024 "cases/$2.in" ;;
    on) "$bin" --episodic-read "$image" "$pin" "$lessons" "$taught" epa "cases/$2.in" ;;
    alone) "$bin" --episodic-read - - "$lessons" "$taught" ccos "cases/$2.in" ;;
    esac 2>"$3.log" | cut -f2- >"$3.answers"
}
sets=(dev final sealed third last dev-claims final-claims sealed-claims third-claims)
measure() { # SET
    for arm in off on alone; do read_with "$arm" "$1" "$1-$arm"; done
    read_with on "$1" "$1-restart"
    cmp "$1-on.answers" "$1-restart.answers"
    for arm in on alone; do
        python3 -I "$root/score.py" "cases/$1.gold" <(sed 's/^/0\t/' "$1-off.answers") \
            <(sed 's/^/0\t/' "$1-$arm.answers") | sed "s/^/$1 $arm /"
    done >"$1.report"
}
jobs=()
for set in "${sets[@]}"; do
    measure "$set" &
    jobs+=($!)
done
for job in "${jobs[@]}"; do wait "$job"; done
for set in "${sets[@]}"; do cat "$set.report"; done >report.txt
# A changed or unknown image must stop before the first answer.
none=$(printf '%064d' 0)
if "$bin" --episodic-read "$image" "$pin" "$lessons" "$none" epa cases/dev.in >wrong.out 2>wrong.log; then exit 66; fi
if "$bin" --episodic-read "$image" "$none" "$lessons" "$taught" epa cases/dev.in >>wrong.out 2>>wrong.log; then exit 66; fi
head -c 1000000 "$lessons" >cut.sme
if "$bin" --episodic-read - - cut.sme "$(sha256sum <cut.sme | cut -d' ' -f1)" ccos cases/dev.in >>wrong.out 2>>wrong.log; then exit 66; fi
test ! -s wrong.out
# Every set has been studied since its first reading: a regression guard, not a score.
awk '$3 == "all" { print; n += 1; if ($4 != $6 || $4 != $10) exit 66 } END { if (n != 18) exit 66 }' report.txt
sha256sum --strict -c - <"$root/answers.sha256"
sha256sum ./*.answers report.txt off.txt >COMPLETE
