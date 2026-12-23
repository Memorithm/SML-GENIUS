#!/usr/bin/env bash
# Offline synthetic A23 destination check. No network, private journals or training.
set -euo pipefail
umask 077
[[ $# == 3 ]] || exit 64
bin=$(realpath -e -- "$1")
image=$(realpath -e -- "$2")
root=$(cd "$(dirname "$0")" && pwd -P)
pin=82cce47cf0d2cf7d0eac815415280850ee6c553327200a5500b8563a8745e366
[[ -x $bin && -f $image && $(sha256sum <"$image") == "$pin  -" ]] || exit 65
mkdir -m 700 -- "$3"
cd "$3"
python3 -I "$root/probes.py" .
for mode in local ccos oracle; do
    python3 -I "$root/run.py" "$bin" "$image" "$pin" . fresh "$mode"
    cut -f2- "fresh.$mode.out" > "$mode.answers"
done
sha256sum -c - <<'PINS'
a39009c9fddea8c3a3ab8c210d1224352fe7b607d7ebb000732af611d7a24c88  local.answers
99d280d1223726e5a398bd063f5606cdf8a60c3558dd813541129ee1da65d81d  ccos.answers
f532a1283ef7873241d9304347b5f4f07659d2364ae6875ebc49fd74666e8453  oracle.answers
PINS
"$bin" --a23-read "$image" "$pin" ccos fresh.in | cut -f2- > restart.answers
cmp ccos.answers restart.answers
if "$bin" --a23-read "$image" "$(printf '%064d' 0)" ccos fresh.in; then exit 66; fi
python3 -I "$root/score.py" . fresh > report.txt
grep -Fx 'fresh all 46 26 46 46 20 0' report.txt
sha256sum ./*.answers report.txt >COMPLETE
