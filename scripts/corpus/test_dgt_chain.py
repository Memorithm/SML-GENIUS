#!/usr/bin/env python3
import json,tempfile,unittest,zipfile,shutil
from pathlib import Path
from dgt_acquis_stage import BASE,SOURCE,PROFILES,h,canon,stage
from verify_dgt_chain import verify

class DgtChain(unittest.TestCase):
    def test_windows_and_rejections(self):
        with tempfile.TemporaryDirectory(prefix='dgt-chain-') as td:
            p=Path(td);root=p/'source';root.mkdir();date='Fri, 15 Mar 2024 10:00:00 GMT'
            data={'a1':['g1','g1','g2','g3'],'en':['English reference corpus. '*10,'Extra English source. '*10,'A second complete source. '*10,'short'],'fr':['Texte français de référence. '*10,'','Une seconde source en français. '*10,'court']};archives={}
            for k in PROFILES:
                name=f'data.{k}.txt.zip';archive=root/name;header=root/f'{k}.headers';header.write_text('HTTP/1.1 200 OK\nLast-Modified: '+date+'\n')
                with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED) as z:z.writestr(f'data.{k}.txt','\n'.join(data[k])+'\n')
                archives[k]={'name':name,'url':BASE+name,'bytes':archive.stat().st_size,'sha256':h(archive.read_bytes()),'headers_sha256':h(header.read_bytes()),'last_modified':date}
            ev=root/'evidence.json';ev.write_bytes(canon({'source':SOURCE,'archives':archives,'rights_status':'PENDING_INDEPENDENT_REVIEW'}));pin=h(ev.read_bytes())
            a=stage(root,ev,pin,0,1,100000,p/'one');b=stage(root,ev,pin,1,2,100000,p/'two');self.assertTrue(b['end_of_source'])
            def entry(q):return {'path':str(q),'receipt_sha256':h((q/'receipt.json').read_bytes())}
            def test_windows(windows,complete=True,expected=None):
                m={'schema':'SML_DGT_WINDOW_CHAIN_V1','revision':a['revision'],'archive_evidence_sha256':pin,'windows':windows};mp=p/'manifest.json';mp.write_bytes(canon(m)+b'\n');return verify(mp,h(mp.read_bytes()),complete)
            windows=[entry(p/'one'),entry(p/'two')];r=test_windows(windows);self.assertEqual(r['next_block'],3);self.assertEqual(r['counts']['staged_documents'],4);self.assertEqual(r['counts']['refused_language_blocks'],2);self.assertFalse(r['admitted']);self.assertFalse(r['source_stream_replayed'])
            with self.assertRaisesRegex(ValueError,'incomplete'):test_windows(windows[:1]);
            self.assertFalse(test_windows(windows[:1],False)['end_of_source'])
            with self.assertRaisesRegex(ValueError,'cursor gap'):test_windows(windows[1:]);
            with self.assertRaisesRegex(ValueError,'duplicate window'):test_windows(windows[:1]*2);
            with self.assertRaisesRegex(ValueError,'after end'):test_windows(windows+[windows[0]]);
            q=p/'broken';shutil.copytree(p/'two',q);s=q/'dgt-00000.jsonl';s.write_bytes(s.read_bytes()+b'x')
            with self.assertRaisesRegex(ValueError,'digest or size'):test_windows([windows[0],entry(q)]);
            shutil.rmtree(q);shutil.copytree(p/'two',q);rp=q/'receipt.json';j=json.loads(rp.read_bytes());j['admitted']=True;rp.write_bytes(canon(j)+b'\n')
            with self.assertRaisesRegex(ValueError,'unexpected admission'):test_windows([windows[0],entry(q)]);
            shutil.rmtree(q);shutil.copytree(p/'two',q);rp=q/'receipt.json';j=json.loads(rp.read_bytes());j['counts']['staged_documents']+=1;rp.write_bytes(canon(j)+b'\n')
            with self.assertRaisesRegex(ValueError,'counter mismatch'):test_windows([windows[0],entry(q)]);
            shutil.rmtree(q);shutil.copytree(p/'two',q);(q/'unexpected').write_text('x')
            with self.assertRaisesRegex(ValueError,'unexpected file'):test_windows([windows[0],entry(q)]);
            (p/'alias').symlink_to(p/'two',target_is_directory=True)
            with self.assertRaisesRegex(ValueError,'noncanonical stage'):test_windows([windows[0],entry(p/'alias')]);
if __name__=='__main__':unittest.main(verbosity=2)
