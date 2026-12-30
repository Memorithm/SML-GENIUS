#!/usr/bin/env python3
"""Build a local byte-window pilot from constantterm/gln (Apache-2.0).

Use the pinned Git blobs, never execute Lean or read worktree sources. Keep the
upstream LICENSE and attribution with local data. Windows are bytes, not UTF-8
documents. Each consecutive group of 64 windows is one independent-lane block.
"""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess

REV = "9924a353b78b2920c20fdf585ae0e302d6206451"
ROOTS = (
    ("GaussianModel.Foundations.RiemannHypothesisAndCodes", 649,
     "b797eff05c41e686b2fb05df4a380d00b2d3b3bf254af4f4498a50bc49f44da3"),
    ("GaussianModel.AbcAndZeta.Zeta.RiemannHypothesis.Main", 551,
     "62d7909bba6f376b32fe09424a90e4b0374889c584fbf32bb9fdfbc58b4143d2"),
)
IMPORT = re.compile(rb"^(?:public[ \t]+)?(?:meta[ \t]+)?import[ \t]+(?:all[ \t]+)?(\S+)[ \t]*\r?\n?$")
WIDTH = 256


def sha(data):
    return hashlib.sha256(data).hexdigest()


def source(git, name):
    if not re.fullmatch(r"[\w']+(?:\.[\w']+)*", name):
        raise ValueError(f"unsafe Lean module name: {name!r}")
    path = name.replace(".", "/") + ".lean"
    git.stdin.write(f"{REV}:{path}\n".encode())
    git.stdin.flush()
    header = git.stdout.readline().split()
    if len(header) != 3 or header[1] != b"blob" or not 0 < int(header[2]) <= 1 << 20:
        raise ValueError(f"missing or invalid blob: {path}")
    raw = git.stdout.read(int(header[2]))
    if len(raw) != int(header[2]) or git.stdout.read(1) != b"\n":
        raise ValueError(f"truncated blob: {path}")
    return path, raw


def closure(git, root, count, pin):
    pending, rows = [root], {}
    while pending:
        name = pending.pop()
        if name in rows or name.split(".")[0] in ("Lean", "Mathlib"):
            continue
        path, raw = source(git, name)
        body = bytearray()
        for line in raw.splitlines(keepends=True):
            match = IMPORT.fullmatch(line)
            if match:
                pending.append(match[1].decode().replace("«", "").replace("»", ""))
            else:
                body.extend(line)
        rows[name] = sha(raw), path, bytes(body).strip()
    manifest = "".join(f"{digest}  {path}\n" for _, (digest, path, _) in sorted(rows.items()))
    if len(rows) != count or sha(manifest.encode()) != pin:
        raise ValueError(f"source closure differs from pin: {root}")
    return sorted(rows.values())


def windows(rows, seen):
    result = []
    for digest, path, body in rows:
        if len(body) < WIDTH:
            continue
        start = (len(body) - WIDTH) // 2
        window = body[start:start + WIDTH]
        if window in seen:
            raise ValueError(f"duplicate window: {path}")
        seen.add(window)
        result.append((path, digest, start, window))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkout", type=Path)
    parser.add_argument("output", type=Path, help="new directory, must not exist")
    args = parser.parse_args()
    cmd = ["git", "--no-replace-objects", "-C", str(args.checkout)]
    if subprocess.check_output(cmd + ["rev-parse", "HEAD"]).decode().strip() != REV:
        raise ValueError(f"checkout must be at {REV}")
    license_text = subprocess.check_output(cmd + ["show", f"{REV}:LICENSE"])
    if sha(license_text) != "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30":
        raise ValueError("unexpected upstream license")
    with subprocess.Popen(cmd + ["cat-file", "--batch"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as git:
        a, b = [closure(git, *spec) for spec in ROOTS]
        git.stdin.close()
        if git.wait():
            raise ValueError("git cat-file failed")
    if len({row[0] for row in a + b}) != len(a) + len(b):
        raise ValueError("duplicate source within or across routes")
    seen = set()
    a, b = windows(a, seen), windows(b, seen)
    if len(a) < 640 or len(b) < 512:
        raise ValueError("insufficient eligible documents")
    rows = ["commit\troute\tsplit\tblock\tlane\tpath\tfile_sha256\tbody_offset\twindow_sha256\n"]
    args.output.mkdir(mode=0o700)
    (args.output / "LICENSE").write_bytes(license_text)
    (args.output / "SOURCE.txt").write_text(
        f"Source: https://github.com/constantterm/gln/tree/{REV} (anonymous, Apache-2.0)\n"
        "Local excerpts. Import lines and outer whitespace removed before slicing.\n"
        "See index.tsv for paths, file digests, byte offsets and excerpt digests.\n",
        encoding="utf-8",
    )
    for route, split, group in (("A", "train", a[:576]), ("A", "val", a[576:640]),
                                ("B", "eval", b[:512])):
        payload = b"".join(row[-1] for row in group)
        with (args.output / f"{split}.bin").open("xb") as out:
            out.write(payload)
        print(f"{split}.bin\t{len(group)}\t{len(payload)}\t{sha(payload)}")
        for i, (path, digest, offset, window) in enumerate(group):
            rows.append(f"{REV}\t{route}\t{split}\t{i // 64}\t{i % 64}\t{path}\t"
                        f"{digest}\t{offset}\t{sha(window)}\n")
    with (args.output / "index.tsv").open("xb") as out:
        out.write("".join(rows).encode())


if __name__ == "__main__":
    main()
