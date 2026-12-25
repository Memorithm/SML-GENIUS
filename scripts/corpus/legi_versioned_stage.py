#!/usr/bin/env python3
"""Offline LEGI pilot -> unreviewed Corpus Factory documents, as-of the archive date.

The archive and source receipt are operator-pinned. Future, expired, malformed
and ambiguous versions cannot enter the current-text candidate projection.
This code does not mint rights, PII review, exposure history, or admission.
"""
import argparse
from collections import Counter
from datetime import date, datetime
import gzip, hashlib, io, json, os, re, shutil, stat, tarfile, tempfile
from pathlib import Path, PurePosixPath
from xml.etree import ElementTree as ET

SCHEMA = 'sml.legi-versioned-candidates/v1'
CATALOGUE = 'https://www.data.gouv.fr/datasets/legi-codes-lois-et-reglements-consolides'
SOURCE = 'https://echanges.dila.gouv.fr/OPENDATA/LEGI/LEGI_{}.tar.gz'
PIN = re.compile(r'[0-9a-f]{64}\Z')
ARTICLE = re.compile(r'LEGIARTI[0-9]{12}\Z')
FAMILY = re.compile(r'(?:LEGI|JORF)TEXT[0-9]{12}\Z')
VERSION = re.compile(r'[0-9]{8}-[0-9]{6}\Z')
CONTACT = re.compile(r'(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b|(?<!\d)(?:\+33\s*|0)[1-9](?:[ .-]?\d{2}){4}(?!\d)')
MAX_ARCHIVE=1<<20
MAX_TAR=2<<20
MAX_MEMBER=512<<10
MAX_EXPANDED=1<<20
MAX_MEMBERS=512
MAX_BODY=256<<10
H=lambda x: hashlib.sha256(x).hexdigest()

def need(ok,why):
    if not ok: raise ValueError(why)

def canonical(x):
    return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()+b'\n'

def read_pinned(path,pin,cap):
    path=Path(path);s=path.lstat()
    need(path.is_absolute() and path.resolve(strict=True)==path and stat.S_ISREG(s.st_mode) and s.st_nlink==1 and s.st_uid==os.getuid() and s.st_mode&0o077==0,'private regular input')
    need(PIN.fullmatch(pin) and pin!='0'*64 and 0<s.st_size<=cap,'pinned input bounds')
    with path.open('rb') as f:
        a=os.fstat(f.fileno()); data=f.read(cap+1);b=os.fstat(f.fileno())
    need((s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns)==(a.st_dev,a.st_ino,a.st_size,a.st_mtime_ns)==(b.st_dev,b.st_ino,b.st_size,b.st_mtime_ns) and len(data)==s.st_size and H(data)==pin,'input drift or digest mismatch')
    return data

def pairs(items):
    out={}
    for key,value in items:
        need(key not in out,'duplicate JSON key');out[key]=value
    return out

def date_field(text):
    need(isinstance(text,str) and re.fullmatch(r'\d{4}-\d{2}-\d{2}',text),'date syntax')
    return date.fromisoformat(text)

class StrictTree(ET.TreeBuilder):
    def doctype(self,*args):raise ValueError('DTD forbidden')

def xml(raw):
    need(0<len(raw)<=MAX_MEMBER and b'\0' not in raw and not re.search(rb'<!\s*(DOCTYPE|ENTITY)',raw,re.I),'unsafe XML')
    raw.decode('utf-8','strict')
    return ET.fromstring(raw,parser=ET.XMLParser(target=StrictTree()))

def receipt(raw):
    r=json.loads(raw,object_pairs_hook=pairs)
    # The source receipt may use ASCII escaping (same JSON semantics); its raw digest is pinned.
    v=r['source_version'];need(type(v) is str and VERSION.fullmatch(v),'version syntax')
    asof=datetime.strptime(v,'%Y%m%d-%H%M%S').date()
    need(r['schema']=='remoteops.sml-legi-catalogue-pilot/v1' and r['pilot_only'] is True and r['source_downloaded'] is True and r['source_url']==SOURCE.format(v) and r['licence_catalogue']==CATALOGUE and r['catalogue_licence']=='Licence Ouverte / Open Licence','source receipt scope')
    need(all(r[k] is False for k in ('admitted','training_started','rights_verified','pii_checked','seen_checked','archive_extracted','content_exported')),'receipt falsely authorised')
    need(PIN.fullmatch(r['source_sha256']) and type(r['archive_bytes']) is int and 0<r['archive_bytes']<=MAX_ARCHIVE,'source receipt digest/budget')
    return r,asof

def article(root,path,asof):
    meta=root.find('./META/META_COMMUN'); specific=root.find('./META/META_SPEC/META_ARTICLE'); context=root.find('./CONTEXTE/TEXTE');body=root.find('./BLOC_TEXTUEL/CONTENU')
    need(all(x is not None for x in (meta,specific,context,body)),'article structure')
    ident=meta.findtext('ID');family=context.get('cid');state=specific.findtext('ETAT');number=specific.findtext('NUM') or ''
    need(isinstance(ident,str) and ARTICLE.fullmatch(ident) and ident==path.stem and meta.findtext('ORIGINE')=='LEGI','article identity')
    need(isinstance(family,str) and FAMILY.fullmatch(family) and family in path.parts,'article family/path mismatch')
    need(state in ('VIGUEUR','MODIFIE'),'unqualified article state')
    start=date_field(specific.findtext('DATE_DEBUT'));end=date_field(specific.findtext('DATE_FIN'));need(start<end,'invalid validity interval')
    # Match the pilot's exact normalized body; keep the legal validity separate in the ledger.
    text=' '.join(' '.join(body.itertext()).split());data=text.encode();need(0<len(data)<=MAX_BODY,'body bounds')
    disposition='future' if asof<start else 'expired' if asof>=end else 'as_of_candidate'
    if disposition=='as_of_candidate' and CONTACT.search(text):disposition='contact_pattern'
    if disposition=='as_of_candidate' and len(data)<128:disposition='short_body'
    return {'id':ident,'family':family,'number':number,'state':state,'valid_from':start.isoformat(),'valid_until_exclusive':end.isoformat(),'as_of':asof.isoformat(),'body_sha256':H(data),'body_bytes':len(data),'status':disposition,'body_child_elements':len(body)},text

def scan(data,r,asof):
    need(len(data)==r['archive_bytes'] and H(data)==r['source_sha256'],'archive receipt binding')
    with gzip.GzipFile(fileobj=io.BytesIO(data)) as g:
        blob=g.read(MAX_TAR+1);need(len(blob)<=MAX_TAR and not g.read(1),'decompressed tar budget')
    paths=set();records={};roots=Counter();states=Counter();expanded=0;all_bodies=Counter();children=0
    with tarfile.open(fileobj=io.BytesIO(blob),mode='r:') as tar:
        for m in tar:
            p=PurePosixPath(m.name);need(len(paths)<MAX_MEMBERS and p.parts and not p.is_absolute() and p.parts[0]==r['source_version'] and '..' not in p.parts and p.as_posix() not in paths and '\\' not in m.name and all(ord(c)>=32 for c in m.name),'tar member path')
            paths.add(p.as_posix())
            if m.isdir():continue
            need(m.isfile() and not m.issym() and not m.islnk() and 0<=m.size<=MAX_MEMBER,'tar member type/budget')
            expanded+=m.size;need(expanded<=MAX_EXPANDED,'expanded budget')
            with tar.extractfile(m) as f:raw=f.read(MAX_MEMBER+1)
            need(len(raw)==m.size,'tar member drift')
            if p.suffix=='.dat':roots['DELETION_LEDGER']+=1;continue
            need(p.suffix=='.xml','unknown archive member')
            x=xml(raw);need(x.tag in ('ARTICLE','SECTION_TA','TEXTELR','TEXTE_VERSION'),'unknown XML root');roots[x.tag]+=1
            if x.tag!='ARTICLE':continue
            row,text=article(x,p,asof);ident=row['id'];need(ident not in records,'duplicate article version')
            row['source_member_sha256']=H(raw);records[ident]=(row,text);states[row['state']]+=1;all_bodies[row['body_sha256']]+=1;children+=row['body_child_elements']
    rows=[row for row,_ in records.values()];actual={'archive_members':len(paths),'expanded_bytes':expanded,'xml_root_counts':dict(roots),'versioned_articles':len(rows),'document_families':len({x['family'] for x in rows}),'article_states':dict(states),'body_bytes':sum(x['body_bytes'] for x in rows),'body_child_elements':children,'unique_normalized_bodies':len(all_bodies),'exact_duplicate_bodies':sum(v-1 for v in all_bodies.values())}
    need(bool(rows) and all(r[k]==v for k,v in actual.items()),'pilot census mismatch')
    # Two distinct versions claiming the same numbered article as of the snapshot
    # are not a safe independent sample. Quarantine both; do not choose one.
    by_number=Counter((x['family'],x['number']) for x in rows if x['status']=='as_of_candidate' and x['number'])
    for x in rows:
        if x['status']=='as_of_candidate' and x['number'] and by_number[x['family'],x['number']]>1:x['status']='ambiguous_current_versions'
    return records,actual

def stage(archive,archive_pin,receipt_path,receipt_pin,out):
    os.umask(0o077);out=Path(out);need(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output path exists or alias')
    r,asof=receipt(read_pinned(receipt_path,receipt_pin,128<<10));need(archive_pin==r['source_sha256'],'archive pin differs from source receipt')
    records,actual=scan(read_pinned(archive,archive_pin,MAX_ARCHIVE),r,asof)
    tmp=Path(tempfile.mkdtemp(prefix='.legi-stage-',dir=out.parent));counts=Counter();shards=[];ledger=[];candidates=[]
    try:
        for ident,(row,text) in sorted(records.items()):
            counts[row['status']]+=1;ledger.append(canonical(row))
            if row['status']!='as_of_candidate':continue
            # Candidate metadata, not a document-level licence grant. Preserve
            # date and source family even if later normalized-text dedup merges bodies.
            d={'id':f'legi-{ident}','text':text,'media':[],'metadata':{'source':'dila-legi','revision':archive_pin,'url':r['source_url'],'title':f"Article {ident} {row['number']} ({row['state']}; {row['valid_from']} to {row['valid_until_exclusive']}, as of {row['as_of']})",'creator':'Direction de l’information légale et administrative (DILA)','author_group':'dila','source_family':'legi-'+row['family'],'translation_group':'legi-'+row['family'],'language':'fr','domain':'legal-versioned-candidate','license':'Etalab-Open-License','source_catalog_url':CATALOGUE,'valid_from':row['valid_from'],'valid_until_exclusive':row['valid_until_exclusive'],'as_of':row['as_of'],'article_state':row['state']}}
            candidates.append(canonical(d));counts['candidate_body_bytes']+=row['body_bytes']
        def write(name,data):
            with (tmp/name).open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
        ledger_bytes=b''.join(ledger);write('source-ledger.jsonl',ledger_bytes)
        if candidates:
            data=b''.join(candidates);need(len(data)<=4<<20,'candidate shard bound');name='candidate-00000.jsonl';write(name,data);shards=[{'name':name,'sha256':H(data),'bytes':len(data),'documents':len(candidates)}]
        result={'schema':SCHEMA,'source_version':r['source_version'],'source_url':r['source_url'],'source_archive_sha256':archive_pin,'source_receipt_sha256':receipt_pin,'catalogue_url':CATALOGUE,'catalogue_licence':r['catalogue_licence'],'as_of':asof.isoformat(),'census':actual,'counts':dict(counts),'candidate_documents':len(candidates),'candidate_body_bytes':counts['candidate_body_bytes'],'ledger_sha256':H(ledger_bytes),'shards':shards,'rights_verified':False,'pii_verified':False,'history_verified':False,'admitted':False,'training_started':False}
        write('receipt.json',canonical(result));fd=os.open(tmp,os.O_DIRECTORY);os.fsync(fd);os.close(fd);need(not out.exists() and not out.is_symlink(),'output race');os.rename(tmp,out);fd=os.open(out.parent,os.O_DIRECTORY);os.fsync(fd);os.close(fd);return result
    except BaseException:
        shutil.rmtree(tmp,ignore_errors=True);raise

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive');p.add_argument('archive_pin');p.add_argument('receipt');p.add_argument('receipt_pin');p.add_argument('out');a=p.parse_args()
    try: result=stage(a.archive,a.archive_pin,a.receipt,a.receipt_pin,a.out)
    except (ValueError,OSError,KeyError,TypeError,tarfile.TarError,ET.ParseError) as e:p.exit(2,f'LEGI_STAGE_REFUSED: {e}\n')
    print(json.dumps({'counts':result['counts'],'candidate_documents':result['candidate_documents'],'admitted':False,'training_started':False},sort_keys=True))
