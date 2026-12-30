#!/usr/bin/env python3
"""Verify two Git object sets, then materialize exactly one miniF2F view."""
import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import re
import subprocess

PORT = "5746b7d6c47855ce1294bed87329618ff7f1bc31"
ORIGIN = "4e433ff5cadff23f9911a2bb5bbab2d351ce5554"
N = 244
PRELUDE = (b"import Mathlib\n\nset_option maxHeartbeats 0\n\n"
           b"open BigOperators Real Nat Topology Rat\n\n")
PORT_FILES = {
    "LICENSE": "da6d3703ed11cbe42bd212c725957c98da23cbff1998c05fa4b3d976d1a58e93",
    "lean-toolchain": "42779d67b81608af8a12aa4328d2ab47ca201925b3b2bd68369587b5340bb434",
    "lakefile.lean": "e8ddaaac68dd191c100a618be75aaf78fd07d435a7ec6e691d16013cc558ad2e",
    "lake-manifest.json": "299e9b28e4bb2b581e2652e346a71c1594930070cd5d0139aa6d1aaa847c25ee",
    "MiniF2F/Valid.lean": "0de799e5ad23cb969fa6a2713653022cef2d75288751fa4ed5e976bb4273d015",
    "MiniF2F/Test.lean": "99957ce1be1088c5533cbefcd6929c775beb265dbd3e665fcbe7beddeb27df51",
}
ORIGIN_FILES = {
    "lean/LICENSE": "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    "lean/src/valid.lean": "46a8162d75ca3350eaf7843c2af16eb90c15553c70df34e8d2f636547ca26028",
    "lean/src/test.lean": "fe8830147623fffbb7f55f878de363fdb2f9738c269b68ab11b31f6e3d59c5fb",
}
TASKS = {
    "valid": "49ffa8045474d445729fcce0d6717e16b90245143e731e27d5e8ae207fabb22c",
    "test": "3ef899ab86f2d0ede92662c100ab9f948c3b01b7e7c193c23fc98ed3e9b894d3",
}
SOURCES = {
    "valid": "477c7618e37059475d3f2f712cec967b73404878aec87801685b730dbbb47415",
    "test": "4d9583ff12400122b26f75a302f468b3f0712cd2e4b794a1b9efb101ee0fe889",
}


def digest(raw):
    return sha256(raw).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def git(repo, *args, data=None):
    return subprocess.check_output(
        ["git", "--no-replace-objects", "-C", str(repo), *args], input=data
    )


def objects(repo, rev, pins, extra=()):
    paths = [*pins, *extra]
    cmd = "".join(f"{rev}:{p}\n" for p in paths).encode("ascii")
    stream = BytesIO(git(repo, "cat-file", "--batch", data=cmd))
    result = {}
    for path in paths:
        header = stream.readline().split()
        require(len(header) == 3 and header[1] == b"blob", "missing pinned blob")
        size = int(header[2])
        data = stream.read(size)
        require(len(data) == size and stream.read(1) == b"\n", "short Git object")
        if path in pins:
            require(digest(data) == pins[path], "metadata or license mismatch")
        result[path] = data
    require(not stream.read(), "extra Git objects")
    return result


def normalized(body):
    return digest(b" ".join(re.sub(rb"--[^\n]*", b" ", body).split()))


def inventory(repo, original):
    origin = objects(original, ORIGIN, ORIGIN_FILES)
    paths = git(repo, "ls-tree", "-r", "--name-only", PORT,
                "MiniF2F/Valid", "MiniF2F/Test").decode("ascii").splitlines()
    pattern = r"MiniF2F/(Valid|Test)/[A-Za-z_][A-Za-z0-9_]{0,100}\.lean"
    require(len(paths) == N * 2 and all(re.fullmatch(pattern, p) for p in paths),
            "unexpected source inventory")
    port = objects(repo, PORT, PORT_FILES, paths)
    seen_names, seen_statements = set(), set()
    data, summary = {}, {}
    for split in SOURCES:
        label = split.title()
        filenames = [p for p in paths if p.startswith(f"MiniF2F/{label}/")]
        sources = sorted(f"{digest(port[p])}  {Path(p).name}\n" for p in filenames)
        require(len(sources) == N and digest("".join(sources).encode()) == SOURCES[split],
                "source aggregate mismatch")
        imports = port[f"MiniF2F/{label}.lean"].decode("ascii").splitlines()
        names = {Path(p).stem for p in filenames}
        require(len(imports) == N and set(imports) == {
            f"import MiniF2F.{label}.{name}" for name in names
        }, "aggregate file disagrees")
        orig = re.findall(rb"(?m)^theorem\s+(\S+)", origin[f"lean/src/{split}.lean"])
        require(len(orig) == len(set(orig)) == N, "unexpected Lean 3 split")
        tasks = []
        for path in sorted(filenames):
            raw = port[path]
            name = Path(path).stem
            decl = b"theorem " + name.encode()
            require(raw.startswith(PRELUDE + decl) and raw.count(b":=") == 1,
                    "invalid prelude or framing")
            statement, hole = raw[len(PRELUDE):].split(b":=")
            body = statement[len(decl):]
            require(re.fullmatch(rb" by\s+sorry\s*", hole) and body[:1].isspace(),
                    "unexpected payload outside statement")
            key = normalized(body)
            require(name not in seen_names and key not in seen_statements, "duplicate task")
            seen_names.add(name)
            seen_statements.add(key)
            tasks.append(dict(id=name, split=split, statement=statement.decode("utf-8"),
                              sha256=digest(statement), source_sha256=digest(raw)))
        data[split] = b"".join(
            (json.dumps(t, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()
            for t in tasks
        )
        require(digest(data[split]) == TASKS[split], "task aggregate mismatch")
        summary[split] = dict(count=N, sources=SOURCES[split], tasks=digest(data[split]),
                              lean3_name_intersection=len(set(orig) & {x.encode() for x in names}))
    licenses = {"LICENSE-port-MIT": port["LICENSE"],
                "LICENSE-original-Apache-2.0": origin["lean/LICENSE"]}
    return data, summary, licenses


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=Path)
    parser.add_argument("original", type=Path)
    parser.add_argument("--split", choices=SOURCES)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--frozen", type=Path, help="frozen protocol and candidate receipt for TEST")
    args = parser.parse_args()
    require(bool(args.split) == bool(args.out), "provide both --split and --out or neither")
    receipt = args.frozen.read_bytes() if args.frozen else None
    if args.split == "test":
        require(receipt and receipt.strip(), "missing TEST freeze receipt")
    data, summary, licenses = inventory(args.port, args.original)
    print(json.dumps(summary, sort_keys=True))
    if args.out:
        args.out.mkdir(mode=0o700)
        files = {**licenses, "prelude.lean": PRELUDE, "tasks.jsonl": data[args.split]}
        for name, blob in files.items():
            (args.out / name).write_bytes(blob)
        manifest = dict(split=args.split, port=PORT, original=ORIGIN, splits=summary,
                        freeze=digest(receipt) if receipt else None)
        (args.out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
