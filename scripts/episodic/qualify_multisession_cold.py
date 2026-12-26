"""Private full historical LongMemEval paired cold-process regression.

No training, no use of gold by the model, no exported text. This is a
transport/retention comparison, not independent generalization.
"""
import argparse
import collections
import hashlib
import json
import os
from pathlib import Path
import resource
import re
import unicodedata
import subprocess
import tempfile
import time

# Same frozen normalized exact-match rule as qualify_a27.py.
REFERENCE = re.compile(r"\[(?:\d{4}-\d{2}-\d{2} )?#\d+\]")

def norm(s):
    return " ".join(re.findall(r"\w+", unicodedata.normalize("NFKC", str(s)).casefold()))

def exact(case, response):
    group, truth, *_ = case
    cleaned = norm(REFERENCE.sub(" ", response).removeprefix("> "))
    refuse = cleaned in ("je ne sais pas", "i don t know")
    if group == "absent" or group.endswith("-absent") or truth is None:
        return refuse and REFERENCE.search(response) is None
    alternatives = truth if isinstance(truth, list) else [truth]
    return not refuse and any(cleaned == norm(t) for t in alternatives)

LONG = "e64d4c156c0f38fd74302b514103d8336c571b55b1a9ef741f4383d420a68534"
GOLD = "9800aef0313485acecac99002acaab7ea325ecfea84c4aa290105c93291f28b4"
IMAGE = "cb9b166582eb6c994146be2ae3e371eb1a3069aa62587f5c396527bfa207b8f1"
LESSONS = "c91f3909b95c6e10a6dbd98d1bcbd52361726eb9865129367ab07f314999159"


def require(ok, why):
    if not ok:
        raise ValueError(why)


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def cases(path, max_bytes):
    """Preserve exact order and session identifiers, never merge cases."""
    rows, size, number = [], 0, 0
    with path.open("rb") as f:
        for row in f:
            require(row.endswith(b"\n"), "journal_line")
            fields = row[:-1].split(b"\t", 2)
            require(len(fields) == 3, "journal_columns")
            kind, key, text = fields
            if kind == b"M":
                require(key.isdigit(), "session_key")
                size += len(row)
                require(size <= max_bytes, "case_budget")
                rows.append(row)
            elif kind == b"Q":
                require(key == str(number).encode() and rows and text, "case_order")
                yield rows, row, text
                rows, size = [], 0
                number += 1
            else:
                raise ValueError("unexpected_record")
    require(not rows and number == 500, "case_count")


def split(rows):
    # Cut between complete contiguous sessions. If there is only one,
    # use one snapshot. Never reorder or silently deduplicate.
    cuts = [
        i for i in range(1, len(rows))
        if rows[i - 1].split(b"\t", 2)[1] != rows[i].split(b"\t", 2)[1]
    ]
    if not cuts:
        return [rows]
    cut = min(cuts, key=lambda i: (abs(2 * i - len(rows)), i))
    return [rows[:cut], rows[cut:]]


def call(args, timeout, stage):
    start = time.monotonic_ns()
    run = subprocess.run([str(x) for x in args], capture_output=True, timeout=timeout)
    require(run.returncode == 0, stage + "_refused")
    return run.stdout, time.monotonic_ns() - start


def output(raw):
    require(raw.count(b"\n") == 1 and raw.endswith(b"\n"), "reader_row")
    fields = raw[:-1].split(b"\t")
    require(len(fields) == 8 and fields[0].isdigit() and fields[2].isdigit(),
            "reader_schema")
    return fields


def percentile(values, numerator, denominator):
    return sorted(values)[(len(values) * numerator + denominator - 1) // denominator - 1]


def run(a):
    os.umask(0o077)
    for path, expected in ((a.reader, a.reader_sha), (a.image, IMAGE),
                           (a.lessons, LESSONS), (a.journal, LONG), (a.gold, GOLD)):
        require(path.is_file() and sha(path) == expected, "input_pin")
    require(a.max_case_bytes > 0 and 1 <= a.timeout <= 600, "host_budget")
    a.output.mkdir(mode=0o700, parents=False, exist_ok=False)
    base = [a.reader, "--a27-read", a.image, IMAGE, a.lessons, LESSONS]
    candidate = [a.reader, "--a27-memory-query", a.image, IMAGE, a.lessons, LESSONS]
    costs = {k: [] for k in ("old", "new", "snapshot")}
    changed = two_phase = 0
    current = 0
    phase = "prepare"
    try:
        with (a.output / "old.out").open("xb") as old, (a.output / "new.out").open("xb") as new:
            for current, (rows, question_row, question) in enumerate(cases(a.journal, a.max_case_bytes)):
                spec = hashlib.sha256(f"retained-longmemeval-case-{current}".encode()).hexdigest()
                with tempfile.TemporaryDirectory(dir=a.output, prefix="case-") as directory:
                    root = Path(directory)
                    journal = root / "legacy.in"
                    journal.write_bytes(b"".join(rows) + question_row)
                    query = root / "query"
                    query.write_bytes(question + b"\n")
                    parts = split(rows)
                    two_phase += len(parts) == 2
                    previous, previous_pin = "-", "-"
                    build_ns = 0
                    for i, part in enumerate(parts):
                        phase = "snapshot"
                        delta = root / f"delta-{i}"
                        saved = root / f"snapshot-{i}"
                        delta.write_bytes(b"".join(part))
                        raw, ns = call([a.reader, "--memory-snapshot-build", spec,
                                        a.max_case_bytes, previous, previous_pin,
                                        delta, sha(delta), saved], a.timeout, phase)
                        build_ns += ns
                        previous, previous_pin = saved, raw.decode("ascii").strip()
                        require(sha(saved) == previous_pin, "snapshot_receipt")
                    old_command = base + [journal]
                    new_command = candidate + [previous, previous_pin, spec, a.max_case_bytes, query, "--memory-policy", a.policy]
                    # Alternating order minimizes cache-order bias.
                    phase = "reader"
                    if current % 2:
                        b, nb = call(new_command, a.timeout, "new")
                        x, nx = call(old_command, a.timeout, "old")
                    else:
                        x, nx = call(old_command, a.timeout, "old")
                        b, nb = call(new_command, a.timeout, "new")
                    xa, ba = output(x), output(b)
                    changed += xa[1:] != ba[1:]
                    if a.policy == "historical":
                        require(xa[1:] == ba[1:], "non_timing_parity")
                    old.write(x)
                    new.write(b)
                    costs["old"].append(nx)
                    costs["new"].append(nb)
                    costs["snapshot"].append(build_ns)
        phase = "score"
        counts = collections.defaultdict(collections.Counter)
        with a.gold.open("r", encoding="utf-8") as gold, (a.output / "old.out").open("rb") as old, (a.output / "new.out").open("rb") as new:
            for g, x, y in zip(gold, old, new, strict=True):
                g = json.loads(g)
                x, y = output(x)[7].decode(), output(y)[7].decode()
                left, right = exact(g, x), exact(g, y)
                for k in ("all", g[0]):
                    counts[k].update(n=1, ref=left, trial=right,
                                     gains=right and not left, losses=left and not right,
                                     ref_refusals=norm(x) in ("i don t know", "je ne sais pas"),
                                     trial_refusals=norm(y) in ("i don t know", "je ne sais pas"))
        require(counts["all"]["n"] == 500, "score_count")
        receipt = {"schema": ("sml.memory-cold-historical-parity/v1" if a.policy == "historical" else "sml.memory-cold-lasting-comparison/v1"), "memory_policy": a.policy, "cases": 500,
                   "two_phase_cases": two_phase, "changed_non_timing_rows": changed,
                   "counts": counts, "wall_ns": {k: {"total": sum(v), "p50": percentile(v, 1, 2),
                                                     "p95": percentile(v, 95, 100)} for k, v in costs.items()},
                   "peak_child_rss_kib_linux": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
                   "image_sha256": IMAGE, "lessons_sha256": LESSONS, "reader_sha256": a.reader_sha,
                   "historical_journal_sha256": LONG, "historical_gold_sha256": GOLD,
                   "old_output_sha256": sha(a.output / "old.out"), "new_output_sha256": sha(a.output / "new.out"),
                   "independent_generalization": False, "training_started": False}
        (a.output / "receipt.json").write_text(json.dumps(receipt, sort_keys=True) + "\n")
        print(json.dumps(receipt, sort_keys=True))
    except (ValueError, OSError, subprocess.TimeoutExpired) as e:
        # Never log private payload, untrusted exception strings, or paths.
        refusal = {"schema": "sml.memory-cold-refusal/v1", "case": current, "phase": phase,
                   "error": type(e).__name__, "completed_cases": len(costs["old"]),
                   "training_started": False}
        (a.output / "failure.json").write_text(json.dumps(refusal, sort_keys=True) + "\n")
        print(json.dumps(refusal, sort_keys=True))
        raise SystemExit(2) from None


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for k in ("reader", "image", "lessons", "journal", "gold", "output"):
        p.add_argument("--" + k, type=Path, required=True)
    p.add_argument("--reader-sha", required=True)
    p.add_argument("--policy", choices=("historical", "lasting"), default="historical")
    p.add_argument("--max-case-bytes", type=int, required=True)
    p.add_argument("--timeout", type=int, required=True)
    run(p.parse_args())
