"""SMD-1 v1.1 rights triage -> quarantine list (ROUGE = not usable commercially, ORANGE = rights not established).
TEST documents are processed by rules only; no TEST text or snippet is written anywhere."""
import json, gzip, re, sys, os, collections
from multiprocessing import Pool
ROOT, AUD = sys.argv[1], sys.argv[2]
prov = [json.loads(l) for l in gzip.open(f'{ROOT}/provenance.jsonl.gz', 'rt')]
P = {d['doc_id']: d for d in prov}
marks = {}
for l in gzip.open(f'{AUD}/out/markers.jsonl.gz', 'rt'):
    r = json.loads(l); marks[r['doc_id']] = r['cnt'] or {}
arx = {r['doc_id']: r for r in json.load(open(f'{AUD}/out/arxiv-check.json'))}
pg = {r['doc_id']: r for r in json.load(open(f'{AUD}/out/pg-check.json'))}
ccm = json.load(open(f'{AUD}/out/cc-meta.json'))
def path(d):
    sub = {'TRAIN': 'data/train', 'DEV': 'data/dev', 'TEST': 'evaluator-only-test/docs'}[d['role']]
    return f"{ROOT}/{sub}/{d['doc_id']}.txt"
I = re.I | re.M
OWN = re.compile(r"(?:this|the)\s+(?:is\s+an?\s+)?(?:open[\s\-]access\s+)?(?:article|manuscript|work|paper|version|chapter|book)\b[^.]{0,220}?(?:Attribution[\s\-–]*Non[\s\-]?Commerc|(?-i:\bBY[\s\-]NC)|Attribution[\s\-–]*No[\s\-]?Deriv|(?-i:\bBY[\s\-]ND\b)|Attribution[\s\-–]*Share[\s\-]?Alike|(?-i:\bBY[\s\-]SA\b))|licen[cs]e terms will switch to a Creative Commons Attribution[\s\-–]*Non|made available under the CC[\s\-]BY[\s\-]NC", I)
PUBKEEP = re.compile(r"Personal use of this material is permitted\.\s*However, permission to use this material for any other purposes must be obtained|©\s*\d{4}\s*(?:Elsevier|Springer|Wiley|IEEE|ACM)[^.\n]{0,60}All rights reserved", I)
COMPIL = re.compile(r"book as a whole[^.]{0,160}(?:BY[\s\-]NC|Non[\s\-]?Commercial|cannot be reproduced|written permission)|compilation\)?\s+cannot be reproduced", I)
GPL = re.compile(r"GNU (?:Lesser |Library |Affero )?General Public Licen[cs]e|SPDX-License-Identifier:\s*\(?\s*(?:GPL|LGPL|AGPL|MPL|EPL|CDDL)|\b[AL]?GPL-?[23]\b|\b[AL]?GPLv[23]\b|Mozilla Public License", I)
CCNC = re.compile(r"Creative Commons[^\n]{0,40}(?:Non[\s\-]?Commercial|NoDeriv|Share[\s\-]?Alike)|\bCC[\s\-]BY[\s\-](?:NC|ND|SA)\b|\bBY[\s\-](?:NC|SA|ND)\b", I)
PROP = re.compile(r"\b(?:proprietary|confidential)\b[^\n]{0,60}\b(?:information|property|software|material|and (?:proprietary|confidential))\b|unpublished (?:proprietary|work)|may not be (?:disclosed|copied|used|reproduced)[^\n]{0,80}without|requires written permission|terms and conditions of usage", I)
BSD = re.compile(r"Redistribution and use in source and binary forms", I)
ARR = re.compile(r"all rights reserved", I)
GRANT = re.compile(r"licen[cs]ed under|permission is hereby granted|SPDX-License-Identifier|Apache License|MIT License|\bBSD\b|Redistribution and use|free software|licen[cs]e:\s*\S|see (?:the )?(?:file )?LICEN[CS]E|MIT license|under the terms of", I)
SPDX = re.compile(r"SPDX-License-Identifier:\s*([^\n*/]+)", I)
THIRD = re.compile(r"Respectfully submitted|^\s*/s/|BEFORE THE (?:U\.\s*S\.\s*)?DEPARTMENT OF|Joint Applications? of", I)
AGENCY = re.compile(r"UNITED STATES ENVIRONMENTAL PROTECTION AGENCY|DEPARTMENT OF TRANSPORTATION|MEMORANDUM|Federal Register", I)
SINC = re.compile(r"^\s*Sincerely,?\s*$", I)
WIRE = re.compile(r"^[^\n]{0,120}\((?:AP|Reuters|AFP)\)\s*[—–-]", I)
YEAR = re.compile(r"(?<!\d)(1[6-9]\d\d|20[0-2]\d)(?!\d)")
GOOG = re.compile(r"Google Book Search|Google Recherche de Livres|books\.google\.com|Consignes d.utilisation\s+Google", I)
FULLDATE = re.compile(r"\b\d{1,2}(?:er)?\s+(?:janvier|f[ée]vrier|mars|avril|mai|juin|juillet|ao[ûu]t|septembre|octobre|novembre|d[ée]cembre)\s+(1[6-9]\d\d|20[0-2]\d)\b", re.I)
YR2 = re.compile(r'\b(1[5-9]\d\d|20[0-2]\d)\b')
LIC_ID = {'MIT_ATTRIBUTION_REVIEWED': 'MIT', 'APACHE_2_0_ATTRIBUTION_REVIEWED': 'Apache-2.0'}
def creator_death(c):
    ys = [int(y) for y in YR2.findall(c or '')]
    return max(ys) if len(ys) >= 2 else None
def judge(doc_id):
    d = P[doc_id]; s = d['source']; m = marks.get(doc_id, {}); out = []; jaune = []
    need_text = s.startswith('code-') or s in ('regulations', 'doab', 'news', 'commoncorpus-fr') or \
        (s in ('arxiv', 'pubmed', 'pes2o') and any(k in m for k in ('NC', 'SA', 'ND', 'PUBCOPY', 'ARR')))
    t = open(path(d), encoding='utf-8', errors='replace').read() if need_text else ''
    if s in ('pressbooks', 'libretexts', 'oercommons') and any(k in m for k in ('NC', 'SA', 'ND')):
        out.append(('ORANGE', 'oer-contenu-nc-sa-nd', 'contient ou adapte des contenus sous licence NC/SA/ND'))
    if s == 'doab':
        if any('as a whole' not in mm.group(0).lower() for mm in OWN.finditer(t)):
            out.append(('ROUGE', 'doab-article-nc-nd-sa', 'un article du livre se déclare sous licence NC/ND/SA'))
        elif any(k in m for k in ('NC', 'SA', 'ND')) and CCNC.search(t):
            jaune.append('doab-credit-figure-nc-sa-nd')
        if COMPIL.search(t):
            out.append(('ORANGE', 'doab-compilation-restreinte', 'pages liminaires sous licence de compilation NC-ND ou droits réservés'))
    if s in ('arxiv', 'pubmed', 'pes2o') and t:
        if OWN.search(t): out.append(('ROUGE', 'sci-licence-propre-nc-nd-sa', 'le document se déclare sous licence NC/ND/SA'))
        elif PUBKEEP.search(t): out.append(('ORANGE', 'sci-copyright-editeur', "mention de copyright éditeur réservé"))
    if s == 'arxiv' and not arx[doc_id]['match']:
        out.append(('ORANGE', 'arxiv-notice-differente', f"notice arXiv actuelle : {arx[doc_id]['meta_class']}"))
    if s.startswith('code-'):
        if GPL.search(t): out.append(('ROUGE', 'code-copyleft', 'en-tête GPL/LGPL/AGPL/MPL dans le fichier'))
        if CCNC.search(t): out.append(('ROUGE', 'code-cc-nc-sa', 'licence Creative Commons NC/SA/ND dans le fichier'))
        if PROP.search(t): out.append(('ROUGE', 'code-proprietaire', 'mention propriétaire/confidentielle'))
        if BSD.search(t): out.append(('ORANGE', 'code-licence-autre', 'texte BSD alors que le libellé est ' + LIC_ID[d['label']]))
        for sp in SPDX.findall(t):
            norm = re.sub(r'[\s\-]', '', sp.lower())
            if not (('apache' in norm) if d['label'].startswith('APACHE') else ('mit' in norm)):
                out.append(('ORANGE', 'code-spdx-different', 'SPDX ' + sp.strip()[:40] + ' / libellé ' + LIC_ID[d['label']])); break
        if ARR.search(t) and not GRANT.search(t):
            out.append(('ORANGE', 'code-droits-reserves', 'droits réservés sans concession de licence dans le fichier'))
    if s == 'regulations':
        head = t[:600]
        if THIRD.search(t) or (SINC.search(t) and not AGENCY.search(head)):
            out.append(('ORANGE', 'regulations-tiers', 'pièce déposée par un tiers (pas une œuvre fédérale)'))
    if s == 'news' and WIRE.search(t):
        out.append(('ORANGE', 'news-depeche', "dépêche d'agence reprise"))
    if s == 'gutenberg':
        v = pg[doc_id]['verdict2']
        if v in ('auteur-mort-apres-1955', 'traducteur-mort-apres-1955'): out.append(('ROUGE', 'pg-non-dp-france', v))
        elif not v.startswith('DP'): out.append(('ORANGE', 'pg-dates-inconnues', v))
    if s == 'commoncorpus-fr':
        cm = ccm[d['url']]; col = cm['collection']; dt = cm['date']; dy = creator_death(cm['creator'])
        if GOOG.search(t): jaune.append('google-boilerplate')
        if (cm.get('identifier') or '').startswith('bpt6k'): jaune.append('gallica-bnf')
        if d['label'] == 'PUBLIC_DOMAIN_REVIEWED':
            news = 'Newspaper' in col
            if dt is None and news:
                ys = collections.Counter(int(y) for y in FULLDATE.findall(t))
                dt_est = ys.most_common(1)[0][0] if ys else None
                # measured on dated issues: estimate >=1956 is right 93 % of the time, <=1886 only 71 % -> never presume PD
                if dt_est is not None and dt_est < 1956: dt_est = None
            else:
                dt_est = dt
            if dy is not None and dy >= 1956: out.append(('ROUGE', 'cc-auteur-mort-apres-1955', f'décès {dy}'))
            elif dt_est is not None and dt_est >= 1956: out.append(('ROUGE', 'cc-publie-apres-1955', f'publication {"estimée " if dt is None else ""}{dt_est}'))
            elif dy is not None: pass
            elif dt_est is None: out.append(('ORANGE', 'cc-sans-date-ni-auteur', col))
            elif dt_est <= 1886: pass
            else: out.append(('ORANGE', 'cc-1887-1955-auteur-inconnu', f'{col} {dt_est}'))
        if col == 'Youtube-Commons': out.append(('ORANGE', 'cc-youtube-commons', 'licence déclarée par le téléverseur'))
    return doc_id, out, jaune
if __name__ == '__main__':
    res = {}
    with Pool(4) as pool:
        for doc_id, out, jaune in pool.imap_unordered(judge, list(P), chunksize=64):
            res[doc_id] = (out, jaune)
    with open(f'{AUD}/out/quarantine-v1.2.tsv', 'w') as fq, open(f'{AUD}/out/jaune-v1.2.tsv', 'w') as fj:
        fq.write('doc_id\trole\tsource\tlang\tlabel\tbytes\tniveau\tmotif\tdetail\n')
        fj.write('doc_id\trole\tsource\tlabel\tbytes\tnote\n')
        for doc_id in sorted(res):
            out, jaune = res[doc_id]; d = P[doc_id]
            if out:
                lvl = 'ROUGE' if any(o[0] == 'ROUGE' for o in out) else 'ORANGE'
                fq.write('\t'.join([doc_id, d['role'], d['source'], d['lang'], d['label'], str(d['bytes']), lvl,
                                    '+'.join(sorted({o[1] for o in out})), ' ; '.join(sorted({o[2] for o in out}))]) + '\n')
            for j in jaune:
                fj.write('\t'.join([doc_id, d['role'], d['source'], d['label'], str(d['bytes']), j]) + '\n')
    print('done', len(res))
