#!/usr/bin/env python3
import json,tempfile,unittest
from pathlib import Path
from legacy_french_candidate_stage import H,canon,stage,split_exact,MAX_BODY
from datatrove_export_adapter import export
class Candidate(unittest.TestCase):
 def test_valid_and_quarantine(self):
  with tempfile.TemporaryDirectory() as td:
   p=Path(td);root=p/'root';root.mkdir();receipt={'status':'candidate_quarantine_only','admitted':False,'training_started':False,'eval_opened':False,'near_duplicate_screened':False,'pii_complete':False,'lanes':{}}
   for lane in ['common','fineweb']:
    bodies=['Texte français autorisé comme fixture. '*8,'Document institutionnel sans adresse HTTP. '*8];payload=b'';meta=b''
    for i,t in enumerate(bodies):
     b=t.encode();row={'offset':len(payload),'length':len(b),'document_sha256':H(b),'source_id':'https://example.test/1' if i==0 else 'opaque-identifier','creator':'Example Institution','title':'Example','collection':'Fixture','license':'CC-BY-4.0','publication_year':2024,'group_sha256':H(b'group'),'input_sha256':H(b'archive'),'row':i};payload+=b+b'\n\n';meta+=canon(row)+b'\n'
    (root/f'{lane}.utf8').write_bytes(payload);(root/f'{lane}.manifest.jsonl').write_bytes(meta);receipt['lanes'][lane]={'written_bytes':len(payload),'written_utf8_bytes':len(payload)-4,'written_rows':2,'manifest_bytes':len(meta),'text_sha256':H(payload),'manifest_sha256':H(meta)}
   rp=root/'receipt.json';rp.write_bytes(canon(receipt)+b'\n');pin=H(rp.read_bytes());a=stage(root,pin,'common',p/'out');self.assertEqual(a['counts']['original_docs'],2);self.assertEqual(a['counts']['candidate_docs'],1);self.assertEqual(a['counts']['withheld_originals'],1);self.assertFalse(a['admitted']);export([(str(p/'out'/sh['name']),sh['sha256']) for sh in a['shards']],p/'native');self.assertEqual(len((p/'native'/'candidates.tsv').read_text().splitlines()),2);self.assertFalse(json.loads((p/'native'/'adapter-receipt.json').read_text())['rights_review_minted']);b=stage(root,pin,'fineweb',p/'quarantine');self.assertEqual(b['counts']['withheld_originals'],2);self.assertEqual(b['shards'],[])
   with self.assertRaisesRegex(ValueError,'receipt pin'):stage(root,'a'*64,'common',p/'wrong')
   (root/'common.utf8').write_bytes((root/'common.utf8').read_bytes()+b'x');
   with self.assertRaisesRegex(ValueError,'receipt pin or size'):stage(root,pin,'common',p/'mutated')
 def test_utf8_split_preserves_bytes(self):
  b=('élève\n'*50000).encode();pieces=list(split_exact(b));self.assertEqual(b''.join(pieces),b);self.assertTrue(all(len(x)<=MAX_BODY and x.decode() for x in pieces))
if __name__=='__main__':unittest.main(verbosity=2)
