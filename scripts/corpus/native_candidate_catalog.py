#!/usr/bin/env python3
"""Bind staged public-source candidates to R0, native language and R1 batches.

This orchestrates preparation only. A capacity receipt does not admit a source,
assert independent exposure, create a split, or start a trainer.
"""
import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import stat
import subprocess
import tempfile

from datatrove_export_adapter import export, HEADER as R0_HEADER, one_record
from verify_dgt_chain import verify as verify_dgt
from an16_debate_stage import SHA as AN16_SHA,SIZE as AN16_SIZE,MEMBERS as AN16_MEMBERS
from an_written_qa_stage import SOURCES as AN_QA_SOURCES
from legi_versioned_stage import SCHEMA as LEGI_SCHEMA, CATALOGUE as LEGI_CATALOGUE, SOURCE as LEGI_SOURCE, VERSION as LEGI_VERSION, ARTICLE as LEGI_ARTICLE, FAMILY as LEGI_FAMILY, date_field as legi_date
from datetime import datetime

HEX=re.compile(r'[0-9a-f]{64}\Z')
GIB=1<<30
MAX_SHARDS=10000
MAX_DOCS=4_000_000
MAX_BYTES=10*GIB
MAX_META=4*GIB
R1_CAP=6_000_000
NEAR_DOC_CAP=1_000_000
NEAR_META_CAP=512<<20
H=lambda b:hashlib.sha256(b).hexdigest()


def need(ok,msg):
    if not ok:raise ValueError(msg)


def canon(v):return json.dumps(v,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()+b'\n'


def pin(s):need(isinstance(s,str) and HEX.fullmatch(s) and s!='0'*64,'invalid pin');return s


def private(p,directory=False):
    s=p.lstat();need(p.is_absolute() and p.resolve(strict=True)==p and s.st_uid==os.getuid() and s.st_mode&0o077==0,'private path')
    need(stat.S_ISDIR(s.st_mode) if directory else stat.S_ISREG(s.st_mode) and s.st_nlink==1,'private path kind');return s


def hash_regular(p,limit,private_only=True):
    s=private(p) if private_only else p.lstat();need(p.is_absolute() and p.resolve(strict=True)==p and stat.S_ISREG(s.st_mode) and 0<s.st_size<=limit,'file bound')
    with p.open('rb') as f:
        start=os.fstat(f.fileno());need((start.st_dev,start.st_ino,start.st_size,start.st_mtime_ns)==(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns),'file replaced')
        digest=hashlib.file_digest(f,'sha256').hexdigest();end=os.fstat(f.fileno())
    need((end.st_dev,end.st_ino,end.st_size,end.st_mtime_ns)==(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns) and p.lstat().st_mtime_ns==s.st_mtime_ns,'file drift');return digest,s.st_size


def json_pinned(p,expected,limit=2<<20):
    digest,n=hash_regular(p,limit);need(digest==pin(expected),'pinned JSON digest');raw=p.read_bytes();need(len(raw)==n and H(raw)==digest,'JSON drift');v=json.loads(raw);need(isinstance(v,dict),'JSON shape');return v


def json_hash(p,limit=2<<20):return hash_regular(p,limit)[0]


def read_tsv(p,limit=65536):
    h,n=hash_regular(p,limit);b=p.read_bytes();need(len(b)==n and H(b)==h and b.endswith(b'\n') and b'\r' not in b,'TSV framing');r={}
    for line in b.decode().splitlines():
        k,v=line.split('\t',1);need(k not in r,'duplicate TSV key');r[k]=v
    return r,h


def nonnegative(v):need(type(v) is int and v>=0,'counter');return v


@dataclass(frozen=True)
class Shard:
    source:str
    catalog_pin:str
    part_pin:str
    path:Path
    digest:str
    bytes:int
    documents:int


def full_legi_roster(root,m,catalog_pin):
    """Verify a sealed full-stock candidate projection, not source admission."""
    need(m['schema']=='sml.legi-full-stock-unreviewed-candidates/v1' and
         all(m[k] is False for k in ('source_rights_verified','pii_verified','history_verified','split_assigned','admitted','training_started','archive_extracted','content_exported','near_duplicate_checked')) and
         all(m[k] is True for k in ('contact_screen_performed','exact_body_dedup_performed')),'full LEGI candidate scope')
    version=m['source_version']
    need(type(version) is str and LEGI_VERSION.fullmatch(version),'full LEGI version')
    asof=datetime.strptime(version,'%Y%m%d-%H%M%S').date()
    need(m['as_of']==asof.isoformat() and m['source_url']=='https://echanges.dila.gouv.fr/OPENDATA/LEGI/Freemium_legi_global_'+version+'.tar.gz' and
         m['catalogue_url']==LEGI_CATALOGUE and m['catalogue_licence']=='Licence Ouverte v2.0','full LEGI source identity')
    for key in ('source_archive_sha256','source_receipt_sha256','source_census_sha256','ledger_sha256'):pin(m[key])
    for key in ('source_run_id','run_id'):need(type(m[key]) is str and re.fullmatch(r'[1-9][0-9]{0,20}',m[key]),'full LEGI run identity')
    need(m['run_id']!=m['source_run_id'] and re.fullmatch(r'[0-9a-f]{40}',m['control_sha']),'full LEGI control identity')
    ledger=root/'candidate-ledger.sqlite3'
    fingerprint=hash_regular(ledger,MAX_META);need(fingerprint[0]==m['ledger_sha256'],'full LEGI ledger pin')
    need(not any((root/('candidate-ledger.sqlite3'+suffix)).exists() for suffix in ('-wal','-shm','-journal')),'full LEGI unsealed ledger')
    expected=nonnegative(m['counts']['selected']);expected_bytes=nonnegative(m['counts']['selected_utf8_bytes'])
    need(0<expected<=MAX_DOCS and 0<expected_bytes<=MAX_BYTES,'full LEGI source envelope')
    docs=nonnegative(m['candidate_documents']);body_bytes=nonnegative(m['candidate_body_bytes'])
    need(0<docs<=expected and 0<body_bytes<=expected_bytes,'full LEGI selected envelope')
    statuses={'ELIGIBLE_UNREVIEWED','EXACT_DUPLICATE_ALIAS','AMBIGUOUS_CURRENT_REVIEW','CONTACT_REVIEW','NATIVE_SIZE_REVIEW','NATIVE_SHORT_REVIEW','PROVENANCE_REVIEW'}
    with sqlite3.connect(ledger.as_uri()+'?mode=ro&immutable=1',uri=True) as db:
        db.execute('PRAGMA trusted_schema=OFF');db.execute('PRAGMA query_only=ON')
        db.execute('PRAGMA cache_size=-16384');db.execute('PRAGMA temp_store=FILE')
        need(db.execute('PRAGMA quick_check').fetchall()==[('ok',)],'full LEGI ledger integrity')
        need(dict(db.execute("SELECT name,type FROM sqlite_master WHERE name IN ('staged','stage_progress')"))=={'staged':'table','stage_progress':'table'},'full LEGI ledger tables')
        progress=db.execute('SELECT archive_sha,members,selected,complete FROM stage_progress').fetchall()
        need(len(progress)==1 and progress[0][0]==m['source_archive_sha256'] and type(progress[0][1]) is int and progress[0][1]>=expected and progress[0][2:]==(expected,1),'full LEGI stage checkpoint')
        columns='id,family,component,state,starts,ends,body_sha,body_bytes,number,status,body,source_member_sha,representative'
        need([v[1] for v in db.execute('PRAGMA table_info(staged)')]==columns.split(','),'full LEGI ledger columns')
        need(db.execute('SELECT count(*),count(DISTINCT id) FROM staged').fetchone()==(expected,expected),'full LEGI ledger unique identities')
        counts=Counter();total=0;parents={};components={};previous=None;first=None;first_n=None;representative=None
        def find(a):
            p=parents.setdefault(a,a)
            while p!=parents[p]:p=parents[p]
            while a!=p:
                old=a;a=parents[a];parents[old]=p
            return p
        for row in db.execute('SELECT id,family,component,state,starts,ends,body_sha,body_bytes,number,status,typeof(body),source_member_sha,representative FROM staged ORDER BY body_sha,id'):
            ident,family,component,state,start,end,digest,n,number,status,body_type,rawsha,rep=row
            need(LEGI_ARTICLE.fullmatch(ident) and LEGI_FAMILY.fullmatch(family) and LEGI_FAMILY.fullmatch(component) and
                 state in ('VIGUEUR','MODIFIE') and legi_date(start)<=asof<legi_date(end) and status in statuses and
                 type(n) is int and 0<n<=8<<20 and type(number) is str,'full LEGI ledger row')
            pin(digest);pin(rawsha);total+=n;counts[status]+=1
            find(family);need(components.setdefault(family,component)==component,'full LEGI family component')
            if digest!=previous:previous=digest;first=family;first_n=n;representative=None
            else:
                need(n==first_n,'full LEGI duplicate length')
                a,b=find(first),find(family)
                if a!=b:parents[max(a,b)]=min(a,b)
            if status in ('ELIGIBLE_UNREVIEWED','EXACT_DUPLICATE_ALIAS'):
                need(128<=n<=256<<10,'full LEGI native body cap')
                if representative is None:
                    need(status=='ELIGIBLE_UNREVIEWED' and rep==ident and body_type=='text','full LEGI representative')
                    representative=ident
                else:need(status=='EXACT_DUPLICATE_ALIAS' and rep==representative and body_type=='null','full LEGI alias')
            else:
                need(body_type=='null' and rep is None,'full LEGI quarantined row body')
                if status=='NATIVE_SHORT_REVIEW':need(n<128,'full LEGI short disposition')
                if status=='NATIVE_SIZE_REVIEW':need(n>256<<10,'full LEGI size disposition')
        need(sum(counts.values())==expected and total==expected_bytes and dict(counts)==m['dispositions'] and counts['ELIGIBLE_UNREVIEWED']==docs,'full LEGI ledger totals')
        need(all(find(f)==c for f,c in components.items()),'full LEGI component closure')
        sizes=Counter(components.values());need(len(sizes)==m['family_components'] and max(sizes.values())==m['largest_component_families'],'full LEGI component census')
        largest=db.execute("SELECT count(*) FROM staged WHERE status='ELIGIBLE_UNREVIEWED' GROUP BY component ORDER BY count(*) DESC LIMIT 1").fetchone()
        need(largest is not None and largest[0]==m['largest_candidate_component_documents'],'full LEGI candidate component census')
        selected=iter(db.execute(f"SELECT {columns} FROM staged WHERE status='ELIGIBLE_UNREVIEWED' ORDER BY id"))
        result=[];seen_docs=0;seen_bytes=0
        need(type(m['shards']) is list and 0<len(m['shards'])<=MAX_SHARDS,'full LEGI shard envelope')
        for k,sh in enumerate(m['shards']):
            name=f'candidate-{k:05}.jsonl';path=root/name
            need(sh['name']==name and type(sh['documents']) is int and 0<sh['documents']<=800,'full LEGI shard identity')
            digest,n=hash_regular(path,4<<20);raw=path.read_bytes()
            need(digest==pin(sh['sha256'])==H(raw) and n==sh['bytes']==len(raw) and raw.endswith(b'\n'),'full LEGI shard pin')
            lines=raw.splitlines();need(len(lines)==sh['documents'],'full LEGI shard count')
            for line in lines:
                ident,body,_=one_record(line);doc=json.loads(line);row=next(selected,None)
                need(row is not None,'full LEGI excess rows')
                i,f,c,state,start,end,body_sha,bn,number,status,text,member,rep=row
                need(ident=='legi-'+i and len(body)==bn and H(body)==body_sha and body==text.encode('utf-8'),'full LEGI body binding')
                meta=doc['metadata']
                expected_meta={'source':'dila-legi','revision':m['source_archive_sha256'],'url':m['source_url'],
                    'title':f'Article {i} {number} ({state}; {start} to {end}, as of {asof})',
                    'creator':'Direction de l’information légale et administrative (DILA)','author_group':'dila','source_family':'legi-'+f,
                    'translation_group':'legi-component-'+c,'language':'fr','domain':'legal-versioned-candidate','license':'Etalab-Open-License',
                    'valid_from':start,'valid_until_exclusive':end,'as_of':str(asof),'article_state':state,'source_catalog_url':LEGI_CATALOGUE}
                need(meta==expected_meta and set(doc)=={'id','text','media','metadata'},'full LEGI metadata binding')
                seen_docs+=1;seen_bytes+=bn
            result.append(Shard('legi-full-stock',catalog_pin,catalog_pin,path,digest,n,sh['documents']))
        need(next(selected,None) is None and (seen_docs,seen_bytes)==(docs,body_bytes),'full LEGI candidate coverage')
    need(hash_regular(ledger,MAX_META)==fingerprint,'full LEGI ledger drift')
    return result,body_bytes


def roster_parts(kind,root,catalog,catalog_pin):
    private(root,True);m=json_pinned(catalog,catalog_pin,4<<20);result=[]
    if kind=='science':
        need(m['schema']=='sml.science-candidate-catalog/v1' and m['admitted'] is False and m['training_started'] is False and m['source_rights_verified'] is False,'science source scope')
        parts=m['parts'];need(len(parts)==48,'complete science part roster')
        expected_docs=nonnegative(m['counts'].get('candidate_documents',0));expected_body=nonnegative(m['counts'].get('candidate_body_bytes',0))
        for i,v in enumerate(parts,1):
            name=f'part-{i:03}';need(v['path']==name,'science part order');p=root/name;private(p,True);rp=v['receipt_sha256'];r=json_pinned(p/'receipt.json',rp)
            need(r['schema']=='sml.french-science-open-candidate-part/v1' and r['source_name']==f'french_open_science_{i:03}.parquet' and r['global_metadata_index_sha256']==m['index_sha256'] and r['admitted'] is False and r['training_started'] is False and r['rights_review_minted'] is False,'science part identity')
            for k,sh in enumerate(r['shards']):
                n=f'candidate-{k:05}.jsonl';need(sh['name']==n,'science shard order');result.append(Shard(kind,catalog_pin,rp,p/n,pin(sh['sha256']),nonnegative(sh['bytes']),nonnegative(sh['documents'])))
            need(sum(x['documents'] for x in r['shards'])==r['counts'].get('candidate_documents',0),'science shard total')
    elif kind=='dgt':
        receipt=verify_dgt(catalog,catalog_pin,True);need(receipt['admitted'] is False and receipt['training_started'] is False and receipt['next_block']==174023 and receipt['counts']['rows']==4900254,'DGT whole source scope')
        expected_docs=nonnegative(receipt['counts']['staged_documents']);expected_body=nonnegative(receipt['counts']['clean_body_bytes'])
        parts=m['windows'];need(len(parts)>0 and len(parts)<=32,'DGT part roster')
        for i,v in enumerate(parts):
            p=Path(v['path']);need(p==root/f'window-{i:03}','DGT path scope');private(p,True);rp=v['receipt_sha256'];r=json_pinned(p/'receipt.json',rp)
            for k,sh in enumerate(r['shards']):
                n=f'dgt-{k:05}.jsonl';need(sh['name']==n,'DGT shard order');result.append(Shard(kind,catalog_pin,rp,p/n,pin(sh['sha256']),nonnegative(sh['bytes']),nonnegative(sh['documents'])))
    elif kind=='legi-full-stock':
        return full_legi_roster(root,m,catalog_pin)
    elif kind=='legi-versioned':
        need(m['schema']==LEGI_SCHEMA and all(m[k] is False for k in ('rights_verified','pii_verified','history_verified','admitted','training_started')),'LEGI candidate scope')
        v=m['source_version'];need(type(v) is str and LEGI_VERSION.fullmatch(v) and m['source_url']==LEGI_SOURCE.format(v) and m['catalogue_url']==LEGI_CATALOGUE and m['catalogue_licence']=='Licence Ouverte / Open Licence','LEGI source identity')
        asof=datetime.strptime(v,'%Y%m%d-%H%M%S').date();need(m['as_of']==asof.isoformat(),'LEGI as-of mismatch');pin(m['source_receipt_sha256']);pin(m['source_archive_sha256'])
        lp=root/'source-ledger.jsonl';lh,ln=hash_regular(lp,2<<20);raw=lp.read_bytes();need(lh==m['ledger_sha256']==H(raw) and len(raw)==ln and raw.endswith(b'\n'),'LEGI source ledger binding')
        ledger={};counts=Counter();expected_body=0;selected={}
        allowed={'future','expired','as_of_candidate','short_body','contact_pattern','ambiguous_current_versions'}
        for line in raw.splitlines():
            x=json.loads(line);ident=x['id'];family=x['family'];st=x['status'];start=legi_date(x['valid_from']);end=legi_date(x['valid_until_exclusive'])
            need(LEGI_ARTICLE.fullmatch(ident) and LEGI_FAMILY.fullmatch(family) and ident not in ledger and st in allowed and x['as_of']==m['as_of'] and start<end,'LEGI ledger identity')
            need(x['state'] in ('VIGUEUR','MODIFIE') and ((asof<start and st=='future') or (asof>=end and st=='expired') or (start<=asof<end and st not in ('future','expired'))),'LEGI temporal disposition')
            pin(x['body_sha256']);pin(x['source_member_sha256']);need(type(x['body_bytes']) is int and 0<x['body_bytes']<=256<<10,'LEGI body bounds');ledger[ident]=x;counts[st]+=1
            if st=='as_of_candidate':selected['legi-'+ident]=x;expected_body+=x['body_bytes']
        expected_docs=len(selected);need(len(ledger)==m['census']['versioned_articles'] and len({x['family'] for x in ledger.values()})==m['census']['document_families'] and sum(x['body_bytes'] for x in ledger.values())==m['census']['body_bytes'],'LEGI ledger census')
        counts['candidate_body_bytes']=expected_body;need(dict(counts)==m['counts'] and expected_docs==m['candidate_documents'] and expected_body==m['candidate_body_bytes'],'LEGI disposition counts')
        seen=set()
        for k,sh in enumerate(m['shards']):
            name=f'candidate-{k:05}.jsonl';need(sh['name']==name,'LEGI shard order');p=root/name;digest,n=hash_regular(p,4<<20);b=p.read_bytes();need(digest==sh['sha256']==H(b) and n==sh['bytes']==len(b) and b.endswith(b'\n'),'LEGI shard pin')
            lines=b.splitlines();need(len(lines)==sh['documents'],'LEGI shard count')
            for line in lines:
                ident,body,meta=one_record(line);doc=json.loads(line);x=selected.get(ident)
                need(x is not None and ident not in seen and len(body)==x['body_bytes'] and H(body)==x['body_sha256'],'LEGI candidate content binding')
                f=doc['metadata'];need(f['source']=='dila-legi' and f['revision']==m['source_archive_sha256'] and f['url']==m['source_url'] and f['source_family']==f['translation_group']=='legi-'+x['family'] and f['author_group']=='dila' and f['language']=='fr' and f['domain']=='legal-versioned-candidate' and f['license']=='Etalab-Open-License' and all(f[key]==x[key] for key in ('valid_from','valid_until_exclusive','as_of')) and f['article_state']==x['state'],'LEGI candidate metadata binding');seen.add(ident)
            result.append(Shard(kind,catalog_pin,catalog_pin,p,digest,n,nonnegative(sh['documents'])))
        need(seen==set(selected) and 0<expected_docs<=512,'LEGI complete candidate roster')
    elif kind in ('an-debates','an-written-qa'):
        if kind=='an-debates':
            need(m['schema']=='sml.an16-debate-candidate/v1' and m['archive_sha256']==AN16_SHA and m['archive_bytes']==AN16_SIZE and m['counts']['sessions']==AN16_MEMBERS,'exact debate source')
            need(all(m[k] is False for k in ('source_rights_verified','pii_verified','history_verified','admitted','training_started')),'debate candidate scope')
            expected_docs=nonnegative(m['counts']['candidate_documents'])
            ledger='paragraph-ledger.jsonl'
        else:
            need(m['schema']=='sml.an-written-qa-candidates/v1' and m['sources']==[{'edition':n,'url':s[0],'catalog_url':s[1],'last_update':s[2],'archive_bytes':s[3],'archive_sha256':s[5]} for n,s in sorted(AN_QA_SOURCES.items())] and m['counts']['source_records']==sum(s[6] for s in AN_QA_SOURCES.values()),'exact written QA source')
            need(all(m[k] is False for k in ('rights_verified','pii_verified','history_verified','truth_verified','admitted','training_started')),'QA candidate scope')
            expected_docs=nonnegative(m['counts']['candidate'])
            ledger='ledger.jsonl'
        expected_body=nonnegative(m['counts']['candidate_body_bytes'])
        need(hash_regular(root/ledger,128<<20)[0]==pin(m['ledger_sha256']),'source ledger digest')
        for k,sh in enumerate(m['shards']):
            name=f'candidate-{k:05}.jsonl';need(sh['name']==name,'parliament shard order')
            result.append(Shard(kind,catalog_pin,catalog_pin,root/name,pin(sh['sha256']),nonnegative(sh['bytes']),nonnegative(sh['documents'])))
    else:raise ValueError('unknown source catalog')
    need(sum(s.documents for s in result)==expected_docs,'candidate roster count');return result,expected_body


def exact_source_projection(s):
    digest,n=hash_regular(s.path,4<<20);need(digest==s.digest and n==s.bytes,'source projection pin');raw=s.path.read_bytes();need(len(raw)==n and H(raw)==digest and raw.endswith(b'\n'),'source projection framing')
    rows={};total=0
    for line in raw.splitlines():
        ident,body,m=one_record(line);need(ident not in rows,'source duplicate identity');total+=len(body);rows[ident]='\t'.join((ident,f'documents/{ident}.txt',str(len(body)),H(body),*m))
    need(len(rows)==s.documents,'source projection count');encoded=(R0_HEADER+'\n'+'\n'.join(rows[k] for k in sorted(rows))+'\n').encode();return H(encoded),total

def read_candidates(root,expected_rows):
    p=root/'candidates.tsv';digest,n=hash_regular(p,16<<20);raw=p.read_bytes();need(H(raw)==digest and len(raw)==n and raw.endswith(b'\n') and b'\r' not in raw,'candidate table framing');lines=raw.decode().splitlines();need(lines[0]==R0_HEADER and len(lines)-1==expected_rows,'candidate row roster');body_bytes=0;ids=set();paths=set()
    for line in lines[1:]:
        fields=line.split('\t');need(len(fields)==15,'candidate shape');id=fields[0];rel=fields[1];need(re.fullmatch(r'[A-Za-z0-9_.-]{1,128}',id) and id not in {'.','..'} and rel==f'documents/{id}.txt' and id not in ids and rel not in paths,'candidate identity');ids.add(id);paths.add(rel);size=int(fields[2]);actual,count=hash_regular(root/rel,256<<10);need(actual==pin(fields[3]) and count==size,'body identity');body_bytes+=size
    need({str(p.relative_to(root)) for p in (root/'documents').iterdir()}==paths,'body roster')
    a_path=root/'adapter-receipt.json';receipt=json_pinned(a_path,json_hash(a_path));need(receipt['schema']=='SML_DATATROVE_BRIDGE_R0' and receipt['candidate_sha256']==digest and receipt['records']==expected_rows and receipt['rights_review_minted'] is False and receipt['admitted'] is False,'R0 receipt scope')
    review='row_sha256\t'+R0_HEADER+'\n'+''.join(H(row.encode())+'\t'+row+'\n' for row in lines[1:]);rp=root/'review-request.tsv';rh,rn=hash_regular(rp,16<<20);need(rh==H(review.encode()) and rn==len(review.encode()),'review request source binding')
    row_bindings={f[0]:(H(row.encode()),f[3],f[12]) for row in lines[1:] for f in [row.split('\t')]}
    return digest,n,body_bytes,receipt,row_bindings


def validate_batch(part,s,index_sha,lid_sha):
    private(part,True);r_path=part/'receipt.json';r=json_pinned(r_path,json_hash(r_path));need(r['schema']=='sml.native-candidate-batch/v1' and r['source']==s.source and r['source_catalog_sha256']==s.catalog_pin and r['source_part_sha256']==s.part_pin and r['source_shard_sha256']==s.digest and r['source_documents']==s.documents and r['source_shard_bytes']==s.bytes and r['index_binary_sha256']==index_sha and r['lid_binary_sha256']==lid_sha and all(r[k] is False for k in ('admitted','training_started','rights_verified','history_verified','technical_domain_verified')),'batch receipt scope')
    cpin,meta,body,ar,row_bindings=read_candidates(part/'r0',s.documents);projection,source_body=exact_source_projection(s);need(projection==cpin and source_body==body and ar['input_shards']==[s.digest] and cpin==r['candidate_sha256'] and body==r['body_bytes'] and meta==r['candidate_metadata_bytes'],'candidate receipt binding')
    idx,ip=read_tsv(part/'index'/'receipt.tsv');segment,size=hash_regular(part/'index'/'index.bin',16<<20);need(idx['schema']=='SML_CORPUS_INDEX_SEGMENT_R1' and idx['source_kind']=='native_r0_candidates_unreviewed' and idx['source_sha256']==cpin and idx['segment_sha256']==segment==r['index_sha256'] and int(idx['records'])==s.documents and int(idx['postings'])==6*s.documents and size==40+97*6*s.documents and int(idx['verified_body_bytes'])==body and idx['admitted']=='false' and ip==r['index_receipt_sha256'],'native index receipt binding')
    lang,lp=read_tsv(part/'lang'/'receipt.tsv');oh,_=hash_regular(part/'lang'/'observations.tsv',16<<20);need(lang['schema']=='SML_CORPUS_LANGUAGE_OBSERVATION_R3' and lang['input_sha256']==cpin and lang['observations_sha256']==oh==r['language_observations_sha256'] and int(lang['documents'])==s.documents and int(lang['body_bytes'])==body and int(lang['matched'])+int(lang['refused'])==s.documents and all(lang[k]=='false' for k in ('rights_admitted','domain_admitted','split_admitted','training_started')) and lp==r['language_receipt_sha256'],'native language receipt binding')
    need(hash_regular(part/'lang'/'policy.txt',65536)[0]==lang['policy_sha256'],'language policy pin');expected_header='document\trow_sha256\tbody_sha256\tdeclared_language\traw_verdict\traw_confidence\tguarded_verdict\tprose_words\tcode_lines\tstatus';lines=(part/'lang'/'observations.tsv').read_text().splitlines();need(lines[0]==expected_header and len(lines)-1==s.documents,'language observation row count');seen=set();matched=0
    for line in lines[1:]:
        f=line.split('\t');need(len(f)==10 and f[0] not in seen and row_bindings.get(f[0])==tuple(f[1:4]),'language observation binding');seen.add(f[0]);agreement=(f[3]=='fr' and f[6]=='Fr') or (f[3]=='en' and f[6]=='En');need(f[9]==('LANGUAGE_MATCH_PENDING_RIGHTS_AND_DOMAIN' if agreement else 'LANGUAGE_ABSTAIN_OR_MISMATCH'),'language observation status');matched+=agreement
    need(matched==int(lang['matched'])==r['matched'],'language observation accounting')
    return r,H(r_path.read_bytes())


def verify_native_replay(part,s,index,lid,index_pin,lid_pin,r):
    """Cold resume cannot trust a self-consistent set of repinned receipts.

    Re-execute both pinned native programs on the independently verified R0
    projection in a private scratch directory. Compare every produced file,
    including the policy, before treating the prior batch as reusable. Never
    overwrite retained evidence. This explicitly charges native replay work.
    """
    need(hash_regular(index,1<<30,False)[0]==index_pin and hash_regular(lid,1<<30,False)[0]==lid_pin,'native binary drift')
    with tempfile.TemporaryDirectory(prefix='.native-candidate-replay-',dir=part.parent) as tmp:
        stage=Path(tmp)
        for binary,op,subdir in ((index,'build-candidates','index'),(lid,'check','lang')):
            subprocess.run([str(binary),op,str(part/'r0'),r['candidate_sha256'],str(stage/subdir),str(s.documents),str(r['body_bytes'])],check=True,timeout=120)
        for subdir,files in [('index',('index.bin','receipt.tsv')),('lang',('observations.tsv','policy.txt','receipt.tsv'))]:
            need({x.name for x in (stage/subdir).iterdir()}==set(files) and {x.name for x in (part/subdir).iterdir()}==set(files),'native replay file roster')
            for name in files:
                need(hash_regular(stage/subdir/name,16<<20)==hash_regular(part/subdir/name,16<<20),'native replay mismatch: '+subdir+'/'+name)
    need(hash_regular(index,1<<30,False)[0]==index_pin and hash_regular(lid,1<<30,False)[0]==lid_pin,'native binary drift after replay')


def prepare_one(part,s,index,lid,index_pin,lid_pin):
    need(0<s.bytes<=4<<20 and 0<s.documents<=800,'source shard cap');digest,n=hash_regular(s.path,4<<20);need(digest==s.digest and n==s.bytes,'source shard pin')
    if part.exists() or part.is_symlink():
        prior=validate_batch(part,s,index_pin,lid_pin)
        verify_native_replay(part,s,index,lid,index_pin,lid_pin,prior[0])
        need(validate_batch(part,s,index_pin,lid_pin)==prior,'retained batch drift during replay')
        return prior
    stage=Path(tempfile.mkdtemp(prefix='.native-candidate-batch-',dir=part.parent));stage.chmod(0o700)
    export([(s.path,s.digest)],stage/'r0');cpin,meta,body,ar,_=read_candidates(stage/'r0',s.documents)
    need(ar['input_shards']==[s.digest],'candidate adapter source pin')
    subprocess.run([str(index),'build-candidates',str(stage/'r0'),cpin,str(stage/'index'),str(s.documents),str(body)],check=True,timeout=120)
    subprocess.run([str(lid),'check',str(stage/'r0'),cpin,str(stage/'lang'),str(s.documents),str(body)],check=True,timeout=120)
    idx,ip=read_tsv(stage/'index'/'receipt.tsv');lang,lp=read_tsv(stage/'lang'/'receipt.tsv')
    r={'schema':'sml.native-candidate-batch/v1','source':s.source,'source_catalog_sha256':s.catalog_pin,'source_part_sha256':s.part_pin,'source_shard_sha256':s.digest,'source_shard_bytes':s.bytes,'source_documents':s.documents,'candidate_sha256':cpin,'candidate_metadata_bytes':meta,'body_bytes':body,'index_binary_sha256':index_pin,'lid_binary_sha256':lid_pin,'index_sha256':idx['segment_sha256'],'index_receipt_sha256':ip,'language_observations_sha256':lang['observations_sha256'],'language_receipt_sha256':lp,'matched':int(lang['matched']),'admitted':False,'training_started':False,'rights_verified':False,'history_verified':False,'technical_domain_verified':False}
    with (stage/'receipt.json').open('xb') as f:f.write(canon(r));f.flush();os.fsync(f.fileno())
    validate_batch(stage,s,index_pin,lid_pin)
    need(not part.exists() and not part.is_symlink(),'output appeared');os.rename(stage,part);return validate_batch(part,s,index_pin,lid_pin)


def check_output_envelope(out,roster):
    """Check path and projected inode occupancy before materializing any batch."""
    need(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not any(c in str(out) for c in '\t\r\n'),'output path')
    need(all(not out.is_relative_to(s.path.parent) and not s.path.is_relative_to(out) for s in roster),'source/output overlap')
    need(shutil.disk_usage(out.parent).free>=100*GIB,'workspace headroom')
    # One body file per document plus bounded directory/receipt overhead.
    pending=[s for i,s in enumerate(roster,1) if not (out/f'batch-{i:05}').exists()]
    required=sum(s.documents+20 for s in pending)+1024
    fs=os.statvfs(out.parent)
    if fs.f_files:
        need(fs.f_favail>=required,'insufficient free inodes')
    return required


def add_batch_identities(db,part,expected_docs):
    """Disk-backed exact identity roster, distinct from body/near dedup."""
    raw=(part/'r0'/'candidates.tsv').read_bytes()
    lines=raw.decode().splitlines();need(lines[0]==R0_HEADER and len(lines)-1==expected_docs,'global identity row roster')
    try:
        db.executemany('INSERT INTO identities VALUES (?)',((r.split('\t',1)[0],) for r in lines[1:]))
    except sqlite3.IntegrityError as e:
        raise ValueError('duplicate document identity across source batches') from e


PROFILES={
    'bilingual-base-v1':{'science','dgt'},
    'french-legi-versioned-pilot-v1':{'legi-versioned'},
    'french-legi-full-stock-v1':{'legi-full-stock'},
    'french-parliament-supplement-v1':{'an-debates','an-written-qa'},
    'bilingual-plus-french-parliament-v1':{'science','dgt','an-debates','an-written-qa'}
}


def require_profile(sources,profile):
    need(profile in PROFILES and len(sources)==len(PROFILES[profile]) and {k for k,_,_ in sources}==PROFILES[profile],'complete exact source profile roster')


def prepare_catalog(sources,index,index_pin,lid,lid_pin,out,profile='bilingual-base-v1'):
    os.umask(0o077);need(hash_regular(index,1<<30,False)[0]==pin(index_pin) and hash_regular(lid,1<<30,False)[0]==pin(lid_pin),'native binary identity')
    require_profile(sources,profile)
    sources=sorted(sources,key=lambda item:item[0]);roster=[];expected_body=0
    need(all(not out.is_relative_to(catalog.parent) and not catalog.is_relative_to(out) for _,catalog,_ in sources),'source catalog/output overlap')
    for kind,catalog,cpin in sources:
        parts,n=roster_parts(kind,catalog.parent,catalog,pin(cpin));roster+=parts;expected_body+=n
    docs=sum(x.documents for x in roster);need(0<len(roster)<=MAX_SHARDS and 0<docs<=MAX_DOCS and 0<expected_body<=MAX_BYTES and len({(x.path,x.digest) for x in roster})==len(roster),'source catalog envelope')
    check_output_envelope(out,roster)
    if not out.exists() and not out.is_symlink():out.mkdir(mode=0o700)
    private(out,True);totals=Counter();entries=[]
    # The route must guarantee exclusive ownership of the output. Each batch is
    # an atomic independent stage; any unfinished private temp dir is ignored.
    with tempfile.TemporaryDirectory(prefix='.native-candidate-identities-',dir=out) as temp:
        db=sqlite3.connect(str(Path(temp)/'ids.sqlite'))
        try:
            db.execute('PRAGMA cache_size=-16384')
            db.execute('PRAGMA temp_store=FILE')
            db.execute('CREATE TABLE identities (id TEXT PRIMARY KEY COLLATE BINARY) WITHOUT ROWID')
            for ordinal,s in enumerate(roster,1):
                part=out/f'batch-{ordinal:05}';r,rpin=prepare_one(part,s,index,lid,index_pin,lid_pin)
                add_batch_identities(db,part,s.documents)
                totals.update({'documents':r['source_documents'],'body_bytes':r['body_bytes'],'metadata_bytes':r['candidate_metadata_bytes'],'language_matched':r['matched'],'postings':6*r['source_documents']});need(totals['metadata_bytes']<=MAX_META,'aggregate metadata envelope')
                entries.append({'path':part.name,'receipt_sha256':rpin,'candidate_sha256':r['candidate_sha256'],'index_sha256':r['index_sha256'],'language_observations_sha256':r['language_observations_sha256']})
            need(db.execute('SELECT count(*) FROM identities').fetchone()[0]==docs,'global unique identity count')
            db.commit()
        finally:
            db.close()
    need(totals['documents']==docs and totals['body_bytes']==expected_body,'global preparation accounting')
    capacity={'r1_current_segment_cap':4096,'r1_current_segments_fit':len(entries)<=4096,'r1_current_posting_cap':R1_CAP,'r1_current_postings_fit':totals['postings']<=R1_CAP,'near_current_doc_cap':NEAR_DOC_CAP,'near_current_docs_fit':docs<=NEAR_DOC_CAP,'near_current_metadata_cap':NEAR_META_CAP,'near_current_metadata_fits':totals['metadata_bytes']<=NEAR_META_CAP,'near_current_work_proven':False,'global_document_identities_unique':True,'global_exact_merge_completed':False,'global_near_search_completed':False}
    root_rows=['candidate_root\tcandidate_sha256'];index_rows=['index_path\tindex_sha256\tpostings']
    for entry,sh in zip(entries,roster,strict=True):
        part=out/entry['path'];root_rows.append(f"{part/'r0'}\t{entry['candidate_sha256']}");index_rows.append(f"{part/'index'/'index.bin'}\t{entry['index_sha256']}\t{6*sh.documents}")
    roots_data=('\n'.join(root_rows)+'\n').encode();index_data=('\n'.join(index_rows)+'\n').encode()
    def publish_exact(path,data):
        if path.exists() or path.is_symlink():need(json_hash(path,32<<20)==H(data),'existing catalog differs')
        else:
            with path.open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
    publish_exact(out/'candidate-roots.tsv',roots_data);publish_exact(out/'index-catalog.tsv',index_data)
    report={'schema':'sml.native-candidate-catalog/v1','source_profile':profile,'source_catalogs':[{'kind':k,'sha256':p} for k,_,p in sources],'native_index_sha256':index_pin,'native_language_sha256':lid_pin,'batches':entries,'totals':dict(totals),'capacity':capacity,'candidate_roots_sha256':H(roots_data),'index_catalog_sha256':H(index_data),'rights_verified':False,'history_verified':False,'admitted':False,'training_started':False};data=canon(report);dest=out/'catalog.json';publish_exact(dest,data)
    d=os.open(out,os.O_DIRECTORY|os.O_RDONLY);os.fsync(d);os.close(d)
    return {'catalog_sha256':H(data),'totals':dict(totals),'capacity':capacity,'admitted':False,'training_started':False}


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--source',nargs=3,action='append',required=True,metavar=('KIND','CATALOG','SHA'));p.add_argument('--index',nargs=2,required=True,metavar=('BINARY','SHA'));p.add_argument('--language',nargs=2,required=True,metavar=('BINARY','SHA'));p.add_argument('--out',type=Path,required=True);p.add_argument('--profile',choices=sorted(PROFILES),default='bilingual-base-v1');a=p.parse_args()
    try:print(json.dumps(prepare_catalog([(k,Path(v),s) for k,v,s in a.source],Path(a.index[0]),a.index[1],Path(a.language[0]),a.language[1],a.out,a.profile),sort_keys=True))
    except (ValueError,OSError,KeyError,TypeError,subprocess.SubprocessError) as e:p.exit(2,f'NATIVE_CANDIDATE_CATALOG_REFUSED: {e}\n')
