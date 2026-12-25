#!/usr/bin/env python3
"""Offline, pinned OpenAlex metadata triage and lossless bounded prose segmentation.

This is a candidate preparation and language-observation input only. Actual
source-version license and personal-data reviews remain pending; do not train.
"""
import argparse,collections,hashlib,json,os,pathlib,re,shutil,tempfile
FIELDS=frozenset({"Computer Science","Engineering","Chemical Engineering","Materials Science","Physics and Astronomy","Mathematics","Energy","Earth and Planetary Sciences","Environmental Science","Decision Sciences"})
MAX_RECEIPT=2*1024*1024
MAX_BATCH=4*1024*1024
MAX_SHARD=4*1024*1024
MAX_OUTPUT=96*1024*1024
MAX_ROWS=800
H=lambda b:hashlib.sha256(b).hexdigest()
def fail_if(ok,msg):
    if not ok:raise ValueError(msg)
def canon(x):return json.dumps(x,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()
def read(p,pin,cap):
    fail_if(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),'input alias')
    with p.open('rb') as f:b=f.read(cap+1)
    fail_if(0<len(b)<=cap and H(b)==pin,'pinned input size or hash')
    return b
def split(text):
    # Freeze rule before measurement: 512-word target, prefer paragraph/sentence boundary
    # in preceding 128 words, merge a short tail if total remains <=768 words.
    words=list(re.finditer(r'\S+',text))
    if not words:return [text]
    cuts=[0];i=0
    while len(words)-i>768:
        target=i+512;lower=i+384
        j=target
        for k in range(target,lower-1,-1):
            gap=text[words[k-1].end():words[k].start()]
            if '\n\n' in gap or text[words[k-1].start():words[k-1].end()].endswith(('.','?','!')):
                j=k;break
        cuts.append(words[j].start());i=j
    cuts.append(len(text))
    parts=[text[a:b] for a,b in zip(cuts,cuts[1:])]
    fail_if(''.join(parts)==text and all(len(list(re.finditer(r'\S+',x)))<=768 for x in parts),'loss or segment size')
    return parts
def run(stage,receipt_pin,oa,summary_pin,out):
    fail_if(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output alias')
    rec=json.loads(read(stage/'receipt.json',receipt_pin,MAX_RECEIPT))
    summary=json.loads(read(oa/'summary.json',summary_pin,MAX_RECEIPT))
    ledger=read(stage/'source-ledger.jsonl',rec['ledger_sha256'],16*1024*1024)
    source_ids=sorted({r['original_identifier'].rsplit('/',1)[1] for l in ledger.splitlines() if (r:=json.loads(l))['status']=='STAGED_UNREVIEWED'})
    fail_if(len(source_ids)==summary['full_requested'] and all(re.fullmatch(r'W\d+',i) for i in source_ids),'metadata source roster')
    metadata={};unexpected=0;seen_batches=set()
    for b in summary['batch_receipts']:
        i=b['batch'];fail_if(i not in seen_batches and type(i) is int and i>=0,'duplicate metadata batch');seen_batches.add(i)
        expected=set(source_ids[100*i:100*(i+1)]);raw=read(oa/f'batch-{i:02}.json',b['sha256'],MAX_BATCH)
        observed=set();n=0
        for r in json.loads(raw)['results']:
            id=r['id'].rsplit('/',1)[1]
            if id not in expected:n+=1;continue
            fail_if(id not in metadata,'repeated matched source identity');metadata[id]=r;observed.add(id)
        fail_if(len(expected)==b['requested'] and len(observed)==b['matched'] and n==b['unexpected'],'metadata batch coverage mismatch')
        unexpected+=n
    fail_if(len(metadata)==summary['received_exact_ID'] and unexpected==summary['unexpected_returned_IDs_quarantined'],'metadata total mismatch')
    dest=pathlib.Path(tempfile.mkdtemp(prefix='.cc-prose-segment-',dir=out.parent));os.chmod(dest,0o700)
    totals=collections.Counter();shards=[];lines=[];current=0;parents=set();h=hashlib.sha256()
    def flush():
        nonlocal lines,current
        if not lines:return
        b=b''.join(lines);name=f'seg-{len(shards):04}.jsonl'
        with (dest/name).open('xb') as f:f.write(b);f.flush();os.fsync(f.fileno())
        shards.append({'name':name,'sha256':H(b),'bytes':len(b),'documents':len(lines)});lines=[];current=0
    try:
        with (dest/'segments-ledger.jsonl').open('xb') as led:
            for sd in rec['shards']:
                name=sd['name'];fail_if(re.fullmatch(r'cc-\d{4}\.jsonl',name),'invalid shard filename')
                raw=read(stage/name,sd['sha256'],MAX_SHARD);fail_if(len(raw)==sd['bytes'] and len(raw.splitlines())==sd['documents'],'shard count')
                for line in raw.splitlines():
                    d=json.loads(line);pid=d['id'];m=d['metadata'];id=m['url'].rsplit('/',1)[1]
                    fail_if(pid not in parents and id in source_ids,'duplicate or unknown parent');parents.add(pid)
                    totals['original_documents']+=1;totals['original_body_bytes']+=len(d['text'].encode())
                    r=metadata.get(id);loc=(r or {}).get('best_oa_location') or {};field=((r or {}).get('primary_topic') or {}).get('field') or {};field=field.get('display_name')
                    why=None
                    if r is None:why='unmatched_identifier'
                    elif loc.get('license')!='cc-by':why='conflicting_or_unknown_license'
                    elif loc.get('version')!='publishedVersion' or not r.get('doi') or r.get('is_retracted'):why='source_version_or_doi_unverified'
                    elif field not in FIELDS:why='outside_technical_field_profile'
                    row={'parent':pid,'parent_sha256':H(d['text'].encode()),'source_identifier':m['url'],'field':field,'observed_license':loc.get('license'),'observed_version':loc.get('version'),'rights_status':'PENDING_INDEPENDENT_REVIEW','domain_status':'PENDING_INDEPENDENT_REVIEW','status':'WITHHELD'}
                    if why:
                        row['reason']=why;totals[why]+=1
                    else:
                        parts=split(d['text']);prepared=[]
                        for i,text in enumerate(parts):
                            sid=f'{pid}-s{i:04}';b=text.encode();fail_if(0<len(b)<=256*1024,'segment byte bound')
                            # Preserve exact text, including short tails. Language gate may abstain.
                            value={'id':sid,'text':text,'media':[],'metadata':m}
                            data=canon(value)+b'\n';fail_if(len(data)<=MAX_SHARD,'segment record bound');prepared.append((sid,H(b),len(b),data))
                        fail_if(totals['jsonl_bytes']+sum(len(v[3]) for v in prepared)<=MAX_OUTPUT,'aggregate output cap')
                        row['status']='STAGED_SEGMENTS_UNREVIEWED';row['segments']=[]
                        totals['eligible_originals']+=1;totals['eligible_original_body_bytes']+=len(d['text'].encode())
                        for sid,sha,n,b in prepared:
                            if current+len(b)>MAX_SHARD or len(lines)>=MAX_ROWS:flush()
                            lines.append(b);current+=len(b);totals['jsonl_bytes']+=len(b);totals['segment_body_bytes']+=n;totals['segments']+=1;row['segments'].append({'id':sid,'sha256':sha,'bytes':n})
                    b=canon(row)+b'\n';led.write(b);h.update(b)
            led.flush();os.fsync(led.fileno())
        flush()
        fail_if(totals['original_documents']==rec['counts']['staged_documents'] and totals['segment_body_bytes']==totals['eligible_original_body_bytes'] and bool(shards),'incomplete stage or byte loss')
        receipt={'schema':'SML_CANDIDATE_PROSE_SEGMENTS_V1','parent_receipt_sha256':receipt_pin,'metadata_summary_sha256':summary_pin,'technical_fields':sorted(FIELDS),'policy':'512 word target, 768 max, 384 lower preferred; exact concatenation; metadata-only triage; no language threshold adjustment','counts':dict(totals),'shards':shards,'ledger_sha256':h.hexdigest(),'rights_review_minted':False,'admitted':False,'training_started':False}
        (dest/'receipt.json').write_bytes(canon(receipt)+b'\n');fail_if(not out.exists() and not out.is_symlink(),'output appeared');os.rename(dest,out);print(json.dumps(receipt['counts'],sort_keys=True))
    except Exception:shutil.rmtree(dest,ignore_errors=True);raise
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('stage',type=pathlib.Path);p.add_argument('receipt_pin');p.add_argument('metadata',type=pathlib.Path);p.add_argument('summary_pin');p.add_argument('out',type=pathlib.Path);a=p.parse_args()
    try:run(a.stage,a.receipt_pin,a.metadata,a.summary_pin,a.out)
    except (ValueError,OSError) as e:p.exit(2,f'PROSE_SEGMENTS_REFUSED: {e}\n')
