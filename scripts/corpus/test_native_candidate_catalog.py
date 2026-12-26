import json,os,sqlite3,tempfile,unittest
from pathlib import Path
import native_candidate_catalog as n

class NativeCandidateCatalog(unittest.TestCase):
    def test_exact_projection_and_native_batch_if_binaries_available(self):
        with tempfile.TemporaryDirectory() as t:
            old=os.umask(0o077)
            try:
                root=Path(t);root.chmod(0o700)
                shard=root/'candidate.jsonl';metadata={'source':'synthetic','revision':'a'*40,'url':'https://example.invalid/synthetic','title':'Example synthetic title','creator':'Example author','author_group':'author-syn','source_family':'source-syn','translation_group':'work-syn','language':'en','domain':'technical-candidate-not-reviewed','license':'CC-BY-4.0'}
                values=[{'id':f'synthetic-{i}','text':('The system stores data and validates each reference before processing the document. '*10)+str(i),'metadata':metadata,'media':[]} for i in range(2)];raw=b''.join(n.canon(x) for x in values);shard.write_bytes(raw);s=n.Shard('science','b'*64,'c'*64,shard,n.H(raw),len(raw),2);cp,body=n.exact_source_projection(s);self.assertEqual(body,sum(len(x['text'].encode()) for x in values));self.assertEqual(len(cp),64)
                dest=root/' r0';n.export([(shard,s.digest)],dest);check=n.read_candidates(dest,2);self.assertEqual(check[:3],(cp,(dest/'candidates.tsv').stat().st_size,body))
                # Tampering receipt or row data does not silently redefine the source projection.
                rp=dest/'review-request.tsv';rp.write_bytes(rp.read_bytes()+b'x');
                with self.assertRaises(ValueError):n.read_candidates(dest,2)
                (dest/'review-request.tsv').write_text('row_sha256\t'+n.R0_HEADER+'\n'+''.join(n.H(x.encode())+'\t'+x+'\n' for x in (dest/'candidates.tsv').read_text().splitlines()[1:]));self.assertEqual(n.read_candidates(dest,2)[0],cp)
                if 'SML_INDEX_BIN' in os.environ and 'SML_LID_BIN' in os.environ:
                    index=Path(os.environ['SML_INDEX_BIN']);lid=Path(os.environ['SML_LID_BIN']);ip=n.hash_regular(index,1<<30,False)[0];lp=n.hash_regular(lid,1<<30,False)[0]
                    part=root/'batch';r,pin=n.prepare_one(part,s,index,lid,ip,lp);self.assertFalse(r['admitted']);self.assertEqual(r['body_bytes'],body);self.assertEqual(n.prepare_one(part,s,index,lid,ip,lp),(r,pin))
                    with self.assertRaises(ValueError):n.validate_batch(part,s,'d'*64,lp)
                    # Actual native negative: forge an internally self-consistent
                    # index segment and both receipts without changing inputs.
                    # Shape/digest checks alone accept the re-pin, cold native
                    # replay must fail, leaving the retained evidence intact.
                    segment=part/'index'/'index.bin';original=segment.read_bytes()
                    altered=original[:-1]+bytes([original[-1]^1]);segment.write_bytes(altered)
                    new_hash=n.H(altered);ixr=part/'index'/'receipt.tsv'
                    ixr.write_text(ixr.read_text().replace(r['index_sha256'],new_hash))
                    forged=dict(r,index_sha256=new_hash,index_receipt_sha256=n.H(ixr.read_bytes()))
                    (part/'receipt.json').write_bytes(n.canon(forged))
                    self.assertEqual(n.validate_batch(part,s,ip,lp)[0],forged)
                    with self.assertRaisesRegex(ValueError,'native replay mismatch'):
                        n.prepare_one(part,s,index,lid,ip,lp)
                    self.assertEqual(segment.read_bytes(),altered)
            finally:os.umask(old)

    def test_cold_replay_refuses_re_pinned_native_output(self):
        # This is an orchestration test, not a native LID/index qualification.
        # The mocked subprocess stands for an independently re-executed binary.
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as t:
            old=os.umask(0o077)
            try:
                root=Path(t);part=root/'batch';part.mkdir()
                (part/'r0').mkdir();(part/'index').mkdir();(part/'lang').mkdir()
                original={'index':{'index.bin':b'index evidence','receipt.tsv':b'index receipt'},
                          'lang':{'observations.tsv':b'observed verdict','policy.txt':b'policy','receipt.tsv':b'language receipt'}}
                for kind,files in original.items():
                    for name,body in files.items():(part/kind/name).write_bytes(body)
                index=root/'index-bin';lid=root/'lang-bin';index.write_bytes(b'index');lid.write_bytes(b'language')
                ip=n.hash_regular(index,1<<30,False)[0];lp=n.hash_regular(lid,1<<30,False)[0]
                shard=n.Shard('science','a'*64,'b'*64,root/'input','c'*64,1,1)
                r={'candidate_sha256':'d'*64,'body_bytes':1}
                calls=[]
                def run(args,**kw):
                    calls.append(args)
                    dest=Path(args[4]);dest.mkdir()
                    for name,body in original[dest.name].items():(dest/name).write_bytes(body)
                with patch.object(n.subprocess,'run',side_effect=run):
                    n.verify_native_replay(part,shard,index,lid,ip,lp,r)
                    self.assertEqual(len(calls),2)
                    # Replace both artifact and its local receipt as an
                    # adversarial self-consistent re-pin; replay still fails.
                    (part/'lang'/'observations.tsv').write_bytes(b'false but locally re-pinned verdict')
                    (part/'lang'/'receipt.tsv').write_bytes(b'new local digest')
                    with self.assertRaisesRegex(ValueError,'native replay mismatch'):
                        n.verify_native_replay(part,shard,index,lid,ip,lp,r)
                    self.assertEqual((part/'lang'/'observations.tsv').read_bytes(),b'false but locally re-pinned verdict')
                    self.assertFalse(any(x.name.startswith('.native-candidate-replay-') for x in root.iterdir()))
            finally:os.umask(old)

    def test_global_identity_collision_and_inode_guard(self):
        from unittest.mock import patch
        from types import SimpleNamespace
        with tempfile.TemporaryDirectory() as t:
            root=Path(t);out=root/'output';src=root/'source';src.mkdir()
            for ordinal,ids in [(1,['a','b']),(2,['c','a'])]:
                part=root/f'batch-{ordinal}';(part/'r0').mkdir(parents=True)
                (part/'r0'/'candidates.tsv').write_text(n.R0_HEADER+'\n'+''.join(i+'\tignored\n' for i in ids))
            db=sqlite3.connect(':memory:')
            db.execute('CREATE TABLE identities (id TEXT PRIMARY KEY COLLATE BINARY) WITHOUT ROWID')
            n.add_batch_identities(db,root/'batch-1',2)
            with self.assertRaisesRegex(ValueError,'duplicate document identity'):
                n.add_batch_identities(db,root/'batch-2',2)
            db.close()
            roster=[n.Shard('science','a'*64,'b'*64,src/'one','c'*64,1,800)]
            with patch.object(n.shutil,'disk_usage',return_value=SimpleNamespace(free=101*n.GIB)):
                with patch.object(n.os,'statvfs',return_value=SimpleNamespace(f_files=10000,f_favail=1843)):
                    with self.assertRaisesRegex(ValueError,'free inodes'):
                        n.check_output_envelope(out,roster)
                with patch.object(n.os,'statvfs',return_value=SimpleNamespace(f_files=10000,f_favail=1844)):
                    self.assertEqual(n.check_output_envelope(out,roster),1844)
                with self.assertRaisesRegex(ValueError,'source/output overlap'):
                    n.check_output_envelope(src/'nested',roster)
                with self.assertRaisesRegex(ValueError,'output path'):
                    n.check_output_envelope(root/'bad\tname',roster)

    def test_explicit_source_profiles_do_not_overlap_or_mint_roles(self):
        pair=[('science',None,'a'),('dgt',None,'b')]
        fr=[('an-debates',None,'c'),('an-written-qa',None,'d')]
        n.require_profile(pair,'bilingual-base-v1')
        n.require_profile(fr,'french-parliament-supplement-v1')
        n.require_profile(pair+fr,'bilingual-plus-french-parliament-v1')
        for sources,profile in [(pair+fr,'bilingual-base-v1'),(fr,'bilingual-base-v1'),
                                (pair+fr[:1],'bilingual-plus-french-parliament-v1'),(fr*2,'french-parliament-supplement-v1')]:
            with self.assertRaises(ValueError):n.require_profile(sources,profile)

class FullLegi(unittest.TestCase):
    def fixture(self,root):
        root.chmod(0o700)
        ledger=root/'candidate-ledger.sqlite3'
        archive='a'*64
        version='20261108-140000';asof='2026-11-08'
        url='https://echanges.dila.gouv.fr/OPENDATA/LEGI/Freemium_legi_global_'+version+'.tar.gz'
        f1='LEGITEXT000000000001';f2='LEGITEXT000000000002';f3='LEGITEXT000000000003'
        ids=[f'LEGIARTI{i:012d}' for i in range(1,6)]
        suffix=' règle documentée dans cet article et applicable à la version retenue.'*3
        texts=['texte commun'+suffix,'texte commun'+suffix,'texte distinct'+suffix,'contact exclu'+suffix,'court']
        specs=[(f1,f1,'ELIGIBLE_UNREVIEWED',ids[0]),(f2,f1,'EXACT_DUPLICATE_ALIAS',ids[0]),(f2,f1,'ELIGIBLE_UNREVIEWED',ids[2]),(f3,f3,'CONTACT_REVIEW',None),(f3,f3,'NATIVE_SHORT_REVIEW',None)]
        with sqlite3.connect(ledger) as db:
            db.execute('CREATE TABLE staged(id TEXT PRIMARY KEY,family TEXT NOT NULL,component TEXT NOT NULL,state TEXT NOT NULL,starts TEXT NOT NULL,ends TEXT NOT NULL,body_sha TEXT NOT NULL,body_bytes INTEGER NOT NULL,number TEXT NOT NULL,status TEXT NOT NULL,body TEXT,source_member_sha TEXT NOT NULL,representative TEXT)')
            db.execute('CREATE TABLE stage_progress(singleton INTEGER PRIMARY KEY,archive_sha TEXT,members INTEGER,selected INTEGER,complete INTEGER)')
            db.execute('INSERT INTO stage_progress VALUES(1,?,10,5,1)',(archive,))
            for i,(f,c,status,rep) in enumerate(specs):
                body=texts[i].encode()
                db.execute('INSERT INTO staged VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)',(ids[i],f,c,'VIGUEUR','2020-01-01','2999-01-01',n.H(body),len(body),str(i+1),status,texts[i] if status=='ELIGIBLE_UNREVIEWED' else None,'b'*64,rep))
        docs=[]
        for i in (0,2):
            f,c,_,_=specs[i]
            metadata={'source':'dila-legi','revision':archive,'url':url,'title':f'Article {ids[i]} {i+1} (VIGUEUR; 2020-01-01 to 2999-01-01, as of {asof})','creator':'Direction de l’information légale et administrative (DILA)','author_group':'dila','source_family':'legi-'+f,'translation_group':'legi-component-'+c,'language':'fr','domain':'legal-versioned-candidate','license':'Etalab-Open-License','valid_from':'2020-01-01','valid_until_exclusive':'2999-01-01','as_of':asof,'article_state':'VIGUEUR','source_catalog_url':n.LEGI_CATALOGUE}
            docs.append({'id':'legi-'+ids[i],'text':texts[i],'media':[],'metadata':metadata})
        raw=b''.join(n.canon(d) for d in docs);(root/'candidate-00000.jsonl').write_bytes(raw)
        m={'schema':'sml.legi-full-stock-unreviewed-candidates/v1','source_version':version,'source_url':url,'as_of':asof,'catalogue_url':n.LEGI_CATALOGUE,'catalogue_licence':'Licence Ouverte v2.0','source_archive_sha256':archive,'source_receipt_sha256':'c'*64,'source_census_sha256':'d'*64,'ledger_sha256':n.H(ledger.read_bytes()),'source_run_id':'123','run_id':'456','control_sha':'a'*40,'counts':{'selected':5,'selected_utf8_bytes':sum(len(t.encode()) for t in texts)},'dispositions':{'ELIGIBLE_UNREVIEWED':2,'EXACT_DUPLICATE_ALIAS':1,'CONTACT_REVIEW':1,'NATIVE_SHORT_REVIEW':1},'candidate_documents':2,'candidate_body_bytes':sum(len(texts[i].encode()) for i in (0,2)),'family_components':2,'largest_component_families':2,'largest_candidate_component_documents':2,'shards':[{'name':'candidate-00000.jsonl','sha256':n.H(raw),'bytes':len(raw),'documents':2}],'contact_screen_performed':True,'exact_body_dedup_performed':True}
        for key in ('source_rights_verified','pii_verified','history_verified','split_assigned','admitted','training_started','archive_extracted','content_exported','near_duplicate_checked'):m[key]=False
        return m,docs
    def roster(self,root,m):
        p=root/'receipt.json';p.write_bytes(n.canon(m));return n.roster_parts('legi-full-stock',root,p,n.H(p.read_bytes()))
    def test_exact_projection_and_group_refusals(self):
        old=os.umask(0o077)
        try:
            with tempfile.TemporaryDirectory() as d:
                root=Path(d);m,docs=self.fixture(root)
                result,body=self.roster(root,m)
                self.assertEqual(len(result),1);self.assertEqual(body,m['candidate_body_bytes'])
                self.assertEqual(n.exact_source_projection(result[0])[1],body)
                if 'SML_INDEX_BIN' in os.environ and 'SML_LID_BIN' in os.environ:
                    index=Path(os.environ['SML_INDEX_BIN']);lid=Path(os.environ['SML_LID_BIN'])
                    ip=n.hash_regular(index,1<<30,False)[0];lp=n.hash_regular(lid,1<<30,False)[0]
                    batch=root/'native-batch';receipt,rpin=n.prepare_one(batch,result[0],index,lid,ip,lp)
                    self.assertEqual(receipt['body_bytes'],body)
                    self.assertFalse(receipt['admitted']);self.assertFalse(receipt['training_started'])
                    self.assertEqual(n.prepare_one(batch,result[0],index,lid,ip,lp),(receipt,rpin))
                n.require_profile([('legi-full-stock',root,'a'*64)],'french-legi-full-stock-v1')
                with self.assertRaises(ValueError):n.require_profile([('legi-full-stock',root,'a'*64)],'french-legi-versioned-pilot-v1')
                altered=dict(m,admitted=True)
                with self.assertRaisesRegex(ValueError,'candidate scope'):self.roster(root,altered)
                # Re-pin a forged shard, but do not alter its ledger.
                docs[1]['metadata']['translation_group']='legi-component-LEGITEXT000000000002'
                raw=b''.join(n.canon(x) for x in docs);(root/'candidate-00000.jsonl').write_bytes(raw)
                altered=dict(m,shards=[dict(m['shards'][0],sha256=n.H(raw),bytes=len(raw))])
                with self.assertRaisesRegex(ValueError,'metadata binding'):self.roster(root,altered)
                # Even a locally re-pinned ledger cannot redefine family closure.
                with sqlite3.connect(root/'candidate-ledger.sqlite3') as db:
                    db.execute("UPDATE staged SET component=family WHERE family='LEGITEXT000000000002'")
                altered['ledger_sha256']=n.H((root/'candidate-ledger.sqlite3').read_bytes())
                with self.assertRaisesRegex(ValueError,'component closure'):self.roster(root,altered)
        finally:os.umask(old)

if __name__=='__main__':unittest.main()
