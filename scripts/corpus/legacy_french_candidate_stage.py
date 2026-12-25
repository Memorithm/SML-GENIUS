#!/usr/bin/env python3
"""Import existing private Thor French candidate receipts into R0 JSONL.
Only candidates; no rights, history, TEST, training or promotion admitted.
"""
import argparse
import collections
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tempfile
from urllib.parse import urlsplit

H=lambda b:hashlib.sha256(b).hexdigest()
PIN=re.compile(r'[0-9a-f]{64}\Z')
MAX_INPUT=1_500_000_000
MAX_MANIFEST=750_000_000
MAX_ROW=65536
MAX_BODY=256*1024
MAX_ORIGINAL=1_000_000
MAX_SHARD=4*1024*1024
MAX_OUTPUT=2_500_000_000
MAX_LEDGER=2_500_000_000
MAX_ROWS=2_000_000
RIGHTS={'CC0-1.0':'CC0-1.0','CC-BY-4.0':'CC-BY-4.0','CC-BY-3.0':'CC-BY-3.0','ETALAB-2.0':'LO-2.0','Public-Domain':'PUBLIC-DOMAIN'}

def req(ok,msg):
    if not ok:raise ValueError(msg)

def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode('utf-8')

def parse(b):
    def unique(rows):
        d={}
        for k,v in rows:
            req(k not in d,'duplicate JSON field');d[k]=v
        return d
    return json.loads(b,object_pairs_hook=unique,parse_constant=lambda _:(_ for _ in ()).throw(ValueError('nonfinite JSON')))

def safe(p,cap,allow_empty=False):
    s=p.lstat();req(p.is_absolute() and p.resolve(strict=True)==p and stat.S_ISREG(s.st_mode) and s.st_nlink==1 and (0<=s.st_size if allow_empty else 0<s.st_size) and s.st_size<=cap,'input alias or size');return s.st_size

def verify_file(p,n,pin,cap):
    req(type(n)is int and safe(p,cap,True)==n and isinstance(pin,str) and PIN.fullmatch(pin),'receipt pin or size');h=hashlib.sha256();read=0
    with p.open('rb') as f:
        for b in iter(lambda:f.read(1024*1024),b''):
            read+=len(b);req(read<=n,'input grew');h.update(b)
    req(read==n and h.hexdigest()==pin,'receipt body/manifest digest')

def metadata(row):
    # The historic candidate manifest only names a specific French lane;
    # native language and document-rights review remain independent gates.
    source=row.get('source_id');creator=row.get('creator');title=row.get('title');collection=row.get('collection');license_=row.get('license')
    if not all(isinstance(s,str) and s and len(s)<=4096 and not any(ord(c)<32 or ord(c)==127 for c in s) for s in (source,creator,title,collection,license_)) or license_ not in RIGHTS:return None,'unreviewed or missing source metadata'
    try:
        u=urlsplit(source);ok=u.scheme=='https' and bool(u.hostname) and not u.username and not u.password
    except ValueError:ok=False
    if not ok:return None,'source lacks exact HTTPS locator'
    group=row.get('group_sha256');raw_sha=row.get('input_sha256');index=row.get('row');year=row.get('publication_year')
    if not (isinstance(group,str) and PIN.fullmatch(group) and isinstance(raw_sha,str) and PIN.fullmatch(raw_sha) and type(index)is int and 0<=index<=8_000_000 and type(year)is int and 2000<=year<=2026):return None,'source row identity'
    # Original creator and source family remain separately pinned. Raw group
    # hash follows the previous reviewed candidate's host/creator grouping.
    identity=H(canon([raw_sha,index,row['document_sha256']]))
    m={'source':'thor-common-candidate','revision':raw_sha,'url':source,'title':title,'creator':creator,'author_group':'creator-'+H(creator.strip().casefold().encode()),'source_family':'source-'+group,'translation_group':'parent-'+identity,'language':'fr','domain':'contemporary-fr-prose-candidate','license':RIGHTS[license_]}
    return (identity,m),None

def split_exact(body):
    pos=0
    while pos<len(body):
        end=min(pos+MAX_BODY,len(body))
        if end<len(body):
            while end>pos and body[end]&0xc0==0x80:end-=1
            split=body.rfind(b'\n',pos+MAX_BODY//2,end)
            if split>=0:end=split+1
        req(end>pos,'utf8 split progress');yield body[pos:end];pos=end

def stage(root,receipt_pin,lane,out):
    req(lane in ('common','fineweb') and root.is_absolute() and root.resolve(strict=True)==root and root.is_dir(),'source root/lane');req(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink() and not out.is_relative_to(root),'output alias')
    rp=root/'receipt.json';safe(rp,65536);raw=rp.read_bytes();req(PIN.fullmatch(receipt_pin) and H(raw)==receipt_pin,'candidate receipt pin');r=parse(raw)
    req(r.get('status')=='candidate_quarantine_only' and all(r.get(k)is False for k in ('admitted','training_started','eval_opened','near_duplicate_screened','pii_complete')),'historical candidate scope')
    v=r['lanes'][lane];p=root/f'{lane}.utf8';q=root/f'{lane}.manifest.jsonl';verify_file(p,v.get('written_bytes',0),v['text_sha256'],MAX_INPUT);verify_file(q,v.get('manifest_bytes',0),v['manifest_sha256'],MAX_MANIFEST)
    stage=Path(tempfile.mkdtemp(prefix='.legacy-fr-candidate-',dir=out.parent));os.chmod(stage,0o700)
    counts=collections.Counter();shards=[];current=[];current_bytes=total_output=0;ledger=hashlib.sha256();bodyhash=hashlib.sha256();manifesthash=hashlib.sha256()
    def flush():
        nonlocal current,current_bytes
        if not current:return
        data=b''.join(current);name=f'{lane}-{len(shards):05}.jsonl'
        with (stage/name).open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
        shards.append({'name':name,'sha256':H(data),'bytes':len(data),'documents':len(current)});current=[];current_bytes=0
    try:
        with p.open('rb') as bodies,q.open('rb') as records,(stage/'source-ledger.jsonl').open('xb') as lf:
            offset=0
            while line:=records.readline(MAX_ROW+1):
                counts['original_docs']+=1;req(counts['original_docs']<=MAX_ROWS and len(line)<=MAX_ROW and line.endswith(b'\n'),'manifest row cap or framing');manifesthash.update(line);row=parse(line)
                n=row['length'];req(type(n)is int and 1<=n<=MAX_ORIGINAL and row['offset']==offset,'candidate offset/length');body=bodies.read(n);delimiter=bodies.read(2);req(len(body)==n and delimiter==b'\n\n' and H(body)==row['document_sha256'],'candidate body or delimiter');bodyhash.update(body);bodyhash.update(delimiter);body.decode('utf-8','strict');offset+=n+2;counts['original_body_bytes']+=n
                base={'row_sha256':H(line),'parent_body_sha256':H(body),'parent_body_bytes':n,'offset':row['offset'],'receipt_sha256':receipt_pin,'rights_status':'PENDING_INDEPENDENT_REVIEW','source_metadata':row}
                candidate,reason=(None,'FineWeb document rights/author unavailable') if lane=='fineweb' else metadata(row)
                if candidate is None:counts['withheld_originals']+=1;base.update(status='WITHHELD',reason=reason)
                else:
                    ident,m=candidate;pieces=[];pieces_bytes=0
                    for part,piece in enumerate(split_exact(body)):
                        pieces_bytes+=len(piece);piece_id=f'legacy-{ident}-{part:04}';h=H(piece)
                        if len(piece)<128:pieces.append({'id':piece_id,'sha256':h,'bytes':len(piece),'status':'WITHHELD_SHORT'});counts['withheld_short_bytes']+=len(piece);continue
                        payload=canon({'id':piece_id,'text':piece.decode('utf-8'),'media':[],'metadata':m})+b'\n';req(len(payload)<=MAX_SHARD and total_output+len(payload)<=MAX_OUTPUT,'output cap')
                        if current and current_bytes+len(payload)>MAX_SHARD:flush()
                        current.append(payload);current_bytes+=len(payload);total_output+=len(payload);counts['candidate_docs']+=1;counts['candidate_body_bytes']+=len(piece);pieces.append({'id':piece_id,'sha256':h,'bytes':len(piece),'status':'CANDIDATE_UNREVIEWED'})
                    req(pieces_bytes==n,'original coverage');base.update(status='SEGMENTED_UNREVIEWED',pieces=pieces)
                rec=canon(base)+b'\n';req(counts['ledger_bytes']+len(rec)<=MAX_LEDGER,'ledger cap');lf.write(rec);ledger.update(rec);counts['ledger_bytes']+=len(rec)
            req(not bodies.read(1) and offset==v.get('written_bytes',0) and counts['original_docs']==v.get('written_rows',0) and counts['original_body_bytes']==v.get('written_utf8_bytes',0) and bodyhash.hexdigest()==v['text_sha256'] and manifesthash.hexdigest()==v['manifest_sha256'],'historical receipt changed or incomplete');flush();lf.flush();os.fsync(lf.fileno())
        rec={'schema':'SML_LEGACY_FR_CANDIDATE_V1','receipt_sha256':receipt_pin,'lane':lane,'counts':dict(counts),'shards':shards,'ledger_sha256':ledger.hexdigest(),'rights_review_minted':False,'admitted':False,'training_started':False}
        with (stage/'receipt.json').open('xb') as f:f.write(canon(rec)+b'\n');f.flush();os.fsync(f.fileno())
        req(not out.exists() and not out.is_symlink(),'output appeared');os.rename(stage,out);return rec
    except BaseException:
        # Never publish partial stage. Retain private incomplete work for explicit reconciliation.
        raise

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('root',type=Path);p.add_argument('pin');p.add_argument('lane',choices=['common','fineweb']);p.add_argument('out',type=Path);a=p.parse_args()
    try:r=stage(a.root,a.pin,a.lane,a.out);print(json.dumps(r['counts'],sort_keys=True));print('LEGACY_FR_CANDIDATES_ONLY')
    except (ValueError,OSError,KeyError,TypeError,UnicodeError) as e:p.exit(2,f'LEGACY_FR_STAGE_REFUSED: {e}\n')
