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
