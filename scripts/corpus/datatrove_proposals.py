#!/usr/bin/env python3
"""Bounded DataTrove R2 signature/bucket bridge to native exact proposals.

Only the pinned 64-bit, one-worker-per-band, no-external-index contract is
supported. Actual worker completion must be independently observed. A missing
or mismatched bucket never becomes an empty bucket or a clean split.
"""
import collections, hashlib, itertools, json, re, struct
MAX_RANKS=32
MAX_DOCUMENTS=4096
MAX_BANDS=32
MAX_HASHES=8
MAX_UNIQUE_PAIRS=4096
MAX_PAIR_OCCURRENCES=200000
TOKEN=re.compile(r'[A-Za-z0-9_.-]{1,128}\Z')
PIN=re.compile(r'[0-9a-f]{64}\Z')
REV='9c0691e8a4f7f394046075fcb287875725cd6580'
HEADER=b'left_document_sha256\tright_document_sha256\n'

def canonical(x):return json.dumps(x,ensure_ascii=True,sort_keys=True,separators=(',',':'),allow_nan=False).encode('ascii')
def sha(x):return hashlib.sha256(x).hexdigest()
def need(condition,message):
    if not condition:raise ValueError(message)
def pin(x):return type(x) is str and PIN.fullmatch(x) and x!='0'*64
def native_id(doc_id):return sha(b'SML_CORPUS_INDEX_KEY_V1\0\x00'+doc_id.encode('ascii'))

def freeze(config,ranks):
    need(type(config) is dict and set(config)=={'datatrove_revision','config_sha256','reader_sha256','bands','hashes_per_band'},'config shape')
    need(config['datatrove_revision']==REV and pin(config['config_sha256']) and pin(config['reader_sha256']),'config pin')
    need(type(config['bands']) is int and 1<=config['bands']<=MAX_BANDS and type(config['hashes_per_band']) is int and 1<=config['hashes_per_band']<=MAX_HASHES,'configuration bounds')
    need(type(ranks) is list and 1<=len(ranks)<=MAX_RANKS,'rank bound');ids=set()
    for i,rank in enumerate(ranks):
        need(type(rank) is dict and set(rank)=={'rank','shards','documents'} and type(rank['rank']) is int and rank['rank']==i,'rank order/shape')
        need(type(rank['shards']) is list and 1<=len(rank['shards'])<=MAX_DOCUMENTS and all(pin(s) for s in rank['shards']),'shard pins')
        need(type(rank['documents']) is list,'rank roster shape')
        for doc in rank['documents']:
            need(type(doc) is dict and set(doc)=={'id','record_sha256','shard'},'document shape')
            need(type(doc['id']) is str and TOKEN.fullmatch(doc['id']) and doc['id'] not in ('.','..') and doc['id'] not in ids and pin(doc['record_sha256']) and type(doc['shard']) is int and 0<=doc['shard']<len(rank['shards']),'document identity')
            ids.add(doc['id']);need(len(ids)<=MAX_DOCUMENTS,'document bound')
    need(bool(ids),'empty roster')
    return {'schema':'SML_DATATROVE_PROPOSAL_ROSTER_R2','config':config,'ranks':ranks}

def signature_receipt(roster_pin,band,rank,raw,*,completed):
    need(completed is True and pin(roster_pin) and type(band) is int and type(rank) is int and type(raw) is bytes,'incomplete signature')
    return {'schema':'SML_DATATROVE_PROPOSAL_SIGNATURE_R2','roster_sha256':roster_pin,'band':band,'rank':rank,'signature_sha256':sha(raw),'bytes':len(raw),'completed':True}

def bucket_receipt(roster_pin,signature_root,band,raw,*,completed):
    need(completed is True and pin(roster_pin) and pin(signature_root) and type(band) is int and type(raw) is bytes and len(raw)%16==0,'incomplete bucket')
    return {'schema':'SML_DATATROVE_PROPOSAL_BUCKET_R2','roster_sha256':roster_pin,'signature_root_sha256':signature_root,'band':band,'bucket_sha256':sha(raw),'edges':len(raw)//16,'completed':True}

def signature_root(expected,roster_pin,observed,signatures,receipts):
    need(expected==freeze(expected['config'],expected['ranks']) and expected==observed and roster_pin==sha(canonical(expected)),'changed roster or pin')
    bands=expected['config']['bands'];hashes=expected['config']['hashes_per_band'];ranks=expected['ranks'];domain={(band,r) for band in range(bands) for r in range(len(ranks))}
    need(set(signatures)==domain and set(receipts)==domain and all(type(b) is int and type(r) is int for m in (signatures,receipts) for b,r in m),'missing/extra signature artifact')
    groups={};receipt_rows=[]
    for band in range(bands):
        buckets=collections.defaultdict(list)
        for r,rank in enumerate(ranks):
            key=(band,r);raw=signatures[key];need(receipts[key]==signature_receipt(roster_pin,band,r,raw,completed=True) and receipts[key]['completed'] is True and type(receipts[key]['band']) is int and type(receipts[key]['rank']) is int,'signature receipt mismatch');receipt_rows.append(receipts[key])
            need(len(raw)==(8*hashes+4)*len(rank['documents']),'signature length');rows=list(struct.iter_unpack('<'+'Q'*hashes+'I',raw))
            need(rows==sorted(rows) and {x[-1] for x in rows}==set(range(len(rank['documents']))) and all(all(h<(1<<61)-1 for h in row[:-1]) for row in rows),'signature ordinals/order')
            for row in rows:buckets[row[:-1]].append((r,row[-1]))
        groups[band]=buckets
    return sha(canonical(receipt_rows)),groups

def expand(expected,roster_pin,observed,signatures,sig_receipts,buckets,bucket_receipts):
    sr,groups=signature_root(expected,roster_pin,observed,signatures,sig_receipts);domain=set(range(expected['config']['bands']));need(set(buckets)==domain and set(bucket_receipts)==domain and all(type(k) is int for m in (buckets,bucket_receipts) for k in m),'missing/extra bucket artifact')
    native_pairs=set();pair_work=0;observed_edges=0;new_pairs=0;receipts=[]
    for band in sorted(domain):
        raw=buckets[band];need(bucket_receipts[band]==bucket_receipt(roster_pin,sr,band,raw,completed=True) and bucket_receipts[band]['completed'] is True and type(bucket_receipts[band]['band']) is int,'bucket receipt mismatch');receipts.append(bucket_receipts[band])
        members=groups[band];index={doc:key for key,docs in members.items() for doc in docs};edges=collections.defaultdict(list)
        for ra,ia,rb,ib in struct.iter_unpack('<4I',raw):
            a=(ra,ia);b=(rb,ib);need(a in index and b in index and a!=b and index[a]==index[b],'bucket invalid endpoint or noncollision')
            edges[index[a]].append(tuple(sorted((a,b))))
        for key,docs in members.items():
            n=len(docs);emitted=edges.get(key,[]);need(len(emitted)==n-1 and len(set(emitted))==len(emitted),'bucket incomplete or duplicate chain')
            # DataTrove stores a chain (n-1 edges), not all colliding combinations.
            # Verify the observed chain spans the full group before expanding.
            neighbors=collections.defaultdict(list)
            for a,b in emitted:neighbors[a].append(b);neighbors[b].append(a)
            seen={docs[0]};stack=[docs[0]]
            while stack:
                for b in neighbors[stack.pop()]:
                    if b not in seen:seen.add(b);stack.append(b)
            need(len(seen)==n,'bucket disconnected chain');observed_edges+=len(emitted)
            pair_work+=n*(n-1)//2;need(pair_work<=MAX_PAIR_OCCURRENCES,'pair expansion work cap')
            original=lambda p:native_id(expected['ranks'][p[0]]['documents'][p[1]]['id'])
            emitted_native={tuple(sorted((original(a),original(b)))) for a,b in emitted}
            for a,b in itertools.combinations(sorted(map(original,docs)),2):
                value=(a,b);need(a!=b,'colliding native identity');native_pairs.add(value)
                need(len(native_pairs)<=MAX_UNIQUE_PAIRS,'pair expansion unique cap')
                if value not in emitted_native:new_pairs+=1
    table=HEADER+b''.join((a+'\t'+b+'\n').encode('ascii') for a,b in sorted(native_pairs))
    return table,{'schema':'SML_DATATROVE_PROPOSALS_R2','roster_sha256':roster_pin,'signature_root_sha256':sr,'bucket_root_sha256':sha(canonical(receipts)),'proposals_sha256':sha(table),'observed_bucket_edges':observed_edges,'expanded_pair_occurrences':pair_work,'additional_pair_occurrences':new_pairs,'unique_proposals':len(native_pairs),'near_search_complete':False,'admitted':False}
