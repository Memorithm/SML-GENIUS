#!/usr/bin/env bash
# Local, shared-host diagnostic only. Remote hosts must be admitted by RemoteOps.
# No adaptive repeat counts, retries, service changes or host-exclusivity claim.
set -euo pipefail

if [[ $# != 3 || $1 != --local-diagnostic ]]; then
  echo 'usage: bash scripts/research/abp02-delta-capture.sh --local-diagnostic /absolute/path/to/rustc /new/output/directory' >&2
  exit 2
fi
abp3_rustc=$2
abp3_out=$3
[[ $abp3_rustc = /* && -x $abp3_rustc && $abp3_out = /* ]]
for abp3_tool in timeout taskset sha256sum awk uname date git realpath; do
  command -v "$abp3_tool" >/dev/null
done
abp3_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
abp3_out=$(realpath -m -- "$abp3_out")
if [[ $abp3_out == "$abp3_root" || $abp3_out == "$abp3_root/"* ]]; then
  echo 'capture output must be outside the repository' >&2
  exit 2
fi
[[ ! -e $abp3_out && ! -L $abp3_out ]]
cd "$abp3_root"
abp3_cpu=$(awk '/^Cpus_allowed_list:/ {split($2, a, /[,-]/); print a[1]}' /proc/self/status)
[[ $abp3_cpu =~ ^[0-9]+$ ]]
[[ $("$abp3_rustc" --version) = 'rustc 1.89.0 '* ]]
mkdir -p "$(dirname "$abp3_out")"
mkdir "$abp3_out"

# Hash every Rust source compiled by the root test target, including the P2
# descendants reused by P3, as well as this script and the frozen P3 protocol.
abp3_sources=(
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
  docs/research/ABP02_DELTA_PROTOCOL.md
  scripts/research/abp02-delta-capture.sh
)
sha256sum "${abp3_sources[@]}" > "$abp3_out/source-SHA256SUMS"
{
  date -u '+start_utc=%Y-%m-%dT%H:%M:%SZ'
  "$abp3_rustc" --version --verbose
  uname -srmo
  printf 'affinity_cpu=%s\n' "$abp3_cpu"
  printf 'host_exclusivity=unverified\nvirtual_memory_KiB=262144\nprocess_timeout_seconds=60\n'
  printf 'compile_flags=--edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes\n'
  printf 'capture_test=dense::timing::delta_timing::capture\ncapture_processes=3\n'
  printf 'source_base_commit='
  git rev-parse HEAD
  printf 'source_status_scoped:\n'
  git status --short -- "${abp3_sources[@]}"
  awk '/^(model name|Hardware|CPU architecture|processor)[[:space:]]*:/ {print; if (++n >= 4) exit}' /proc/cpuinfo
} > "$abp3_out/metadata.txt"

# Compilation precedes the execution cap. Qualification and the three fresh
# capture processes each use 256 MiB, one test thread, and the same CPU.
"$abp3_rustc" --edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes \
  crates/sml-core/tests/abp02_posit.rs -o "$abp3_out/abp02-delta-tests" \
  > "$abp3_out/compile.txt" 2>&1
sha256sum "$abp3_out/abp02-delta-tests" > "$abp3_out/binary-SHA256SUMS"
(
  ulimit -v 262144
  timeout --kill-after=5s 60s taskset -c "$abp3_cpu" \
    "$abp3_out/abp02-delta-tests" --test-threads=1 --nocapture
) > "$abp3_out/qualification.txt" 2>&1

abp3_failed=0
for abp3_process in 0 1 2; do
  if (
    ulimit -v 262144
    export ABP02_P3_PROCESS_INDEX=$abp3_process
    timeout --kill-after=5s 60s taskset -c "$abp3_cpu" \
      "$abp3_out/abp02-delta-tests" --exact dense::timing::delta_timing::capture \
      --ignored --nocapture --test-threads=1
  ) > "$abp3_out/process-$abp3_process.txt" 2>&1; then
    abp3_exit=0
  else
    abp3_exit=$?
    abp3_failed=1
  fi
  printf '%s\n' "$abp3_exit" > "$abp3_out/process-$abp3_process.exit"
  printf 'ABP02_P3_PROCESS index=%s exit=%s\n' "$abp3_process" "$abp3_exit"
done
sha256sum --check "$abp3_out/source-SHA256SUMS" > "$abp3_out/source-verification.txt"
date -u '+finish_utc=%Y-%m-%dT%H:%M:%SZ' >> "$abp3_out/metadata.txt"
exit "$abp3_failed"
