# SML-BCD panel scripts

Each `*.sh` file is the body of one `sml-bcd-*` workflow. The workflow calls the
reusable `.github/workflows/_sml-bcd-panel.yml`, which checks out the PR head,
installs Rust 1.89.0, builds `-p sml-bcd` in release mode, records provenance and
runs `bash scripts/bcd/<name>.sh "$out"`. The script writes its CSV/text evidence
under `$out`, which is uploaded as the job artifact.

Run one locally from the repository root:

```bash
cargo build --locked --release -p sml-bcd
out=$(mktemp -d) && bash scripts/bcd/streaming.sh "$out"
```

## Peak memory

`timev.sh` replaces `/usr/bin/time -v -o FILE CMD...`. It uses GNU time when
present and otherwise `timev.py` (Python `getrusage`), which writes the same
`-v` lines (`Maximum resident set size (kbytes): ...`). The disposable Dell
VMs ship without GNU time.

## Where the jobs run

All BCD jobs (`_sml-bcd-panel.yml`, `sml-bcd-differential.yml`,
`sml-bcd-search-panels.yml`, `sml-bcd-qualification.yml`) read the repository
variable `SML_BCD_RUNS_ON`, a JSON list of runner labels:

| Value | Runners |
| --- | --- |
| unset (default) | `["self-hosted","Linux","X64","remoteops","ci-isolated"]`, one-job Dell VMs |
| `["self-hosted","Linux","ARM64","sml-pr-thor"]` | Thor helpers `sml-pr-thor-01/02` (RemoteOps `bootstrap-thor-sml-pr.sh`) |

`fmt` and `rust` in `ci.yml` always stay on the Dell pool. The labels are fixed
when a job is queued, and a re-run keeps the original run's context: after
changing the variable, push a new commit to route queued work.
