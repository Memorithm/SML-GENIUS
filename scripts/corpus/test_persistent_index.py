#!/usr/bin/env python3
"""Independent exact-key oracle for the bounded immutable R1 prototype."""
import collections, hashlib, json, os, pathlib, shutil, signal, subprocess, sys, tempfile, time
P=pathlib.Path(sys.argv[1]).resolve();H=lambda b:hashlib.sha256(b).digest(); hx=lambda p:H(p.read_bytes()).hex()
HEADER=b'document\traw_sha256\tnormalized_sha256\tmetadata_sha256\tsource_family\tauthor_group\ttranslation_group\n'
S=97

def k(kind,s):return H(b'SML_CORPUS_INDEX_KEY_V1\0'+bytes([kind])+s.encode())
def run(args,success=True):
    p=subprocess.run([str(P),*map(str,args)],capture_output=True,text=True,timeout=40)
    assert (p.returncode==0)==success,(p.returncode,p.stdout,p.stderr)
    return p.stdout+p.stderr

def make(i):
    raw=H(f'raw{i%9973}'.encode()).hex();norm=H(f'norm{i%9539}'.encode()).hex()
    return (f'doc{i:06d}',raw,norm,H(f'meta{i}'.encode()).hex(),f'fam{i%137}',f'author{i%169}',f'translation{i%211}')
def row(t):return ('\t'.join(t)+'\n').encode()
def expected(rows):
    allp=set()
    for t in rows:
        d=k(0,t[0]);r=H(row(t))
        for kind,key in [(0,d),(1,bytes.fromhex(t[1])),(2,bytes.fromhex(t[2])),(3,k(3,t[4])),(4,k(4,t[5])),(5,k(5,t[6]))]:
            allp.add(bytes([kind])+key+d+r)
    a=sorted(allp);groups=collections.defaultdict(list)
    for p in a:
        if p[0]:groups[p[:33]].append(p[33:65])
    edges=[]
    for kg,members in sorted(groups.items()):
        assert len(set(members))==len(members)
        for d in members[1:]:edges.append(kg+members[0]+d)
    return b''.join(a),b''.join(edges)

def check(p,magic):
    b=p.read_bytes();assert b[:8]==magic and (len(b)-40)%S==0;return b[40:]

def build(d,name,rows):
    f=d/(name+'.tsv');f.write_bytes(HEADER+b''.join(row(t) for t in rows));out=d/name
    assert 'SEGMENT_COMMITTED' in run(['build',f,hx(f),out,len(rows)])
    return out/'index.bin'

def merge(d,name,segs,cap=600000,success=True,pins=None):
    o=d/name;args=['merge',o,cap]
    for i,p in enumerate(segs):args.extend([p,(pins[i] if pins is not None else hx(p))])
    r=run(args,success);assert o.exists()==success
    return o,r

with tempfile.TemporaryDirectory(prefix='corpus-index-r1-fixture-') as td:
    d=pathlib.Path(td);rows=[make(i) for i in range(12000)]
    # three independent batches; 39 exact stable IDs replay after an earlier generation.
    a=build(d,'a',rows[:4000]);b=build(d,'b',rows[4000:8000]+rows[:13]);c=build(d,'c',rows[8000:]+rows[100:126]);
    assert check(a,b'SMLIDX1\n')==expected(rows[:4000])[0]
    expected_i,expected_e=expected(rows)
    first,_=merge(d,'first',[a,b]);whole,log=merge(d,'whole',[a,b,c]);reverse,_=merge(d,'reverse',[c,b,a]);resume,_=merge(d,'resume',[first/'index.bin',c]);
    for q in (whole,reverse,resume):
        assert check(q/'index.bin',b'SMLIDX1\n')==expected_i
        assert check(q/'edges.bin',b'SMLEDG1\n')==expected_e
    assert hx(whole/'index.bin')==hx(reverse/'index.bin') and hx(whole/'edges.bin')==hx(reverse/'edges.bin')
    same,_=merge(d,'repeat',[a,b,c,a]);assert hx(same/'index.bin')==hx(whole/'index.bin')
    # Identical blob at a new path verifies its own bytes, but leaves same postings.
    copy=d/'copy.bin';shutil.copyfile(a,copy);again,_=merge(d,'copy-repeat',[a,b,c,copy]);assert hx(again/'index.bin')==hx(whole/'index.bin')
    # Entire identical document ID with a changed raw/content or metadata must never overwrite.
    altered=list(rows[0]);altered[3]=H(b'altered metadata').hex();bad=build(d,'conflict',[tuple(altered)])
    _,msg=merge(d,'reject-conflict',[a,bad],success=False);assert 'conflicting document identity' in msg
    # Tampered existing pinned segment, truncation, and unsorted repinned segment.
    badpin=hx(a);mutated=d/'mutated.bin';q=bytearray(a.read_bytes());q[-1]^=1;mutated.write_bytes(q)
    _,msg=merge(d,'reject-tamper',[mutated],success=False,pins=[badpin]);assert 'digest mismatch' in msg
    truncated=d/'truncated.bin';truncated.write_bytes(a.read_bytes()[:-1]);merge(d,'reject-truncate',[truncated],success=False)
    swapped=d/'swapped.bin';q=a.read_bytes();swapped.write_bytes(q[:40]+q[40+S:40+2*S]+q[40:40+S]+q[40+2*S:]);_,msg=merge(d,'reject-order',[swapped],success=False);assert 'unsorted' in msg
    _,msg=merge(d,'reject-cap',[a,b],cap=1000,success=False);assert 'cap exceeded' in msg
    alias=d/'alias.bin';alias.symlink_to(a);_,msg=merge(d,'reject-alias',[alias],success=False);assert 'alias' in msg
    missing=d/'missing.bin';merge(d,'reject-missing',[missing],success=False,pins=[badpin])
    p=d/'invalid.tsv';p.write_bytes(HEADER+row(rows[0]).rstrip(b'\n'));assert 'framing' in run(['build',p,hx(p),d/'reject-input',1],False)
    assert not (d/'reject-input').exists()
    # Synthetic failed/private staging is never the final directory. A valid cold retry remains deterministic.
    # Kill the actual native writer after its private stage exists, before publication.
    before=set(d.glob('.sml-index-*'));killed=d/'killed-output';args=[str(P),'merge',str(killed),'600000']
    for seg in (a,b,c):args.extend((str(seg),hx(seg)))
    proc=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE);deadline=time.monotonic()+3
    while proc.poll() is None and time.monotonic()<deadline:
        if set(d.glob('.sml-index-*'))-before:
            os.kill(proc.pid,signal.SIGSTOP);break
        time.sleep(.0005)
    if proc.poll() is None:proc.kill()
    proc.communicate(timeout=3);assert proc.returncode==-signal.SIGKILL and not killed.exists() and set(d.glob('.sml-index-*'))-before
    after,_=merge(d,'after-refusal',[a,b,c]);assert hx(after/'index.bin')==hx(whole/'index.bin')
    counts=collections.Counter(p[0] for p in (expected_e[i:i+S] for i in range(0,len(expected_e),S)))
    print(log.strip())
    print('CORPUS_R1_PERSISTENT_INDEX_OK documents=12000 replayed_documents=39 exact_postings='+str(len(expected_i)//S)+' exact_content_edges='+str(counts[1]+counts[2])+' provenance_edges='+str(counts[3]+counts[4]+counts[5])+' oracle_equal=true reordered_equal=true resumed_equal_payload=true alias_conflict_refused=true tamper_refused=true caps_refused=true actual_writer_sigkill_no_publish=true no_training=true')

# Exact near bridge arrives only after A is frozen DEV and C exposed TRAIN.
with tempfile.TemporaryDirectory(prefix='corpus-index-r1-bridge-') as td:
    d=pathlib.Path(td);bodies=d/'bodies';bodies.mkdir();seq=[f'terme{i:03}' for i in range(28)]
    def body_record(name,words,family):
        text=' '.join(words).encode();identity=k(0,name).hex();(bodies/(identity+'.txt')).write_bytes(text)
        return (name,H(text).hex(),H(text.lower()).hex(),H(name.encode()).hex(),family,name,name)
    a=body_record('alpha',seq[:24],'fa');b=body_record('bridge',seq[2:26],'fb');c=body_record('charlie',seq[4:28],'fc');e=body_record('alias', [f'autre{x:03}' for x in range(24)],'fb')
    ap=build(d,'a',[a]);cp=build(d,'c',[c]);bp=build(d,'b',[b,e]);old,_=merge(d,'old',[ap,cp]);new,_=merge(d,'new',[old/'index.bin',bp]);all_at_once,_=merge(d,'all',[ap,bp,cp]);assert check(new/'index.bin',b'SMLIDX1\n')==check(all_at_once/'index.bin',b'SMLIDX1\n')
    ident=lambda t:k(0,t[0]).hex()
    def reconcile(name,index,roles,pairs,ok=True,role_override=None,near_override=None):
        rp=d/(name+'-roles.tsv');np=d/(name+'-near.tsv');dest=d/name
        rp.write_text('document_sha256\trole\n'+''.join(f'{ident(t)}\t{role}\n' for t,role in sorted(roles,key=lambda x:ident(x[0]))))
        np.write_text('left_document_sha256\tright_document_sha256\n'+''.join('\t'.join(x)+'\n' for x in sorted(tuple(sorted((ident(x),ident(y)))) for x,y in pairs)))
        if role_override is not None:rp.write_bytes(role_override)
        if near_override is not None:np.write_bytes(near_override)
        msg=run(['reconcile',index,hx(index),rp,hx(rp),np,hx(np),bodies,dest],ok);assert dest.exists()==ok
        if not ok:return msg
        receipt=dict(line.split('\t') for line in (dest/'receipt.tsv').read_text().splitlines());data={};
        for line in (dest/'reconciliation.tsv').read_text().splitlines()[1:]:
            id,component,mask,decision=line.split('\t');data[id]=(component,mask,decision)
        return receipt,data
    old_index=old/'index.bin';old_pin=hx(old_index)
    r,prior=reconcile('prior',old_index,[(a,'DEV_FROZEN'),(c,'TRAIN_EXPOSED')],[]);assert r['conflicting_components']=='0' and r['split_admitted']=='false';assert prior[ident(a)][0]!=prior[ident(c)][0]
    roles=[(a,'DEV_FROZEN'),(c,'TRAIN_EXPOSED'),(b,'NEW'),(e,'NEW')]
    r,data=reconcile('late',new/'index.bin',roles,[(a,b),(b,c)]);assert r['verified_near_pairs']=='2' and r['conflicting_components']=='1' and r['quarantined_new']=='2' and r['retire_evaluation_successor']=='1';assert len({x[0] for x in data.values()})==1
    assert data[ident(a)][1:]==('2','RETIRE_EVAL_SUCCESSOR') and data[ident(c)][1:]==('1','PRESERVE_HISTORY')
    assert data[ident(b)][1:]==('0','QUARANTINE_NEW') and data[ident(e)][1:]==('0','QUARANTINE_NEW')
    assert hx(old_index)==old_pin;assert prior[ident(a)][2]=='PRESERVE_HISTORY'
    r,batch=reconcile('fresh',all_at_once/'index.bin',[(x,'NEW') for x in (a,b,c,e)],[(a,b),(b,c)]);assert r['conflicting_components']=='0' and all(v[2]=='PENDING_REVIEW' for v in batch.values());assert {x[0] for x in batch.values()}=={x[0] for x in data.values()}
    msg=reconcile('reject-false-proposal',new/'index.bin',roles,[(a,c)],False);assert 'not verified' in msg
    msg=reconcile('reject-missing-history',new/'index.bin',roles[:-1],[],False);assert 'history roster' in msg
    original=(bodies/(ident(b)+'.txt')).read_bytes();(bodies/(ident(b)+'.txt')).write_bytes(original+b'X');msg=reconcile('reject-body',new/'index.bin',roles,[(a,b)],False);assert 'body pin' in msg;(bodies/(ident(b)+'.txt')).write_bytes(original)
    # Re-pinned malicious posting cannot alter a row record on reconciliation.
    raw=bytearray((new/'index.bin').read_bytes());last=40+S*(len(raw[40:])//S-1);raw[last+65]^=1;bad=d/'repinned.bin';bad.write_bytes(raw);msg=reconcile('reject-repinned',bad,roles,[],False);assert 'record' in msg
    print('CORPUS_R1_LATE_BRIDGE_OK verified_pairs=2 quarantined_incoming=2 retired_eval=1 preserved_train=1 immutable_prior=true exact_false_near_refused=true missing_history_refused=true body_tamper_refused=true inconsistent_posting_refused=true near_search_complete=false')

# Actual R0 adapter -> R1 native candidate path; the adapter cannot mint review.
with tempfile.TemporaryDirectory(prefix='corpus-index-r1-candidate-') as td:
    d=pathlib.Path(td);adapter=pathlib.Path(__file__).with_name('datatrove_export_adapter.py');shard=d/'source.jsonl';stage=d/'unreviewed'
    docs=[]
    for i in range(8):
        docs.append({'id':f'candidate{i}','text':' '.join(f'exemple{i}terme{k}' for k in range(40)), 'media':[],'metadata':{'source':'example','revision':'d'*40,'url':f'https://example.invalid/{i}','title':'synthetic technical fixture','creator':'synthetic','author_group':f'author{i%2}','source_family':f'family{i%2}','translation_group':f'translation{i//2}','language':'fr' if i%2 else 'en','domain':'technical','license':'CC0-1.0'}})
    shard.write_text(''.join(json.dumps(x)+'\n' for x in docs));subprocess.run([sys.executable,'-B',str(adapter),'--shard',str(shard),hx(shard),'--out',str(stage)],check=True,capture_output=True,timeout=10)
    candidate=stage/'candidates.tsv';out=d/'native-index';pin=hx(candidate);assert 'SEGMENT_COMMITTED' in run(['build-candidates',stage,pin,out,8,65536])
    rows=[]
    for line in candidate.read_bytes().splitlines(keepends=True)[1:]:
        f=line.decode().rstrip('\n').split('\t');raw=(stage/f[1]).read_bytes();norm=' '.join(raw.decode().lower().split()).encode();rows.append((f[0],H(raw).hex(),H(norm).hex(),H(line).hex(),f[10],f[9],f[11]))
    oracle,_=expected(rows);assert check(out/'index.bin',b'SMLIDX1\n')==oracle
    rec=dict(line.split('\t') for line in (out/'receipt.tsv').read_text().splitlines());assert rec['admitted']=='false' and rec['verified_body_bytes']==str(sum(len(x['text'].encode()) for x in docs));assert not (stage/'reviews.tsv').exists()
    # Wrong table pin fails before access to any referenced body; correct pin with tampered raw fails separately.
    f=candidate.read_text().splitlines()[1].split('\t')[1];body=stage/f;body.write_bytes(body.read_bytes()+b'x')
    assert 'table digest' in run(['build-candidates',stage,'a'*64,d/'bad-table',8,65536],False);assert 'raw digest mismatch' in run(['build-candidates',stage,pin,d/'bad-body',8,65536],False);assert not (d/'bad-table').exists() and not (d/'bad-body').exists()
    print('CORPUS_R1_NATIVE_R0_ADAPTER_OK documents=8 pin_verified_before_body=true raw_tamper_refused=true oracle_equal=true no_review_minted=true')
