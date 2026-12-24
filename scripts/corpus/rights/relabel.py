"""Licence relabels toward a more demanding accepted label (text declares a stricter licence).
Usage: relabel.py V11_DIR AUDIT_DIR -> AUDIT_DIR/out/relabel-v1.2.tsv"""
import json, gzip, re, csv, sys, collections
ROOT_ARGS = sys.argv[1:3]  # V11_DIR AUDIT_DIR
sys.argv = ['x', *ROOT_ARGS]
exec(open(__file__.rsplit('/', 1)[0] + '/classify.py').read().split("if __name__ == '__main__':")[0])
q = {r['doc_id'] for r in csv.DictReader(open(f'{AUD}/out/quarantine-v1.2.tsv'), delimiter='\t')}
OWNBY = re.compile(r"(?:this|the)\s+(?:is\s+an?\s+)?(?:open[\s\-]access\s+)?(?:article|chapter|work|book|paper)\b[^.]{0,160}?(?:distributed|licensed|available|published)\s+under\s+(?:the\s+terms\s+of\s+)?(?:a\s+|the\s+)?Creative Commons Attribution(?![\s\-–]*(?:-?\s*)?(?:Non|NoDeriv|Share|NC|ND|SA))", re.I)
out = []; c = collections.Counter()
for d in prov:
    if d['doc_id'] in q or d['label'] not in ('PUBLIC_DOMAIN_REVIEWED', 'CC0_REVIEWED'): continue
    if d['source'] in ('arxiv', 'gutenberg', 'commoncorpus-fr', 'caselaw', 'usgpo', 'regulations', 'bhl'): continue
    if 'POS_BY' not in marks.get(d['doc_id'], {}): continue
    t = open(path(d), encoding='utf-8', errors='replace').read()
    if OWNBY.search(t):
        out.append((d['doc_id'], d['role'], d['source'], d['label'], 'CC_BY_ATTRIBUTION_REVIEWED', 'le texte se déclare sous CC BY'))
        c[(d['source'], d['label'], d['role'])] += 1
with open(f'{AUD}/out/relabel-v1.2.tsv', 'w') as f:
    f.write('doc_id\trole\tsource\tancien\tnouveau\tpreuve\n')
    for r in sorted(out): f.write('\t'.join(r) + '\n')
print(len(out), c)
