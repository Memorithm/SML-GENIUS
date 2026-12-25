#!/usr/bin/env python3
"""Synthetic aligned ZIPs and resume/rights-boundary test, no external data."""
import json,tempfile,unittest,zipfile
from pathlib import Path
from dgt_acquis_stage import BASE,SOURCE,PROFILES,h,canon,stage

class Dgt(unittest.TestCase):
    def test_alignment_resume_and_refusals(self):
        with tempfile.TemporaryDirectory(prefix='dgt-fixture-') as td:
            p=Path(td);root=p/'source';root.mkdir();date='Fri, 15 Mar 2024 10:00:00 GMT'
            fr=['Texte français autorisé comme fixture. '*8,'','Document du second groupe. '*10,'court'];en=['Synthetic English authorized fixture. '*8,'Second segment of the first group. '*8,'Third sentence in second source. '*9,'short'];data={'a1':['g1','g1','g2','g3'],'en':en,'fr':fr};archives={}
            for k in PROFILES:
                name=f'data.{k}.txt.zip';archive=root/name;header=root/f'{k}.headers';header.write_text('HTTP/1.1 200 OK\nLast-Modified: '+date+'\n')
                with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED) as z:z.writestr(f'data.{k}.txt','\n'.join(data[k])+'\n')
                archives[k]={'name':name,'url':BASE+name,'bytes':archive.stat().st_size,'sha256':h(archive.read_bytes()),'headers_sha256':h(header.read_bytes()),'last_modified':date}
            ev=root/'evidence.json';ev.write_bytes(canon({'source':SOURCE,'archives':archives,'rights_status':'PENDING_INDEPENDENT_REVIEW'}));pin=h(ev.read_bytes())
            a=stage(root,ev,pin,0,1,100000,p/'one');b=stage(root,ev,pin,0,1,100000,p/'replay');self.assertEqual(a,b);self.assertEqual(a['next_block'],1);self.assertEqual(a['counts']['missing_fr'],1);self.assertEqual(a['counts']['staged_documents'],2)
            self.assertEqual((p/'one'/'source-ledger.jsonl').read_bytes(),(p/'replay'/'source-ledger.jsonl').read_bytes());
            docs=[json.loads(l) for l in (p/'one'/a['shards'][0]['name']).read_text().splitlines()];bylang={x['metadata']['language']:x for x in docs};self.assertEqual(bylang['fr']['text'],fr[0].strip());self.assertEqual(bylang['en']['text'],'\n'.join(x.strip() for x in en[:2]));self.assertEqual(bylang['fr']['metadata']['translation_group'],bylang['en']['metadata']['translation_group']);self.assertFalse(a['admitted']);self.assertFalse(a['rights_review_minted'])
            c=stage(root,ev,pin,a['next_block'],2,100000,p/'next');self.assertEqual(c['next_block'],3);self.assertTrue(c['end_of_source']);self.assertEqual(c['counts']['refused_language_blocks'],2);self.assertEqual(c['counts']['staged_documents'],2)
            with self.assertRaisesRegex(ValueError,'input digest'):stage(root,ev,'e'*64,0,1,100000,p/'wrong')
            with self.assertRaisesRegex(ValueError,'empty stage'):stage(root,ev,pin,0,1,1,p/'small')
            hd=root/'en.headers';hd.write_bytes(hd.read_bytes()+b'x');
            with self.assertRaisesRegex(ValueError,'input digest'):stage(root,ev,pin,0,1,100000,p/'bad-header')
            self.assertFalse((p/'bad-header').exists())
if __name__=='__main__':unittest.main(verbosity=2)
