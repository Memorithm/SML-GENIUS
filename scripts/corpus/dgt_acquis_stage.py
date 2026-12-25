#!/usr/bin/env python3
"""Bounded, resumable preparation of pinned DGT-Acquis aligned text archives.

This produces candidate JSONL only; rights, independent exposure, splits and
training are deliberately not admitted. No download or execution of sources.
"""
import argparse
import collections
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import stat
import tempfile
import zipfile

SOURCE='https://joint-research-centre.ec.europa.eu/language-technology-resources/dgt-acquis_en'
BASE='https://wt-public.emm4u.eu/Resources/DGT-Acquis-2012/'
PIN=re.compile(r'[0-9a-f]{64}\Z')
MAX_ARCHIVE=256*1024*1024
MAX_EXPANDED=1024*1024*1024
MAX_LINE=256*1024
MAX_GROUP=8*1024*1024
MAX_BLOCKS=20000
MAX_RAW=512*1024*1024
MAX_BODY=256*1024
MAX_OUTPUT=640*1024*1024
MAX_SHARD=4*1024*1024
MAX_ROWS_PER_SHARD=800
PROFILES=('a1','en','fr')
def require(ok,msg):
    if not ok:raise ValueError(msg)
def h(data):return hashlib.sha256(data).hexdigest()
def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode('utf-8')
def exact_file(p,pin,maximum):
    require(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),'input alias')
    require(type(pin) is str and PIN.fullmatch(pin) and pin!='0'*64,'pin')
    size=p.stat().st_size;require(0<size<=maximum,'input size')
    digest=hashlib.sha256();n=0
    with p.open('rb') as f:
        for chunk in iter(lambda:f.read(1024*1024),b''):
            n+=len(chunk);require(n<=size,'input grew');digest.update(chunk)
    require(n==size and digest.hexdigest()==pin,'input digest or size')
    return size
def file_bytes(path,pin,maximum):
    exact_file(path,pin,maximum);data=path.read_bytes();require(h(data)==pin,'metadata changed');return data
def archive(root,record,key,stack):
    name=f'data.{key}.txt.zip';p=root/name
    require(record.get('name')==name and record.get('url')==BASE+name,'source locator')
    size=exact_file(p,record['sha256'],MAX_ARCHIVE);require(size==record['bytes'],'archive byte count')
    hp=root/f'{key}.headers';header=file_bytes(hp,record['headers_sha256'],65536)
    dates=[x.split(b':',1)[1].strip().decode('ascii') for x in header.splitlines() if x.lower().startswith(b'last-modified:')]
    require(len(dates)==1 and dates[0]==record.get('last_modified'),'header date mismatch')
    z=stack.enter_context(zipfile.ZipFile(p));infos=z.infolist();require(len(infos)==1,'archive member roster')
    m=infos[0];require(m.filename==f'data.{key}.txt' and not m.is_dir() and not m.flag_bits&1 and not stat.S_ISLNK(m.external_attr>>16) and 0<m.file_size<=MAX_EXPANDED,'archive member safety')
    return stack.enter_context(z.open(m))
def line_iter(f):
    while True:
        raw=f.readline(MAX_LINE+1)
        if not raw:return
        require(len(raw)<=MAX_LINE,'line cap')
        require(raw.endswith(b'\n'),'line framing');text=raw.rstrip(b'\n').rstrip(b'\r').decode('utf-8','strict')
        require(not any(ord(c)<32 and c!='\t' for c in text),'line control')
        yield text,len(raw)
def aligned(streams):
    sentinel=object()
    for trio in itertools.zip_longest(*(line_iter(x) for x in streams),fillvalue=sentinel):
        require(all(x is not sentinel for x in trio),'alignment length mismatch')
        label=trio[0][0];require(0<len(label.encode())<=512 and label.strip()==label and '\t' not in label,'source label')
        yield label,trio[1][0],trio[2][0],sum(x[1] for x in trio)
def blocks(rows):
    prior=set()
    for label,items in itertools.groupby(rows,key=lambda x:x[0]):
        require(label not in prior,'non-contiguous source group')
        prior.add(label);require(len(prior)<=1_000_000,'source group cap')
        texts={'en':[],'fr':[]};missing=collections.Counter();n=raw=0
        for _,en,fr,b in items:
            n+=1;raw+=b;require(raw<=MAX_GROUP,'source group byte cap')
            for k,t in [('en',en),('fr',fr)]:
                if t.strip():texts[k].append(t.strip())
                else:missing[k]+=1
        yield label,texts,missing,n,raw

def split_segments(lines):
    pieces=[];current=[];size=0
    for line in lines:
        b=len(line.encode());require(b<=MAX_BODY,'source segment body cap')
        if current and size+b+1>MAX_BODY:
            pieces.append('\n'.join(current));current=[];size=0
        current.append(line);size+=b+(len(current)>1)
    if current:pieces.append('\n'.join(current))
    require('\n'.join(pieces)=='\n'.join(lines),'source segment loss')
    return pieces

def stage(root,evidence,pin,start,max_blocks,raw_limit,out):
    require(root.is_absolute() and root.resolve(strict=True)==root and root.is_dir(),'source root alias')
    require(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink() and not out.is_relative_to(root),'output alias or overlap')
    require(0<=start<=1_000_000 and 0<max_blocks<=MAX_BLOCKS and 0<raw_limit<=MAX_RAW,'stage envelope')
    e=json.loads(file_bytes(evidence,pin,128*1024));require(e.get('source')==SOURCE and set(e.get('archives',{}))==set(PROFILES) and e.get('rights_status')=='PENDING_INDEPENDENT_REVIEW','source evidence shape')
    revision=h(canon({'source':SOURCE,'archives':e['archives']}));work=Path(tempfile.mkdtemp(prefix='.dgt-acquis-stage-',dir=out.parent));os.chmod(work,0o700)
    counts=collections.Counter();shards=[];rows=[];shard_bytes=0;total=0;ledger=hashlib.sha256();cursor=start
    def flush():
        nonlocal rows,shard_bytes
        if not rows:return
        q=work/f'dgt-{len(shards):05}.jsonl';data=b''.join(rows)
        with q.open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
        shards.append({'name':q.name,'sha256':h(data),'bytes':len(data),'documents':len(rows)});rows=[];shard_bytes=0
    def write_row(record):
        nonlocal shard_bytes,total
        row=canon(record)+b'\n';require(len(row)<=MAX_SHARD,'record cap');require(total+len(row)<=MAX_OUTPUT,'aggregate output cap')
        if rows and (len(rows)>=MAX_ROWS_PER_SHARD or shard_bytes+len(row)>MAX_SHARD):flush()
        rows.append(row);shard_bytes+=len(row);total+=len(row)
    from contextlib import ExitStack
    import shutil
    reached_end=False
    try:
        with ExitStack() as stack, (work/'source-ledger.jsonl').open('xb') as lf:
            streams=[archive(root,e['archives'][key],key,stack) for key in PROFILES]
            for ix,(label,texts,missing,n,raw) in enumerate(blocks(aligned(streams))):
                if ix<start:continue
                if ix>=start+max_blocks or counts['raw_bytes']+raw>raw_limit:break
                cursor=ix+1;counts['source_blocks']+=1;counts['rows']+=n;counts['raw_bytes']+=raw
                group=h(label.encode());counts['missing_en']+=missing['en'];counts['missing_fr']+=missing['fr']
                for lang in ('fr','en'):
                    chunks=split_segments(texts[lang]);disposition=[]
                    for part,body in enumerate(chunks):
                        b=body.encode();
                        if not 128<=len(b)<=MAX_BODY:continue
                        id=f'dgt-{group}-{lang}-{part:04}'
                        write_row({'id':id,'text':body,'media':[],'metadata':{'source':'dgt-acquis','revision':revision,'url':SOURCE,'title':'DGT-Acquis source group '+group,'creator':'European Commission JRC','author_group':'eu-commission-jrc','source_family':'dgt-acquis','translation_group':'dgt-'+group,'language':lang,'domain':'administrative' if lang=='fr' else 'technical-legal-candidate','license':'EU-2011-833-UNREVIEWED'}})
                        disposition.append({'id':id,'body_sha256':h(b),'body_bytes':len(b)});counts['staged_documents']+=1;counts['clean_body_bytes']+=len(b)
                    counts['staged_language_blocks' if disposition else 'refused_language_blocks']+=1
                    lr=canon({'group_sha256':group,'source_block':ix,'language':lang,'original_rows':n,'missing_segments':missing[lang],'body_parts':disposition,'status':'STAGED_UNREVIEWED' if disposition else 'REFUSED','rights_status':'PENDING_INDEPENDENT_REVIEW'})+b'\n';lf.write(lr);ledger.update(lr)
            else:reached_end=True
            require(counts['source_blocks']>0,'empty stage window');flush();lf.flush();os.fsync(lf.fileno())
        rec={'schema':'SML_DGT_ACQUIS_CANDIDATE_V1','source':SOURCE,'archive_evidence_sha256':pin,'revision':revision,'start_block':start,'next_block':cursor,'end_of_source':reached_end,'counts':dict(counts),'ledger_sha256':ledger.hexdigest(),'shards':shards,'rights_review_minted':False,'admitted':False,'training_started':False}
        with (work/'receipt.json').open('xb') as f:f.write(canon(rec)+b'\n');f.flush();os.fsync(f.fileno())
        require(not out.exists() and not out.is_symlink(),'output appeared');os.rename(work,out);fd=os.open(out.parent,os.O_DIRECTORY);os.fsync(fd);os.close(fd);return rec
    except BaseException:
        shutil.rmtree(work,ignore_errors=True);raise

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('root',type=Path);p.add_argument('evidence',type=Path);p.add_argument('pin');p.add_argument('start',type=int);p.add_argument('blocks',type=int);p.add_argument('raw_limit',type=int);p.add_argument('out',type=Path);a=p.parse_args()
    try:r=stage(a.root,a.evidence,a.pin,a.start,a.blocks,a.raw_limit,a.out);print(json.dumps(r['counts'],sort_keys=True));print('DGT_ACQUIS_STAGED_UNREVIEWED',r['next_block'])
    except (ValueError,OSError,KeyError,UnicodeError,zipfile.BadZipFile) as ex:p.exit(2,f'DGT_ACQUIS_REFUSED: {ex}\n')
