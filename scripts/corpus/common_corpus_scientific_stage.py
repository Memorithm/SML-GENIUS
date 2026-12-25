#!/usr/bin/env python3
"""Pinned local Common Corpus scientific prose staging, no automatic rights or domain admission.

This first scope is English OpenAlex records with title, creator, date and HTTPS identifier.
Dataset-declared unversioned CC-By remains unsupported until independent document rights review.
Other collections (including Wikipedia) are never staged.
"""
import argparse, collections, hashlib, json, os, pathlib, re, shutil, tempfile, unicodedata
import pyarrow.parquet as pq

MAX_INPUT=2*1024*1024*1024
MAX_RAW_DOC=8*1024*1024
MAX_DOC=256*1024
MAX_SHARD=4*1024*1024
MAX_OUTPUT=64*1024*1024
MAX_ROWS=250000
REPO="PleIAs/common_corpus"
def H(b):return hashlib.sha256(b).hexdigest()
def require(ok,msg):
    if not ok:raise ValueError(msg)
def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()
def file_hash(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
    return h.hexdigest()
def safe(x,maxlen):
    if x is None:return None
    s=' '.join(str(x).split())
    return s if 0<len(s)<=maxlen and not any(unicodedata.category(c)=='Cc' for c in s) else None
def group(prefix,s):return prefix+'-'+H(unicodedata.normalize('NFKC',s).casefold().encode())[:32]
def clean(text):
    if not isinstance(text,str) or '\x00' in text or '\ufffd' in text:raise ValueError('invalid_text')
    data=text.encode()
    if not 128<=len(data)<=MAX_RAW_DOC:raise ValueError('source_size')
    text=unicodedata.normalize('NFC',text.replace('\r\n','\n').replace('\r','\n'))
    text=''.join(c for c in text if c in '\n\t' or unicodedata.category(c)!='Cc')
    text='\n'.join(x.rstrip() for x in text.split('\n')).strip()+'\n'
    sample=text[:20000];nonspace=sum(not c.isspace() for c in sample)
    if nonspace==0 or sum(c.isalpha() for c in sample)/nonspace<0.6:raise ValueError('low_prose_quality')
    return text.encode()
def chunks(b):
    pos=0
    while pos<len(b):
        end=min(pos+MAX_DOC,len(b))
        if end<len(b):
            start=pos+MAX_DOC//2
            cut=b.rfind(b'\n\n',start,end)
            if cut<0:cut=b.rfind(b'\n',start,end)
            if cut>=start:end=cut+1
            else:
                while end>pos and b[end]&0xc0==0x80:end-=1
        piece=b[pos:end]
        if len(piece)<128:raise ValueError('short_chunk')
        yield piece
        pos=end
def run(path,revision,remote,pin,expected,out):
    require(path.is_absolute() and path.resolve(strict=True)==path and path.is_file(),'input alias')
    require(re.fullmatch(r'[0-9a-f]{40}',revision) and re.fullmatch(r'common_corpus_\d+/subset_\d+_\d+\.parquet',remote),'source locator')
    require(re.fullmatch(r'[0-9a-f]{64}',pin) and pin!='0'*64 and 0<expected<=MAX_INPUT and path.stat().st_size==expected and file_hash(path)==pin,'source size or digest')
    require(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output alias or exists')
    pf=pq.ParquetFile(path)
    cols=['identifier','collection','license','date','title','creator','language','text']
    require(set(cols)<=set(pf.schema.names) and 0<pf.metadata.num_rows<=MAX_ROWS,'source schema or row cap')
    stage=pathlib.Path(tempfile.mkdtemp(prefix='.cc-scientific-stage-',dir=out.parent));os.chmod(stage,0o700)
    totals=collections.Counter();shards=[];lines=[];current=0;ledger=hashlib.sha256();ids=set()
    def flush():
        nonlocal lines,current
        if not lines:return
        b=b''.join(lines);name=f'cc-{len(shards):04}.jsonl'
        with (stage/name).open('xb') as f:f.write(b);f.flush();os.fsync(f.fileno())
        shards.append({'name':name,'sha256':H(b),'bytes':len(b),'documents':len(lines)});lines=[];current=0
    try:
        with (stage/'source-ledger.jsonl').open('xb') as audit:
            for batch in pf.iter_batches(batch_size=32,columns=cols):
                for r in batch.to_pylist():
                    row=totals['source_rows'];totals['source_rows']+=1
                    if r['language']!='English' or r['collection']!='OpenAlex' or r['license']!='CC-By':
                        totals['outside_profile']+=1;continue
                    totals['profile_rows']+=1
                    ident=safe(r['identifier'],1024);title=safe(r['title'],1024);creator=safe(r['creator'],4096);date=safe(r['date'],128)
                    rec={'row':row,'source_revision':revision,'source_shard':remote,'source_archive_sha256':pin,'original_identifier':ident,'declared_license':'CC-By','status':'WITHHELD'}
                    if not ident or not ident.startswith('https://') or any(c.isspace() for c in ident) or not title or not creator or not date:
                        rec['reason']='provenance_missing';totals['refused']+=1
                    else:
                        try:
                            cleaned=clean(r['text']);pieces=list(chunks(cleaned));raw_sha=H(r['text'].encode());parent=group('cc-work',ident);author=group('cc-author',creator)
                            rec.update(raw_sha256=raw_sha,title=title,creator=creator,source_date=date,rights_status='PENDING_INDEPENDENT_REVIEW',domain_status='PENDING_TECHNICAL_REVIEW',chunks=[])
                            prepared=[]
                            for i,piece in enumerate(pieces):
                                id=group('cc-article',revision+'|'+remote+'|'+str(row)+'|'+str(i))
                                require(id not in ids,'document identity collision')
                                value={'id':id,'text':piece.decode(),'media':[],'metadata':{'source':'common-corpus-openalex','revision':revision,'url':ident,'title':title,'creator':creator,'author_group':author,'source_family':'common-corpus-openalex','translation_group':parent,'language':'en','domain':'technical-candidate-not-reviewed','license':'CC-By-UNVERSIONED'}}
                                line=canon(value)+b'\n';require(len(line)<=MAX_SHARD,'single JSONL cap')
                                prepared.append((id,line,H(piece),len(piece)))
                            if totals['jsonl_bytes']+sum(len(v[1]) for v in prepared)>MAX_OUTPUT:raise RuntimeError('output cap; no partial stage')
                            for id,line,sha,n in prepared:
                                if current+len(line)>MAX_SHARD:flush()
                                ids.add(id);lines.append(line);current+=len(line);totals['jsonl_bytes']+=len(line);totals['clean_body_bytes']+=n;totals['staged_documents']+=1
                                rec['chunks'].append({'document':id,'sha256':sha,'bytes':n})
                            rec['status']='STAGED_UNREVIEWED';totals['staged_source_records']+=1
                        except ValueError as e:rec['reason']=str(e);totals['refused']+=1
                    line=canon(rec)+b'\n';audit.write(line);ledger.update(line)
            audit.flush();os.fsync(audit.fileno())
        flush()
        require(totals['source_rows']==pf.metadata.num_rows and totals['profile_rows']==totals['refused']+totals['staged_source_records'] and bool(shards),'incomplete source disposition')
        result={'schema':'SML_COMMON_CORPUS_SCIENTIFIC_STAGE_R5','source':REPO,'revision':revision,'shard':remote,'archive_sha256':pin,'archive_bytes':expected,'counts':dict(totals),'shards':shards,'ledger_sha256':ledger.hexdigest(),'rights_review_minted':False,'domain_review_minted':False,'admitted':False,'training_started':False}
        with (stage/'receipt.json').open('xb') as f:f.write(canon(result)+b'\n');f.flush();os.fsync(f.fileno())
        require(not out.exists() and not out.is_symlink(),'output appeared');os.rename(stage,out)
        print(json.dumps(result['counts'],sort_keys=True));return result
    except Exception:
        shutil.rmtree(stage,ignore_errors=True);raise
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('file',type=pathlib.Path);p.add_argument('revision');p.add_argument('shard');p.add_argument('sha');p.add_argument('bytes',type=int);p.add_argument('out',type=pathlib.Path);a=p.parse_args()
    try:run(a.file,a.revision,a.shard,a.sha,a.bytes,a.out)
    except (ValueError,OSError,RuntimeError) as e:p.exit(2,f'COMMON_CORPUS_STAGE_REFUSED: {e}\n')
