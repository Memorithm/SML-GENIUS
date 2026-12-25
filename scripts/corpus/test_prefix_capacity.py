"""Actual native capacity mode vs both exact prefix joins on authored fixture."""
import hashlib,os,subprocess,sys,tempfile
from pathlib import Path
from datatrove_export_adapter import HEADER
H=lambda b:hashlib.sha256(b).hexdigest()
def receipt(p):return dict(l.split('\t',1) for l in (p/'receipt.tsv').read_text().splitlines())
def test(binary):
    binary=Path(binary).resolve(strict=True)
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)/'r0';root.mkdir();(root/'documents').mkdir()
        a=' '.join(f'example{i}' for i in range(50))
        docs=[('a',a),('b',a),('c',' '.join(f'other{i}' for i in range(55))),('short',' '.join(['x'*50,'y'*50,'z'*50]))]
        rows=[HEADER];total=0
        for ident,text in docs:
            b=text.encode();total+=len(b);rel=f'documents/{ident}.txt';(root/rel).write_bytes(b)
            rows.append('\t'.join([ident,rel,str(len(b)),H(b),'fixture','a'*40,'https://example.invalid','title','creator','author','family','work','en','technical','CC-BY-4.0']))
        raw=('\n'.join(rows)+'\n').encode();(root/'candidates.tsv').write_bytes(raw)
        def run(name,flags,disk=20<<20,part=1<<20,pin=H(raw),success=True):
            out=Path(td)/name
            cmd=[str(binary),*flags,str(out),str(total),str(disk),str(part),str(root),pin]
            res=subprocess.run(cmd,capture_output=True,check=False,timeout=60)
            assert (res.returncode==0)==success,res.stderr.decode()
            if success:return receipt(out)
            assert not out.exists()
        c=run('capacity',['--capacity-only','--short-quarantine'])
        cr=run('rare-capacity',['--capacity-only','--rare-first','--short-quarantine'])
        j=run('join',['--short-quarantine'])
        jr=run('rare-join',['--short-quarantine','--rare-first'])
        for cap,actual,name in [(c,j,"join"),(cr,jr,"rare-join")]:
            assert cap['schema']=='SML_CORPUS_EXTERNAL_PREFIX_CAPACITY_V1'
            assert cap['complete_prefix_join']=='false' and cap['pair_work_proven']=='false' and cap['rights_admitted']=='false'
            assert cap['short_documents']=='1' and cap['documents']=='4'
            assert cap['shingle_entries']==actual['shingle_entries'] and cap['prefix_entries']==actual['prefix_entries']
            assert int(cap['selected_prepair_spool_bytes'])+8*int(actual['pair_occurrences'])+(Path(td)/name/'exact.tsv').stat().st_size==int(actual['spool_written_bytes'])
            assert cap['selected_prepair_spool_fits']=='true' and cap['selected_prepair_partition_fits']=='true'
        assert j['exact_positive']==jr['exact_positive']=='1' and j['exact_sha256']==jr['exact_sha256']
        compact=run('compact-rare',['--compact-rare-first','--short-quarantine'])
        for k in ('documents','input_bytes','shingle_entries','prefix_entries','prefix_visits','pair_occurrences','unique_candidates','exact_positive','exact_sha256','comparison_work','short_ledger_sha256'):
            assert compact[k]==jr[k],(k,compact[k],jr[k])
        window=run('compact-window',['--compact-window-rare-first','--short-quarantine'])
        assert window['pair_enumeration']=='length_window_exact'
        assert int(window['enumerated_pair_visits'])==int(window['pair_occurrences'])
        assert int(window['length_rejected_pair_visits'])==int(window['prefix_visits'])-int(window['pair_occurrences'])
        for k in ('documents','input_bytes','shingle_entries','prefix_entries','prefix_visits','pair_occurrences','unique_candidates','exact_positive','exact_sha256','comparison_work','spool_written_bytes','short_ledger_sha256'):
            assert compact[k]==window[k],(k,compact[k],window[k])
        assert (Path(td)/'compact-rare'/'exact.tsv').read_bytes()==(Path(td)/'compact-window'/'exact.tsv').read_bytes()
        run('window-and-census',['--compact-window-rare-first','--collision-census','--short-quarantine'],success=False)
        run('window-and-compact',['--compact-window-rare-first','--compact-rare-first','--short-quarantine'],success=False)
        assert compact['prefix_storage']=='compact_ordinal_recomputed'
        assert int(jr['spool_written_bytes'])-int(compact['spool_written_bytes'])==24*int(jr['shingle_entries'])
        run('compact-and-census',['--compact-rare-first','--collision-census','--short-quarantine'],success=False)
        for name,flags,actual in [('census',['--collision-census','--short-quarantine'],j),
                                  ('rare-census',['--collision-census','--rare-first','--short-quarantine'],jr)]:
            observed=run(name,flags)
            assert observed['schema']=='SML_CORPUS_EXTERNAL_PREFIX_COLLISION_CENSUS_V1'
            for k in ('documents','input_bytes','shingle_entries','prefix_entries','prefix_visits','pair_occurrences'):
                assert observed[k]==actual[k],(name,k,observed[k],actual[k])
            assert int(observed['occurrence_spool_bytes'])==8*int(actual['pair_occurrences'])
            assert observed['complete_prefix_join']=='false' and observed['pair_work_proven']=='false'
            assert not (Path(td)/name/'exact.tsv').exists()
        run('both-preflight',['--capacity-only','--collision-census','--short-quarantine'],success=False)
        run('tiny-census',['--collision-census','--short-quarantine'],1,36,success=False)
        tiny=run('tiny',['--capacity-only','--short-quarantine'],1,36)
        assert tiny['selected_prepair_spool_fits']=='false' and tiny['complete_prefix_join']=='false'
        run('wrong-pin',['--capacity-only','--short-quarantine'],pin='b'*64,success=False)
        run('short-not-enabled',['--capacity-only'],success=False)
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)/'r0';root.mkdir();(root/'documents').mkdir()
        rows=[HEADER];total=0
        for i in range(24):
            text=' '.join(f'common{j%17}' for j in range(20+i))+ ' '+' '.join(f'unique{i%4}-{j}' for j in range(10+(i%5)*7))
            raw=text.encode();total+=len(raw);ident=f'd{i:02}';rel=f'documents/{ident}.txt';(root/rel).write_bytes(raw)
            rows.append('\t'.join([ident,rel,str(len(raw)),H(raw),'fixture','a'*40,'https://example.invalid','title','creator','author','family','work','en','technical','CC-BY-4.0']))
        raw=('\n'.join(rows)+'\n').encode();(root/'candidates.tsv').write_bytes(raw)
        for tag,flags in [('ordinary',[]),('rare',['--rare-first'])]:
            outputs=[]
            for mode in ('join','census'):
                out=Path(td)/(tag+'-'+mode)
                subprocess.run([str(binary),*flags,*(['--collision-census'] if mode=='census' else []),str(out),str(total),str(20<<20),str(1<<20),str(root),H(raw)],check=True,capture_output=True,timeout=60)
                outputs.append(receipt(out))
            j,c=outputs
            assert int(j['prefix_visits'])>0
            assert all(j[k]==c[k] for k in ('shingle_entries','prefix_entries','prefix_visits','pair_occurrences'))
            assert int(j['pair_occurrences'])<=int(j['prefix_visits'])
            if tag=='rare':
                out=Path(td)/'compact'
                subprocess.run([str(binary),'--compact-rare-first',str(out),str(total),str(20<<20),str(1<<20),str(root),H(raw)],check=True,capture_output=True,timeout=60)
                compact=receipt(out)
                assert all(j[k]==compact[k] for k in ('shingle_entries','prefix_entries','prefix_visits','pair_occurrences','unique_candidates','exact_positive','exact_sha256','comparison_work'))
                assert int(j['spool_written_bytes'])-int(compact['spool_written_bytes'])==24*int(j['shingle_entries'])
                window_out=Path(td)/'window'
                subprocess.run([str(binary),'--compact-window-rare-first',str(window_out),str(total),str(20<<20),str(1<<20),str(root),H(raw)],check=True,capture_output=True,timeout=60)
                window=receipt(window_out)
                assert all(compact[k]==window[k] for k in ('shingle_entries','prefix_entries','prefix_visits','pair_occurrences','unique_candidates','exact_positive','exact_sha256','comparison_work','spool_written_bytes'))
                assert (out/'exact.tsv').read_bytes()==(window_out/'exact.tsv').read_bytes()
                assert int(window['length_rejected_pair_visits'])==int(window['prefix_visits'])-int(window['pair_occurrences'])
    print('PREFIX_CAPACITY_AND_COLLISION_CENSUS_EXACT_SYNTHETIC_OK')
if __name__=='__main__':test(sys.argv[1])
