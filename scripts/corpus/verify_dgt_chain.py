#!/usr/bin/env python3
"""Read-only validation of explicit pinned DGT candidate windows; never admits data."""
import argparse
import collections
import hashlib
import json
from pathlib import Path
import re
from dgt_acquis_stage import SOURCE, MAX_BODY, MAX_SHARD, MAX_ROWS_PER_SHARD, canon, h

MAX_WINDOWS=4096
MAX_WINDOWS_FILE=4*1024*1024
MAX_RECEIPT=2*1024*1024
MAX_LEDGER=256*1024*1024
MAX_GROUPS=1_000_000
HEX=re.compile(r'[0-9a-f]{64}\Z')

def need(ok,msg):
    if not ok: raise ValueError(msg)

def safe(p,maximum):
    need(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),'noncanonical input file')
    n=p.stat().st_size
    need(0<n<=maximum,'input size')
    return n

def pinned(p,pin,maximum):
    need(isinstance(pin,str) and HEX.fullmatch(pin) and pin!='0'*64,'invalid pin')
    n=safe(p,maximum)
    data=p.read_bytes()
    need(len(data)==n and h(data)==pin,'input digest or size')
    return data

def parse_json(raw):
    def no_dups(items):
        d={}
        for k,v in items:
            need(k not in d,'duplicate JSON field');d[k]=v
        return d
    return json.loads(raw,object_pairs_hook=no_dups,parse_constant=lambda v:(_ for _ in ()).throw(ValueError('nonfinite JSON')))

def canonical_json(raw):
    v=parse_json(raw)
    need(isinstance(v,dict) and raw==canon(v)+b'\n','noncanonical JSON')
    return v

def integer(v):
    need(type(v) is int and v>=0,'invalid counter')
    return v

def receipt_window(root,pin,start,revision,evidence,prior_groups):
    need(root.is_absolute() and root.resolve(strict=True)==root and root.is_dir(),'noncanonical stage')
    r=canonical_json(pinned(root/'receipt.json',pin,MAX_RECEIPT))
    need(r['schema']=='SML_DGT_ACQUIS_CANDIDATE_V1' and r['source']==SOURCE,'receipt schema')
    need(r['admitted'] is False and r['training_started'] is False and r['rights_review_minted'] is False,'unexpected admission')
    need(r['revision']==revision and r['archive_evidence_sha256']==evidence,'source lineage drift')
    need(integer(r['start_block'])==start and start<integer(r['next_block'])<=MAX_GROUPS and type(r['end_of_source']) is bool,'cursor gap or invalid end')
    c=collections.Counter();expected={};ledger=root/'source-ledger.jsonl';n=safe(ledger,MAX_LEDGER);digest=hashlib.sha256();read=0;cursor=start;lang='fr';group=None;old_n=None
    with ledger.open('rb') as f:
        while raw:=f.readline(MAX_RECEIPT+1):
            read+=len(raw);need(read<=n and len(raw)<=MAX_RECEIPT,'ledger limit');digest.update(raw);v=canonical_json(raw)
            need(v['source_block']==cursor and v['language']==lang and v['rights_status']=='PENDING_INDEPENDENT_REVIEW','ledger cursor/language/rights')
            g=v['group_sha256'];need(isinstance(g,str) and HEX.fullmatch(g),'group hash');rows=integer(v['original_rows']);missing=integer(v['missing_segments']);need(0<rows and missing<=rows,'invalid row counters')
            if lang=='fr':
                need(g not in prior_groups,'duplicate source group');prior_groups.add(g);need(len(prior_groups)<=MAX_GROUPS,'source group cap');group=g;old_n=rows;c['source_blocks']+=1;c['rows']+=rows
            else:need(g==group and rows==old_n,'bilingual group mismatch')
            c['missing_'+lang]+=missing
            parts=v['body_parts'];need(isinstance(parts,list) and (v['status']=='STAGED_UNREVIEWED' if parts else v['status']=='REFUSED'),'ledger disposition')
            c['staged_language_blocks' if parts else 'refused_language_blocks']+=1
            for part in parts:
                ident=part['id'];size=integer(part['body_bytes']);sha=part['body_sha256']
                need(isinstance(ident,str) and re.fullmatch(r'dgt-'+g+'-'+lang+r'-[0-9]{4,}',ident) and ident not in expected,'ledger identity')
                need(128<=size<=MAX_BODY and isinstance(sha,str) and HEX.fullmatch(sha),'ledger body tuple')
                expected[ident]=(g,lang,size,sha);c['staged_documents']+=1;c['clean_body_bytes']+=size
            if lang=='fr':lang='en'
            else:lang='fr';cursor+=1
    need(read==n and digest.hexdigest()==r['ledger_sha256'] and lang=='fr' and cursor==r['next_block'],'ledger digest or cursor')
    files={'receipt.json','source-ledger.jsonl'};shards=r['shards'];need(isinstance(shards,list) and len(shards)<=65536,'shard roster')
    for i,shard in enumerate(shards):
        name=f'dgt-{i:05}.jsonl';need(shard['name']==name and name not in files,'shard name');files.add(name)
        raw=pinned(root/name,shard['sha256'],MAX_SHARD);need(len(raw)==integer(shard['bytes']),'shard byte count')
        lines=raw.splitlines(keepends=True);need(0<len(lines)<=MAX_ROWS_PER_SHARD and len(lines)==integer(shard['documents']),'shard document count')
        for line in lines:
            d=canonical_json(line);ident=d['id'];need(ident in expected,'unlisted or duplicate document');g,lang,size,sha=expected.pop(ident)
            body=d['text'].encode('utf-8');m=d['metadata'];need(len(body)==size and h(body)==sha,'ledger body digest')
            need(d['media']==[] and m['source']=='dgt-acquis' and m['revision']==revision and m['url']==SOURCE and m['source_family']=='dgt-acquis' and m['translation_group']=='dgt-'+g and m['language']==lang and m['license']=='EU-2011-833-UNREVIEWED','document provenance or rights')
    need(not expected and {p.name for p in root.iterdir()}==files,'missing document or unexpected file')
    stated=r['counts'];need(isinstance(stated,dict),'counter shape')
    for k in ('source_blocks','rows','missing_en','missing_fr','staged_documents','clean_body_bytes','staged_language_blocks','refused_language_blocks'):
        need(integer(stated.get(k,0))==c[k],'counter mismatch: '+k)
    c['raw_bytes_reported']=integer(stated['raw_bytes']);need(c['raw_bytes_reported']>0,'raw-byte counter')
    return r['next_block'],r['end_of_source'],c

def verify(manifest,pin,require_complete=True):
    raw=pinned(manifest,pin,MAX_WINDOWS_FILE);m=canonical_json(raw)
    need(m['schema']=='SML_DGT_WINDOW_CHAIN_V1','manifest schema')
    revision=m['revision'];evidence=m['archive_evidence_sha256'];need(all(isinstance(x,str) and HEX.fullmatch(x) and x!='0'*64 for x in (revision,evidence)),'source pins')
    windows=m['windows'];need(isinstance(windows,list) and 0<len(windows)<=MAX_WINDOWS,'window roster')
    cursor=0;end=False;total=collections.Counter();paths=set();groups=set()
    for w in windows:
        need(not end,'windows after end-of-source');p=Path(w['path']);need(p not in paths,'duplicate window path');paths.add(p)
        cursor,end,c=receipt_window(p,w['receipt_sha256'],cursor,revision,evidence,groups);total.update(c)
    need(end or not require_complete,'incomplete source coverage')
    return {'schema':'SML_DGT_WINDOW_CHAIN_VERIFIED_V1','manifest_sha256':pin,'revision':revision,'archive_evidence_sha256':evidence,'windows':len(windows),'next_block':cursor,'end_of_source':end,'counts':dict(total),'source_stream_replayed':False,'admitted':False,'rights_review_minted':False,'training_started':False}

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('manifest',type=Path);p.add_argument('pin');p.add_argument('--allow-partial',action='store_true');a=p.parse_args()
    try: print(json.dumps(verify(a.manifest,a.pin,not a.allow_partial),sort_keys=True))
    except (ValueError,OSError,KeyError,AttributeError,TypeError,UnicodeError) as ex: p.exit(2,f'DGT_CHAIN_REFUSED: {ex}\n')
