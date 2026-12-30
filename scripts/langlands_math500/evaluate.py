"""PRM800K TEST bridge. Evaluation only. No raw examples or per-row releases."""
import argparse
import hashlib
import importlib.metadata
import json
from pathlib import Path
import re
import resource
import subprocess
import sys
import tempfile
import time

# OpenAI prm800k 7ecc794703b2877f63226f2477a49b34f9b25163, original LFS bytes.
PINS = {
    "LICENSE": "22d61a2226e035da51c56149c3358c36d1f61716435866bc6e6fe0e54c7270db",
    "math500.jsonl": "35dc41080a3680858b27fa7e0533d2d547825316fc5dafe5d316f4ccc5a06132",
    "grading/grader.py": "9e8bbb6f504ee0d8068e1eca031d78174f1c925cfec391996fdf45c21bb016a9",
    "grading/math_normalize.py": "13998bf8c35bdc8a76868c84e1704a78567e2552557fda69027cc186568d3a4d",
}
QUESTIONS = "8e8f3be9aa8ccd4cad38ae5cd1103e19f35f965478ff7622b4282326439af996"
VERSIONS = {"sympy": "1.14.0", "pylatexenc": "2.10", "mpmath": "1.3.0"}
N = 500


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def pinned(source):
    files = {path: (source / path).read_bytes() for path in PINS}
    require(all(digest(raw) == PINS[path] for path, raw in files.items()), "bad source pin")
    rows = [json.loads(data) for data in files["math500.jsonl"].splitlines()]
    require(len(rows) == N, "incomplete roster")
    require(len({x["unique_id"] for x in rows}) == N, "duplicate identifier")
    require(len({" ".join(x["problem"].split()).casefold() for x in rows}) == N, "duplicate question")
    prompts = b"".join((json.dumps({"problem": x["problem"]}, ensure_ascii=False,
                                  separators=(",", ":")) + "\n").encode() for x in rows)
    require(digest(prompts) == QUESTIONS, "prompt projection")
    return files, prompts, rows


def call(binary, arg, data, work):
    cmd = subprocess.run([binary, arg], cwd=work, input=data, capture_output=True,
                         check=False, env={}, timeout=90)
    require(cmd.returncode == 0, "native reader failed")
    return cmd.stdout


def validate_answers(raw):
    pairs = [json.loads(x) for x in raw.splitlines()]
    require(len(pairs) == N, "incomplete native answer stream")
    for pair in pairs:
        require(type(pair) is list and len(pair) == 2, "pair shape")
        for value in pair:
            # Never pass free-form executable expressions into the upstream parser.
            require(value is None or
                    (type(value) is str and re.fullmatch(r"-?[0-9]{1,39}(?:/[1-9][0-9]{0,38})?", value)),
                    "non-scalar native response")
    return pairs


def check_inputs():
    pair = b'[null,"1/3"]\n'
    validate_answers(pair * N)
    for bad in [pair * (N - 1), pair * (N + 1), pair * (N - 1) + b'[null,"1/0"]\n',
                pair * (N - 1) + b'[null,"x"]\n', pair * (N - 1) + b'[null,3]\n']:
        try:
            validate_answers(bad)
        except ValueError:
            continue
        raise AssertionError("invalid output accepted")


def qualify(grade):
    # Check compatibility with the actual grader, including known limitations.
    probes = [("1", "1", True), ("1/2", r"\frac{1}{2}", True),
              ("0.5", r"\frac{1}{2}", True), ("x+x", "2x", True),
              ("1,000", "1000", True), ("2/4", "1/2", False),
              ("0", "1", False), ("2", "-2", False),
              ("(1,2)", "(2,1)", False), ("(0,1)", "[0,1]", False),
              ("0.6", "1/2", False), ("2", r"\sqrt{4}", False)]
    for x, y, expected in probes:
        require(bool(grade(x, y)) == expected, "official grader conformance failure")
    return len(probes)


def score(pairs, rows, grade):
    hits = [0, 0]
    refused = [0, 0]
    gains = losses = 0
    for pair, row in zip(pairs, rows, strict=True):
        ok = [False, False]
        for j, value in enumerate(pair):
            if value is None:
                refused[j] += 1
            else:
                ok[j] = bool(grade(value, row["answer"]))
                hits[j] += int(ok[j])
        gains += int(ok[1] and not ok[0])
        losses += int(ok[0] and not ok[1])
    require(hits[1] - hits[0] == gains - losses, "paired accounting")
    return {"gained": gains, "lost": losses,
            "arms": [{"reader": label, "correct": h, "wrong": N - h - r, "refused": r,
                      "accuracy": h / N} for label, h, r in zip(("R215", "R215-TeX"), hits, refused)]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--reader", type=Path)
    parser.add_argument("--test", action="store_true")
    args = parser.parse_args()
    require(sys.flags.isolated and sys.flags.dont_write_bytecode, "launch python with -I -B")
    require(sys.platform.startswith("linux"), "Linux RSS accounting required")
    require(not args.test or args.reader, "missing reader")
    files, prompts, rows = pinned(args.source)
    check_inputs()
    receipt = {"roster": N, "pins": PINS, "prompt_sha256": digest(prompts),
               "mode": "test" if args.test else "preflight", "packages": VERSIONS,
               "python": sys.version.split()[0], "evaluator_sha256": digest(Path(__file__).read_bytes())}
    with tempfile.TemporaryDirectory() as work:
        if args.reader:
            reader = args.reader.resolve(strict=True)
            receipt["reader_sha256"] = digest(reader.read_bytes())
            require(call(reader, "--check", b"", work) == b"", "unexpected self-test output")
        # Only the two verified source files are imported from the archive.
        grading = Path(work) / "grading"
        grading.mkdir()
        (grading / "__init__.py").touch()
        for name in ("grader.py", "math_normalize.py"):
            (grading / name).write_bytes(files["grading/" + name])
        sys.path.insert(0, work)
        for package, version in VERSIONS.items():
            require(importlib.metadata.version(package) == version, "unqualified grader dependency")
        from grading.grader import grade_answer
        receipt["qualification"] = qualify(grade_answer)
        if args.test:
            # No labels, solutions, IDs, extra fields or input paths enter Rust.
            with tempfile.TemporaryDirectory() as empty:
                start = time.monotonic_ns()
                raw = call(reader, "--test", prompts, empty)
                receipt["native_wall_ns"] = time.monotonic_ns() - start
            receipt["child_peak_rss_kib"] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
            receipt["response_stream_sha256"] = digest(raw)
            pairs = validate_answers(raw)
            require(digest(reader.read_bytes()) == receipt["reader_sha256"], "reader changed")
            receipt.update(score(pairs, rows, grade_answer))
    print(json.dumps(receipt, sort_keys=True))


if __name__ == "__main__":
    main()
