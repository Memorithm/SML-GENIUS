#!/usr/bin/env bash
# Local, shared-host diagnostic only. Remote hosts must be admitted by RemoteOps.
# No adaptive repeat counts, retries, service changes or host-exclusivity claim.
set -euo pipefail

if [[ $# != 3 || $1 != --local-diagnostic ]]; then
  echo 'usage: bash scripts/research/abp02-compact-capture.sh --local-diagnostic /absolute/path/to/rustc /new/output/directory' >&2
  exit 2
fi
abp4_rustc=$2
abp4_out=$3
[[ $abp4_rustc = /* && -x $abp4_rustc && $abp4_out = /* ]]
for abp4_tool in timeout taskset sha256sum awk uname date git realpath; do
  command -v "$abp4_tool" >/dev/null
done
abp4_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
abp4_out=$(realpath -m -- "$abp4_out")
if [[ $abp4_out == "$abp4_root" || $abp4_out == "$abp4_root/"* ]]; then
  echo 'capture output must be outside the repository' >&2
  exit 2
fi
[[ ! -e $abp4_out && ! -L $abp4_out ]]
cd "$abp4_root"
abp4_cpu=$(awk '/^Cpus_allowed_list:/ {split($2, a, /[,-]/); print a[1]}' /proc/self/status)
[[ $abp4_cpu =~ ^[0-9]+$ ]]
[[ $("$abp4_rustc" --version) = 'rustc 1.89.0 '* ]]
mkdir -p "$(dirname "$abp4_out")"
mkdir "$abp4_out"

# Hash every Rust source compiled by the root test target, including the
# P1/P2/P3 ancestors reused by P4, this script and the frozen P4 protocol.
abp4_sources=(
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
  docs/research/ABP02_COMPACT_PROTOCOL.md
  scripts/research/abp02-compact-capture.sh
)
sha256sum "${abp4_sources[@]}" > "$abp4_out/source-SHA256SUMS"
{
  date -u '+start_utc=%Y-%m-%dT%H:%M:%SZ'
  "$abp4_rustc" --version --verbose
  uname -srmo
  printf 'affinity_cpu=%s\n' "$abp4_cpu"
  printf 'host_exclusivity=unverified\nvirtual_memory_KiB=262144\nprocess_timeout_seconds=60\n'
  printf 'compile_flags=--edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes\n'
  printf 'capture_test=dense::timing::delta_timing::compact_timing::capture\ncapture_processes=3\n'
  printf 'source_base_commit='
  git rev-parse HEAD
  printf 'source_status_scoped:\n'
  git status --short -- "${abp4_sources[@]}"
  awk '/^(model name|Hardware|CPU architecture|processor)[[:space:]]*:/ {print; if (++n >= 4) exit}' /proc/cpuinfo
} > "$abp4_out/metadata.txt"

# Compilation precedes the execution cap. Qualification and the three fresh
# capture processes each use 256 MiB, one test thread, and the same CPU.
"$abp4_rustc" --edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes \
  crates/sml-core/tests/abp02_posit.rs -o "$abp4_out/abp02-compact-tests" \
  > "$abp4_out/compile.txt" 2>&1
sha256sum "$abp4_out/abp02-compact-tests" > "$abp4_out/binary-SHA256SUMS"
(
  ulimit -v 262144
  timeout --kill-after=5s 60s taskset -c "$abp4_cpu" \
    "$abp4_out/abp02-compact-tests" --test-threads=1 --nocapture
) > "$abp4_out/qualification.txt" 2>&1

abp4_failed=0
for abp4_process in 0 1 2; do
  if (
    ulimit -v 262144
    export ABP02_P4_PROCESS_INDEX=$abp4_process
    timeout --kill-after=5s 60s taskset -c "$abp4_cpu" \
      "$abp4_out/abp02-compact-tests" --exact dense::timing::delta_timing::compact_timing::capture \
      --ignored --nocapture --test-threads=1
  ) > "$abp4_out/process-$abp4_process.txt" 2>&1; then
    abp4_exit=0
  else
    abp4_exit=$?
    abp4_failed=1
  fi
  printf '%s\n' "$abp4_exit" > "$abp4_out/process-$abp4_process.exit"
  printf 'ABP02_P4_PROCESS index=%s exit=%s\n' "$abp4_process" "$abp4_exit"
done
sha256sum --check "$abp4_out/source-SHA256SUMS" > "$abp4_out/source-verification.txt"
date -u '+finish_utc=%Y-%m-%dT%H:%M:%SZ' >> "$abp4_out/metadata.txt"
exit "$abp4_failed"
