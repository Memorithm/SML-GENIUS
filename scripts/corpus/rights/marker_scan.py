"""Licence-marker scan. TEST documents: only doc_id + counts are kept (no text)."""
import json, gzip, re, sys, os
from multiprocessing import Pool
ROOT = sys.argv[1]; OUT = sys.argv[2]
P = {
 'NC': r"\bCC[\s\-]?BY[\s\-]NC|\bBY[\s\-]NC\b|Attribution[\s\-–]+Non[\s\-]?Commercial|\bNonCommercial|non[\s\-]?commercial[\s\-](?:use|purposes?|licen[cs]e|re-?use|only|basis)|pas d.utilisation commerciale|utilisation commerciale[^.]{0,20}interdite|à des fins non commerciales|usage non commercial",
 'SA': r"\bCC[\s\-]?BY[\s\-]SA\b|\bBY[\s\-]SA\b|Share[\s\-]?Alike|partage dans les m[êe]mes conditions",
 'ND': r"\bBY[\s\-]ND\b|\bNoDeriv|No[\s\-]Derivatives?\b|-NC-ND\b",
 'ARR': r"all rights reserved|tous droits réservés|tous droits de (?:reproduction|traduction)|droits de (?:traduction|reproduction)[^.]{0,80}réservés|reproduction (?:interdite|réservée)",
 'PUBCOPY': r"(?:©|\(c\)|copyright)\s*(?:\d{4}[\s,]*)?(?:by\s+)?(?:the\s+)?(?:Elsevier|Springer|Wiley|IEEE|ACM\b|Taylor\s*(?:&|and)\s*Francis|Oxford University Press|Cambridge University Press|American Chemical Society|SAGE|Nature Publishing|Macmillan|Pearson|McGraw|Lippincott|Wolters|Karger|Thieme|De Gruyter|Emerald|Informa)",
 'PERM': r"(?:reprinted|reproduced|used|adapted) (?:with|by) (?:the )?(?:kind |express |written )?permission|with (?:kind )?permission (?:of|from)\b|used under licen[cs]e from|reproduit avec (?:l.)?autorisation|avec l.aimable autorisation",
 'GPL': r"GNU (?:Lesser |Library |Affero )?General Public Licen[cs]e|SPDX-License-Identifier:\s*\(?\s*(?:GPL|LGPL|AGPL)|\b[AL]?GPL-?[23]\b|\b[AL]?GPLv[23]\b",
 'BSD': r"Redistribution and use in source and binary forms",
 'PROPRIETARY': r"\bproprietary and confidential\b|\bconfidential and proprietary\b|unpublished (?:proprietary|work)|do not (?:distribute|redistribute|copy)\b|unauthori[sz]ed copying",
 'SYND': r"\((?:AP|Reuters|AFP)\)\s*[—–-]|\bAssociated Press\b|\bReuters\b|Agence France[\s\-]Presse|Getty Images",
 'LETTER': r"^\s*(?:Dear (?:Sir|Madam|Ms|Mr|Dr|Secretary|Administrator)|To whom it may concern)|^\s*(?:Sincerely|Respectfully submitted|Respectfully),?\s*$",
 'POS_BY': r"Creative Commons Attribution(?![\s\-–]*(?:-?\s*)?(?:Non|NoDeriv|Share|NC|ND|SA))|\bCC[\s\-]BY(?![\s\-](?:NC|ND|SA))\s*[234]\.0|licen[cs]e CC[\s\-]BY\b",
 'POS_PD': r"public domain|domaine public",
 'POS_LO': r"licence ouverte|open licen[cs]e|etalab",
 'SPDX': r"SPDX-License-Identifier:\s*[A-Za-z0-9.\-+]+",
}
RX = re.compile("|".join(f"(?P<{k}>{v})" for k, v in P.items()), re.I | re.M)
def scan(item):
    doc_id, role, path = item
    try:
        t = open(path, encoding='utf-8', errors='replace').read()
    except FileNotFoundError:
        return doc_id, role, None, None
    cnt = {}; snip = {}
    for m in RX.finditer(t):
        k = m.lastgroup
        cnt[k] = cnt.get(k, 0) + 1
        if role != 'TEST' and len(snip.setdefault(k, [])) < 3:
            a, b = max(0, m.start() - 110), min(len(t), m.end() + 110)
            snip[k].append(t[a:b].replace('\n', ' '))
    return doc_id, role, cnt, (snip if role != 'TEST' else None)
def items():
    for l in gzip.open(os.path.join(ROOT, 'provenance.jsonl.gz'), 'rt'):
        d = json.loads(l)
        sub = {'TRAIN': 'data/train', 'DEV': 'data/dev', 'TEST': 'evaluator-only-test/docs'}[d['role']]
        yield d['doc_id'], d['role'], os.path.join(ROOT, sub, d['doc_id'] + '.txt')
if __name__ == '__main__':
    n = 0; miss = 0
    with Pool(4) as pool, gzip.open(OUT, 'wt') as fo:
        for doc_id, role, cnt, snip in pool.imap_unordered(scan, items(), chunksize=64):
            n += 1
            if cnt is None: miss += 1
            fo.write(json.dumps({'doc_id': doc_id, 'role': role, 'cnt': cnt, 'snip': snip}) + '\n')
    print('docs', n, 'missing', miss)
