#!/usr/bin/env python3
"""Check pass@1 on a pinned miniF2F panel. Only isolated Lean successes count."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import resource
import subprocess
import tempfile
import time

from extract import N, PRELUDE, TASKS, digest, git, require

LEAN = "8fadc3ed92cc9decb94c96ee9c0876e91e03a3a5e69138f32114f02789e2766c"
LEAN_REV = "797c613eb9b6d4ec95db23e3e00af9ac6657f24b"
MATHLIB = "f897ebcf72cd16f89ab4577d0c826cd14afaafc7"
LAKE = "d1208145605d20579ecc91977126e7647e0216a3f7b7d2b9a55d33d040bcd0b8"
AXIOMS = frozenset(["propext", "Classical.choice", "Quot.sound"])
ACTIONS = frozenset([
    "rfl", "assumption", "exact True.intro", "simp_all", "norm_num", "omega",
    "ring", "linarith", "nlinarith", "positivity", "decide", "aesop",
    "constructor <;> assumption", "subst_vars <;> rfl", "rw [eq_comm] <;> assumption",
    "simp_all <;> ring",
] + ["norm_num at * <;> " + t for t in (
    "linarith", "nlinarith", "ring", "omega", "simp_all", "positivity", "assumption",
    "rfl", "norm_num", "decide", "subst_vars <;> rfl",
)])
SECONDS = 30
HEARTBEATS = 1_000_000
MEMORY_MB = 4096


def unique_keys(fields):
    result = dict(fields)
    require(len(fields) == len(result), "duplicate JSON key")
    return result


def read_panel(raw_tasks, raw_predictions):
    split = next((name for name, pin in TASKS.items() if pin == digest(raw_tasks)), None)
    require(split, "unrecognized task stream")
    tasks = [json.loads(line) for line in raw_tasks.splitlines()]
    require(len(tasks) == N, "task count")
    require(len(raw_predictions) <= N * 512, "oversize answer file")
    actions = {}
    for line in raw_predictions.splitlines():
        p = json.loads(line, object_pairs_hook=unique_keys)
        require(isinstance(p, dict) and set(p) == {"id", "action"}, "answer schema")
        key, action = p["id"], p["action"]
        require(type(key) is str and key not in actions, "invalid or repeated ID")
        require(action is None or type(action) is str and action in ACTIONS,
                "action outside fixed grammar")
        actions[key] = action
    require(len(actions) == N and set(actions) == {t["id"] for t in tasks}, "ID coverage")
    return split, [(t, actions[t["id"]]) for t in tasks]


def locked_repo(path, rev):
    require(git(path, "rev-parse", "HEAD").decode().strip() == rev, "wrong dependency commit")
    git(path, "diff", "--quiet", "HEAD", "--")


def environment(lean, mathlib):
    require(digest(lean.read_bytes()) == LEAN, "wrong Lean executable")
    manifest = (mathlib / "lake-manifest.json").read_bytes()
    require(digest(manifest) == LAKE, "wrong Mathlib manifest")
    locked_repo(mathlib, MATHLIB)
    libs = [mathlib / ".lake/build/lib/lean"]
    require((libs[0] / "Mathlib.olean").is_file(), "missing complete Mathlib import")
    for p in json.loads(manifest)["packages"]:
        path = mathlib / ".lake/packages" / p["name"]
        locked_repo(path, p["rev"])
        lib = path / ".lake/build/lib/lean"
        if lib.is_dir():
            libs.append(lib)
    env = {"PATH": str(lean.parent) + ":/usr/bin:/bin", "LC_ALL": "C.UTF-8",
           "LEAN_PATH": os.pathsep.join(map(str, libs))}
    require(subprocess.check_output([lean, "--githash"], env=env).decode().strip() == LEAN_REV,
            "wrong Lean build")
    return env


def script(attempts, prelude=PRELUDE):
    src = prelude.decode() + f"set_option maxHeartbeats {HEARTBEATS}\n"
    prints = {}
    for task, action in attempts:
        require(action in ACTIONS, "unrecognized action")
        src += f'section\n{task["statement"]}:= by\n  {action}\n'
        prints[src.count("\n") + 1] = task["id"]
        src += f'#print axioms {task["id"]}\nend\n'
    return src, prints


def axiom_report(name, data):
    if data == f"'{name}' does not depend on any axioms":
        return []
    match = re.fullmatch(r"'" + re.escape(name) + r"' depends on axioms: \[([^\]]+)\]", data)
    if not match:
        return None
    names = [x.strip() for x in match.group(1).split(",")]
    return sorted(names) if set(names) <= AXIOMS else None


def inspect(messages, prints):
    results = {}
    errors = False
    for raw in messages.splitlines():
        msg = json.loads(raw, object_pairs_hook=unique_keys)
        level = msg.get("severity")
        data = msg.get("data", "")
        if level == "error" or (level == "warning" and "sorry" in data):
            errors = True
        name = prints.get(msg.get("pos", {}).get("line"))
        if name and level == "information":
            require(name not in results, "ambiguous axioms output")
            results[name] = axiom_report(name, data)
    return results, errors


def invoke(lean, env, cwd, source, prints, timeout, memory=MEMORY_MB):
    (cwd / "Problem.lean").write_text(source, encoding="utf-8")
    # Lean's default error ceiling would silently drop later #print commands.
    try:
        job = subprocess.run(
            [lean, "--json", "-j1", "-t0", "-DmaxErrors=10000",
             f"-M{memory}", f"-T{HEARTBEATS}", "Problem.lean"],
            env=env, cwd=cwd, capture_output=True, timeout=timeout, check=False,
        )
    except subprocess.TimeoutExpired:
        return "timeout", {}
    if job.returncode not in (0, 1) or job.stderr.strip():
        return "oracle_error", {}
    try:
        reports, errors = inspect(job.stdout, prints)
    except (ValueError, KeyError, TypeError, AttributeError):
        return "oracle_error", {}
    return ("failed" if job.returncode or errors else "ok"), reports


def verify(panel, lean, env, cwd, memory, cache):
    cached = 0
    attempts = [(t, a) for t, a in panel if a is not None]
    probe = dict(id="sml_check_lean", statement="theorem sml_check_lean : True ")
    calibration = script([(probe, "exact True.intro")])
    require(invoke(lean, env, cwd, *calibration, SECONDS, memory) == ("ok", {probe["id"]: []}),
            "Lean control failed")
    bad = dict(id="sml_check_bad", statement="theorem sml_check_bad : False ")
    rejection, _ = invoke(lean, env, cwd, *script([(bad, "exact True.intro")]), SECONDS, memory)
    require(rejection == "failed", "Lean negative control failed")
    # One Mathlib import for screening. The batch cannot grant credit.
    screen = {}
    if attempts:
        state, screen = invoke(lean, env, cwd, *script(attempts), SECONDS * len(attempts), memory)
        require(state in ("ok", "failed"), "panel failed to run")
        require(set(screen) == {t["id"] for t, _ in attempts}, "incomplete axiom reports")
    rows = []
    for task, action in panel:
        name = task["id"]
        row = dict(id=name, status="abstain", statement_sha256=task["sha256"])
        if action is not None:
            row["status"] = "failed"
            if screen.get(name) is not None:
                source, prints = script([(task, action)])
                proof = digest(source.encode())
                key = (name, task["sha256"], action, proof)
                if key in cache:
                    cached += 1
                else:
                    state, reports = invoke(lean, env, cwd, source, prints, SECONDS, memory)
                    require(state != "oracle_error", "isolated oracle error")
                    if state == "timeout":
                        row["status"] = "timeout"
                    if state == "ok" and reports.get(name) is not None:
                        cache[key] = reports[name]
                if key in cache:
                    row.update(status="verified", axioms=cache[key], proof_sha256=proof)
        rows.append(row)
    return rows, cached


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tasks", type=Path)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--also", action="append", default=[], nargs=2, type=Path,
                        metavar=("PREDICTIONS", "OUTPUT"))
    parser.add_argument("--lean", required=True, type=Path)
    parser.add_argument("--mathlib", required=True, type=Path)
    parser.add_argument("--memory-mib", type=int, default=MEMORY_MB)
    parser.add_argument("--frozen", type=Path)
    args = parser.parse_args()
    require(MEMORY_MB <= args.memory_mib <= 12288, "memory outside allowed range")
    raw = args.tasks.read_bytes()
    panels = {}
    for pred, output in [(args.predictions, args.output), *args.also]:
        require(not output.exists() and output.resolve() not in panels, "output exists")
        responses = pred.read_bytes()
        split, panel = read_panel(raw, responses)
        panels[output.resolve()] = (digest(responses), panel)
    receipt = args.frozen.read_bytes() if args.frozen else None
    if split == "test":
        require(receipt and receipt.strip(), "missing TEST freeze receipt")
        manifest = json.loads(args.tasks.with_name("manifest.json").read_bytes())
        require(manifest.get("freeze") == digest(receipt), "freeze mismatch")
    lean = args.lean.resolve(strict=True)
    env = environment(lean, args.mathlib.resolve(strict=True))
    cache, results, baseline = {}, {}, None
    for output, (pin, panel) in panels.items():
        start = time.monotonic()
        with tempfile.TemporaryDirectory() as work:
            rows, cached = verify(panel, lean, env, Path(work), args.memory_mib, cache)
        counts = Counter(row["status"] for row in rows)
        require(len(rows) == N and sum(counts.values()) == N, "incomplete run")
        hits = {row["id"] for row in rows if row["status"] == "verified"}
        if baseline is None:
            baseline = hits
        report = dict(
            split=split, lean=LEAN_REV, mathlib=MATHLIB, denominator=N,
            oracle_seconds=time.monotonic() - start,
            cumulative_child_peak_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
            tasks=digest(raw), predictions=pin, counts=counts, cached=cached,
            checker=digest(Path(__file__).read_bytes()), pass_at_1=len(hits) / N,
            memory_mib=args.memory_mib, seconds_per_attempt=SECONDS, heartbeats=HEARTBEATS,
            retained=len(hits & baseline), gained=len(hits - baseline), lost=len(baseline - hits),
            frozen=digest(receipt) if receipt else None,
        )
        results[output] = (report, rows)
    for output, (report, rows) in results.items():
        with output.open("x", encoding="utf-8") as file:
            json.dump({**report, "results": rows}, file, indent=2)
        print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
