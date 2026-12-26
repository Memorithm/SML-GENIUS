#!/usr/bin/env python3
"""Private matched ordinary A26/R3 replay, no training or dispatch.

The independently prepared labels file binds each baseline payload exactly
(no duration), so a veto is never scored as a newly correct assertion.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import resource
import subprocess
import time
from collections import defaultdict


def fail(message):
    raise ValueError(message)


def sha(path):
    if path.is_symlink() or not path.is_file():
        fail("pinned regular file required")
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def pin(value):
    if not isinstance(value, str) or len(value) != 64 or value == "0" * 64 or any(c not in "0123456789abcdef" for c in value):
        fail("canonical SHA-256 pin required")
    return value


def check(entry):
    if not isinstance(entry, dict) or set(entry) != {"path", "sha256"}:
        fail("pinned file schema")
    p = Path(entry["path"]).absolute()
    if sha(p) != pin(entry["sha256"]):
        fail("input identity mismatch")
    return p


def perc(xs, q):
    if not xs:
        return None
    return sorted(xs)[math.ceil(q * len(xs)) - 1]


def timings(xs):
    return {"n": len(xs), "p50_ns": perc(xs, .5), "p95_ns": perc(xs, .95)}


def journal_kinds(path, cap):
    kinds = []
    with path.open("rb") as f:
        for row in f:
            if not row.endswith(b"\n"):
                fail("truncated journal")
            columns = row.split(b"\t", 2)
            if len(columns) != 3:
                fail("invalid journal")
            kind = columns[0].decode("ascii")
            if kind not in {"M", "D", "E", "Z", "H", "T", "Q", "R", "N"}:
                fail("not an ordinary journal")
            if kind in {"Q", "R", "N"}:
                kinds.append(kind)
                if len(kinds) > cap:
                    fail("journal row budget")
    if not kinds:
        fail("empty journal")
    return kinds


def labels(path, kinds):
    result = []
    with path.open(encoding="ascii") as f:
        for i, line in enumerate(f, 1):
            row, kind, lang, digest, status = line.rstrip("\n").split("\t")
            if i > len(kinds) or int(row) != i or kind != kinds[i - 1] or lang not in {"fr", "en"} or status not in {"correct", "wrong", "abstain"}:
                fail("independent label roster mismatch")
            result.append((kind, lang, pin(digest), status))
    if len(result) != len(kinds):
        fail("incomplete labels")
    return result


def outputs(path, expected):
    out = []
    with path.open("rb") as f:
        for row in f:
            if not row.endswith(b"\n"):
                fail("truncated output")
            ns, payload = row[:-1].split(b"\t", 1)
            fields = payload.split(b"\t", 6)
            if len(fields) != 7:
                fail("output shape")
            n = int(ns)
            if n < 0:
                fail("negative latency")
            out.append((n, payload, fields))
            if len(out) > expected:
                fail("extra output")
    if len(out) != expected:
        fail("incomplete ordinary output")
    return out


def support_rows(path, expected, mode):
    rows = []
    terminal = None
    with path.open(encoding="utf-8") as f:
        for line in f:
            if line.startswith("R3_SUPPORT_ROW\t"):
                fields = line.rstrip("\n").split("\t")
                if len(fields) != 6:
                    fail("support output shape")
                _, ordinal, signal, status, count, ns = fields
                if int(ordinal) != len(rows) + 1:
                    fail("support row order")
                if signal == "bypass":
                    if (count, ns) != ("0", "0"):
                        fail("bypass accounting")
                    admitted = applied = False
                else:
                    if signal not in {"Keep", "Veto", "Unscored"} or status not in {"0:0", "1:0", "1:1"}:
                        fail("support signal")
                    admitted, applied = (x == "1" for x in status.split(":"))
                    if (admitted or applied) and signal != "Veto":
                        fail("non-veto changed assertion")
                rows.append((signal, admitted, applied, int(count), int(ns)))
            if line.startswith("R3_SUPPORT_COMPLETE "):
                if terminal is not None:
                    fail("duplicate terminal support receipt")
                parts = line.rstrip("\n").split()[1:]
                terminal = dict(x.split("=", 1) for x in parts)
    if terminal is None or len(rows) != expected or terminal.get("mode") != mode or terminal.get("model_mutated") != "false" or terminal.get("probe_only") != "false":
        fail("incomplete support receipt")
    counts = {
        "rows": expected,
        "scored": sum(r[0] in {"Keep", "Veto"} for r in rows),
        "model_unscored": sum(r[0] == "Unscored" for r in rows),
        "bypass": sum(r[0] == "bypass" for r in rows),
        "raw_veto": sum(r[0] == "Veto" for r in rows),
        "admitted_veto": sum(r[1] for r in rows),
        "applied_veto": sum(r[2] for r in rows),
        "scored_bytes": sum(r[3] for r in rows),
        "feature_ns": sum(r[4] for r in rows),
    }
    for key, value in counts.items():
        if int(terminal[key]) != value:
            fail("support receipt accounting mismatch")
    if mode != "active" and counts["applied_veto"]:
        fail("shadow modified answer")
    if mode == "control_shadow" and int(terminal["parent_head_calls"]) != 0:
        fail("R3-off arm called parent")
    return rows, terminal


def validate_assertions(base, arm, metadata, logs, active):
    counts = defaultdict(lambda: {"rows": 0, "correct_retained": 0, "correct_veto": 0, "wrong_veto": 0, "existing_abstain": 0})
    for (_, before, pre), (_, after, post), (kind, lang, expected, status), log in zip(base, arm, metadata, logs):
        if hashlib.sha256(before).hexdigest() != expected:
            fail("independent scorer does not bind this baseline output")
        signal, admitted, applied, _, _ = log
        row = counts[(lang, kind)]
        row["rows"] += 1
        if status == "abstain":
            row["existing_abstain"] += 1
        if not applied:
            if before != after:
                fail("new or changed assertion outside a recorded veto")
            row["correct_retained"] += status == "correct"
            continue
        if not active or not admitted or signal != "Veto" or before == after or status == "abstain":
            fail("invalid applied veto")
        allowed = b"-" if kind == "N" else ("Je ne sais pas." if lang == "fr" else "I don't know.").encode()
        # The organ can only withdraw the factual payload and its citations;
        # no changed asserted class, span, author, value or evidence.
        if post[6] != allowed or post[5] != b"" or post[1] != b"0":
            fail("veto produced a non-abstention or evidence")
        if (pre[0], pre[2], pre[4]) != (post[0], post[2], post[4]):
            fail("veto changed retrieval accounting")
        row["correct_veto"] += status == "correct"
        row["wrong_veto"] += status == "wrong"
    return {f"{lang}_{kind}": c for (lang, kind), c in counts.items()}


def run(manifest, out):
    if out.exists():
        fail("new private output directory required")
    paths = {k: check(manifest[k]) for k in ("binary", "image", "lessons", "journal", "labels", "model", "control", "receipt")}
    r3 = manifest["r3"]
    for k in ("q4", "metrics", "manifest"):
        pin(r3[k])
    cpu, ram, timeout, cap, repeats = (manifest["limits"][k] for k in ("cpu", "ram_bytes", "timeout_seconds", "max_rows", "repetitions"))
    if cpu not in os.sched_getaffinity(0) or not all(isinstance(n, int) and n > 0 for n in (ram, timeout, cap, repeats)):
        fail("invalid admitted resource envelope")
    kinds = journal_kinds(paths["journal"], cap)
    roster = labels(paths["labels"], kinds)
    with paths["receipt"].open(encoding="ascii") as f:
        if f.readline().strip() != "SML_R3_SUPPORT_DEV_V1":
            fail("support receipt schema")
        header = f.readline().strip().split("\t")
        if len(header) != 5:
            fail("support receipt header")
        mask = int(header[3])
    if not 0 <= mask <= 255:
        fail("invalid support mask")
    args = [str(paths["binary"]), "--a26-read", str(paths["image"]), manifest["image"]["sha256"], str(paths["lessons"]), manifest["lessons"]["sha256"], str(paths["journal"])]
    common = args.copy()
    common[1] = "--a27-r3-read"
    common.extend([r3["root"], r3["q4"], r3["metrics"], r3["manifest"]])
    def command(flag, model):
        return common + [flag, str(paths[model]), manifest[model]["sha256"], str(paths["receipt"]), manifest["receipt"]["sha256"]]
    arms = {
        "baseline": args,
        "shadow": command("--support-shadow", "model"),
        "control_shadow": command("--support-control", "control"),
    }
    if mask:
        arms["active"] = command("--support", "model")
    os.umask(0o077)
    out.mkdir(mode=0o700)
    def admitted():
        os.sched_setaffinity(0, {cpu})
        resource.setrlimit(resource.RLIMIT_AS, (ram, ram))
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    all_latency = defaultdict(list)
    feature_latency = defaultdict(list)
    terminal_receipts = defaultdict(list)
    reports = []
    for repeat in range(repeats):
        # Rotate process order rather than systematically giving one arm
        # the initial cold filesystem state. Same exact journal and pins.
        order = list(arms)
        shift = repeat % len(order)
        order = order[shift:] + order[:shift]
        actual = {}
        for arm in order:
            prefix = out / f"{repeat:03d}-{arm}"
            stdout, stderr = prefix.with_suffix(".out"), prefix.with_suffix(".err")
            start = time.monotonic_ns()
            with stdout.open("xb") as o, stderr.open("xb") as e:
                subprocess.run(arms[arm], stdout=o, stderr=e, check=True, timeout=timeout, preexec_fn=admitted)
            wall_ns = time.monotonic_ns() - start
            rows = outputs(stdout, len(kinds))
            all_latency[arm].extend(r[0] for r in rows)
            logs, terminal = (None, None) if arm == "baseline" else support_rows(stderr, len(kinds), arm)
            if logs is not None:
                feature_latency[arm].extend(r[4] for r in logs)
                terminal_receipts[arm].append(terminal)
            actual[arm] = rows, logs, wall_ns
        base = actual["baseline"][0]
        result = {"repeat": repeat, "wall_ns": {a: v[2] for a, v in actual.items()}}
        for arm, (rows, logs, _) in actual.items():
            if logs is not None:
                result[arm] = validate_assertions(base, rows, roster, logs, arm == "active")
        reports.append(result)
    for k in paths:
        check(manifest[k])
    result = {
        "rows": len(kinds),
        "repetitions": repeats,
        "active_qualified_mask": mask,
        "active_executed": "active" in arms,
        "no_new_assertions_verified": True,
        "row_latency": {a: timings(ns) for a, ns in all_latency.items()},
        "support_feature_latency_all_rows": {a: timings(ns) for a, ns in feature_latency.items()},
        "support_receipts": dict(terminal_receipts),
        "paired": reports,
        "note": "wrong_veto is an abstention, never a new correct assertion; correct_veto is a regression. No TEST access or promotion.",
    }
    (out / "aggregate.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("new_private_output", type=Path)
    args = parser.parse_args()
    run(json.loads(args.manifest.read_text(encoding="utf-8")), args.new_private_output)
