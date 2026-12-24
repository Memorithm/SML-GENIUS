"""Read Common Corpus metadata columns (collection, creator, date, licence...) by HTTP ranges for
every SMD-1 Common Corpus document. Usage: cc_meta.py PROVENANCE.jsonl.gz OUT.json"""
import sys, json, gzip
sys.path.insert(0, __file__.rsplit('/', 1)[0])
from httprange import HTTPRangeFile
import pyarrow.parquet as pq
prov, out = sys.argv[1:3]
want = set()
for l in gzip.open(prov, 'rt'):
    d = json.loads(l)
    if d['source'] == 'commoncorpus-fr': want.add(d['url'])
base = 'https://huggingface.co/datasets/PleIAs/common_corpus/resolve/41a168bb09f9f77ab1161c1ad2dd6c82b0172d0b/'
res = {}
for d in range(1, 11):
    for i in (1, 2, 3):
        path = f'common_corpus_{d}/subset_100_{i}.parquet'
        try:
            t = pq.ParquetFile(HTTPRangeFile(base + path)).read(columns=['identifier', 'collection', 'open_type', 'curator', 'license', 'date', 'creator', 'title', 'language'])
        except Exception as e:
            print('FAIL', path, e, flush=True); continue
        n = 0
        for r in t.to_pylist():
            if r['identifier'] in want:
                res[r['identifier']] = r; n += 1
        print(path, t.num_rows, 'matched', n, flush=True)
json.dump(res, open(out, 'w'), ensure_ascii=False)
print('total matched', len(res), 'of', len(want))
