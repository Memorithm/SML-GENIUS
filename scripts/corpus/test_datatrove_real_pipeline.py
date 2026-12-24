#!/usr/bin/env python3
"""Pinned DataTrove 0.11.0 four-stage local synthetic qualification.

Uses a fixture-only tokenizer, not a FR/EN language classifier. No collection,
model download, HF token, paid compute or training. The native oracle receives
ALL source records including removed aliases so provenance is not lost.
"""
import csv
import os
import signal
import importlib.metadata
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from datatrove.pipeline.dedup.minhash import (
    MinhashConfig, MinhashDedupSignature, MinhashDedupBuckets,
    MinhashDedupCluster, MinhashDedupFilter,
)
from datatrove.pipeline.readers.jsonl import JsonlReader
from datatrove.pipeline.writers.jsonl import JsonlWriter
from datatrove.utils.hashing import HashConfig
from datatrove.utils.word_tokenizers import WordTokenizer
from datatrove_export_adapter import FIELDS
from datatrove_rank_guard import canonical,digest,roster,make_receipt,verify_filter,verify_roster
from cluster_lineage import verify_cluster_lineage,make_cluster_receipt

REVISION='9c0691e8a4f7f394046075fcb287875725cd6580'
RANKS=3
BUCKETS=14
ROWS=12

class FixtureWordTokenizer(WordTokenizer):
    """Deterministic whitespace tokens for these artificial fixture texts only."""
    def word_tokenize(self,text): return text.split()
    def sent_tokenize(self,text): return [text]
    def span_tokenize(self,text): return [(0,len(text))]


def require(ok,message):
    if not ok: raise ValueError(message)


def hfile(p):return digest(p.read_bytes())

def command(args):
    p=subprocess.run([str(x) for x in args],capture_output=True,text=True,timeout=30)
    require(p.returncode==0,p.stdout+p.stderr)
    return p.stdout+p.stderr


def record_identity(doc, shard):
    return {'id':doc.id,'shard':shard,'record_sha256':digest(canonical({
        'id':doc.id,'body_sha256':digest(doc.text.encode('utf-8')),
        'metadata':{k:doc.metadata[k] for k in FIELDS}}))}


def words(prefix,count=120):
    return ' '.join(prefix+chr(97+i//26)+chr(97+i%26) for i in range(count))


def fixture(i, prefix, *,body=None, group=None):
    name=f'doc-{i:02}'
    return {'id':name,'text':body or words(prefix),'media':[], 'metadata':{
        'source':f'local-fixture-{i%3}','revision':'d'*40,
        'url':f'https://example.invalid/{name}','title':f'Fixture {name}',
        'creator':'Synthetic fixture author','author_group':f'author-{i}',
        'source_family':group or f'family-{i}', 'translation_group':group or f'translation-{i}',
        'language':'fr' if i%2==0 else 'en','domain':'technical','license':'CC0-1.0'}}


def create_inputs(root):
    root.mkdir(); same=words('groupea')
    near=same.replace('groupeabb','replacementtoken',1)
    docs=[fixture(0,'groupea',body=same),fixture(1,'groupeb'),fixture(2,'groupec'),fixture(3,'grouped'),
          fixture(4,'groupea',body=same),fixture(5,'groupea',body=near),fixture(6,'groupee'),fixture(7,'groupef'),
          fixture(8,'groupeg'),fixture(9,'groupeh'),fixture(10,'groupei',group='translation-pair'),fixture(11,'groupej',group='translation-pair')]
    paths=[]
    for r in range(RANKS):
        p=root/f'rank-{r}.jsonl'; p.write_bytes(b''.join(canonical(d)+b'\n' for d in docs[4*r:4*(r+1)]));paths.append(p)
    return paths


def create_scale_inputs(root):
    root.mkdir(); paths=[]; clusters=[]
    # 300 synthetic docs, ten known exact-copy clusters cross all three shards.
    # 20 alphabetic tokens per document keep the native exact near-pair oracle
    # within its hard pair-work limit; this is not multi-GB throughput.
    for r in range(RANKS):
        docs=[]
        for j in range(100):
            i=r*100+j; key=j if j<10 else i
            label=chr(97+key//26)+chr(97+key%26)
            docs.append(fixture(i,'group'+label,body=words('vector'+label,20)))
        p=root/f'rank-{r}.jsonl';p.write_bytes(b''.join(canonical(d)+b'\n' for d in docs));paths.append(p)
    for j in range(10):clusters.append({f'doc-{r*100+j:02}' for r in range(RANKS)})
    return paths,clusters


def read_rank(root,paths_file,rank):
    reader=JsonlReader(str(root),paths_file=str(paths_file),compression=None,shuffle_files=False,add_file_path=False)
    return list(reader.run(rank=rank,world_size=RANKS))


def observed_roster(root,paths,paths_file,config_commit):
    ranks=[]
    for r in range(RANKS):
        docs=read_rank(root,paths_file,r)
        named_path=paths[r]
        # Exactly one pinned source shard per rank in this bounded fixture.
        ranks.append({'rank':r,'shards':[hfile(named_path)],'documents':[record_identity(d,0) for d in docs]})
    return roster(config_commit,ranks)


def minhash_config():
    return MinhashConfig(n_grams=5,num_buckets=BUCKETS,hashes_per_bucket=8,seed=1,hash_config=HashConfig(precision=64,hash_fc='xxhash'))


def observe_signature_rank(sig, rank):
    r=rank['rank']; size=struct.calcsize('<8QI')*len(rank['documents']); hashes=[]
    for b in range(BUCKETS):
        p=sig/f'bucket_{b:03}'/f'{r:05}.minhash.sig'
        require(p.is_file() and p.stat().st_size==size,'missing/incomplete signature')
        hashes.append(hfile(p))
    return {'rank':r,'rank_sha256':digest(canonical(rank)),'signatures_sha256':hashes,'completed':True}


def verify_signatures(sig,expected,receipts):
    require(set(receipts)==set(range(RANKS)),'incomplete signature receipt set')
    require(len(list(sig.rglob('*.minhash.sig')))==BUCKETS*RANKS,'missing/extra signature artifact')
    for rank in expected['ranks']:
        require(receipts[rank['rank']]==observe_signature_rank(sig,rank),'signature artifact changed')


def interrupted_real_rank_stage(root, paths, paths_file, work, config_commit):
    # Child executes the actual DataTrove signature worker on rank 0, emits
    # its receipt and then dies before other ranks. Only a fresh complete
    # stage may advance. This does not claim mid-stage resumability.
    work.mkdir();sig=work/'sig'
    expected=observed_roster(root,paths,paths_file,config_commit)
    child=subprocess.run([sys.executable,"-B",str(Path(__file__).resolve()),'--partial-fixture',str(root),str(paths_file),str(sig),str(work/'receipt.json')],
                         stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=20)
    require(child.returncode==-signal.SIGKILL,'actual rank fixture worker did not reach deliberate kill')
    receipt=json.loads((work/'receipt.json').read_text())
    require(receipt==observe_signature_rank(sig,expected['ranks'][0]),'partial rank identity mismatch')
    try:verify_signatures(sig,expected,{0:receipt})
    except ValueError as exc:require('incomplete' in str(exc),'wrong partial-stage refusal')
    else:raise ValueError('killed actual stage erroneously admitted')


def partial_fixture_worker(root,paths_file,sig,receipt_path):
    require(os.environ.get('HF_HUB_OFFLINE')=='1' and os.environ.get('HF_DATASETS_OFFLINE')=='1','fixture must be offline')
    parent=root.parent
    require(parent.name.startswith('actual-datatrove-fixture-') and root==parent/'inputs' and paths_file==parent/'paths.txt' and sig==parent/'interrupted'/'sig' and receipt_path==parent/'interrupted'/'receipt.json','partial worker fixture-only paths')
    docs=read_rank(root,paths_file,0);original=root/'rank-0.jsonl'
    rank={'rank':0,'shards':[hfile(original)],'documents':[record_identity(d,0) for d in docs]}
    MinhashDedupSignature(str(sig),config=minhash_config(),language=FixtureWordTokenizer('synthetic'),skip_existing_sigs=False).run(iter(docs),rank=0,world_size=RANKS)
    receipt_path.write_bytes(canonical(observe_signature_rank(sig,rank)))
    os.kill(os.getpid(),signal.SIGKILL)


def run_pipeline(root,paths,paths_file,work,config_commit,*,rows=ROWS,clusters=None,require_empty=True):
    work.mkdir(); sig=work/'sig'; buckets=work/'buckets'; removals_dir=work/'remove'; filtered=work/'filtered'
    expected=observed_roster(root,paths,paths_file,config_commit); pin=digest(canonical(expected));
    clusters=clusters or [{'doc-00','doc-04','doc-05'}]
    require([len(r['documents']) for r in expected['ranks']]==[rows//RANKS]*RANKS,'incomplete reader roster')
    require([d['id'] for r in expected['ranks'] for d in r['documents']]==[f'doc-{i:02}' for i in range(rows)],'unexpected reader order')
    (work/'roster.json').write_bytes(canonical(expected))
    config=minhash_config(); signature_receipts={}
    for r in range(RANKS):
        observed=observed_roster(root,paths,paths_file,config_commit);verify_roster(expected,pin,observed)
        docs=read_rank(root,paths_file,r)
        require([record_identity(d,0) for d in docs]==expected['ranks'][r]['documents'],'signature reader changed')
        MinhashDedupSignature(str(sig),config=config,language=FixtureWordTokenizer('synthetic'),skip_existing_sigs=False).run(iter(docs),rank=r,world_size=RANKS)
        signature_receipts[r]=observe_signature_rank(sig,expected['ranks'][r])
    verify_signatures(sig,expected,signature_receipts)
    # Detect a same-size mutated artifact before any bucket work.
    victim=sig/'bucket_000'/'00000.minhash.sig';old=victim.read_bytes()
    victim.write_bytes(bytes([old[0]^1])+old[1:])
    try:verify_signatures(sig,expected,signature_receipts)
    except ValueError as exc:require('changed' in str(exc),'wrong tamper refusal')
    else:raise ValueError('tampered signature admitted')
    victim.write_bytes(old);verify_signatures(sig,expected,signature_receipts)
    for b in range(BUCKETS):
        MinhashDedupBuckets(str(sig),str(buckets),config=config).run(rank=b,world_size=BUCKETS)
    require(len(list(buckets.glob('*.dups')))==BUCKETS,'missing bucket result')
    MinhashDedupCluster(str(buckets),str(removals_dir),config=config,save_cluster_id=True,save_cluster_size=True).run(world_size=1)
    removals={}; receipts={};
    # All signature/bucket artifacts and cluster completion validated above. A
    # successful explicit rank with no removal gets a real zero-byte sidecar.
    guarded=work/'guarded-removals';guarded.mkdir()
    for rank in expected['ranks']:
        i=rank['rank'];f=removals_dir/f'{i:06}.remove';raw=f.read_bytes() if f.exists() else b''; removals[i]=raw
        (guarded/f'{i:06}.remove').write_bytes(raw)
        receipts[i]=make_receipt(pin,rank,raw,completed=True)
        (guarded/f'{i:06}.json').write_bytes(canonical(receipts[i]))
    # Exact negative: do not hand stale positional artifacts to upstream filter.
    swapped=work/'swapped.txt';swapped.write_text('\n'.join(p.name for p in (paths[1],paths[0],paths[2]))+'\n')
    try:
        observed=observed_roster(root,[paths[1],paths[0],paths[2]],swapped,config_commit)
        verify_roster(expected,pin,observed)
    except ValueError as exc:require('ordered' in str(exc),'wrong reorder refusal')
    else:raise ValueError('reordered real reader admitted')
    retained={}
    for r in range(RANKS):
        observed=observed_roster(root,paths,paths_file,config_commit);verify_roster(expected,pin,observed)
        require(hfile(guarded/f'{r:06}.remove')==receipts[r]['removal_sha256'],'removal bytes tampered')
        docs=read_rank(root,paths_file,r);require([record_identity(d,0) for d in docs]==expected['ranks'][r]['documents'],'filter reader actual changed')
        result=list(MinhashDedupFilter(str(guarded)).run(iter(docs),rank=r,world_size=RANKS))
        retained[r]=[record_identity(d,0) for d in result]
        list(JsonlWriter(str(filtered),compression=None).run(iter(result),rank=r,world_size=RANKS))
        # Re-read writer output, not merely the in-memory outputs.
        f=filtered/f'{r:05}.jsonl'
        require(f.is_file(),'missing writer output')
        reader=JsonlReader(str(filtered),compression=None,glob_pattern=f.name,shuffle_files=False,add_file_path=False)
        disk_docs=list(reader.run(rank=0,world_size=1))
        require([record_identity(d,0) for d in disk_docs]==retained[r],'writer altered records')
    try:verify_filter(expected,pin,expected,{0:receipts[0],1:receipts[1]},removals,retained)
    except ValueError as exc:require('missing' in str(exc),'wrong incomplete refusal')
    else:raise ValueError('missing completion receipt admitted')
    result=verify_filter(expected,pin,expected,receipts,removals,retained)
    artifacts={};cluster_receipts={}
    for rank in expected['ranks']:
        i=rank['rank'];p=removals_dir/f'{i:06}.clusters';raw=p.read_bytes() if p.exists() else b'';artifacts[i]=raw;cluster_receipts[i]=make_cluster_receipt(pin,rank,raw,completed=True)
    lineage=verify_cluster_lineage(expected,pin,expected,receipts,removals,retained,artifacts,cluster_receipts)
    (work/'cluster-lineage.json').write_bytes(canonical(lineage))
    require(lineage['removed_count']==sum(len(c)-1 for c in clusters),'lineage count')
    require({frozenset(d['id'] for d in c['originals']) for c in lineage['components']}=={frozenset(c) for c in clusters},'cluster original identity mismatch')
    try:verify_cluster_lineage(expected,pin,expected,receipts,removals,retained,{k:v for k,v in artifacts.items() if k!=1},cluster_receipts)
    except ValueError:pass
    else:raise ValueError('missing cluster metadata admitted')
    # Strip one removed member from its cluster but generate an internally
    # consistent receipt. Membership can't be bypassed by self-consistency.
    rank=next(r for r in expected['ranks'] if removals[r['rank']]);i=rank['rank'];removed_ord=struct.unpack('<I',removals[i][:4])[0]
    bad=dict(artifacts);bad[i]=b''.join(struct.pack('<II',o,c) for o,c in struct.iter_unpack('<II',bad[i]) if o!=removed_ord)
    altered=dict(cluster_receipts);altered[i]=make_cluster_receipt(pin,rank,bad[i],completed=True)
    try:verify_cluster_lineage(expected,pin,expected,receipts,removals,retained,bad,altered)
    except ValueError:pass
    else:raise ValueError('removed alias without a cluster admitted')
    print('DATATROVE_CLUSTER_LINEAGE_OK',len(lineage['components']),lineage['removed_count'])
    expected_removed=sum(len(c)-1 for c in clusters);actual=set(result['retained_ids']);cluster_ids=set().union(*clusters)
    require(len(actual)==rows-expected_removed,'actual MinHash duplicate count mismatch')
    if require_empty:require(sum(1 for r in receipts.values() if r['status']=='explicit_empty')>=1,'empty-rank control absent')
    for c in clusters:require(len(actual&c)==1,'wrong cluster coverage')
    require(actual-cluster_ids=={f'doc-{i:02}' for i in range(rows)}-cluster_ids,'nonduplicate removed')
    return result,receipts


def native_oracle(root,paths,work,factory,checker,*,rows=ROWS,expected_retained=10):
    adapter=Path(__file__).with_name('datatrove_export_adapter.py'); stage=work/'all-unreviewed';args=[sys.executable,"-B",adapter]
    for p in paths:args+=['--shard',p,hfile(p)]
    command(args+['--out',stage]);req=list(csv.DictReader((stage/'review-request.tsv').open(),delimiter='\t'));require(len(req)==rows,'lost alias provenance')
    review=work/'review.tsv';review.write_text('row_sha256\tlicense\trights_review\tpersonal_review\treviewer\tevidence\n'+''.join(f"{r['row_sha256']}\tCC0-1.0\tCC0_REVIEWED\tCLEAR\tfixture-reviewer\tsynthetic-fixture\n" for r in req))
    policy=digest(subprocess.check_output([factory,'--policy']));seen=work/'seen.tsv';seen.write_text(f'SML_COHORT_METADATA_V1\tSEEN\t{policy}\n'+'document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes\n'+f'previous\tfamily-other\tauthor-other\t{"b"*64}\t{"c"*64}\tother-near\tOWNED_REVIEWED\t500\n')
    dest=work/'native';command([factory,stage,stage/'candidates.tsv',hfile(stage/'candidates.tsv'),review,hfile(review),seen,hfile(seen),dest]);
    args=[checker,'--bind-native',dest/'native-manifest.tsv',hfile(dest/'native-manifest.tsv'),policy];
    for label in ('TRAIN','DEV','TEST','SEEN'):
        p=dest/'cohort'/f'{label}.tsv';args.extend([p,hfile(p)])
    require('SML_COHORT_NATIVE_MANIFEST_MATCH' in command(args),'native cohort mismatch')
    native=set()
    for label in ('TRAIN','DEV','TEST'):
        with (dest/'cohort'/f'{label}.tsv').open() as f:
            next(f);native.update(r['document'] for r in csv.DictReader(f,delimiter='\t'))
    require(len(native)==expected_retained and (dest/'duplicates.tsv').read_text().count('\n')==rows-expected_retained+1,'native independent dedup mismatch')
    return native


def main():
    require(importlib.metadata.version('datatrove')=='0.11.0','exact datatrove version')
    if len(sys.argv)==6 and sys.argv[1]=='--partial-fixture':
        partial_fixture_worker(*map(Path,sys.argv[2:]));return
    require(len(sys.argv)==3,'usage: test_datatrove_real_pipeline.py FACTORY_BIN COHORT_BIN');factory,checker=map(lambda p:Path(p).resolve(strict=True),sys.argv[1:]);
    with tempfile.TemporaryDirectory(prefix='actual-datatrove-fixture-') as td:
        work=Path(td); root=work/'inputs';paths=create_inputs(root);paths_file=work/'paths.txt';paths_file.write_text('\n'.join(p.name for p in paths)+'\n')
        config_commit={'datatrove_revision':REVISION,'config_sha256':digest(canonical({'ngrams':5,'buckets':BUCKETS,'hashes_per_bucket':8,'seed':1,'hash':'xxhash64','tokenizer':'fixture-whitespace-v1'})),'reader_sha256':digest(canonical({'reader':'JsonlReader','ordered_paths':[p.name for p in paths],'world_size':RANKS,'shuffle':False,'compression':None}))}
        interrupted_real_rank_stage(root,paths,paths_file,work/'interrupted',config_commit)
        result,receipts=run_pipeline(root,paths,paths_file,work/'first',config_commit)
        repeat,_=run_pipeline(root,paths,paths_file,work/'second',config_commit)
        require(result==repeat,'cold rerun output differs')
        native=native_oracle(root,paths,work,factory,checker);actual=set(result['retained_ids']);
        # Representative may differ by union tie/order. Compare the duplicate class and all singleton IDs.
        cluster={'doc-00','doc-04','doc-05'};require(actual-cluster==native-cluster and len(actual&cluster)==len(native&cluster)==1,'native/DataTrove partition differs')
        # Larger bounded qualification with actual DataTrove and the same
        # native independent oracle, 10 cross-shard clusters (300→280).
        scale=work/'scale';scale.mkdir(); scale_root=scale/'inputs'; scale_paths,scale_clusters=create_scale_inputs(scale_root)
        scale_order=scale/'paths.txt';scale_order.write_text('\n'.join(p.name for p in scale_paths)+'\n')
        scale_result,_=run_pipeline(scale_root,scale_paths,scale_order,scale/'actual',config_commit,rows=300,clusters=scale_clusters,require_empty=False)
        scale_native=native_oracle(scale_root,scale_paths,scale,factory,checker,rows=300,expected_retained=280)
        scale_actual=set(scale_result['retained_ids']);all_cluster=set().union(*scale_clusters)
        require(scale_actual-all_cluster==scale_native-all_cluster and all(len(scale_actual&c)==len(scale_native&c)==1 for c in scale_clusters),'scale cluster disagreement')
        print(json.dumps({'schema':'SML_DATATROVE_SCALE_FIXTURE_R0','input_docs':300,'retained_actual':len(scale_actual),'retained_native':len(scale_native),'cross_rank_clusters':len(scale_clusters),'bounded_synthetic_only':True,'training_started':False},sort_keys=True))
        print(json.dumps({'schema':'SML_DATATROVE_REAL_FIXTURE_R0','datatrove':'0.11.0','revision':REVISION,'input_docs':ROWS,'ranks':RANKS,'buckets':BUCKETS,'minhash_retained':len(actual),'native_retained':len(native),'explicit_empty_ranks':sum(r['status']=='explicit_empty' for r in receipts.values()),'native_cluster_agreement':True,'cold_rerun_identical':True,'reordered_reader_refused':True,'missing_receipt_refused':True,'actual_rank_worker_sigkill_refused':True,'signature_same_size_mutation_refused':True,'all_originals_to_native_oracle':True,'real_language_or_corpus_qualified':False,'training_started':False},sort_keys=True));print('DATATROVE_REAL_PIPELINE_SYNTHETIC_OK')

if __name__=='__main__':main()
