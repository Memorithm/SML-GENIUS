"""Fresh gln DEV from the pinned ANF-03 header inventory, without running a tactic."""
from pathlib import Path
import json
import re
import sys

from core import PIN, digest, require
from corpus import ALLOWED, normalize
from extract import PRELUDE

N = 24


def separate(statement):
    depth = 0
    for ix, c in enumerate(statement):
        if c in '({':
            depth += 1
        elif c in ')}':
            depth -= 1
        elif depth == 0 and c == ':':
            return statement[:ix], statement[ix+1:]
    raise ValueError('missing declaration boundary')


def inventory(raw):
    require(digest(raw) == PIN, 'unknown gln inventory')
    rows = [json.loads(line) for line in raw.splitlines()]
    require(not any(r['original'] for r in rows[160:]), 'original traces beyond discovery prefix')
    # The entire old discovery prefix is excluded, even rejected proofs.
    seen_files = {r['path'] for r in rows[:160]}
    seen_keys = {normalize(r['statement']) for r in rows[:160]}
    selected = []
    for r in rows[160:]:
        key = normalize(r['statement'])
        if r['path'] in seen_files or key in seen_keys:
            continue
        # The original binder regexp can misread casted applications as
        # declarations. Exclude long foreign identifiers, e.g. local functions.
        names = re.findall(r"[^\W\d][\w']*", r['statement'])
        if any(len(w) > 3 and w not in ALLOWED for w in names):
            continue
        selected.append(r)
        seen_files.add(r['path'])
        seen_keys.add(key)
        if len(selected) == N:
            return selected
    raise ValueError('insufficient disjoint sources')


def main():
    source, out = map(Path, sys.argv[1:])
    rows = inventory(source.read_bytes())
    probe = PRELUDE.decode() + 'set_option autoImplicit false\n'
    tasks = []
    for i, row in enumerate(rows):
        binders, goal = separate(row['statement'])
        probe += f'def sml_header_{i} {binders} : Prop := {goal}\n'
        name = f'sml_fresh_{i}'
        stmt = f'theorem {name} {row["statement"]} '
        tasks.append(dict(id=name, split='valid', statement=stmt,
                          sha256=digest(stmt.encode()), source_sha256=row['source_sha256']))
    out.mkdir(exist_ok=True, mode=0o700)
    raw = ''.join(json.dumps(t, ensure_ascii=False, sort_keys=True, separators=(',', ':'))+'\n'
                  for t in tasks).encode()
    (out/'tasks.jsonl').write_bytes(raw)
    (out/'headers.lean').write_text(probe)
    (out/'provenance.json').write_text(json.dumps(
        [{k: r[k] for k in ('revision','path','line','key','source_sha256')} for r in rows],
        indent=2))
    print(digest(raw))


if __name__ == '__main__':
    main()
