#!/usr/bin/env python3
"""Predeclared synthetic near-threshold calibration; no real corpus or model.
Run with the already hash-pinned DataTrove 0.11.0 environment.
R0 native equivalence uses lowercase, whitespace and exact 5-word shingles.
"""
import collections, hashlib, importlib.metadata, itertools, json, os, random, struct, subprocess, sys, tempfile, time
from pathlib import Path
from datatrove.data import Document
from datatrove.pipeline.dedup.minhash import MinhashConfig,MinhashDedupSignature,MinhashDedupBuckets
from datatrove.utils.hashing import HashConfig
from datatrove.utils.text import TextNormConfig
from datatrove.utils.word_tokenizers import WordTokenizer
from datatrove_proposals import canonical,sha,freeze,signature_receipt,bucket_receipt,signature_root,expand
assert importlib.metadata.version('datatrove')=='0.11.0'
assert os.environ.get('HF_HUB_OFFLINE')=='1' and os.environ.get('HF_DATASETS_OFFLINE')=='1'
# Predeclared profiles; do not select parameters using the held-back synthetic panel.
PROFILES=(('r0-default',14,8,False),('aligned-14x8',14,8,True),('aligned-32x6',32,6,True))
# 90 exact shingles, chosen shifts straddle 0.8 exactly. Disjoint families.
SHIFTS=(0,5,8,9,10,11,13,22)
NATIVE=Path(sys.argv[1]).resolve() if len(sys.argv)==2 else None
class FixtureTokenizer(WordTokenizer):
    def word_tokenize(self,text):return text.split()
    def sent_tokenize(self,text):return [text]
    def span_tokenize(self,text):return [(0,len(text))]
def letters(n):
    return ''.join(chr(97+(n//(26**k))%26) for k in (3,2,1,0))
def shingle(text):
    words=text.lower().split();return set(zip(*(words[i:] for i in range(5))))
def make(cohort,count,seed):
    docs={};pairs={};prefix='develop' if cohort=='DEV' else 'heldback';serial=0
    def add(a,b,category):
        nonlocal serial
        ids=(f'{prefix}-{serial:05d}-a',f'{prefix}-{serial:05d}-b');serial+=1;docs[ids[0]]=a;docs[ids[1]]=b;pairs[ids]=category
    for shift in SHIFTS:
        for _ in range(count):
            tokens=[prefix+letters(serial)+'word'+letters(k) for k in range(94+shift)]
            add(' '.join(tokens[:94]),' '.join(tokens[shift:shift+94]),f'shift{shift}')
    for variant in ('number','accent','punctuation'):
        for _ in range(count//2):
            tokens=[prefix+letters(serial)+'term'+letters(k) for k in range(94)]
            if variant=='number':a=[t+'123' for t in tokens];b=[t+'456' for t in tokens]
            elif variant=='accent':a=[t+'e' for t in tokens];b=[t+'é' for t in tokens]
            else:a=[t+'-module' for t in tokens];b=[t+'_module' for t in tokens]
            add(' '.join(a),' '.join(b),variant)
    # Deliberately disjoint group: exact 0.818, 0.818, 0.667. An unverified transitive
    # upstream component is not a proof of every pair. Separate from primary pairs.
    seq=[prefix+'bridge'+letters(k) for k in range(28)];ids=[prefix+'-bridge-'+x for x in 'abc']
    for i,k in enumerate(ids):docs[k]=' '.join(seq[2*i:2*i+24])
    # Every primary pair is cross-rank; randomize ordinal within each rank.
    ranks=[[],[],[]]
    for i,(a,b) in enumerate(pairs):ranks[i%3].append(a);ranks[(i+1)%3].append(b)
    for i,k in enumerate(ids):ranks[i].append(k)
    randomizer=random.Random(seed)
    for rank in ranks:randomizer.shuffle(rank)
    return docs,pairs,ranks,ids

def oracle(docs):
    sets={k:shingle(v) for k,v in docs.items()};inverted=collections.defaultdict(list)
    for k,s in sets.items():
        assert len(s)>0
        for x in s:inverted[x].append(k)
    counts=collections.Counter()
    for members in inverted.values():
        for a,b in itertools.combinations(sorted(members),2):counts[(a,b)]+=1
    exact={pair for pair,n in counts.items() if 5*n>=4*(len(sets[pair[0]])+len(sets[pair[1]])-n)}
    return sets,counts,exact

def measure(docs,ranks,profile):
    name,bands,hashes,aligned=profile
    config=MinhashConfig(n_grams=5,num_buckets=bands,hashes_per_bucket=hashes,seed=1,hash_config=HashConfig(precision=64,hash_fc='xxhash'),norm_config=TextNormConfig(remove_punctuation=not aligned,norm_unicode_diacritics=not aligned,norm_numbers=not aligned))
    start=time.monotonic()
    details={'bands':bands,'hashes_per_band':hashes,'seed':1,'n_grams':5,'precision':64,'hash':'xxhash','aligned':aligned,'tokenizer':'fixture-whitespace'}
    frozen=freeze({'datatrove_revision':'9c0691e8a4f7f394046075fcb287875725cd6580','config_sha256':sha(canonical(details)),'reader_sha256':sha(canonical(ranks)),'bands':bands,'hashes_per_band':hashes},[{'rank':r,'shards':[sha(canonical(ids))],'documents':[{'id':k,'record_sha256':sha(canonical({'id':k,'text':docs[k]})),'shard':0} for k in ids]} for r,ids in enumerate(ranks)])
    roster_pin=sha(canonical(frozen));signatures={};sig_receipts={};bucket_buffers={};bucket_receipts={}
    with tempfile.TemporaryDirectory(prefix='sml-minhash-recall-') as td:
        d=Path(td);sig=d/'sig';bucket=d/'bucket';candidate=set();occurrences=0;artifact_hash=hashlib.sha256();sizes=0
        for r,ids in enumerate(ranks):
            MinhashDedupSignature(str(sig),config=config,language=FixtureTokenizer('synthetic'),skip_existing_sigs=False).run(iter(Document(text=docs[k],id=k) for k in ids),rank=r,world_size=len(ranks))
            for k in range(bands):
                f=sig/f'bucket_{k:03}'/f'{r:05}.minhash.sig';buf=f.read_bytes();assert len(buf)==len(ids)*(8*hashes+4);sizes+=len(buf)
                artifact_hash.update(hashlib.sha256(buf).digest());signatures[(k,r)]=buf;sig_receipts[(k,r)]=signature_receipt(roster_pin,k,r,buf,completed=True)
        assert len(list(sig.rglob('*.minhash.sig')))==bands*len(ranks)
        sigroot,_=signature_root(frozen,roster_pin,frozen,signatures,sig_receipts)
        for k in range(bands):MinhashDedupBuckets(str(sig),str(bucket),config=config).run(rank=k,world_size=bands)
        files=sorted(bucket.glob('*.dups'));assert len(files)==bands
        for f in files:
            data=f.read_bytes();assert len(data)%16==0;artifact_hash.update(hashlib.sha256(data).digest());occurrences+=len(data)//16;band=int(f.name.split("_")[0]);bucket_buffers[band]=data;bucket_receipts[band]=bucket_receipt(roster_pin,sigroot,band,data,completed=True)
            for ra,ia,rb,ib in struct.iter_unpack('<4I',data):
                assert ra<len(ranks) and rb<len(ranks) and ia<len(ranks[ra]) and ib<len(ranks[rb]);a=ranks[ra][ia];b=ranks[rb][ib];assert a!=b
                candidate.add(tuple(sorted((a,b))))
        table,receipt=expand(frozen,roster_pin,frozen,signatures,sig_receipts,bucket_buffers,bucket_receipts)
        mapping={native_id(doc):doc for doc in docs};expanded={tuple(sorted(map(mapping.get,line.split('\t')))) for line in table.decode().splitlines()[1:]};assert candidate<=expanded
        assert receipt['unique_proposals']==len(expanded) and receipt['observed_bucket_edges']==occurrences
        return expanded,occurrences,sizes,artifact_hash.hexdigest(),time.monotonic()-start,len(candidate),receipt,table

def native_id(doc_id):return hashlib.sha256(b'SML_CORPUS_INDEX_KEY_V1\0\x00'+doc_id.encode()).hexdigest()
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def native(args,success=True):
    p=subprocess.run([str(NATIVE),*map(str,args)],capture_output=True,text=True,timeout=45)
    assert (p.returncode==0)==success,(p.returncode,p.stdout,p.stderr)
    return p.stdout+p.stderr

def native_prepare(docs,root):
    bodies=root/'bodies';bodies.mkdir();table=root/'metadata.tsv';lines=[]
    for id,text in docs.items():
        x=native_id(id);raw=text.encode();(bodies/(x+'.txt')).write_bytes(raw)
        n=' '.join(text.lower().split()).encode();h=hashlib.sha256(id.encode()).hexdigest();group='group'+h
        lines.append('\t'.join((id,hashlib.sha256(raw).hexdigest(),hashlib.sha256(n).hexdigest(),h,group,group,group))+'\n')
    table.write_text('document\traw_sha256\tnormalized_sha256\tmetadata_sha256\tsource_family\tauthor_group\ttranslation_group\n'+''.join(lines))
    dest=root/'index';native(['build',table,digest(table),dest,len(docs)])
    roles=root/'roles.tsv';roles.write_text('document_sha256\trole\n'+''.join(x+'\tNEW\n' for x in sorted(map(native_id,docs))))
    return dest/'index.bin',roles,bodies

def native_filter(root,prepared,profile,candidate,truth,sets,intersections,proposal_bytes,proposal_receipt):
    index,roles,bodies=prepared;name=profile[0];proposals=root/(name+'-proposals.tsv');filtered=root/(name+'-filtered');rec=root/(name+'-reconciled');ids={native_id(d):d for d in sets}
    mapped=sorted(tuple(sorted(map(native_id,p))) for p in candidate)
    expected=('left_document_sha256\tright_document_sha256\n'+''.join(a+'\t'+b+'\n' for a,b in mapped)).encode('ascii')
    assert proposal_bytes==expected and proposal_receipt['proposals_sha256']==sha(proposal_bytes);proposals.write_bytes(proposal_bytes)
    native(['filter-near',index,digest(index),proposals,digest(proposals),bodies,filtered]);v=filtered/'verified.tsv';r=filtered/'rejected.tsv'
    actual={tuple(sorted(map(ids.get,line.split('\t')))) for line in v.read_text().splitlines()[1:]};assert actual==candidate&truth
    rejected=set()
    for line in r.read_text().splitlines()[1:]:
        a,b,n,total,reason=line.split('\t');pair=tuple(sorted((ids[a],ids[b])));expected=intersections.get(pair,0);assert int(n)==expected and int(total)==len(sets[pair[0]])+len(sets[pair[1]])-expected and reason=='BELOW_EXACT_THRESHOLD';rejected.add(pair)
    assert rejected==candidate-truth
    report=dict(s.split('\t') for s in (filtered/'receipt.tsv').read_text().splitlines());assert report['near_search_complete']=='false' and report['split_admitted']=='false' and int(report['examined'])==len(candidate) and int(report['verified'])==len(actual) and int(report['rejected'])==len(rejected)
    assert report['verified_sha256']==digest(v) and report['rejected_sha256']==digest(r)
    native(['reconcile',index,digest(index),roles,digest(roles),v,digest(v),bodies,rec]);rr=dict(s.split('\t') for s in (rec/'receipt.tsv').read_text().splitlines());assert int(rr['verified_near_pairs'])==len(actual) and rr['split_admitted']=='false'
    # True integrity violations refuse an entire publication, not just a pair.
    if mapped:
        bad=root/(name+'-bad-pin');msg=native(['filter-near',index,digest(index),proposals,'a'*64,bodies,bad],False);assert 'table digest' in msg and not bad.exists()
        first=mapped[0][0];body=bodies/(first+'.txt');old=body.read_bytes();body.write_bytes(old+b'x');bad=root/(name+'-bad-body');msg=native(['filter-near',index,digest(index),proposals,digest(proposals),bodies,bad],False);assert 'raw body pin' in msg and not bad.exists();body.write_bytes(old)
    return {'native_verifier_executed':True,'native_verified_count':len(actual),'native_rejected_count':len(rejected),'native_downstream_reconcile':True,'verified_sha256':digest(v),'rejected_sha256':digest(r)}

def run(cohort,count,seed):
    docs,pairs,ranks,bridge_ids=make(cohort,count,seed);sets,intersections,truth=oracle(docs)
    category_counts=collections.Counter(pairs.values())
    assert all(len(sets[a])==90 and len(sets[b])==90 for a,b in pairs)
    for (a,b),c in pairs.items():
        if c.startswith('shift'):assert intersections.get((a,b),0)==90-int(c[5:])
    assert len(truth)==count*5+2 # shifts 0,5,8,9,10 plus bridge adjacent
    data_sha=hashlib.sha256(json.dumps(docs,sort_keys=True,ensure_ascii=False,separators=(',',':')).encode()).hexdigest()
    temp=tempfile.TemporaryDirectory(prefix="sml-r2-native-") if NATIVE else None
    prepared=native_prepare(docs,Path(temp.name)) if temp else None
    for profile in PROFILES:
        candidate,occurrences,sizes,pin,seconds,raw_count,bridge_receipt,proposal_bytes=measure(docs,ranks,profile);tp=candidate&truth;fp=candidate-truth;fn=truth-candidate
        found=collections.Counter(pairs[p] for p in candidate if p in pairs);per_category={k:{'pairs':n,'candidates':found[k],'exact_positive':sum(p in truth for p,c in pairs.items() if c==k)} for k,n in sorted(category_counts.items())}
        known_pairs=set(pairs);bridge_pairs=set(itertools.combinations(bridge_ids,2));unexpected=candidate-known_pairs-bridge_pairs
        report={'schema':'SML_R2_MINHASH_RECALL_SYNTHETIC','cohort':cohort,'profile':profile[0],'bands':profile[1],'hashes_per_band':profile[2],'documents':len(docs),'ground_truth_positive':len(truth),'candidate_count':len(candidate),'true_candidates':len(tp),'false_candidates':len(fp),'missed_exact_positive':len(fn),'recall':len(tp)/len(truth),'proposal_precision':len(tp)/len(candidate) if candidate else None,'oracle_false_candidates':len(fp),'native_verifier_executed':False,'unexpected_cross_family_candidates':len(unexpected),'bridge_pairs_returned':sorted(p for p in candidate if p in bridge_pairs),'per_category':per_category,'signature_bytes':sizes,'pair_occurrences':occurrences,'raw_chain_unique_pairs':raw_count,'bucket_expansion_unique_pairs':len(candidate),'additional_bucket_pair_occurrences':bridge_receipt['additional_pair_occurrences'],'proposal_receipt_sha256':sha(canonical(bridge_receipt)),'fixture_sha256':data_sha,'signature_and_bucket_sha256':pin,'wall_s':round(seconds,3),'actual_text_language_qualified':False,'training_started':False}
        if prepared:report.update(native_filter(Path(temp.name),prepared,profile,candidate,truth,sets,intersections,proposal_bytes,bridge_receipt))
        print(json.dumps(report,sort_keys=True),flush=True)
        assert len(tp)+len(fn)==len(truth) and len(tp)+len(fp)==len(candidate)
    if temp:temp.cleanup()
run('DEV',32,7941)
run('HELD_BACK_SYNTHETIC',64,8201)
print('SML_R2_MINHASH_RECALL_SYNTHETIC_OK')
