#!/usr/bin/env bash
# Local, shared-host diagnostic only. Remote hosts must be admitted by RemoteOps.
# No adaptive repeat counts, retries, service changes or host-exclusivity claim.
set -euo pipefail

if [[ $# != 3 || $1 != --local-diagnostic ]]; then
  echo 'usage: bash scripts/research/abp02-shift-capture.sh --local-diagnostic /absolute/path/to/rustc /new/output/directory' >&2
  exit 2
fi
abp5_rustc=$2
abp5_out=$3
[[ $abp5_rustc = /* && -x $abp5_rustc && $abp5_out = /* ]]
for abp5_tool in timeout taskset sha256sum awk uname date git realpath; do
  command -v "$abp5_tool" >/dev/null
done
abp5_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
abp5_out=$(realpath -m -- "$abp5_out")
if [[ $abp5_out == "$abp5_root" || $abp5_out == "$abp5_root/"* ]]; then
  echo 'capture output must be outside the repository' >&2
  exit 2
fi
[[ ! -e $abp5_out && ! -L $abp5_out ]]
cd "$abp5_root"
abp5_cpu=$(awk '/^Cpus_allowed_list:/ {split($2, a, /[,-]/); print a[1]}' /proc/self/status)
[[ $abp5_cpu =~ ^[0-9]+$ ]]
[[ $("$abp5_rustc" --version) = 'rustc 1.89.0 '* ]]
mkdir -p "$(dirname "$abp5_out")"
mkdir "$abp5_out"

# Hash every Rust source compiled by the root test target, including the
# P1/P2/P3/P4 ancestors reused by P5, this script and the frozen P5 protocol.
abp5_sources=(
  crates/sml-core/tests/abp02_posit.rs
  crates/sml-core/tests/support/abp02_qualification.rs
  crates/sml-core/tests/support/abp02_dense.rs
  crates/sml-core/tests/support/abp02_dense_qualification.rs
  crates/sml-core/tests/support/abp02_dense_timing.rs
  crates/sml-core/tests/support/abp02_delta.rs
  crates/sml-core/tests/support/abp02_delta_qualification.rs
  crates/sml-core/tests/support/abp02_delta_timing.rs
  crates/sml-core/tests/support/abp02_compact.rs
  crates/sml-core/tests/support/abp02_compact_qualification.rs
  crates/sml-core/tests/support/abp02_compact_timing.rs
  crates/sml-core/tests/support/abp02_shift.rs
  crates/sml-core/tests/support/abp02_shift_qualification.rs
  crates/sml-core/tests/support/abp02_shift_timing.rs
  research/boolean-posit/posit8_signed_decode_oracle.rs
  docs/research/ABP02_SHIFT_PROTOCOL.md
  scripts/research/abp02-shift-capture.sh
)
sha256sum "${abp5_sources[@]}" > "$abp5_out/source-SHA256SUMS"
{
  date -u '+start_utc=%Y-%m-%dT%H:%M:%SZ'
  "$abp5_rustc" --version --verbose
  uname -srmo
  printf 'affinity_cpu=%s\n' "$abp5_cpu"
  printf 'host_exclusivity=unverified\nvirtual_memory_KiB=262144\nprocess_timeout_seconds=60\n'
  printf 'compile_flags=--edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes\n'
  printf 'capture_test=dense::timing::delta_timing::compact_timing::shift_timing::capture\ncapture_processes=3\n'
  printf 'source_base_commit='
  git rev-parse HEAD
  printf 'source_status_scoped:\n'
  git status --short -- "${abp5_sources[@]}"
  awk '/^(model name|Hardware|CPU architecture|processor)[[:space:]]*:/ {print; if (++n >= 4) exit}' /proc/cpuinfo
} > "$abp5_out/metadata.txt"

# Compilation precedes the execution cap. Qualification and the three fresh
# capture processes each use 256 MiB, one test thread, and the same CPU.
"$abp5_rustc" --edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes \
  crates/sml-core/tests/abp02_posit.rs -o "$abp5_out/abp02-shift-tests" \
  > "$abp5_out/compile.txt" 2>&1
sha256sum "$abp5_out/abp02-shift-tests" > "$abp5_out/binary-SHA256SUMS"
(
  ulimit -v 262144
  timeout --kill-after=5s 60s taskset -c "$abp5_cpu" \
    "$abp5_out/abp02-shift-tests" --test-threads=1 --nocapture
) > "$abp5_out/qualification.txt" 2>&1

abp5_failed=0
for abp5_process in 0 1 2; do
  if (
    ulimit -v 262144
    export ABP02_P5_PROCESS_INDEX=$abp5_process
    timeout --kill-after=5s 60s taskset -c "$abp5_cpu" \
      "$abp5_out/abp02-shift-tests" --exact dense::timing::delta_timing::compact_timing::shift_timing::capture \
      --ignored --nocapture --test-threads=1
  ) > "$abp5_out/process-$abp5_process.txt" 2>&1; then
    abp5_exit=0
  else
    abp5_exit=$?
    abp5_failed=1
  fi
  printf '%s\n' "$abp5_exit" > "$abp5_out/process-$abp5_process.exit"
  printf 'ABP02_P5_PROCESS index=%s exit=%s\n' "$abp5_process" "$abp5_exit"
done
sha256sum --check "$abp5_out/source-SHA256SUMS" > "$abp5_out/source-verification.txt"
date -u '+finish_utc=%Y-%m-%dT%H:%M:%SZ' >> "$abp5_out/metadata.txt"
exit "$abp5_failed"
