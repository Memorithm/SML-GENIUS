#!/usr/bin/env python3
"""Synthetic-only fixture and independent native cohort CLI verification."""
import csv, hashlib, os, shutil, subprocess, sys, tempfile
from pathlib import Path
ROOT=Path(__file__).parent
if len(sys.argv) not in (3,5):
    raise SystemExit('usage: test_corpus_factory.py FACTORY_BIN COHORT_BIN [TUTOR_BIN READER_BIN]')
BIN=Path(sys.argv[1]).resolve(strict=True)
CHECK=Path(sys.argv[2]).resolve(strict=True)
TUTOR=Path(sys.argv[3]).resolve(strict=True) if len(sys.argv)==5 else None
READER=Path(sys.argv[4]).resolve(strict=True) if len(sys.argv)==5 else None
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
