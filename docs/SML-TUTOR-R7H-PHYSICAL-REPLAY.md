# SML-TUTOR R7h — archived physical-bank replay

2026-12-11. Scope: bounded expressivity on the original R7g memory, not new acquisition, teacher inference, production admission or generalization to an unseen family.

## Pinned provenance

- RemoteOps run [46973967691](https://github.com/Memorithm/RemoteOps/actions/runs/46973967691), attempt 3, successful workflow_dispatch by CHECKUPAUTO.
- Physical curriculum artifact ID 15660275802, name `rust-r7g-curriculum-46973967691-3`, SHA-256 `e11a3a21062ccb2741b4046a38aeb53d23248298a5ec1acaae31bc1fdcdffeec`.
- Recovery RemoteOps revision `e5f0a36c769cb44137379f08253870de84f2aa54`; curriculum SML revision `f6f86a29ded19b9f39f121e8907f2b3503e90d7f`.
- Frozen store HEAD version 6, manifest `5be968bd6795d1b4848902d032e60d66ca1756d8b466d20c703eda12d467407d`.
- Evaluation code base `6d945124e7d710de419755760babcc36489656aa`, containing R7h–R7l.

Independent offline audit on the downloaded ZIP: 298 checksummed members, all six linked manifest versions and ten content-addressed objects verified, retained entries unchanged across the chain, three single-entry R7g extensions with exact request/TRAIN/lineage digests. Seven stored operations were manually decoded into an independent Python integer evaluator (no execution of archive source) and compared with wider-integer references on 458752 input/skill pairs: zero discrepancies. Two-call closure 20 vs 53, triple target hits 0/64 vs 15/64. This is a semantic replay of physical bank bytes, not a reconstruction of teacher raw responses or native Rust execution. The target family was already known. Equal stored-skill calls do not imply equal primitive work.

## Native replay

Use only a disposable isolated CPU environment with Rust 1.89.0 and an authenticated operator's downloaded copy. Do not copy raw teacher journals to the repository. Verify the pinned ZIP digest and inventory before extracting. The example operates on the extracted copy, audits the existing store, pins the six bank/evidence objects and checks three evidence links. It invokes the existing native and interpreted R7h checker without inducing or publishing. It checks store snapshot and audit statistics again. It does not authenticate ZIP bytes itself or independently reconstruct all certificates from teacher journals.

```bash
cargo +1.89.0 run --locked -p sml-tutor --release --example sml_tutor_r7g_replay -- /path/to/verified/extracted-copy
```

## Native result, 2026-12-13

The unmodified examiner at `3598caf0a3a1e8823c336471e0b45ec22b444532`
passed both locally and on the isolated Dell CPU runner using Rust 1.89.0.
[RemoteOps 49135394954, attempt 1](https://github.com/Memorithm/RemoteOps/actions/runs/49135394954/job/151147939432)
ran revision `513c28fa721d99142596a1709e6ef3f2b2a1dd08`.
Both contract and replay succeeded. The archive verifier checked 299 files
before and after execution. No teacher was called. With at most two stored
calls, R6 reaches 20 functions and hits 0/64 triples. R7g reaches 53 and
hits 15/64. These are the original known targets.

The [verdict artifact](https://github.com/Memorithm/RemoteOps/actions/runs/49135394954/artifacts/16684509395)
has ZIP SHA-256 `4ebf4a855d71370573da278d75f150ec8dae92f7f361f4bccc6b20579b9462ff`.
Its only member `native.txt` is byte-identical to the local 211-byte verdict,
SHA-256 `67f54bd5e74d5225e648f7a569b4ae698839e948ad65d1e431ba770dfb8e65fb`.
The [extended native measurements](SML-TUTOR-R7N-CONTROL.md) were run
separately on a local disposable copy. The Dell job covers R7h only.
