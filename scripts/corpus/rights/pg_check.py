"""Project Gutenberg check: author and translator death dates from the pinned
LeData/media-metadata-gutenberg-books. Usage: pg_check.py PROVENANCE.jsonl.gz PG.parquet OUT.json"""
import json, gzip, sys, collections
import pyarrow.parquet as pq
prov, pgp, out = sys.argv[1:4]
t = pq.read_table(pgp).to_pylist()
cat = {}
for r in t:
    auth = []
    for a in (r['authors'] or []):
        a = json.loads(a) if isinstance(a, str) else a
        auth.append(a)
    cat[str(r['gutenberg_id'])] = (auth, list(r['translators'] or []), r['copyright'], r['languages'], r['title'])
rows = []; tab = collections.Counter(); tabB = collections.Counter()
for l in gzip.open(prov, 'rt'):
    d = json.loads(l)
    if d['source'] != 'gutenberg': continue
    gid = d['url'].rstrip('/').split('/ebooks/')[-1].split('.')[0]
    c = cat.get(gid)
    if c is None:
        v = 'absent-catalogue'; dy = None; tr = []
    else:
        auth, tr, cr, lang, title = c
        deaths = [a.get('death_year') for a in auth]
        names = [a.get('name') for a in auth]
        dy = max([x for x in deaths if x is not None], default=None)
        if cr: v = 'copyright-PG'
        elif not auth or any(n and n.lower() in ('anonymous', 'various', 'unknown') for n in names) and dy is None: v = 'auteur-inconnu-ou-collectif'
        elif dy is not None and dy >= 1956: v = 'auteur-mort-apres-1955'
        elif any(x is None for x in deaths): v = 'deces-inconnu'
        elif tr: v = 'traducteur-dates-inconnues'
        else: v = 'DP-UE-auteur'
    tab[(v, d['role'])] += 1; tabB[v] += d['bytes']
    rows.append({'doc_id': d['doc_id'], 'role': d['role'], 'gid': gid, 'verdict': v, 'death_max': dy,
                 'authors': c[0] if c else None, 'translators': tr, 'title': d['title']})
json.dump(rows, open(out, 'w'), ensure_ascii=False)
for k, v in sorted(tab.items()): print(k, v)
for k, v in sorted(tabB.items()): print(k, round(v / 2**20, 1), 'MiB')
