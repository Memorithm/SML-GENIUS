#!/usr/bin/env python3
"""Stage exact official French parliamentary transcripts, never admit TRAIN.

Only the observed 16th legislature archive is accepted. Additional editions
need a separate frozen source roster and format qualification.
"""
import argparse, collections, datetime, hashlib, json, os, re, shutil, stat, tempfile, zipfile
from pathlib import Path
import xml.etree.ElementTree as ET

SCHEMA='http://schemas.assemblee-nationale.fr/referentiel'
PREFIX='{'+SCHEMA+'}'
URL='https://data.assemblee-nationale.fr/static/openData/repository/16/vp/syceronbrut/syseron.xml.zip'
SOURCE='https://data.assemblee-nationale.fr/archives-16e/debats'
LICENSE_URL='https://data.assemblee-nationale.fr/licence-ouverte-open-licence'
SHA='52519bf690fd31720f568a311a60dcda79c57adea5ee9c6de16c1b171127a424'
MD5='25eafad3378cde1b1c75ba8c3afdc0c7'
SIZE=57553703
MEMBERS=605
EXPANDED=344417470
MEMBER=re.compile(r'xml/compteRendu/((?:CRSANR5L16S[0-9]{4}[A-Z][0-9]+N[0-9]+|CRSCGR5L16S2024O1N001))\.xml\Z')
CONTACT=re.compile(r'(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b|\bhttps?://\S+|(?<!\d)(?:\+33\s*|0)[1-9](?:[ .-]?\d{2}){4}(?!\d)')
INLINE={PREFIX+x for x in ('texte','br','italique','exposant','indice')}
MAX_MEMBER=4<<20
MAX_BODY=48<<10
MAX_SHARD=4<<20
MAX_ROWS=800
H=lambda b:hashlib.sha256(b).hexdigest()

def need(ok,msg):
    if not ok: raise ValueError(msg)

def enc(v):
    return json.dumps(v,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()+b'\n'

def regular(p):
    s=p.lstat()
    need(p.is_absolute() and p.resolve(strict=True)==p and stat.S_ISREG(s.st_mode) and s.st_nlink==1 and s.st_uid==os.getuid() and s.st_mode&0o077==0,'source path')
    return s

def filehash(f):
    f.seek(0)
    h=hashlib.sha256();m=hashlib.md5(usedforsecurity=False)
    for b in iter(lambda:f.read(1<<20),b''):h.update(b);m.update(b)
    f.seek(0)
    return h.hexdigest(),m.hexdigest()

def normalize(e):
    def collect(n):
        need(n.tag in INLINE,'unknown inline tag')
        if n.tag==PREFIX+'br':
            need(not len(n) and not (n.text or '').strip(),'nonempty break')
            return ' '
        parts=[n.text or '']
        for c in n:
            parts.extend((collect(c),c.tail or ''))
        return ''.join(parts)
    return ' '.join(collect(e).split())

def parse_session(raw,uid):
    need(0<len(raw)<=MAX_MEMBER and b'\x00' not in raw and not any(x in raw.upper() for x in (b'<!DOCTYPE',b'<!ENTITY')),'XML DTD or byte budget')
    raw.decode('utf-8','strict')
    r=ET.fromstring(raw)
    need(r.tag==PREFIX+'compteRendu' and r.findtext(PREFIX+'uid')==uid,'session identity')
    m=r.find(PREFIX+'metadonnees');c=r.find(PREFIX+'contenu')
    need(m is not None and c is not None and m.findtext(PREFIX+'legislature')=='16','session shape')
    date=m.findtext(PREFIX+'dateSeance')
    need(isinstance(date,str) and re.fullmatch(r'\d{17}',date) is not None,'session date')
    day=datetime.datetime.strptime(date[:14],'%Y%m%d%H%M%S').date().isoformat()
    for p in c.iter(PREFIX+'paragraphe'):
        need([x.tag for x in p]==[PREFIX+'orateurs',PREFIX+'texte'],'paragraph schema')
        yield day,normalize(p[1])

def records(raw,uid,ledger):
    chunk=[];size=0;ordinals=[];serial=0;counts=collections.Counter()
    def flush():
        nonlocal chunk,size,ordinals,serial
        if not chunk:return None
        text='\n\n'.join(chunk);b=text.encode();need(len(b)==size,'chunk accounting')
        rec=None
        if len(b)<128:
            counts['short_paragraphs']+=len(chunk)
            for i in ordinals:ledger.write(enc({'session':uid,'paragraph':i,'status':'short_chunk'}))
        else:
            serial+=1;ident=f'an16-{uid}-{serial:05d}'
            counts.update({'candidate_documents':1,'candidate_body_bytes':len(b),'candidate_paragraphs':len(chunk)})
            for i in ordinals:ledger.write(enc({'session':uid,'paragraph':i,'status':'candidate','candidate_id':ident}))
            rec={'id':ident,'text':text,'media':[],'metadata':{'source':'assemblee-nationale-debats-16','revision':SHA,'url':URL,'title':f'Séance {uid} ({day})','creator':'Assemblée nationale','author_group':'assemblee-nationale','source_family':'assemblee-nationale-debats','translation_group':f'an16-{uid}','language':'fr','domain':'parliamentary-discourse-candidate','license':'Etalab-Open-License','source_last_update':'2024-06-28','source_catalog_url':SOURCE,'license_url':LICENSE_URL}}
        chunk=[];size=0;ordinals=[];return rec
    for i,(day,text) in enumerate(parse_session(raw,uid),1):
        counts['source_paragraphs']+=1
        b=text.encode();counts['normalized_body_bytes']+=len(b)
        reason='empty' if not b else 'contact_pattern' if CONTACT.search(text) else 'oversize_paragraph' if len(b)>MAX_BODY else None
        if reason:
            x=flush()
            if x:yield x
            counts[reason]+=1;ledger.write(enc({'session':uid,'paragraph':i,'status':reason}))
            continue
        extra=len(b)+(2 if chunk else 0)
        if size+extra>MAX_BODY:
            x=flush()
            if x:yield x
            extra=len(b)
        chunk.append(text);ordinals.append(i);size+=extra
    x=flush()
    if x:yield x
    need(counts['source_paragraphs']==sum(counts[k] for k in ('candidate_paragraphs','short_paragraphs','empty','contact_pattern','oversize_paragraph')),'full paragraph census')
    ledger.write(enc({'session':uid,'counts':dict(counts),'type':'session_summary'}))

def stage(archive,out):
    os.umask(0o077)
    s=regular(archive)
    need(s.st_size==SIZE and out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'archive size or output path')
    tmp=Path(tempfile.mkdtemp(prefix='.an16-stage-',dir=out.parent))
    shard_list=[];rows=[];row_bytes=0;totals=collections.Counter();session_ids=set()
    def emit():
        nonlocal rows,row_bytes
        if not rows:return
        b=b''.join(rows);need(len(b)==row_bytes and len(b)<=MAX_SHARD,'shard budget')
        name=f'candidate-{len(shard_list):05d}.jsonl'
        with (tmp/name).open('xb') as f:f.write(b);f.flush();os.fsync(f.fileno())
        shard_list.append({'name':name,'sha256':H(b),'bytes':len(b),'documents':len(rows)})
        rows=[];row_bytes=0
    try:
        with archive.open('rb') as f:
            start=os.fstat(f.fileno());need((start.st_dev,start.st_ino,start.st_size,start.st_mtime_ns)==(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns),'archive drift')
            need(filehash(f)==(SHA,MD5),'archive pin')
            with zipfile.ZipFile(f) as z, (tmp/'paragraph-ledger.jsonl').open('xb') as ledger:
                entries=sorted(z.infolist(),key=lambda x:x.filename)
                need(len(entries)==MEMBERS and sum(x.file_size for x in entries)==EXPANDED,'ZIP roster')
                for info in entries:
                    match=MEMBER.fullmatch(info.filename)
                    need(match and not info.is_dir() and not info.flag_bits&1 and 0<info.file_size<=MAX_MEMBER and (info.external_attr>>16&0o170000) in (0,0o100000),'ZIP member contract')
                    uid=match[1];need(uid not in session_ids,'duplicate session');session_ids.add(uid)
                for info in entries:
                    uid=MEMBER.fullmatch(info.filename)[1]
                    with z.open(info) as inp:raw=inp.read(MAX_MEMBER+1)
                    need(len(raw)==info.file_size,'member size')
                    for rec in records(raw,uid,ledger):
                        b=enc(rec)
                        if len(rows)>=MAX_ROWS or row_bytes+len(b)>MAX_SHARD:emit()
                        need(len(b)<=MAX_SHARD,'candidate JSONL budget')
                        rows.append(b);row_bytes+=len(b)
                    totals['sessions']+=1
                emit();ledger.flush();os.fsync(ledger.fileno())
            need(filehash(f)==(SHA,MD5),'archive drift after parse')
        # Independent aggregate scan of complete ledger; no missing disposition.
        with (tmp/'paragraph-ledger.jsonl').open('rb') as f:
            ledger_pin=hashlib.file_digest(f,'sha256').hexdigest()
        with (tmp/'paragraph-ledger.jsonl').open('rb') as f:
            previous_uid=None;ordinals=set();summaries=set();body_ids=collections.Counter()
            for l in f:
                r=json.loads(l);uid=r['session']
                if uid!=previous_uid:
                    need(previous_uid is None or previous_uid in summaries,'missing session summary')
                    previous_uid=uid;ordinals=set()
                if r.get('type')=='session_summary':
                    need(uid not in summaries and ordinals==set(range(1,r['counts']['source_paragraphs']+1)),'ledger coverage')
                    summaries.add(uid);totals.update(r['counts'])
                else:
                    n=r['paragraph'];need(n not in ordinals,'duplicate paragraph');ordinals.add(n)
                    if r['status']=='candidate':body_ids[r['candidate_id']]+=1
            need(summaries==session_ids,'ledger session roster')
        seen=set();nbytes=0
        for info in shard_list:
            raw=(tmp/info['name']).read_bytes();need(H(raw)==info['sha256'],'shard drift')
            lines=raw.splitlines();need(len(lines)==info['documents'],'shard count')
            for line in lines:
                r=json.loads(line);i=r['id'];need(i in body_ids and i not in seen,'candidate ledger binding');seen.add(i);nbytes+=len(r['text'].encode());need(r['text'].count('\n\n')+1==body_ids[i],'chunk paragraph count')
        need(seen==set(body_ids) and len(seen)==totals['candidate_documents'] and nbytes==totals['candidate_body_bytes'],'candidate coverage')
        report={'schema':'sml.an16-debate-candidate/v1','archive_sha256':SHA,'archive_bytes':SIZE,'source_url':URL,'source_catalog_url':SOURCE,'license_url':LICENSE_URL,'source_last_update':'2024-06-28','ledger_sha256':ledger_pin,'shards':shard_list,'counts':dict(totals),'source_rights_verified':False,'pii_verified':False,'history_verified':False,'admitted':False,'training_started':False}
        body=enc(report)
        with (tmp/'receipt.json').open('xb') as f:f.write(body);f.flush();os.fsync(f.fileno())
        need(not out.exists() and not out.is_symlink(),'output appeared');os.rename(tmp,out)
        print(json.dumps({'receipt_sha256':H(body),'counts':dict(totals),'shards':len(shard_list),'admitted':False},sort_keys=True))
    except BaseException:
        shutil.rmtree(tmp,ignore_errors=True)
        raise

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    try:stage(a.archive,a.out)
    except (ValueError,OSError,zipfile.BadZipFile,ET.ParseError):p.exit(2,'AN16_CANDIDATE_STAGE_REFUSED\n')
