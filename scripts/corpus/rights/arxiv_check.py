"""arXiv licence check: compare each SMD-1 arXiv document with its notice in the pinned
librarian-bots/arxiv-metadata-snapshot. Usage: arxiv_check.py PROVENANCE.jsonl.gz METADIR OUT.json"""
import json, gzip, glob, collections, sys
import pyarrow.parquet as pq
prov = sys.argv[1]; metadir = sys.argv[2]; out = sys.argv[3]
docs = collections.defaultdict(list)
for l in gzip.open(prov, 'rt'):
    d = json.loads(l)
    if d['source'] != 'arxiv': continue
    aid = d['url'].split('/abs/')[-1]
    docs[aid].append(d)
want = set(docs)
meta = {}
for f in sorted(glob.glob(metadir + '/*.parquet')):
    t = pq.read_table(f, columns=['id', 'license', 'versions', 'journal-ref', 'doi'])
    for aid, lic, ver, jr, doi in zip(*[t.column(c).to_pylist() for c in ['id', 'license', 'versions', 'journal-ref', 'doi']]):
        if aid in want:
            meta[aid] = (lic, len(ver or []), jr, doi)
def cls(lic):
    if lic is None: return 'none'
    l = lic.lower()
    if 'by-nc' in l: return 'NC'
    if 'by-sa' in l: return 'SA'
    if 'nonexclusive' in l: return 'arxiv-nonexclusive'
    if '/licenses/by/' in l: return 'BY'
    if 'publicdomain/zero' in l: return 'CC0'
    if 'licenses/publicdomain' in l: return 'PD'
    return 'other:' + lic
expect = {'CC_BY_ATTRIBUTION_REVIEWED': 'BY', 'CC0_REVIEWED': 'CC0', 'PUBLIC_DOMAIN_REVIEWED': 'PD'}
tab = collections.Counter(); rows = []
for aid, ds in docs.items():
    m = meta.get(aid)
    c = cls(m[0]) if m else 'absent'
    for d in ds:
        ok = (c == expect[d['label']])
        tab[(d['label'], c, d['role'])] += 1
        rows.append({'doc_id': d['doc_id'], 'role': d['role'], 'arxiv_id': aid, 'label': d['label'], 'cp_licence': d['licence'],
                     'meta_licence': m[0] if m else None, 'meta_class': c, 'n_versions': m[1] if m else None, 'match': ok})
json.dump(rows, open(out, 'w'))
print('papers', len(docs), 'found in snapshot', len(meta))
for k, v in sorted(tab.items()): print(k, v)
