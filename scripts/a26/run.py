"""Run one arm of the private, paired offline evaluation using a fresh process.
The A24 grader is called separately, after the reader exits.
"""
from pathlib import Path
import hashlib
import resource
import subprocess
import sys
import time

exe, image, pin, assets, dest, suite, version, arm, width, budget = sys.argv[1:]
if version not in ("a24", "a25", "a26") or not suite.isalnum():
    raise ValueError("experiment")
src = Path(assets) / (suite + (".oracle" if arm == "oracle" and suite != "nli" else ".in"))
dst = Path(dest) / f"{suite}-{width}-{budget}-{arm}"
with open(image, "rb") as f:
    if hashlib.file_digest(f, "sha256").hexdigest() != pin:
        raise ValueError("model digest")
with dst.with_suffix(".out").open("x") as out, dst.with_suffix(".log").open("x") as log:
    begin = time.monotonic()
    subprocess.run([exe, f"--{version}-read", image, pin, arm, width, budget, src],
                   stdout=out, stderr=log, check=True)
    print("seconds", time.monotonic() - begin, "peak_kib",
          resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss, file=log)
