"""Measure fresh training processes under Linux. No learning or prediction here."""
import os
from pathlib import Path
import tempfile
import time
import sys
import hashlib

engine = str(Path(sys.argv[1]).resolve(strict=True))
baseline = "ed1d70c093baa6ce749b9d7e550d3dab219d492ef955539833d6f1dbbee763bb"
trial = "ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7"
for repetition in range(4):
    arms = ["train", "train-g25"]
    if repetition % 2:
        arms.reverse()
    for arm in arms:
        with tempfile.TemporaryDirectory() as stage:
            a, b = [str(Path(stage) / name) for name in ("base", "trial")]
            argv = [engine, arm, "train-en", "train-fr", a, b]
            start = time.monotonic_ns()
            pid = os.posix_spawn(engine, argv, os.environ, file_actions=[
                (os.POSIX_SPAWN_OPEN, 1, os.devnull, os.O_WRONLY, 0)
            ])
            _, status, usage = os.wait4(pid, 0)
            elapsed = time.monotonic_ns() - start
            if os.waitstatus_to_exitcode(status):
                raise RuntimeError("training refused")
            for path, digest in [(a, baseline), (b, trial)]:
                if hashlib.sha256(Path(path).read_bytes()).hexdigest() != digest:
                    raise RuntimeError("weight mismatch")
            print(f"round={repetition} arm={arm} ns={elapsed} peak_kib={usage.ru_maxrss}", flush=True)
