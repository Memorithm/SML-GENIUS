#!/usr/bin/env python3
"""Offline bridge from a bounded DataTrove Document JSONL shard set to unreviewed TSV.

Does not import or execute DataTrove. Production DataTrove pipeline and pinned
source recipes remain a separate qualification. No review or admission is minted.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import tempfile
from pathlib import Path
from datatrove_rank_guard import canonical

FIELDS = ('source', 'revision', 'url', 'title', 'creator', 'author_group',
          'source_family', 'translation_group', 'language', 'domain', 'license')
HEADER = '\t'.join(('document', 'path', 'bytes', 'sha256', *FIELDS))
TOKEN = re.compile(r'[A-Za-z0-9_.-]{1,128}\Z')
SHA = re.compile(r'[0-9a-f]{64}\Z')
MAX_BYTES = 16 << 20
MAX_DOC = 256 << 10
MAX_ROWS = 1024
H = lambda buf: hashlib.sha256(buf).hexdigest()


def unique_pairs(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError('duplicate JSON key')
        out[key] = value
    return out


def read_pinned_bytes(path, pin, remaining):
    """Verify regular-file identity and immutable bytes, independent of file format."""
    if not path.is_absolute() or path.resolve(strict=True) != path:
        raise ValueError('shard path alias')
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or not 0 < info.st_size <= remaining or not SHA.fullmatch(pin):
        raise ValueError('invalid shard/pin/budget')
    with path.open('rb') as f:
        opened = os.fstat(f.fileno())
        if not stat.S_ISREG(opened.st_mode) or opened.st_size != info.st_size or opened.st_mtime_ns != info.st_mtime_ns or (opened.st_dev, opened.st_ino) != (info.st_dev, info.st_ino):
            raise ValueError('shard changed before read')
        data = f.read(remaining + 1)
        end = os.fstat(f.fileno())
        if (end.st_size, end.st_mtime_ns) != (opened.st_size, opened.st_mtime_ns):
            raise ValueError('shard changed during read')
    if len(data) != info.st_size or H(data) != pin:
        raise ValueError('unpinned or incomplete shard')
    return data


def read_pinned(path, pin, remaining):
    data = read_pinned_bytes(path, pin, remaining)
    if not data.endswith(b'\n'):
        raise ValueError('unpinned or incomplete shard')
    return data


def one_record(line):
    d = json.loads(line, object_pairs_hook=unique_pairs)
    if type(d) is not dict or type(d.get('id')) is not str or not TOKEN.fullmatch(d['id']) or type(d.get('text')) is not str or d.get('media', []) != []:
        raise ValueError('invalid Document identity/text/media')
    m = d.get('metadata')
    if type(m) is not dict or set(FIELDS) - m.keys():
        raise ValueError('missing source metadata; no inference')
    values = [m[f] for f in FIELDS]
    if any(type(s) is not str or len(s) > 4096 or any(ord(c) < 32 or ord(c) == 127 for c in s) for s in values):
        raise ValueError('unsafe/malformed metadata')
    if not TOKEN.fullmatch(m['source']):
        raise ValueError('invalid source identifier')
    body = d['text'].encode('utf-8', 'strict')
    if not 0 < len(body) <= MAX_DOC:
        raise ValueError('document bounds')
    return d['id'], body, values


def export(shards, out):
    if out.exists() or out.is_symlink():
        raise ValueError('output already exists')
    if not out.is_absolute() or out.parent.resolve(strict=True) != out.parent:
        raise ValueError('output path alias')
    if not out.parent.is_dir():
        raise ValueError('output parent absent')
    tmp = Path(tempfile.mkdtemp(prefix='.datatrove-r0-partial-', dir=out.parent))
    rows = {}
    shard_pins = set()
    ordered_shards = []
    ordered_records = []
    remaining = MAX_BYTES
    try:
        for path, pin in shards:
            if pin in shard_pins:
                raise ValueError('duplicate shard')
            shard_pins.add(pin)
            shard_ordinal = len(ordered_shards)
            ordered_shards.append(pin)
            raw = read_pinned(Path(path), pin, remaining)
            remaining -= len(raw)
            for line in raw.splitlines():
                doc_id, body, m = one_record(line)
                if doc_id in rows or len(rows) >= MAX_ROWS:
                    raise ValueError('duplicate record or row budget')
                ordered_records.append({"id": doc_id, "shard": shard_ordinal,
                    "record_sha256": H(canonical({"id": doc_id, "body_sha256": H(body),
                                                   "metadata": dict(zip(FIELDS, m, strict=True))}))})
                rel = f'documents/{doc_id}.txt'
                dest = tmp / rel
                dest.parent.mkdir(exist_ok=True, mode=0o700)
                dest.write_bytes(body)
                rows[doc_id] = '\t'.join((doc_id, rel, str(len(body)), H(body), *m))
        if not rows:
            raise ValueError('empty batch')
        lines = [rows[k] for k in sorted(rows)]
        manifest = (HEADER + '\n' + '\n'.join(lines) + '\n').encode()
        (tmp/'candidates.tsv').write_bytes(manifest)
        (tmp/'review-request.tsv').write_text('row_sha256\t' + HEADER + '\n' + ''.join(H(row.encode())+'\t'+row+'\n' for row in lines))
        (tmp/'adapter-receipt.json').write_text(json.dumps({'schema':'SML_DATATROVE_BRIDGE_R0','input_shards':ordered_shards,'ordered_records':ordered_records,'ordered_roster_sha256':H(canonical({'shards':ordered_shards,'documents':ordered_records})),'candidate_sha256':H(manifest),'records':len(rows),'rights_review_minted':False,'admitted':False},sort_keys=True)+'\n')
        os.rename(tmp,out)
    except BaseException:
        shutil.rmtree(tmp)
        raise


def main():
    os.umask(0o077)
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--shard',nargs=2,action='append',metavar=('LOCAL_JSONL','SHA256'),required=True)
    p.add_argument('--out',required=True,type=Path)
    a=p.parse_args()
    try:
        export(a.shard,a.out)
    except (ValueError,OSError) as exc:
        p.exit(2,f'DATATROVE_BRIDGE_REFUSED: {exc}\n')
    print('DATATROVE_BRIDGE_UNREVIEWED_ONLY')

if __name__=='__main__':
    main()
