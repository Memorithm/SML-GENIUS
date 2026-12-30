"""Lossless DEV receipts without source statements. Replay does not invoke Lean."""
import json
from pathlib import Path
import sys

import coverage04 as c
from extract import digest, require

# Capital letters denote the already verified ANF-03 receipt stream.
CODES = {'s': ('screen', 'failed'), 'f': ('isolated', 'failed'),
         'v': ('isolated', 'verified'), 'x': ('isolated', 'oracle_error'),
         't': ('isolated', 'timeout'), 'F': ('dev03', 'failed'), 'V': ('dev03', 'verified')}


def pack(directory):
    report = json.loads((directory / 'report.json').read_bytes())
    raw = (directory / 'receipts.jsonl').read_bytes()
    require(digest(raw) == report['receipts'], 'receipt digest')
    cells = [json.loads(line) for line in raw.splitlines()]
    codes = {pair: code for code, pair in CODES.items()}
    text = ''.join(codes[row['source'], row['status']] for row in cells)
    return dict(report=report, rows=[text[i:i+6] for i in range(0, len(text), 6)],
                certificates=[{k: row[k] for k in ('proof_sha256', 'axioms')}
                              for row in cells if row['status'] == 'verified'])


def unpack(raw, archive):
    fresh = digest(raw) == c.FRESH
    tasks = c.roster(raw, fresh)
    report = archive['report']
    require(report['contract']['tasks'] == digest(raw) and report['contract']['grammar'] == c.GRAMMAR
            and report['contract']['source'] == digest(Path(c.__file__).read_bytes())
            and report['contract']['checker'] == digest(Path(c.check.__file__).read_bytes()),
            'different DEV run contract')
    receipts, rows = [], []
    certs = iter(archive['certificates'])
    for task, codes in zip(tasks, archive['rows'], strict=True):
        statuses = []
        for action, code in zip(c.ACTIONS, codes, strict=True):
            source, status = CODES[code]
            require(not (fresh and source == 'dev03'), 'unexpected historical receipt')
            row = dict(id=task['id'], statement_sha256=task['sha256'], action=action,
                       status=status, source=source)
            if status == 'verified':
                cert = next(certs)
                require(set(cert) == {'proof_sha256', 'axioms'}, 'invalid certificate')
                row.update(cert)
            c.validate(task, action, row, fresh)
            receipts.append(c.encode(row))
            statuses.append(status)
        rows.append(dict(id=task['id'], statement_sha256=task['sha256'], status=statuses,
                         solved=[s == 'verified' for s in statuses]))
    require(not list(certs), 'extra certificates')
    matrix = dict(split='valid', tasks=digest(raw), grammar=c.GRAMMAR, rows=rows)
    require(all(report[k] == v for k, v in c.summary(matrix).items()), 'invalid summary')
    data = b''.join(receipts)
    require(digest(data) == report['receipts'] and digest(c.encode(matrix)) == report['matrix'],
            'replay mismatch')
    return {'receipts.jsonl': data, 'matrix.json': c.encode(matrix), 'report.json': c.encode(report)}


def main():
    mode, tasks, src, dest = sys.argv[1:]
    raw = Path(tasks).read_bytes()
    src, dest = Path(src), Path(dest)
    if mode == 'pack':
        archive = pack(src)
        for name, data in unpack(raw, archive).items():
            require(data == (src / name).read_bytes(), 'lossy archive')
        with dest.open('x') as out:
            json.dump(archive, out, sort_keys=True, indent=2)
            out.write('\n')
    elif mode == 'replay':
        data = unpack(raw, json.loads(src.read_bytes(), object_pairs_hook=c.check.unique_keys))
        dest.mkdir(mode=0o700)
        for name, blob in data.items():
            (dest / name).write_bytes(blob)
            print(name, digest(blob))
    else:
        raise ValueError('pack TASKS ORACLE_DIR FILE | replay TASKS FILE DIR')


if __name__ == '__main__':
    main()
