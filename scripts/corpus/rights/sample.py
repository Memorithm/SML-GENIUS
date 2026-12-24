"""Stratified sample (source x language x label, 10 per stratum, seed 20261224) of TRAIN+DEV for
manual review. Usage: sample.py V11_DIR AUDIT_DIR -> AUDIT_DIR/out/echantillon-stratifie.tsv"""
import json, gzip, random, collections, csv, sys, re
from urllib.parse import urlparse
ROOT_ARGS = sys.argv[1:3]  # V11_DIR AUDIT_DIR
sys.argv = ['x', *ROOT_ARGS]
exec(open(__file__.rsplit('/', 1)[0] + '/classify.py').read().split("if __name__ == '__main__':")[0])
q = {r['doc_id']: r for r in csv.DictReader(open(f'{AUD}/out/quarantine-v1.2.tsv'), delimiter='\t')}
HOST = {'arxiv': 'arxiv.org', 'pubmed': 'ncbi.nlm.nih.gov', 'gutenberg': 'gutenberg.org', 'bhl': 'biodiversitylibrary.org', 'caselaw': 'case.law',
        'usgpo': 'govinfo.gov', 'regulations': 'regulations.gov', 'oercommons': 'oercommons.org', 'libretexts': 'libretexts.org', 'pressbooks': 'pressbooks',
        'code-c': 'githubusercontent.com', 'code-python': 'githubusercontent.com', 'code-rust': 'githubusercontent.com'}
POSBY = re.compile(P_POS_BY := r"Creative Commons Attribution(?![\s\-–]*(?:-?\s*)?(?:Non|NoDeriv|Share|NC|ND|SA))|\bCC[\s\-]BY(?![\s\-](?:NC|ND|SA))\b|licen[cs]e CC[\s\-]BY\b", re.I)
POSPD = re.compile(r"public domain|domaine public", re.I)
POSLIC = re.compile(r"SPDX-License-Identifier|Permission is hereby granted|Licensed under the Apache License|MIT License|Apache License", re.I)
strata = collections.defaultdict(list)
for d in prov:
    strata[(d['source'], d['lang'], d['label'])].append(d)
rng = random.Random(20261224)
rows = []; stat = {}
for k in sorted(strata):
    L = strata[k]
    # stratum-wide evidence rates (all roles, rules only)
    ev = collections.Counter()
    for d in L:
        m = marks.get(d['doc_id'], {})
        ev['pos_by'] += 'POS_BY' in m; ev['pos_pd'] += 'POS_PD' in m; ev['pos_lo'] += 'POS_LO' in m; ev['spdx'] += 'SPDX' in m
        ev['author'] += bool(d['author']); ev['title'] += bool(d['title']); ev['q'] += d['doc_id'] in q
        u = d['url']; ev['url'] += u.startswith('http')
    stat[k] = (len(L), ev)
    pool = [d for d in L if d['role'] != 'TEST']
    for i, d in enumerate(rng.sample(pool, min(10, len(pool)))):
        t = open(path(d), encoding='utf-8', errors='replace').read()
        u = d['url']; host = urlparse(u).netloc if u.startswith('http') else ''
        indep = ''
        if d['source'] == 'arxiv': indep = 'notice arXiv=' + arx[d['doc_id']]['meta_class']
        elif d['source'] == 'gutenberg': indep = 'catalogue PG=' + pg[d['doc_id']]['verdict2']
        elif d['source'] == 'commoncorpus-fr':
            cm = ccm[d['url']]; indep = f"collection={cm['collection']} date={cm['date']} createur={(cm['creator'] or '')[:30]}"
        pos = []
        for nm, rx in (('CC-BY', POSBY), ('DP', POSPD), ('licence-code', POSLIC)):
            mm = rx.search(t)
            if mm: pos.append(nm)
        mm = POSBY.search(t) or POSPD.search(t) or POSLIC.search(t)
        exc = (t[max(0, mm.start() - 80): mm.end() + 80] if mm else t[:160]).replace('\n', ' ').replace('\t', ' ')
        rows.append({'strate': '|'.join(k), 'doc_id': d['doc_id'], 'role': d['role'], 'url': u[:120], 'hote_attendu': str(HOST.get(d['source'], '') in host) if HOST.get(d['source']) else 'n/a',
                     'auteur': d['author'][:40], 'titre': d['title'][:60], 'licence_source': d['licence'][:60], 'preuve_independante': indep,
                     'preuve_dans_texte': ','.join(pos) or 'aucune', 'verdict_regles': (q[d['doc_id']]['niveau'] + ':' + q[d['doc_id']]['motif']) if d['doc_id'] in q else 'CONSERVE',
                     'lu': 'oui' if i < 3 else 'non', 'extrait': exc[:240]})
cols = list(rows[0])
with open(f'{AUD}/out/echantillon-stratifie.tsv', 'w') as f:
    f.write('\t'.join(cols) + '\n')
    for r in rows: f.write('\t'.join(r[c] for c in cols) + '\n')
json.dump({'|'.join(k): {'n': n, **ev} for k, (n, ev) in stat.items()}, open(f'{AUD}/out/strates.json', 'w'), indent=1)
print('sample rows', len(rows))
print(f"{'strate':58}{'n':>6}{'auteur%':>8}{'titre%':>7}{'url%':>6}{'BYtxt%':>7}{'DPtxt%':>7}{'SPDX%':>6}{'quar%':>6}")
for k, (n, ev) in stat.items():
    print(f"{'|'.join(k)[:58]:58}{n:>6}{100*ev['author']/n:>8.0f}{100*ev['title']/n:>7.0f}{100*ev['url']/n:>6.0f}{100*ev['pos_by']/n:>7.0f}{100*ev['pos_pd']/n:>7.0f}{100*ev['spdx']/n:>6.0f}{100*ev['q']/n:>6.0f}")
