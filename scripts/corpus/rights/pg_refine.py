"""Second pass on pg-check.json: birth year <= 1850 when death is unknown, and translator
dates looked up among catalogue authors. A public-domain verdict needs every author AND every
translator to be eligible (pg_check.py already sends a book with any contributor dead in 1956 or
later to auteur-mort-apres-1955). Writes verdict2 in place."""
import json, sys
import pyarrow.parquet as pq
out, pgp = sys.argv[1:3]
rows = json.load(open(out))
dates = {}
for r in pq.read_table(pgp, columns=['authors']).to_pylist():
    for a in r['authors'] or []:
        a = json.loads(a) if isinstance(a, str) else a
        if a.get('name'): dates[a['name']] = (a.get('birth_year'), a.get('death_year'))
def translators_verdict(names):
    # Every translator must be eligible: known death <= 1955, or birth <= 1850 when death is unknown.
    td = [dates.get(t, (None, None)) for t in names]
    if any(d[1] is not None and d[1] >= 1956 for d in td): return 'traducteur-mort-apres-1955'
    if all((d[1] is not None and d[1] <= 1955) or (d[1] is None and d[0] is not None and d[0] <= 1850) for d in td):
        return 'DP-UE-auteur+traducteur'
    return 'traducteur-dates-inconnues'
for r in rows:
    v = r['verdict']
    if v == 'deces-inconnu':
        # pg_check already sent any book with a coauthor dead in 1956 or later to auteur-mort-apres-1955.
        births = [a.get('birth_year') for a in r['authors'] if a.get('death_year') is None]
        if all(b is not None and b <= 1850 for b in births):
            v = 'DP-UE-naissance<=1850'
            if r['translators']:
                t = translators_verdict(r['translators'])
                v = v if t == 'DP-UE-auteur+traducteur' else t
    elif v == 'traducteur-dates-inconnues':
        v = translators_verdict(r['translators'])
    r['verdict2'] = v
json.dump(rows, open(out, 'w'), ensure_ascii=False)
