#!/usr/bin/env python3
"""Synthetic-only fixture and independent native cohort CLI verification."""
import csv, hashlib, os, shutil, subprocess, sys, tempfile
from pathlib import Path
ROOT=Path(__file__).parent
if len(sys.argv) not in (3,5,6):
    raise SystemExit('usage: test_corpus_factory.py FACTORY_BIN COHORT_BIN [TUTOR_BIN READER_BIN [SYNTHETIC_A10_CPU_ORACLE]]')
BIN=Path(sys.argv[1]).resolve(strict=True)
CHECK=Path(sys.argv[2]).resolve(strict=True)
TUTOR=Path(sys.argv[3]).resolve(strict=True) if len(sys.argv)>=5 else None
READER=Path(sys.argv[4]).resolve(strict=True) if len(sys.argv)>=5 else None
A10_ORACLE=Path(sys.argv[5]).resolve(strict=True) if len(sys.argv)==6 else None
H=lambda b:hashlib.sha256(b).hexdigest()
S=lambda p:H(p.read_bytes())

def call(cmd, code=0):
    p=subprocess.run([str(x) for x in cmd],capture_output=True,text=True)
    assert p.returncode==code,(cmd,p.returncode,p.stdout,p.stderr)
    return p.stdout+p.stderr

def data(prefix,n=80):
    return (' '.join(f'{prefix}mot{i:03}' for i in range(n))+'\n').encode()

def verify_cohort(out, expect=0):
    n=out/'native-manifest.tsv'; d=out/'cohort'; policy=S(d/'POLICY.txt')
    args=[CHECK,'--bind-native',n,S(n),policy]
    for role in ['TRAIN','DEV','TEST','SEEN']:
        f=d/f'{role}.tsv'; args += [f,S(f)]
    return call(args,expect)

with tempfile.TemporaryDirectory(prefix='corpus-factory-fixture-') as td:
    work=Path(td); root=work/'data';root.mkdir();(root/'source-A').mkdir();(root/'source-B').mkdir()
    rows=[]; reviews=[]; originals={}; row_ids={}
    def add(id,body,*,shard='source-A', lic='CC-BY-4.0', approve=True, privacy='CLEAR', language='fr', domain='general', author=None, family=None, translation=None, creator='Synthetic author', actual=True, review_label='CC_BY_ATTRIBUTION_REVIEWED'):
        path=f'{shard}/{id}.txt'; row='\t'.join(map(str,[id,path,len(body),H(body),shard,'a'*40,f'https://example.invalid/{id}',f'Titre {id}',creator,author or f'author-{id}',family or f'family-{id}',translation or f'translation-{id}',language,domain,lic]));rows.append(row);row_ids[id]=H(row.encode())
        if actual:(root/path).write_bytes(body)
        if approve:reviews.append('\t'.join([row_ids[id],lic or 'UNKNOWN',review_label,privacy,'synthetic-reviewer','fixture-rights-proof']))
        originals[id]=body
    for i in range(12):add(f'a{i:02}',data(f'group{i:02}'),language='en' if i%2 else 'fr',domain='technical')
    # Translations grouped with independent contents; author and family add transitive links.
    add('b-trans-fr',data('translatedfr'),translation='translation-pair',family='family-trans')
    add('b-trans-en',data('translateden'),translation='translation-pair',language='en',domain='technical',shard='source-B')
    add('b-family-link',data('familylink'),family='family-trans',author='author-special')
    add('b-author-link',data('authorlink'),author='author-special',shard='source-B')
    # Cross-shard exact, normalized, and near duplicates must select one stable representative.
    base=data('identicaltext')
    add('c-00-original',base,family='family-origin')
    add('c-raw-copy',base,shard='source-B',family='family-historical')
    add('c-space-copy',base.upper().replace(b' ',b'  '),shard='source-B')
    add('c-near-copy',base.replace(b'identicaltextmot040',b'altlemma'),shard='source-B')
    add('d-nc',data('nc'),lic='CC-BY-NC-4.0',actual=False)
    add('d-unknown',data('unknown'),lic='',actual=False)
    add('d-unreviewed',data('unreviewed'),approve=False,actual=False)
    add('d-private',data('private'),privacy='PENDING',actual=False)
    add('d-lic-mismatch',data('mismatch'),review_label='MIT_ATTRIBUTION_REVIEWED',actual=False)
    add('d-author-missing',data('missing'),creator='',actual=False)
    add('d-language',data('unknownlang'),language='de',actual=False)
    add('d-en-general',data('engeneral'),language='en',actual=False)
    add('d-invalid-text',b'\xff'*200)
    add('d-short',b'five words but only twenty bytes',actual=False)
    cols='document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense'
    cand=work/'candidates.tsv'; cand.write_text(cols+'\n'+'\n'.join(reversed(rows))+'\n')
    review=work/'reviews.tsv'; review.write_text('row_sha256\tlicense\trights_review\tpersonal_review\treviewer\tevidence\n'+'\n'.join(reversed(reviews))+'\n')
    policy=H(subprocess.check_output([BIN,'--policy']))
    seen=work/'seen.tsv'; seen.write_text(f'SML_COHORT_METADATA_V1\tSEEN\t{policy}\n'+'document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes\n'+f'previous\tfamily-historical\tprevious-author\t{"b"*64}\t{"c"*64}\tprevious-near\tOWNED_REVIEWED\t500\n')
    out=work/'committed'
    def execute(dest=out, code=0, candpin=None, reviewpin=None):
        return call([BIN,root,cand,candpin or S(cand),review,reviewpin or S(review),seen,S(seen),dest],code)
    # A stale interrupted directory must not be used, attached, or deleted.
    stale=work/'.corpus-r0-partial-stale';stale.mkdir();(stale/'partial').write_text('interruption')
    assert 'COMMITTED' in execute(); assert stale.exists()
    receipt=dict(line.split('\t',1) for line in (out/'receipt.tsv').read_text().splitlines())
    print('receipt:',receipt)
    assert int(receipt['rejected_docs'])==10,receipt
    assert int(receipt['duplicate_docs'])==3,receipt
    assert sum(int(receipt[f'{r}_docs']) for r in ['TRAIN','DEV','TEST'])==17
    assert receipt['training_started']=='false'
    # Actual independent CLI validates cohort binding, not merely our own reader.
    result=verify_cohort(out);print('native cohort preflight:', result.strip());assert 'SML_COHORT_NATIVE_MANIFEST_MATCH' in result
    roles={}; cohorts={}
    for role in ['TRAIN','DEV','TEST']:
        with (out/'cohort'/f'{role}.tsv').open() as f:
            next(f); cohort=list(csv.DictReader(f, delimiter='\t'));cohorts[role]=cohort
            roles.update({r['document']:role for r in cohort})
    assert len({roles[k] for k in ['b-trans-fr','b-trans-en','b-family-link','b-author-link']})==1
    assert roles['c-00-original']=='TRAIN' # alias was previously exposed; no DEV/TEST even though alias was removed
    assert len([k for k in roles if k.startswith('c-')])==1
    assert all(not k.startswith('d-') for k in roles)
    for field in ['document','source_family','author_group','content_sha256','normalized_sha256','near_duplicate_group']:
        sets=[{row[field] for row in cohorts[r]} for r in ['TRAIN','DEV','TEST']]
        assert all(not sets[i]&sets[j] for i in range(3) for j in range(i))
    # TEST bytes are physically separated from the native data root; all native rows validate by independent digest + file checks.
    native=(out/'native-manifest.tsv').read_text();assert 'TEST\t' not in native
    assert len(list((out/'evaluator-only-test/docs').glob('*.txt')))==int(receipt['TEST_docs'])
    for line in native.splitlines()[1:]:
        role,path,n,sha,label=line.split('\t');body=(out/'data'/path).read_bytes();assert H(body)==sha and len(body)==int(n)
    # Actual destination preflight and priority handshake at the ordinary
    # A26 reader's entry. No private model or real TEST is touched.
    if TUTOR is not None:
        import fcntl,time
        priority=work/'priority';assert 'SML_STUDY_PRIORITY_INITIALIZED' in call([TUTOR,'study','init',priority])
        need=work/'need.tsv';need.write_text('schema\tSML_IDLE_STUDY_NEED_V1\nparent_sha256\t'+H(b'synthetic parent')+'\ngap_evidence_sha256\t'+H(b'synthetic observed gap')+'\nsource_catalog_sha256\t'+H(b'synthetic catalogue')+'\ntopic\tfr-language\nmax_documents\t256\nmax_bytes\t8388608\n')
        args=[TUTOR,'study','packet',priority,need,S(need),out,S(out/'receipt.tsv'),S(out/'native-manifest.tsv')]
        baseline=call(args);assert 'SML_STUDY_PACKET_VERIFIED' in baseline and 'training_started=false' in baseline
        # TEST directory withheld entirely, exact packet preflight still succeeds.
        tests_only=out/'evaluator-only-test';hidden=work/'evaluator-held';tests_only.rename(hidden)
        try:assert call(args)==baseline
        finally:hidden.rename(tests_only)
        bad_args=args.copy();bad_args[-2]='1'*64;assert 'SML_STUDY_REFUSED' in call(bad_args,1)
        with (priority/'inference-intent.lock').open('rb') as intent:
            fcntl.flock(intent,fcntl.LOCK_SH);assert 'SML_STUDY_DEFERRED' in call(args)
        # Prove the real ordinary reader announces pending intent before
        # opening its deliberately unavailable synthetic input files.
        with (priority/'study-resource.lock').open('rb') as resource:
            fcntl.flock(resource,fcntl.LOCK_EX)
            env=dict(os.environ,SML_STUDY_PRIORITY_ROOT=str(priority));proc=subprocess.Popen([str(READER),'--a26-read','/nonexistent-study-fixture','1'*64,'/nonexistent-study-lessons','2'*64,'/nonexistent-study-journal'],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            try:
                observed=False
                for _ in range(100):
                    with (priority/'inference-intent.lock').open('rb') as intent:
                        try:fcntl.flock(intent,fcntl.LOCK_EX|fcntl.LOCK_NB);fcntl.flock(intent,fcntl.LOCK_UN)
                        except BlockingIOError:observed=True;break
                    time.sleep(.02)
                assert observed and proc.poll() is None,'ordinary reader did not announce pending inference'
                fcntl.flock(resource,fcntl.LOCK_UN);proc.communicate(timeout=10);assert proc.returncode!=0
            finally:
                if proc.poll() is None:proc.kill();proc.communicate()
        print('CORPUS_FACTORY_TUTOR_IDLE_PACKET_E2E_OK')
        # Actual A10-compatible TRAIN framing through the native idle path.
        # The output remains a separate UNADMITTED candidate, not a bulk
        # training order or a receipt usable by the physical worker.
        packet=baseline.split('packet_sha256=',1)[1].split()[0]
        parent=H(b'synthetic parent')
        by_sha={H(originals[row.split('\t')[0]]):row.split('\t')[12].upper() for row in rows}
        train_lines=[r.split('\t') for r in native.splitlines()[1:] if r.startswith('TRAIN\t')]
        attr=work/'language-attribution.tsv'
        attr.write_text('SML_A10_LANGUAGE_ATTRIBUTION_V1\n'+S(out/'native-manifest.tsv')+'\nsha256\tlanguage\treview_evidence_sha256\n'+''.join(c[3]+'\t'+by_sha[c[3]]+'\t'+H(('fixture-review-'+c[3]).encode())+'\n' for c in train_lines))
        frames=work/'frames'
        frame_args=[TUTOR,'study','frames',priority,need,S(need),out,S(out/'receipt.tsv'),S(out/'native-manifest.tsv'),packet,parent,attr,S(attr),frames]
        hidden=work/'hidden-test-for-frames';tests_only.rename(hidden)
        try:
            # Busy inference refuses before creating output.
            with (priority/'inference-intent.lock').open('rb') as intent:
                fcntl.flock(intent,fcntl.LOCK_SH);assert 'SML_STUDY_DEFERRED' in call(frame_args)
            assert not frames.exists()
            wrong=frame_args.copy();wrong[10]='3'*64;assert 'SML_STUDY_REFUSED' in call(wrong,1);assert not frames.exists()
            wrong=frame_args.copy();wrong[9]='4'*64;assert 'SML_STUDY_REFUSED' in call(wrong,1);assert not frames.exists()
            result=call(frame_args);assert 'SML_STUDY_A10_FRAMES_PREPARED' in result and 'admitted=false' in result
            count=0;volume=0
            for lang in ['FR','EN']:
                expected=b''.join(len(data).to_bytes(4,'little')+data for c in train_lines if by_sha[c[3]]==lang for data in [(out/'data'/c[1]).read_bytes()])
                if expected:
                    expected+=b'\0'*4;assert (frames/(lang+'.frames')).read_bytes()==expected
                    rec=(frames/(lang+'.candidate.tsv')).read_text();assert rec.startswith('SML_A10_IDLE_STUDY_CANDIDATE_V1\n'+lang+'\nUNADMITTED_IDLE_STUDY\n') and 'frames_sha256\t'+H(expected) in rec
                    count+=int(next(x.split('\t')[1] for x in rec.splitlines() if x.startswith('documents\t')))
                    volume+=int(next(x.split('\t')[1] for x in rec.splitlines() if x.startswith('utf8_bytes\t')))
                else: assert not (frames/(lang+'.frames')).exists()
            order=(frames/'order.candidate.tsv').read_text().splitlines();assert order[0]=='SML_IDLE_STUDY_A10_ORDER_CANDIDATE_V1' and order[5:]==[c[3] for c in train_lines]
            assert count==int(receipt['TRAIN_docs']) and volume==sum(int(c[2]) for c in train_lines)
            assert 'status\tUNADMITTED_IDLE_STUDY' in (frames/'catalog.tsv').read_text()
            # Exact cold replay, no overwrite and no historical bulk seal.
            old_files={p.name:S(p) for p in frames.iterdir()};assert 'SML_STUDY_REFUSED' in call(frame_args,1)
            assert old_files=={p.name:S(p) for p in frames.iterdir()}
            replay=work/'frames-replay';args2=frame_args.copy();args2[-1]=replay
            assert call(args2)==result;assert old_files=={p.name:S(p) for p in replay.iterdir()}
            # Actual native second disjoint factory packet; transport only.
            packet_root=work/'batch-input';packet_root.mkdir(mode=0o700)
            shutil.copytree(frames,packet_root/'one')
            second_root=work/'second-source';second_root.mkdir();(second_root/'s').mkdir()
            second_rows=[];second_reviews=[];second_labels={}
            for i in range(12):
                ident=f'batch2-{i}';body=data(f'batch2-independent-{i}-',80)
                path='s/'+ident+'.txt';(second_root/path).write_bytes(body)
                lang='en' if i%2 else 'fr';digest=H(body);second_labels[digest]=lang.upper()
                row='\t'.join(map(str,[ident,path,len(body),digest,'batch2-source','a'*40,f'https://example.invalid/{ident}',f'Title {ident}','Synthetic author',f'author-{ident}',f'family-{ident}',f'translation-{ident}',lang,'technical','CC-BY-4.0']))
                second_rows.append(row);second_reviews.append('\t'.join([H(row.encode()),'CC-BY-4.0','CC_BY_ATTRIBUTION_REVIEWED','CLEAR','synthetic-reviewer','fixture-rights-proof']))
            cand2=work/'second-candidates.tsv';cand2.write_text(cols+'\n'+'\n'.join(second_rows)+'\n')
            review2=work/'second-reviews.tsv';review2.write_text('row_sha256\tlicense\trights_review\tpersonal_review\treviewer\tevidence\n'+'\n'.join(second_reviews)+'\n')
            out2=work/'second-committed';assert 'COMMITTED' in call([BIN,second_root,cand2,S(cand2),review2,S(review2),seen,S(seen),out2])
            p2=out2/'native-manifest.tsv';need2=work/'second-need.tsv';need2.write_text(need.read_text().replace(H(b'synthetic catalogue'),H(b'synthetic catalogue second packet')).replace(H(b'synthetic observed gap'),H(b'synthetic observed gap second packet')))
            args2=[TUTOR,'study','packet',priority,need2,S(need2),out2,S(out2/'receipt.tsv'),S(p2)]
            p2res=call(args2);packet2=p2res.split('packet_sha256=',1)[1].split()[0]
            train2=[r.split('\t') for r in p2.read_text().splitlines()[1:] if r.startswith('TRAIN\t')]
            attr2=work/'second-attribution.tsv';attr2.write_text('SML_A10_LANGUAGE_ATTRIBUTION_V1\n'+S(p2)+'\nsha256\tlanguage\treview_evidence_sha256\n'+''.join(c[3]+'\t'+second_labels[c[3]]+'\t'+H(('fixture-review-'+c[3]).encode())+'\n' for c in train2))
            second_frames=packet_root/'two'
            withheld=work/'second-held';(out2/'evaluator-only-test').rename(withheld)
            assert 'SML_STUDY_A10_FRAMES_PREPARED' in call([TUTOR,'study','frames',priority,need2,S(need2),out2,S(out2/'receipt.tsv'),S(p2),packet2,parent,attr2,S(attr2),second_frames])
            roster=work/'batch-roster.tsv'
            header='SML_IDLE_STUDY_A10_BATCH_INPUT_V1\n'+parent+'\n8388608\npacket_dir\tcatalog_sha256\n'
            roster.write_text(header+'one\t'+S(packet_root/'one'/'catalog.tsv')+'\ntwo\t'+S(second_frames/'catalog.tsv')+'\n')
            batch=work/'batch-output';batch_args=[TUTOR,'study','batch',priority,packet_root,roster,S(roster),parent,batch]
            with (priority/'inference-intent.lock').open('rb') as intent:
                fcntl.flock(intent,fcntl.LOCK_SH);assert 'SML_STUDY_DEFERRED' in call(batch_args)
            assert not batch.exists()
            resultbatch=call(batch_args);assert 'SML_STUDY_A10_BATCH_PREPARED' in resultbatch and 'packets=2' in resultbatch and 'admitted=false' in resultbatch
            assert 'family_overlap_verified\tfalse' in (batch/'batch.catalog.tsv').read_text()
            for lang in ['FR','EN']:
                streams=[(p/(lang+'.frames')).read_bytes() for p in (packet_root/'one',second_frames) if (p/(lang+'.frames')).exists()]
                if streams:assert (batch/(lang+'.frames')).read_bytes()==b''.join(x[:-4] for x in streams)+b'\0'*4
                else:assert not (batch/(lang+'.frames')).exists()
            # Actual independent CPU fitting oracle: aggregating the transport
            # must sum the exact integer deltas, not quantized weights. Synthetic
            # transport equivalence only; this is not a throughput or language test.
            if A10_ORACLE is not None:
                import struct,array
                checked_coefficients=0
                for lang in ['FR','EN']:
                    inputs=[d/(lang+'.frames') for d in (packet_root/'one',second_frames) if (d/(lang+'.frames')).exists()]
                    if len(inputs)!=2:continue
                    paths=[work/f'batch-oracle-{lang}-{i}.delta' for i in range(3)]
                    for inp,dest in zip(inputs+[batch/(lang+'.frames')],paths):
                        with inp.open('rb') as f,dest.open('xb') as d:
                            q=subprocess.run([A10_ORACLE,'fit'],stdin=f,stdout=d,stderr=subprocess.PIPE,timeout=60)
                        assert q.returncode==0,q.stderr
                        assert dest.stat().st_size==40+(1<<25)*4
                    with paths[0].open('rb') as a,paths[1].open('rb') as b,paths[2].open('rb') as c:
                        assert all(f.read(8)==b'SML10D01' for f in (a,b,c))
                        ta,tb,tc=[struct.unpack('<4Q',f.read(32)) for f in (a,b,c)]
                        assert tuple(x+y for x,y in zip(ta,tb))==tc
                        for _ in range((1<<25)//65536):
                            chunks=[]
                            for f in (a,b,c):
                                v=array.array('i');v.frombytes(f.read(65536*4))
                                if sys.byteorder!='little':v.byteswap()
                                assert len(v)==65536;chunks.append(v)
                            assert all(x+y==z for x,y,z in zip(*chunks))
                            checked_coefficients+=65536
                        assert all(not f.read(1) for f in (a,b,c))
                    for f in paths:f.unlink()
                assert checked_coefficients>=1<<25
                print('SML_A10_BATCH_CPU_DELTA_PARITY_OK',checked_coefficients)
            # Exact cold replay (the output path itself is not part of the receipt).
            replay_batch=batch_args.copy();replay_batch[-1]=work/'batch-replay';assert call(replay_batch)==resultbatch
            assert {p.name:S(p) for p in batch.iterdir()}=={p.name:S(p) for p in replay_batch[-1].iterdir()}
            # Refuse repeated packet/candidate plus changed parent or host budget before output.
            repeated=work/'repeated-roster.tsv';repeated.write_text(header+('one\t'+S(packet_root/'one'/'catalog.tsv')+'\n')*2)
            invalid=batch_args.copy();invalid[5]=repeated;invalid[6]=S(repeated);invalid[-1]=work/'batch-repeated'
            assert 'SML_STUDY_REFUSED' in call(invalid,1) and not invalid[-1].exists()
            invalid=batch_args.copy();invalid[7]='e'*64;invalid[-1]=work/'batch-parent'
            assert 'SML_STUDY_REFUSED' in call(invalid,1) and not invalid[-1].exists()
            too_small=work/'batch-small.tsv';too_small.write_text(roster.read_text().replace('8388608\n','3\n'))
            invalid=batch_args.copy();invalid[5]=too_small;invalid[6]=S(too_small);invalid[-1]=work/'batch-budget'
            assert 'SML_STUDY_REFUSED' in call(invalid,1) and not invalid[-1].exists()
            # Even a same-length frame edit with unchanged catalog cannot commit.
            edited=next(second_frames.glob('*.frames'));original=edited.read_bytes();edited.write_bytes(original[:4]+bytes([original[4]^1])+original[5:])
            invalid=batch_args.copy();invalid[-1]=work/'batch-mutated';assert 'SML_STUDY_REFUSED' in call(invalid,1)
            assert not (invalid[-1]/'batch.catalog.tsv').exists();edited.write_bytes(original)
            print('CORPUS_FACTORY_TUTOR_A10_BATCH_NATIVE_E2E_OK')
            # A freshly re-pinned attribution must not smuggle a DEV identity.
            extra=work/'extra-attr.tsv';dev_row=next(r.split('\t') for r in native.splitlines()[1:] if r.startswith('DEV\t'))
            extra.write_text(attr.read_text()+dev_row[3]+'\tFR\t'+H(b'fixture extra row')+'\n')
            invalid=frame_args.copy();invalid[11]=extra;invalid[12]=S(extra);invalid[-1]=work/'invalid-attribution'
            assert 'SML_STUDY_REFUSED' in call(invalid,1) and not invalid[-1].exists()
            # Synthetic monochrome attribution proves single-language framing.
            # It is a fixture of the transport, not a linguistic label oracle.
            single=work/'single-attr.tsv'
            single.write_text('SML_A10_LANGUAGE_ATTRIBUTION_V1\n'+S(out/'native-manifest.tsv')+'\nsha256\tlanguage\treview_evidence_sha256\n'+''.join(c[3]+'\tFR\t'+H(('fixture-fr-'+c[3]).encode())+'\n' for c in train_lines))
            solo=frame_args.copy();solo[11]=single;solo[12]=S(single);solo[-1]=work/'one-language'
            assert 'SML_STUDY_A10_FRAMES_PREPARED' in call(solo)
            expected=b''.join(len(data).to_bytes(4,'little')+data for c in train_lines for data in [(out/'data'/c[1]).read_bytes()])+b'\0'*4
            assert (solo[-1]/'FR.frames').read_bytes()==expected and not (solo[-1]/'EN.frames').exists()
            # The existing independent native CPU statistics parser must
            # consume the exact FRAME layout; this is a synthetic oracle only.
            if A10_ORACLE is not None:
                import struct,array
                delta=work/'synthetic.delta'
                with (solo[-1]/'FR.frames').open('rb') as f,delta.open('xb') as d:
                    q=subprocess.run([A10_ORACLE,'fit'],stdin=f,stdout=d,stderr=subprocess.PIPE,timeout=60)
                assert q.returncode==0,q.stderr
                assert delta.stat().st_size==40+(1<<25)*4
                with delta.open('rb') as d:
                    assert d.read(8)==b'SML10D01'
                    stats=struct.unpack('<4Q',d.read(32));assert stats[:2]==(count,volume)
                    # Reference trigram-event conservation, independent of
                    # the coefficient/word hashing implementation.
                    tri=0
                    for _ in range(256):
                        chunk=array.array('i');chunk.frombytes(d.read((1<<16)*4))
                        if sys.byteorder!='little':chunk.byteswap()
                        assert len(chunk)==1<<16 and min(chunk)>=0
                        tri+=sum(chunk)
                    assert tri==volume-2*count
                delta.unlink()
                print('SML_A10_SYNTHETIC_NATIVE_CPU_PARSER_OK')
            only_en=work/'only-en.tsv';only_en.write_text(single.read_text().replace('\tFR\t','\tEN\t'))
            solo[11]=only_en;solo[12]=S(only_en);solo[-1]=work/'wrong-language'
            assert 'SML_STUDY_REFUSED' in call(solo,1) and not solo[-1].exists()
            print('CORPUS_FACTORY_TUTOR_A10_IDLE_FRAMES_E2E_OK')
        finally:hidden.rename(tests_only)
    # Accepted and dedup provenance, independent rejection reasons. No prohibited source body opened (these paths intentionally missing).
    prov=list(csv.DictReader((out/'provenance.tsv').open(),delimiter='\t'))
    dup=list(csv.DictReader((out/'duplicates.tsv').open(),delimiter='\t'))
    assert len(prov)==17 and len(dup)==3
    assert all(r['reviewer']=='synthetic-reviewer' and r['creator']=='Synthetic author' and r['license']=='CC-BY-4.0' for r in prov+dup)
    assert {r['document'] for r in dup}=={'c-raw-copy','c-space-copy','c-near-copy'}
    # Rerun idempotent and entire output tree digests exactly equal, stale stage untouched.
    old={str(p.relative_to(out)):S(p) for p in out.rglob('*') if p.is_file()};assert 'REUSED' in execute()
    assert old=={str(p.relative_to(out)):S(p) for p in out.rglob('*') if p.is_file()}
    # Corrupted input bytes and missing accepted input fail before publication.
    f=root/'source-A/a00.txt'; original=f.read_bytes(); f.write_bytes(b'Z'+original[1:]);bad=work/'bad'; result=execute(bad,2);assert 'hash mismatch' in result and not bad.exists();f.write_bytes(original)
    f.unlink();result=execute(bad,2);assert not bad.exists();f.write_bytes(original)
    result=execute(bad,2,candpin='1'*64);assert 'input pin mismatch' in result and not bad.exists()
    result=execute(bad,2,reviewpin='2'*64);assert 'input pin mismatch' in result and not bad.exists()
    # Canonical paths and output separation; nested directory symlink and source root symlink refused.
    alias=work/'root-alias';alias.symlink_to(root,target_is_directory=True)
    alias_cmd=[BIN,alias,cand,S(cand),review,S(review),seen,S(seen),bad]
    assert 'alias' in call(alias_cmd,2) and not bad.exists()
    bdir=root/'source-B'; moved=root/'source-B-real';bdir.rename(moved);bdir.symlink_to(moved,target_is_directory=True)
    assert 'alias' in execute(bad,2) and not bad.exists();bdir.unlink();moved.rename(bdir)
    meta_alias=work/'review-alias';meta_alias.symlink_to(review)
    alias_cmd=[BIN,root,cand,S(cand),meta_alias,S(review),seen,S(seen),bad]
    assert 'alias' in call(alias_cmd,2) and not bad.exists()
    assert 'overlaps input' in execute(root/'forbidden-output',2)
    assert not (root/'forbidden-output').exists()
    # Tampered committed directory must not be replaced or silently reused.
    output_file=next((out/'data/train').glob('*.txt'));output_file.write_bytes(b'tampered');assert 'differs' in execute(code=2);assert output_file.read_bytes()==b'tampered'
    # Independent negative cohort control: add a source family overlap to DEV and recompute pin solely for synthetic negative oracle.
    devfile=out/'cohort/DEV.tsv'; devlines=devfile.read_text().splitlines(); cells=devlines[2].split('\t');cells[1]=cohorts['TRAIN'][0]['source_family'];devlines[2]='\t'.join(cells);devfile.write_text('\n'.join(devlines)+'\n')
    neg=verify_cohort(out,expect=1);print('native independent cross-split negative:',neg.strip())
    print('CORPUS_FACTORY_E2E_OK')
