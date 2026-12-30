# LANGLANDS ANF 03 — MATH-500 reader protocol

Frozen before scoring on 30 December 2026. Base
[0a156f2c](https://github.com/Memorithm/SML-GENIUS/commit/0a156f2cf9c620715cdcc016e743b9947087cb6e).
This is a zero-shot component experiment. A result here measures the Tutor
closed-expression reader with a controlled change of input representation.
It does not measure full A26 generation, a learned theorem prover, the effect
of gate selection, or the PRM paper's best-of-many selection procedure.

## Sources and admission

The roster is the 500 held-out questions of Lightman et al. (2023),
[Let's Verify Step by Step](https://arxiv.org/abs/2305.20050), from
[OpenAI's PRM800K split](https://github.com/openai/prm800k/tree/7ecc794703b2877f63226f2477a49b34f9b25163/prm800k/math_splits).
The upstream repository ships an
[MIT license](https://github.com/openai/prm800k/blob/7ecc794703b2877f63226f2477a49b34f9b25163/LICENSE).
Keep the original text, questions, solutions, reference answers and private
response streams outside Git. Only local evaluation is used here. No claim
about independent rights in third-party contest questions.

The [evaluator](../../scripts/langlands_math500/evaluate.py) verifies the
license, two upstream grading files and TEST content by SHA-256 before use.
The full LFS object has 500 unique identifiers and 500 distinct questions
after case folding and whitespace normalization. Its digest is
`35dc41080a3680858b27fa7e0533d2d547825316fc5dafe5d316f4ccc5a06132`.
A UTF-8 JSONL projection with only a `problem` string at each line, in the
original order, has digest
`8e8f3be9aa8ccd4cad38ae5cd1103e19f35f965478ff7622b4282326439af996`.
Newlines inside a question survive JSON decoding. The Rust process checks
the whole stream before answering. It receives no file path, labels, IDs,
topic, difficulty, worked solution, hint or retrieval corpus.

This experiment has no TRAIN or DEV data, learned weights, repeated fitting,
feedback loop or cross-question state. It is independent of the Lean learner.
The [earlier report](../SML-STANDARD-MODEL-EVALUATION-V1.md) mentions a
three-hit scalar diagnostic with 420 refusals. It does not identify a
replayable frozen image and complete inference command for that run. Its
score and scoring rule cannot serve as this run's baseline. Prior exposure
of other model components to these public questions remains unknown.

## Paired decision

Each original question yields at most one answer per arm. Both arms call
`sml_tutor::episodic::operations::extended::ir::characterization::symbolic_expression::read`
once with an empty passage. The same 2048-byte and 128-token R215 reader
bounds apply. R215 checks agreement of two parsers and exact rational
arithmetic. The certificate is research-only. An arithmetic certificate does
not certify translation of natural language to mathematics.

- A uses the original question verbatim.
- B adds a deterministic adapter for a complete delimited TeX expression,
  optionally following a supported request. It preserves grouping, handles
  braced fractions and exponents, explicit multiplication and division, and
  substitutes one explicitly bound lowercase variable with a signed integer.
  Group nesting is limited to 16. Unsupported inputs go to the original
  route unchanged. The adapter does not pick fragments out of prose or
  invent unknown values. Its additional parsing time counts in the shared run.

Run once on all 500. No TEST-based changes. All refusals count as incorrect.
An invalid stream or grader error invalidates the run. Report correct,
wrong answer, refusals, gains, losses and accuracy over 500. The candidate
passes the *reader* criterion only with at least one gain and zero losses.
Zero baseline successes make preservation vacuous. This is a measurement
of paired outcomes, without a statistical generalization claim.

The independent Python process uses the authors'
[recommended checker](https://github.com/openai/prm800k/blob/7ecc794703b2877f63226f2477a49b34f9b25163/README.md#answer-grading)
[`grade_answer`](https://github.com/openai/prm800k/blob/7ecc794703b2877f63226f2477a49b34f9b25163/prm800k/grading/grader.py)
without modifications, after checking the entire response stream. It accepts
only bounded integer or rational strings emitted by R215 and pinned reference
data. Twelve fixed conformance probes cover equivalent and unequal values,
normalization, fractions, tuples and intervals. They also document conservative
rejections, including 2 against the square root of 4. Grader acceptance is
not a formal proof. Python isolated mode separates imports from the workspace.
Use only trusted binaries and the pinned files. This is not a security sandbox.

## Replay on Linux

From the repository root with Rust 1.89 and CPython 3.12. Content pins are
checked even in preflight. No upstream code or raw test data is committed.

```bash
set -eu
d=$(mktemp -d)
rev=7ecc794703b2877f63226f2477a49b34f9b25163
url="https://raw.githubusercontent.com/openai/prm800k/$rev"
mkdir "$d/grading"
curl -fsSL "$url/LICENSE" -o "$d/LICENSE"
for name in grader.py math_normalize.py; do
    curl -fsSL "$url/prm800k/grading/$name" -o "$d/grading/$name"
done
curl -fsSL "https://media.githubusercontent.com/media/openai/prm800k/$rev/prm800k/math_splits/test.jsonl" -o "$d/math500.jsonl"
python3 -m venv "$d/env"
"$d/env/bin/python" -m pip install sympy==1.14.0 mpmath==1.3.0 pylatexenc==2.10
cargo build --locked --release -p sml-tutor --example langlands_math500
reader="${CARGO_TARGET_DIR:-target}/release/examples/langlands_math500"
"$d/env/bin/python" -I -B scripts/langlands_math500/evaluate.py "$d" --reader "$reader"
```

At the frozen boundary only, execute the next command in the same shell.
The output contains aggregate metrics, hashes and combined wall time and
peak RSS of the native subprocesses, including startup and transport.
Rollback consists of keeping arm A and omitting the optional example.

```bash
"$d/env/bin/python" -I -B scripts/langlands_math500/evaluate.py "$d" --reader "$reader" --test
```
