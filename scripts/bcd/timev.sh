#!/usr/bin/env bash
# Usage: timev.sh OUTFILE CMD [ARGS...]  (same as `bash scripts/bcd/timev.sh OUTFILE CMD`).
# Uses GNU time when installed, otherwise the portable scripts/bcd/timev.py.
set -euo pipefail
if [ -x /usr/bin/time ]; then
  exec /usr/bin/time -v -o "$@"
fi
exec python3 "$(dirname "$0")/timev.py" "$@"
