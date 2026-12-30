#!/usr/bin/env python3
"""Exhaust all six frozen actions on DEV. This oracle has no training interface.

Use a private working directory and trusted toolchains as for check.py. An existing
checkpoint is local trusted state. Its digest detects accidental changes, not forgery.
For a cold replication use a new directory and omit --cache03.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import resource
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'langlands_minif2f'))
import check
from extract import digest, require

DEV = '49ffa8045474d445729fcce0d6717e16b90245143e731e27d5e8ae207fabb22c'
FRESH = 'df95ee0a5dddab2bc57ebc1a1881df0b3437ab06f5585c511f70c1c981e60a8e'
CHECKER = '2e5eab868a721b3794b753b61f49f7c509ebf7600917c853c884f1ef291b4e80'
GRAMMAR = ['assumption', 'omega', 'ring', 'linarith', 'nlinarith', 'simp_all']
ACTIONS = ['norm_num at * <;> ' + tail for tail in GRAMMAR]
MEMORY = 8192
BATCH = 60
UNKNOWN = {'oracle_error', 'timeout'}
# Exact ANF-03 DEV .out bytes in dev/ of the 30 December evidence package.
# Each receipt itself pins its prediction stream. Do not admit arbitrary logs.
OLD = {
    'base': '62a44aaae727e8f6932ac0a6f19c3f51dc2f5a8fae71e507268c9c3200543a92',
    'static': 'ca9ea04ddbbcdddcdd07d9d34a741a2a35800a670bcaf63ebf228bf02595c57b',
    'omega': '46f6e49692cf25ef122f5f8b0afbd08a58bf5efd3afddd5e7278a5e3bc2efcc9',
    'fixed': '97a12622241cbbb6627c3d66a27d8f65c67dd3a70ca5fe45f4ed217cfbb400c3',
    'linear': 'df9efdc82a9b614ce16ce1ab321f01b7d86114b0125e71ef41416e645eb42b2d',
    'blind': '83e63da8398133a0965502abd63c04d493fa07f4f7b77374ab6f390352fe9f71',
    'learned': '869d67e2df46d9a39ecb5a0a2ff9bdc9c1c566c16914dccc55f3b3f63ab3ceb1',
}


def encode(obj):
    return (json.dumps(obj, sort_keys=True, separators=(',', ':')) + '\n').encode()


def atomic(path, raw):
    tmp = path.with_suffix('.partial')
    tmp.write_bytes(raw)
    tmp.replace(path)


def roster(raw, fresh=False):
    require(digest(raw) == (FRESH if fresh else DEV), 'expected pinned DEV roster')
    tasks = [json.loads(line) for line in raw.splitlines()]
    require(len(tasks) == len({t['id'] for t in tasks}) == (24 if fresh else 244), 'DEV coverage')
    require(all(t['split'] == 'valid' and digest(t['statement'].encode()) == t['sha256']
                for t in tasks), 'invalid statement')
    return tasks


def script(group, fresh=False):
    prelude = check.PRELUDE + (b'set_option autoImplicit false\n' if fresh else b'')
    return check.script(group, prelude)


def validate(task, action, row, fresh=False):
    require(row['id'] == task['id'] and row['statement_sha256'] == task['sha256']
            and action in ACTIONS, 'foreign cell')
    require(row['status'] in {'verified', 'failed'} | UNKNOWN, 'invalid status')
    if row['status'] == 'verified':
        source, _ = script([(task, action)], fresh)
        require(row.get('proof_sha256') == digest(source.encode()), 'proof script mismatch')
        axioms = row.get('axioms')
        require(type(axioms) is list and set(axioms) <= check.AXIOMS, 'unapproved axioms')
    else:
        require('proof_sha256' not in row and 'axioms' not in row, 'unverified certificate')


def imported(directory, raw, settings):
    cells = {}
    seconds = 0.0
    for name, pin in OLD.items():
        data = (directory / (name + '.out')).read_bytes()
        require(digest(data) == pin, 'untrusted DEV receipt ' + name)
        report = json.loads(data, object_pairs_hook=check.unique_keys)
        pred = directory / name
        if not pred.is_file():
            pred = directory / 'actions' / (name + '.jsonl')
        proposals = pred.read_bytes()
        require(all(report.get(k) == v for k, v in settings.items())
                and report['predictions'] == digest(proposals), 'receipt provenance')
        split, panel = check.read_panel(raw, proposals)
        require(split == 'valid', 'foreign split')
        seconds += report['oracle_seconds']
        for (task, action), row in zip(panel, report['results'], strict=True):
            validate(task, action, row)
            if row['status'] in UNKNOWN:
                continue  # repeat inconclusive calls under this run's budget
            key = task['id'], action
            item = dict(row, action=action, source='dev03')
            require(cells.setdefault(key, item) == item, 'conflicting DEV receipts')
    return cells, seconds


def summary(matrix):
    rows = matrix['rows']
    covered = sum(any(r['solved']) for r in rows)
    unresolved = sum(not any(r['solved']) and not UNKNOWN.isdisjoint(r['status']) for r in rows)
    return dict(denominator=len(rows), verified_union=covered,
                unresolved_outside_union=unresolved, upper_if_unresolved=covered + unresolved,
                by_action={tail: dict(Counter(r['status'][i] for r in rows))
                           for i, tail in enumerate(GRAMMAR)})


def controls(invoke):
    good = dict(id='sml_check_lean', statement='theorem sml_check_lean : True ')
    bad = dict(id='sml_check_bad', statement='theorem sml_check_bad : False ')
    require(invoke([(good, 'exact True.intro')], 'controls') == ('ok', {good['id']: []}),
            'positive control')
    state, reports = invoke([(bad, 'exact True.intro')], 'controls')
    require(state == 'failed' and reports.get(bad['id']) is None, 'negative control')


def screen(group, invoke, save):
    """Split broken screens. A batch is never a certificate."""
    if not group:
        return
    if len(group) > 1:
        state, reports = invoke(group, 'screen')
        if state not in ('ok', 'failed') or set(reports) != {t['id'] for t, _ in group}:
            mid = len(group) // 2
            screen(group[:mid], invoke, save)
            screen(group[mid:], invoke, save)
            return
        rejected = [(t, a) for t, a in group if reports[t['id']] is None]
        if rejected:
            save(rejected, 'failed', 'screen')
        group = [(t, a) for t, a in group if reports[t['id']] is not None]
    for task, action in group:
        state, reports = invoke([(task, action)], 'isolated')
        axioms = reports.get(task['id'])
        if state in UNKNOWN:
            status = state
        elif set(reports) != {task['id']}:
            status = 'oracle_error'
        elif state == 'ok' and axioms is not None:
            status = 'verified'
        else:
            status = 'failed'
        save([(task, action)], status, 'isolated', axioms)


def run(raw, out, lean, mathlib, cache03, fresh_panel=False):
    require(not (fresh_panel and cache03), 'ANF-03 cache prohibited for fresh DEV')
    tasks = roster(raw, fresh_panel)
    pin = digest(raw)
    require(digest(Path(check.__file__).read_bytes()) == CHECKER, 'checker changed')
    settings = dict(split='valid', tasks=pin, lean=check.LEAN_REV, mathlib=check.MATHLIB,
                    checker=CHECKER, seconds_per_attempt=check.SECONDS, memory_mib=MEMORY,
                    heartbeats=check.HEARTBEATS, denominator=len(tasks))
    contract = dict(settings, grammar=GRAMMAR, lean_sha256=check.LEAN, batch=BATCH,
                    source=digest(Path(__file__).read_bytes()), imports=OLD if cache03 else {})
    cells, historical = imported(cache03, raw, settings) if cache03 else ({}, 0.0)
    reused = len(cells)
    fresh = []
    cost = Counter()
    out.mkdir(mode=0o700, parents=True, exist_ok=True)
    checkpoint = out / 'checkpoint.json'
    if checkpoint.exists():
        obj = json.loads(checkpoint.read_bytes(), object_pairs_hook=check.unique_keys)
        checksum = obj.pop('digest')
        require(digest(encode(obj)) == checksum and obj['contract'] == contract, 'stale checkpoint')
        lookup = {t['id']: t for t in tasks}
        for row in obj['fresh']:
            key = row['id'], row['action']
            validate(lookup[key[0]], key[1], row, fresh_panel)
            require(key not in cells and row['source'] in ('screen', 'isolated')
                    and (row['source'] == 'isolated' or row['status'] == 'failed'),
                    'invalid checkpoint cell')
            cells[key] = row
            fresh.append(row)
        cost.update(obj['cost'])
    env = check.environment(lean, mathlib)

    def invoke(group, stage):
        src, prints = script(group, fresh_panel)
        start = time.monotonic()
        result = check.invoke(lean, env, cwd, src, prints,
                              min(145, check.SECONDS * len(group)), MEMORY)
        cost[stage + '_seconds'] += time.monotonic() - start
        cost[stage + '_calls'] += 1
        cost['peak_child_kib'] = max(cost['peak_child_kib'],
                                     resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
        return result

    def save(group, status, source, axioms=None):
        for task, action in group:
            key = task['id'], action
            require(key not in cells, 'duplicate cell')
            item = dict(id=task['id'], statement_sha256=task['sha256'], action=action,
                        status=status, source=source)
            if status == 'verified':
                src, _ = script([(task, action)], fresh_panel)
                item.update(proof_sha256=digest(src.encode()), axioms=axioms)
            validate(task, action, item, fresh_panel)
            cells[key] = item
            fresh.append(item)
        obj = dict(contract=contract, fresh=fresh, cost=cost)
        atomic(checkpoint, encode(dict(obj, digest=digest(encode(obj)))))
        print(len(cells), '/', len(tasks)*len(ACTIONS), group[0][1], status, len(group), flush=True)

    print('admitted DEV cache:', reused, 'resumed:', len(fresh), flush=True)
    with tempfile.TemporaryDirectory() as work:
        cwd = Path(work)
        controls(invoke)
        for action in ACTIONS:
            pending = [(t, action) for t in tasks if (t['id'], action) not in cells]
            # This DEV declaration exhausted the ANF-03 screen. Give it the
            # same singleton budget, without jeopardizing any other task.
            fragile = 'mathd_numbertheory_543'
            screen([p for p in pending if p[0]['id'] == fragile], invoke, save)
            batch = [p for p in pending if p[0]['id'] != fragile]
            for i in range(0, len(batch), BATCH):
                screen(batch[i:i+BATCH], invoke, save)
        controls(invoke)
    receipts = b''.join(encode(cells[t['id'], a]) for t in tasks for a in ACTIONS)
    rows = []
    for task in tasks:
        status = [cells[task['id'], a]['status'] for a in ACTIONS]
        rows.append(dict(id=task['id'], statement_sha256=task['sha256'], status=status,
                         solved=[s == 'verified' for s in status]))
    matrix = dict(split='valid', tasks=pin, grammar=GRAMMAR, rows=rows)
    report = dict(summary(matrix), contract=contract, matrix=digest(encode(matrix)),
                  receipts=digest(receipts), imported=reused, new=len(fresh),
                  cost=cost, prior_complete_panels_seconds=historical)
    atomic(out / 'receipts.jsonl', receipts)
    atomic(out / 'matrix.json', encode(matrix))
    atomic(out / 'report.json', encode(report))
    print(json.dumps(report, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tasks', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--lean', required=True, type=Path)
    parser.add_argument('--mathlib', required=True, type=Path)
    parser.add_argument('--fresh', action='store_true', help='use pinned independent 24-goal gln DEV')
    parser.add_argument('--cache03', type=Path, help='optional pinned ANF-03 DEV directory')
    args = parser.parse_args()
    run(args.tasks.read_bytes(), args.out, args.lean.resolve(strict=True),
        args.mathlib.resolve(strict=True), args.cache03, args.fresh)


if __name__ == '__main__':
    main()
