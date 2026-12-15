#!/usr/bin/env bash
# Local, shared-host diagnostic only. Remote hosts must be admitted by RemoteOps.
# No adaptive repeat counts, retries, service changes or host-exclusivity claim.
set -euo pipefail

if [[ $# != 3 || $1 != --local-diagnostic ]]; then
  echo 'usage: bash scripts/research/abp02-dense-capture.sh --local-diagnostic /absolute/path/to/rustc /new/output/directory' >&2
  exit 2
fi
abp_rustc=$2
abp_out=$3
[[ $abp_rustc = /* && -x $abp_rustc && $abp_out = /* ]]
[[ ! -e $abp_out ]]
for abp_tool in timeout taskset sha256sum awk uname date; do
  command -v "$abp_tool" >/dev/null
done
abp_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$abp_root"
mkdir -p "$abp_out"
abp_cpu=$(awk '/^Cpus_allowed_list:/ {split($2, a, /[,-]/); print a[1]}' /proc/self/status)
[[ $abp_cpu =~ ^[0-9]+$ ]]
[[ $("$abp_rustc" --version) = 'rustc 1.89.0 '* ]]

abp_sources=(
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
  docs/research/ABP02_DENSE_PROTOCOL.md
  scripts/research/abp02-dense-capture.sh
)
sha256sum "${abp_sources[@]}" > "$abp_out/source-SHA256SUMS"
{
  date -u '+start_utc=%Y-%m-%dT%H:%M:%SZ'
  "$abp_rustc" --version --verbose
  uname -srmo
  printf 'affinity_cpu=%s\n' "$abp_cpu"
  printf 'host_exclusivity=unverified\nvirtual_memory_KiB=262144\nprocess_timeout_seconds=60\n'
  printf 'compile_flags=--edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes\n'
  printf 'source_base_commit='
  git rev-parse HEAD
  printf 'source_status_scoped:\n'
  git status --short -- "${abp_sources[@]}"
  awk '/^(model name|Hardware|CPU architecture|processor)[[:space:]]*:/ {print; if (++n >= 4) exit}' /proc/cpuinfo
} > "$abp_out/metadata.txt"

# Compilation and qualification precede capture and do not inherit the 256 MiB
# execution cap. The same optimized binary executes both compared algorithms.
"$abp_rustc" --edition 2021 --test -D warnings -C opt-level=3 -C overflow-checks=yes \
  crates/sml-core/tests/abp02_posit.rs -o "$abp_out/abp02-dense-tests" \
  > "$abp_out/compile.txt" 2>&1
sha256sum "$abp_out/abp02-dense-tests" > "$abp_out/binary-SHA256SUMS"
(
  ulimit -v 262144
  timeout --kill-after=5s 60s taskset -c "$abp_cpu" \
    "$abp_out/abp02-dense-tests" --test-threads=1 --nocapture
) > "$abp_out/qualification.txt" 2>&1

abp_failed=0
for abp_process in 0 1 2; do
  if (
    ulimit -v 262144
    export ABP02_PROCESS_INDEX=$abp_process
    timeout --kill-after=5s 60s taskset -c "$abp_cpu" \
      "$abp_out/abp02-dense-tests" --exact dense::timing::capture \
      --ignored --nocapture --test-threads=1
  ) > "$abp_out/process-$abp_process.txt" 2>&1; then
    abp_exit=0
  else
    abp_exit=$?
    abp_failed=1
  fi
  printf '%s\n' "$abp_exit" > "$abp_out/process-$abp_process.exit"
  printf 'ABP02_P2_PROCESS index=%s exit=%s\n' "$abp_process" "$abp_exit"
done
sha256sum --check "$abp_out/source-SHA256SUMS" > "$abp_out/source-verification.txt"
date -u '+finish_utc=%Y-%m-%dT%H:%M:%SZ' >> "$abp_out/metadata.txt"
exit "$abp_failed"
