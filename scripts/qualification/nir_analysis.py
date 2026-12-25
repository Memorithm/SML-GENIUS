#!/usr/bin/env python3
"""Paired CPU DEV benchmark of the ordinary pinned reader, no model writes.

No retained journal, text, per-row answer or tenant digest is emitted. Each
policy starts in a fresh process. Correctness is evaluated independently of
cache counters and wall time. Linux only (wait4 RSS in KiB, CPU affinity).
"""
import argparse
import collections
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def require(ok, label):
    if not ok:
        raise ValueError(label)


def sha(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def synthetic():
    # Each record is (family, premises, hypothesis, acceptable classes).
    # Contradictory sources and absent evidence demand abstention.
    for i in range(24):
        fr = i % 2 == 0
        a, b = f"Zela{i}", f"Nuro{i}"
        def act(x, y):
            return f"{x} aide {y}." if fr else f"{x} helps {y}."
        fact = act(a, b)
        denied = f"{a} n'aide pas {b}." if fr else f"{a} does not help {b}."
        other = f"La clef de {a} est rouge." if fr else f"The key of {a} is red."
        for j in range(16):
            yield ("cold" if j == 0 else "repeat", [fact], fact, "0")
        yield ("new-question", [fact], act(b, a), "1")
        yield ("changed-fact", [act(b, a)], fact, "1")
        yield ("unrelated", [fact, other], fact, "0")
        yield ("negation", [denied], fact, "2")
        yield ("contradiction", [fact, denied], fact, "-")
        yield ("empty", [], fact, "-")
        yield ("return", [fact], fact, "0")
    # Unique pairs force capacity pressure even when no documents recur later.
    for i in range(128):
        p = f"The pilot with signal {i} follows the guard near gate {i}."
        for _ in range(4):
            yield ("pressure", [p], p, "0")
    for i in range(0, 24, 2):
        p = f"Zela{i} aide Nuro{i}."
        yield ("retention", [p], p, "0")


def make(path, panel):
    with path.open("x", encoding="utf-8") as f:
        for i, (_, facts, q, _) in enumerate(panel):
            for j, p in enumerate(facts):
                f.write(f"M\t{1000+3*i+j}\t{p}\n")
            f.write(f"N\t0\t{q}\n")


def grade(panel, rows):
    counts = collections.defaultdict(collections.Counter)
    require(len(panel) == len(rows), "case count")
    for i, ((key, facts, _, target), row) in enumerate(zip(panel, rows)):
        _, size, _, _, _, refs, text = row.decode().rstrip("\n").split("\t")
        require(text in {"-", "0", "1", "2"}, "class")
        want = ",".join(f"{j}:{1000+3*i+j}:{j}" for j in range(len(facts)))
        receipt = (not refs and int(size) == 0 if text == "-" else
                   bool(facts) and refs == want and int(size) == len("\n".join(facts).encode()))
        counts[key].update(rows=1, correct=int(text == target),
                           receipt=int(receipt), strict=int(receipt and text == target))
    return counts


def stats(seq):
    return [int(statistics.median(seq)), sorted(seq)[math.ceil(.95*len(seq))-1]]


def run(cmd):
    rows, times, intervals = [], [], []
    with tempfile.TemporaryFile() as err:
        start = prev = time.monotonic_ns()
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=err) as p:
            for row in p.stdout:
                now = time.monotonic_ns()
                elapsed, body = row.split(b"\t", 1)
                require(len(body.split(b"\t")) == 7 and body.endswith(b"\n"), "output schema")
                times.append(int(elapsed))
                rows.append(body)
                intervals.append(now - prev)
                prev = now
            _, status, usage = os.wait4(p.pid, 0)
            p.returncode = os.waitstatus_to_exitcode(status)
            wall = time.monotonic_ns() - start
            require(p.returncode == 0 and rows, "reader failed")
        err.seek(0)
        data = {"rows": len(rows), "digest": hashlib.sha256(b"".join(rows)).hexdigest(),
                "reader_p50_p95_ns": stats(times), "first_ns": intervals[0],
                "stream_p50_p95_ns": stats(intervals[1:] or intervals),
                "wall_ns": wall, "rss_kib": usage.ru_maxrss,
                "rows_per_second": len(rows)*1e9/wall, "profile": {}}
        for line in err:
            if not line.startswith((b"NIR_ANALYSIS ", b"NIR_PROFILE ")):
                continue
            fields = dict(p.split("=", 1) for p in line.decode().split()[1:])
            name = fields.pop("op", "cache")
            data["profile"][name] = {k: int(v) if v.isdecimal() else v for k, v in fields.items()}
    return rows, data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "image", "episodic"):
        parser.add_argument("--"+name, type=Path, required=True)
        parser.add_argument("--"+name+"-sha256", required=True)
    parser.add_argument("--cpu", type=int, required=True)
    parser.add_argument("--pairs", type=int, default=3, choices=range(1, 13))
    parser.add_argument("--entries", type=int, default=16)
    parser.add_argument("--dev-journal", type=Path)
    parser.add_argument("--journal-sha256")
    parser.add_argument("--profile", action="store_true")
    args = parser.parse_args()
    require(0 < args.entries <= 4096, "entries")
    os.sched_setaffinity(0, {args.cpu})
    paths = [(getattr(args, name), getattr(args, name+"_sha256"))
             for name in ("binary", "image", "episodic")]
    with tempfile.TemporaryDirectory() as tmp:
        panel = None
        journal = args.dev_journal
        if journal is None:
            panel = list(synthetic())
            journal = Path(tmp)/"synthetic.in"
            make(journal, panel)
            pin = sha(journal)
        else:
            pin = args.journal_sha256
        paths.append((journal, pin))
        for path, digest in paths:
            require(sha(path) == digest, "input pin")
        report = {"pins": [p for _, p in paths], "synthetic": bool(panel),
                  "cpu": args.cpu, "entries": args.entries, "runs": []}
        baseline = None
        for i in range(args.pairs):
            flag = ["--a26-read", "--a27-read"][i % 2]
            order = ["direct", "lru", "work"]
            tenant = hashlib.sha256(f"synthetic DEV {i}".encode()).hexdigest()
            for policy in order[i % 3:] + order[:i % 3]:
                cmd = [args.binary.resolve(), flag, args.image, args.image_sha256,
                       args.episodic, args.episodic_sha256, journal]
                if policy != "direct" or args.profile:
                    cmd += ["--nir-profile" if args.profile else "--nir-analysis",
                            tenant, policy, str(args.entries)]
                rows, data = run(cmd)
                if baseline is None:
                    baseline = rows
                    if panel:
                        report["quality"] = grade(panel, rows)
                require(rows == baseline, "decision, order or evidence drift")
                require((policy == "direct") == ("cache" not in data["profile"]), "route")
                if policy != "direct":
                    c = data["profile"]["cache"]
                    require(c["entries"] <= args.entries and c["persistent"] == "false"
                            and c["bypass"] + c["misses"] + c["hits"] == c["calls"]
                            and c["avoided"] == c["hits"], "accounting")
                    if panel:
                        require(c["hits"] > 0, "inactive cache")
                        if args.entries <= 16:
                            require(c["displaced"] > 0, "missing displacement")
                report["runs"].append(dict(data, flag=flag, policy=policy, pair=i))
        for path, digest in paths:
            require(sha(path) == digest, "inputs changed")
        print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
