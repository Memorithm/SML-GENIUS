"""Reconstruct ANF-04 inputs directly from gln or miniF2F Valid only."""
from pathlib import Path
import json
import re
import subprocess
import sys

import corpus
from core import PIN
from extract import (PORT, PORT_FILES, PRELUDE, TASKS, digest, git, objects, require)


def gln(repo):
    rev = corpus.GLN
    license_bytes = git(repo, 'show', rev + ':LICENSE')
    require(digest(license_bytes) == corpus.LICENSE, 'gln license mismatch')
    require(git(repo, 'show', rev + ':lean-toolchain').strip() == b'leanprover/lean4:v4.34.1',
            'wrong gln toolchain')
    # Reproduce the *identical* historical input without opening any benchmark.
    command = ['git', '--no-replace-objects', '-C', str(repo), 'grep', '--threads=1',
               '-n', '-E', corpus.QUERY, rev, '--', '*.lean']
    with subprocess.Popen(command, stdout=subprocess.PIPE, encoding='utf-8') as proc:
        rows = corpus.get_candidates(proc.stdout, set())
        require(proc.wait() == 0, 'gln source scan failed')
    raw = ''.join(json.dumps(r, ensure_ascii=False, sort_keys=True) + '\n' for r in rows).encode()
    require(digest(raw) == PIN, 'historical source inventory mismatch')
    return {'sources.jsonl': raw, 'LICENSE': license_bytes,
            'SOURCE': f'https://github.com/constantterm/gln/tree/{rev}\n'.encode()}


def valid(repo):
    paths = git(repo, 'ls-tree', '-r', '--name-only', PORT, 'MiniF2F/Valid').decode().splitlines()
    require(len(paths) == 244 and all(re.fullmatch(
        r'MiniF2F/Valid/[A-Za-z_][A-Za-z0-9_]*\.lean', p) for p in paths), 'wrong Valid inventory')
    pins = {k: v for k, v in PORT_FILES.items()
            if not k.startswith('MiniF2F/') or k == 'MiniF2F/Valid.lean'}
    src = objects(repo, PORT, pins, paths)
    tasks = []
    for path in sorted(paths):
        name = Path(path).stem
        decl = src[path]
        require(decl.startswith(PRELUDE + b'theorem ' + name.encode()), 'unexpected declaration')
        statement, hole = decl[len(PRELUDE):].split(b':=')
        require(re.fullmatch(rb' by\s+sorry\s*', hole), 'unexpected declaration body')
        tasks.append(dict(id=name, split='valid', statement=statement.decode(),
                          sha256=digest(statement), source_sha256=digest(decl)))
    raw = ''.join(json.dumps(t, ensure_ascii=False, sort_keys=True, separators=(',', ':')) + '\n'
                  for t in tasks).encode()
    require(digest(raw) == TASKS['valid'], 'Valid roster mismatch')
    return {'tasks.jsonl': raw, 'LICENSE': src['LICENSE'],
            'SOURCE': f'https://github.com/yangky11/miniF2F-lean4/tree/{PORT}/MiniF2F/Valid\n'.encode()}


if __name__ == '__main__':
    mode, checkout, out = sys.argv[1:]
    files = {'gln': gln, 'valid': valid}[mode](Path(checkout))
    Path(out).mkdir(mode=0o700)
    for name, data in files.items():
        (Path(out) / name).write_bytes(data)
        print(name, digest(data))
