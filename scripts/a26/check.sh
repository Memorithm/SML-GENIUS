#!/usr/bin/env bash
# Synthetic check on a trusted Linux x86_64 research image. No personal data.
set -euo pipefail
umask 077
[[ $# == 3 ]] || exit 64
bin=$(realpath -e -- "$1")
image=$(realpath -e -- "$2")
root=$(cd "$(dirname "$0")" && pwd -P)
pin=cb9b166582eb6c994146be2ae3e371eb1a3069aa62587f5c396527bfa207b8f1
[[ -x $bin && -f $image && $(sha256sum <"$image") == "$pin  -" ]] || exit 65
mkdir -m 700 -- "$3"
cd "$3"
python3 -I "$root/../a24/cases.py" .
python3 -I "$root/cases.py" .
python3 -I "$root/../a25/guard.py" "$bin" "$image" "$pin" >protection.txt
grep -Fx 'bytes=188 previous_evictions=12 protected=12 extended=0' protection.txt
grep -Fx 'bytes=512 previous_evictions=0 protected=0 extended=12' protection.txt
for suite in industry transfer26; do
    modes=(off epa oracle)
    if [[ $suite == industry ]]; then modes+=(e p a ep ea pa); fi
    for mode in "${modes[@]}"; do
        python3 -I "$root/run.py" "$bin" "$image" "$pin" . . "$suite" a26 "$mode" 2 1024
        cut -f2- "$suite-2-1024-$mode.out" >"$suite-$mode.answers"
    done
    python3 -I "$root/../a24/score.py" . . "$suite" 2 1024 "${modes[@]}" >>report.txt
    "$bin" --a24-read "$image" "$pin" off 2 1024 "$suite.in" 2>"$suite-prior.log" | cut -f2- >"$suite-prior.answers"
    cmp "$suite-off.answers" "$suite-prior.answers"
    "$bin" --a26-read "$image" "$pin" epa 2 1024 "$suite.in" 2>"$suite-restart.log" | cut -f2- >"$suite-restart.answers"
    cmp "$suite-epa.answers" "$suite-restart.answers"
    cmp <(grep $'^a24\t' "$suite-restart.log") <(grep $'^a24\t' "$suite-2-1024-epa.log")
done
if "$bin" --a26-read "$image" "$(printf '%064d' 0)" epa 2 1024 industry.in >wrong.out 2>wrong.log; then exit 66; fi
test ! -s wrong.out
grep -E '^industry-2-1024-off 144 ok 71 ' report.txt
grep -E '^industry-2-1024-epa 144 ok 144 ' report.txt
sha256sum --strict -c - <<'PINS'
d158c04dde8b665fe8294ebfd13c55ac5ecd7e31f3646f3474849a845408433c  industry-a.answers
851f830b4b53938317949e8f2e8468fbd2541ba4247b07a39918bc29029249b1  industry-e.answers
d158c04dde8b665fe8294ebfd13c55ac5ecd7e31f3646f3474849a845408433c  industry-ea.answers
2daf7d07f5a75b4086526d1801378deb877c519b6023c1f4a45d4e04f52673b2  industry-ep.answers
c9753ee45eda8842166373b76f304066102ce34f64a6e8a1b5c386cb3c95bcca  industry-epa.answers
a7482cd3bed98bc72536886306f80ed4c60a5c4c7128399934f2e41de746d7a4  industry-off.answers
7bb397271434deed3dd10edd429c726e0f38c39e6acf92b0006417d9bfb44644  industry-oracle.answers
2daf7d07f5a75b4086526d1801378deb877c519b6023c1f4a45d4e04f52673b2  industry-p.answers
c9753ee45eda8842166373b76f304066102ce34f64a6e8a1b5c386cb3c95bcca  industry-pa.answers
ccd1c79608cc5d5fdbc82fdf75396826524441c8782b1c184ccdf64ac8b13b31  transfer26-epa.answers
b0f107335bc4c0ea13c20d4e87d646ed3b895c3c823cb585c0a17823eb26a4e0  transfer26-off.answers
73b3d98532b8e0f1f5eca1a576726451791d0491719658cbc2ac04ea3664303a  transfer26-oracle.answers
PINS
grep -E '^transfer26-2-1024-epa 144 ok 144 ' report.txt
sha256sum ./*.answers protection.txt report.txt ./*.tsv >COMPLETE
