"""Re-elaborate self-contained original proof spans with the gln toolchain."""
import json
import re
from pathlib import Path
import subprocess as sp
import sys
import tempfile

from corpus import digest, require

PIN = "95c61ac1a20bc77cb1ada0bdac99afa52d5fad724566d2d86c12290cfc4d8700"
GRAPH = Path(__file__).with_name('Graph.lean')
LEAN = "e8baaa71855a616dc351028f3ad2200051b0671f423a1696a100e809302d5550"


def load(directory):
    raw = (directory / "sources.jsonl").read_bytes()
    require(digest(raw) == PIN, "source spans changed")
    return [json.loads(row) for row in raw.splitlines()]


def trace(lean, inputs, strict):
    prelude = GRAPH.read_text() + """
set_option autoImplicit false
set_option maxHeartbeats 2000000
local notation "ℕ" => Nat
local notation "ℤ" => Int
"""
    blocks = [f"theorem {k} {r['statement']} := {r['original']}\nrun_meta SmlTrace.emit ``{k}\n"
              for k, r in inputs.items()]
    with tempfile.TemporaryDirectory() as work:
        job = sp.run([lean, "-t0", "-j1", "-DmaxErrors=10000", "--stdin"], cwd=work,
                     input=prelude+"".join(blocks), capture_output=True, timeout=180, text=True)
    require(not job.stderr and job.returncode in ((0,) if strict else (0, 1)),
            job.stderr[:500]+' '.join(l for l in job.stdout.splitlines() if not l.startswith('LC03 '))[:600])
    rejected = set()
    for line in job.stdout.splitlines():
        m = re.search(r":(\d+):\d+: error", line)
        if m:
            i = (int(m[1]) - prelude.count("\n") - 1) // 2
            require(0 <= i < len(inputs), line)
            rejected.add(list(inputs)[i])
    found = {}
    for line in job.stdout.splitlines():
        if line.startswith("LC03 "):
            obj = json.loads(line[5:])
            name = obj["name"]
            require(name in inputs and name not in found, "foreign or repeated trace")
            if name in rejected:
                continue
            found[name] = dict(source=inputs[name], graph=obj)
    require(found and (not strict or set(inputs) == set(found)), "incomplete graph")
    return found


def main():
    directory, lean = map(lambda p: Path(p).resolve(), sys.argv[1:])
    require(digest(lean.read_bytes()) == LEAN, "unexpected toolchain")
    rows = {f"trace{i}": r for i, r in enumerate(load(directory)) if r['original']}
    hits = trace(lean, rows, False)
    certs = trace(lean, {k: v for k, v in rows.items() if k in hits}, True)
    raw = "".join(json.dumps(obj, ensure_ascii=False, sort_keys=True)+"\n" for obj in certs.values()).encode()
    (directory / 'core.jsonl').write_bytes(raw)
    print(dict(eligible=len(rows), verified=len(certs), sha256=digest(raw)))


if __name__ == "__main__":
    main()
