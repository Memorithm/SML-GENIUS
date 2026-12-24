"""Second pass on pg-check.json: birth year <= 1850 when death is unknown, and translator
dates looked up among catalogue authors. Writes verdict2 in place."""
import json, sys
import pyarrow.parquet as pq
out, pgp = sys.argv[1:3]
rows = json.load(open(out))
dates = {}
for r in pq.read_table(pgp, columns=['authors']).to_pylist():
    for a in r['authors'] or []:
        a = json.loads(a) if isinstance(a, str) else a
        if a.get('name'): dates[a['name']] = (a.get('birth_year'), a.get('death_year'))
for r in rows:
    v = r['verdict']
    if v == 'deces-inconnu':
        births = [a.get('birth_year') for a in r['authors'] if a.get('death_year') is None]
        if all(b is not None and b <= 1850 for b in births): v = 'DP-UE-naissance<=1850'
    if v == 'traducteur-dates-inconnues':
        td = [dates.get(t, (None, None)) for t in r['translators']]
        if all(d[1] is not None and d[1] <= 1955 for d in td): v = 'DP-UE-auteur+traducteur'
        elif any(d[1] is not None and d[1] >= 1956 for d in td): v = 'traducteur-mort-apres-1955'
        elif all(d[0] is not None and d[0] <= 1850 for d in td): v = 'DP-UE-auteur+traducteur'
    r['verdict2'] = v
json.dump(rows, open(out, 'w'), ensure_ascii=False)
