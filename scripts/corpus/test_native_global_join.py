"""Actual native synthetic end-to-end catalog -> exact join -> positive recheck."""
import json,os,sys,tempfile
from pathlib import Path
import native_candidate_catalog as n
import native_global_join as g

def test(index,lid,prefix):
    index,lid,prefix=[Path(p).resolve(strict=True) for p in (index,lid,prefix)]
    ip=n.hash_regular(index,1<<30,False)[0];lp=n.hash_regular(lid,1<<30,False)[0];pp=n.hash_regular(prefix,1<<30,False)[0]
    old=os.umask(0o077)
    try:
        with tempfile.TemporaryDirectory() as td:
            root=Path(td);prepared=root/'prepared';prepared.mkdir()
            cat_rows=['candidate_root\tcandidate_sha256'];idx_rows=['index_path\tindex_sha256\tpostings'];batches=[]
            totals={'documents':0,'body_bytes':0,'metadata_bytes':0,'language_matched':0,'postings':0}
            a=' '.join(f'exemple{i}' for i in range(60))
            sources=[('an-debates','a'*64,[('one',a),('two',' '.join(f'other{i}' for i in range(60)))]),('an-written-qa','b'*64,[('three',a),('four',' '.join(f'rest{i}' for i in range(70)))] )]
            for i,(kind,source_pin,docs) in enumerate(sources,1):
                meta={'source':kind,'revision':'d'*40,'url':'https://example.invalid','title':'Example','creator':'synthetic','author_group':'common_author','source_family':kind,'translation_group':'work','language':'fr','domain':'synthetic','license':'CC-BY-4.0'}
                shard=root/f'source-{i}.jsonl';raw=b''.join(n.canon({'id':ident,'text':body,'metadata':meta,'media':[]}) for ident,body in docs);shard.write_bytes(raw)
                sh=n.Shard(kind,source_pin,source_pin,shard,n.H(raw),len(raw),len(docs))
                part=prepared/f'batch-{i:05d}';r,rpin=n.prepare_one(part,sh,index,lid,ip,lp)
                batches.append({'path':part.name,'receipt_sha256':rpin,'candidate_sha256':r['candidate_sha256'],'index_sha256':r['index_sha256'],'language_observations_sha256':r['language_observations_sha256']})
                cat_rows.append(f"{part/'r0'}\t{r['candidate_sha256']}");idx_rows.append(f"{part/'index'/'index.bin'}\t{r['index_sha256']}\t{6*len(docs)}")
                totals['documents']+=len(docs);totals['body_bytes']+=r['body_bytes'];totals['metadata_bytes']+=r['candidate_metadata_bytes'];totals['language_matched']+=r['matched'];totals['postings']+=6*len(docs)
            cr=('\n'.join(cat_rows)+'\n').encode();ir=('\n'.join(idx_rows)+'\n').encode()
            (prepared/'candidate-roots.tsv').write_bytes(cr);(prepared/'index-catalog.tsv').write_bytes(ir)
            c={'schema':'sml.native-candidate-catalog/v1','source_profile':'french-parliament-supplement-v1','source_catalogs':[{'kind':k,'sha256':p} for k,p,_ in sources],'native_index_sha256':ip,'native_language_sha256':lp,'batches':batches,'totals':totals,'capacity':{k:True for k in ('r1_current_segments_fit','r1_current_postings_fit','near_current_docs_fit','near_current_metadata_fits','global_document_identities_unique')},'candidate_roots_sha256':n.H(cr),'index_catalog_sha256':n.H(ir),'rights_verified':False,'history_verified':False,'admitted':False,'training_started':False}
            blob=n.canon(c);catalog=prepared/'catalog.json';catalog.write_bytes(blob)
            common=(catalog,n.H(blob),index,ip,prefix,pp)
            out=root/'global';r=g.run(*common,out,32<<20,1<<20,512<<20,60)
            assert r['status']=='exact_global_preparation_complete' and r['complete_prefix_join'] and r['split_admitted'] is False
            recheck=json.loads((out/'positive-recheck'/'receipt.json').read_bytes());assert recheck['verified_pairs']==1 and recheck['all_positive_edges_reverified'] and not recheck['admitted']
            window_out=root/'global-window';wr=g.run(*common,window_out,32<<20,1<<20,512<<20,60,True)
            assert wr['status']=='exact_global_preparation_complete' and wr['complete_prefix_join'] and not wr['split_admitted']
            assert wr['pair_enumeration_profile']=='length_window_exact'
            assert wr['enumerated_pair_visits']==wr['pair_occurrences']
            assert wr['length_rejected_pair_visits']==wr['prefix_visits']-wr['pair_occurrences']
            assert (out/'near'/'exact.tsv').read_bytes()==(window_out/'near'/'exact.tsv').read_bytes()
            assert g.exact_pair_budget(g.MAX_VISITS+1,1,True) and not g.exact_pair_budget(g.MAX_VISITS+1,1,False)
            assert not g.exact_pair_budget(g.MAX_VISITS+1,g.MAX_VISITS+1,True)
            try:g.check_window_receipt({'pair_enumeration':'length_window_exact','enumerated_pair_visits':'2','length_rejected_pair_visits':'9','legacy_theoretical_visit_cap_fits':'true'},10,1)
            except ValueError:pass
            else:raise AssertionError('forged work receipt accepted')
            blocked=g.run(*common,root/'blocked',1,40,512<<20,60)
            assert blocked['status']=='blocked_collision_census_budget' and not blocked['complete_prefix_join']
            (prepared/'candidate-roots.tsv').write_bytes(cr+b'foreign')
            try:g.run(*common,root/'mutated',32<<20,1<<20,512<<20,60)
            except ValueError:pass
            else:raise AssertionError('mutated roster accepted')
            assert not (root/'mutated').exists()
    finally:os.umask(old)
    print('NATIVE_GLOBAL_PREPARATION_ACTUAL_SYNTHETIC_OK')
if __name__=='__main__':test(*sys.argv[1:])
