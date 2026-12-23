"""Independent process per arm, no gold labels or remote access. Linux, Python 3.11+."""
from pathlib import Path
import hashlib, resource, subprocess, sys, time
exe, image, pin, assets, dest, suite, arm, width, budget = sys.argv[1:]
src = Path(assets) / (suite + (".oracle" if arm == "oracle" else ".in"))
dst = Path(dest) / f"{suite}-{width}-{budget}-{arm}"
with open(image, "rb") as f:
    if hashlib.file_digest(f, "sha256").hexdigest() != pin:
        raise ValueError("model digest")
with dst.with_suffix(".out").open("x") as out, dst.with_suffix(".log").open("x") as log:
    begin = time.monotonic()
    subprocess.run([exe, "--a24-read", image, pin, arm, width, budget, src],
                   stdout=out, stderr=log, check=True)
    print("seconds", time.monotonic() - begin, "peak_kib",
          resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss, file=log)
