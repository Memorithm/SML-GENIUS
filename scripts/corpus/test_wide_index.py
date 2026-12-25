#!/usr/bin/env python3
"""Bound the widened native index and history conflict path with authored metadata."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

BIN=Path(sys.argv[1]).resolve(strict=True)
H=lambda b:hashlib.sha256(b).hexdigest()
S=lambda p:H(p.read_bytes())
def key(n):return H(b'SML_CORPUS_INDEX_KEY_V1\0\x00'+n.encode())
def run(args,ok=True):
    p=subprocess.run([str(x) for x in args],capture_output=True,text=True,timeout=120)
    assert (p.returncode==0)==ok,(p.returncode,p.stdout,p.stderr)
    return p.stdout+p.stderr
HEADER='document\traw_sha256\tnormalized_sha256\tmetadata_sha256\tsource_family\tauthor_group\ttranslation_group\n'
N=101000
positive_bodies={0:' '.join(f'word{i}' for i in range(80)).encode(),N-1:(' '.join(f'word{i}' for i in range(79))+' last').encode()}
with tempfile.TemporaryDirectory(prefix='wide-index-synthetic-') as td:
    p=Path(td); segments=[]; role_rows=[]
    for i,start in enumerate(range(0,N,8000)):
        lines=[]
        for j in range(start,min(N,start+8000)):
            name=f'd-{j:06}';family='late-bridge' if j in (0,50000,N-1) else 'f-'+name
            raw=positive_bodies.get(j,('raw'+name).encode())
            norm=positive_bodies.get(j,('norm'+name).encode())
            lines.append('\t'.join((name,H(raw),H(norm),H(('metadata'+name).encode()),family,'a-'+name,'t-'+name))+'\n')
            role_rows.append((key(name),'TRAIN_EXPOSED' if j==0 else 'DEV_FROZEN' if j==50000 else 'NEW'))
        src=p/f'source-{i}.tsv';src.write_text(HEADER+''.join(lines));out=p/f'segment-{i}'
        run([BIN,'build',src,S(src),out,len(lines)]);idx=out/'index.bin';segments.extend((idx,S(idx)))
    assert len(segments)==26
    assert 'segment or posting cap' in run([BIN,'merge',p/'legacy',N*6,*segments],False)
    assert 'aggregate posting cap exceeded' in run([BIN,'merge-wide',p/'underbudget',N*6-1,*segments],False)
    out=p/'wide';run([BIN,'merge-wide',out,N*6,*segments]);idx=out/'index.bin';receipt=dict(l.split('\t') for l in (out/'receipt.tsv').read_text().splitlines());assert int(receipt['identity_count'])==N and int(receipt['postings'])==N*6 and int(receipt['edges'])==2 and receipt['admitted']=='false'
    roles=p/'roles.tsv';roles.write_text('document_sha256\trole\n'+''.join(f'{a}\t{b}\n' for a,b in sorted(role_rows)));near=p/'near.tsv';near.write_text('left_document_sha256\tright_document_sha256\n');bodies=p/'bodies';bodies.mkdir();args=[idx,S(idx),roles,S(roles),near,S(near),bodies]
    assert 'index posting cap' in run([BIN,'reconcile',*args,p/'legacy-reconcile'],False)
    assert 'index posting cap' in run([BIN,'reconcile-wide',*args,p/'under-reconcile',N*6-1,1,1],False)
    r=p/'reconcile';run([BIN,'reconcile-wide',*args,r,N*6,1,1]);rec=dict(l.split('\t') for l in (r/'receipt.tsv').read_text().splitlines());assert rec['conflicting_components']=='1' and rec['quarantined_new']=='1' and rec['retire_evaluation_successor']=='1' and rec['retained_historical']=='1' and rec['split_admitted']=='false' and rec['near_search_complete']=='false' and rec['training_started']=='false'
    decisions={row.split('\t')[0]:row.split('\t')[3] for row in (r/'reconciliation.tsv').read_text().splitlines()[1:]};assert decisions[key('d-000000')]=='PRESERVE_HISTORY' and decisions[key('d-050000')]=='RETIRE_EVAL_SUCCESSOR' and decisions[key('d-100999')]=='QUARANTINE_NEW'
    assert 'wide index resource envelope' in run([BIN,'reconcile-wide',*args,p/'over',6000001,1,1],False)
    # Positive exact body verification over more than the legacy 600k postings,
    # without creating synthetic TRAIN/DEV/TEST roles for this filter operation.
    for j,b in positive_bodies.items():(bodies/f'{key(f"d-{j:06}")}.txt').write_bytes(b)
    near_filter=p/'positive-proposal.tsv';left,right=sorted(key(f'd-{j:06}') for j in positive_bodies)
    near_filter.write_text(f'left_document_sha256\tright_document_sha256\n{left}\t{right}\n')
    filter_args=[idx,S(idx),near_filter,S(near_filter),bodies]
    assert 'index posting cap' in run([BIN,'filter-near',*filter_args,p/'filter-legacy'],False)
    assert 'index posting cap' in run([BIN,'filter-near-wide',*filter_args,p/'filter-undercap',N*6-1,1,4096],False)
    assert 'raw body pin or bound' in run([BIN,'filter-near-wide',*filter_args,p/'filter-underread',N*6,1,1],False)
    f=p/'filter-wide';run([BIN,'filter-near-wide',*filter_args,f,N*6,1,4096])
    fr=dict(l.split('\t') for l in (f/'receipt.tsv').read_text().splitlines())
    assert fr['examined']==fr['verified']=='1' and fr['rejected']=='0' and fr['split_admitted']=='false' and fr['training_started']=='false'
    assert (f/'verified.tsv').read_bytes()==near_filter.read_bytes()
    print('CORPUS_R6_WIDE_RECOVERY_SYNTHETIC_OK identities=101000 postings=606000 late_bridge=true legacy_refused=true no_training=true')
