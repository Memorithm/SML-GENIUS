#!/usr/bin/env python3
"""Hierarchical merge versus one exact native reference on 40 synthetic segments."""
import hashlib,json,subprocess,sys,tempfile
from pathlib import Path
from merge_index_catalog import merge
BIN=Path(sys.argv[1]).resolve(strict=True);H=lambda b:hashlib.sha256(b).hexdigest();S=lambda p:H(p.read_bytes())
HEADER='document\traw_sha256\tnormalized_sha256\tmetadata_sha256\tsource_family\tauthor_group\ttranslation_group\n'
with tempfile.TemporaryDirectory(prefix='native-catalog-merge-fixture-') as td:
    p=Path(td);entries=[];all_lines=[]
    for i in range(40):
        names=[f'd-{i:02}-{j}' for j in range(9)]
        rows=['\t'.join((n,H(('raw-'+n).encode()),H(('norm-'+n).encode()),H(('row-'+n).encode()),'same-family' if j==0 else n,'author-'+n,'translation-'+n))+'\n' for j,n in enumerate(names)]
        all_lines.extend(rows);inp=p/f'in-{i}.tsv';inp.write_text(HEADER+''.join(rows));out=p/f'shard-{i}'
        subprocess.run([BIN,'build',inp,S(inp),out,'9'],check=True,capture_output=True)
        idx=out/'index.bin';entries.append(f'{idx}\t{S(idx)}\t54\n')
    catalog=p/'catalog.tsv';catalog.write_text('index_path\tindex_sha256\tpostings\n'+''.join(entries));out=p/'out';merge(BIN,catalog,S(catalog),out,2160)
    r=json.loads((out/'catalog-receipt.json').read_text());assert r['original_segments']==40 and r['merged_postings']==2160 and len(r['levels'])==1
    inp=p/'whole.tsv';inp.write_text(HEADER+''.join(all_lines));base=p/'base';subprocess.run([BIN,'build',inp,S(inp),base,'360'],check=True,capture_output=True)
    reference=p/'reference';idx=base/'index.bin';subprocess.run([BIN,'merge-wide',reference,'2160',idx,S(idx)],check=True,capture_output=True)
    for name in ('index.bin','edges.bin'):assert (out/name).read_bytes()[40:]==(reference/name).read_bytes()[40:]
    try:merge(BIN,catalog,S(catalog),p/'bad',2159)
    except ValueError as e:assert 'catalog total posting cap' in str(e)
    else:raise AssertionError('underbudget catalog accepted')
    assert not (p/'bad').exists();print('CORPUS_HIERARCHICAL_INDEX_SYNTHETIC_OK segments=40 documents=360 exact_payload_parity=true explicit_budget_refused=true')
