#!/usr/bin/env python3
"""Deterministic acquisition/staging controls (no CI network or real text)."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from datatrove_rank_guard import canonical,digest
from github_markdown_stage import acquire,stage,clean_markdown,NoRedirect

class SourceStage(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix='github-source-stage-')
        self.root=Path(self.temp.name);self.registry=self.root/'registry.json'
        self.raw=(('Texte technique français. '*12)+'\n<!--English original hidden.-->\n{{#include sample.rs}}\nFin du texte.\n').encode()
        self.record={'repo':'example/book','rev':'a'*40,'lang':'fr','prefix':'src','copyright':'b'*40,
                     'path':'src/ch01.md','id':'sample-fr','blob':hashlib.sha1(f'blob {len(self.raw)}\0'.encode()+self.raw).hexdigest(),
                     'sha256':digest(self.raw),'bytes':len(self.raw),'url':'https://github.com/example/book/blob/'+'a'*40+'/src/ch01.md',
                     'license_candidate':'MIT','source_family':'book','author_group':'author','translation_group':'chapter1',
                     'rights_status':'PENDING_INDEPENDENT_REVIEW'}
        self.write_registry()
    def tearDown(self): self.temp.cleanup()
    def write_registry(self):self.registry.write_bytes(canonical([self.record])+b'\n');self.pin=digest(self.registry.read_bytes())
    def fetch(self,url,size):
        self.assertEqual(url,'https://raw.githubusercontent.com/example/book/'+'a'*40+'/src/ch01.md');self.assertEqual(size,len(self.raw));return self.raw
    def test_acquisition_and_cleaning(self):
        acquired=self.root/'acquired';out=self.root/'cleaned';self.assertEqual(len(acquire(self.registry,self.pin,acquired,self.fetch)),1)
        result=stage(acquired,self.registry,self.pin,out);self.assertFalse(result['admitted']);self.assertFalse(result['rights_review_minted'])
        data=json.loads((out/'fr.jsonl').read_text());self.assertNotIn('English original hidden',data['text']);self.assertNotIn('#include',data['text']);self.assertIn('Fin du texte',data['text']);self.assertEqual(data['metadata']['translation_group'],'chapter1')
        self.assertEqual(result['records'][0]['mdbook_marker_lines_removed'],1)
    def test_raw_without_final_newline(self):
        self.raw=self.raw.rstrip(b'\n');self.record.update(bytes=len(self.raw),sha256=digest(self.raw),blob=hashlib.sha1(f'blob {len(self.raw)}\0'.encode()+self.raw).hexdigest());self.write_registry()
        acquired=self.root/'acquired';out=self.root/'cleaned';acquire(self.registry,self.pin,acquired,self.fetch)
        self.assertEqual((acquired/'sample-fr.md').read_bytes(),self.raw)
        result=stage(acquired,self.registry,self.pin,out)
        self.assertEqual(result['records'][0]['raw_sha256'],digest(self.raw));self.assertEqual(result['records'][0]['raw_bytes'],len(self.raw))
        self.assertTrue((out/'fr.jsonl').read_bytes().endswith(b'\n'));self.assertFalse(result['admitted'])
    def test_registry_still_requires_final_newline(self):
        self.registry.write_bytes(self.registry.read_bytes().rstrip(b'\n'));self.pin=digest(self.registry.read_bytes())
        with self.assertRaisesRegex(ValueError,'incomplete shard'):acquire(self.registry,self.pin,self.root/'bad',self.fetch)
    def test_tampered_acquisition_and_registry(self):
        bad=self.root/'bad';
        with self.assertRaisesRegex(ValueError,'identity'):acquire(self.registry,self.pin,bad,lambda u,n:b'x'*n)
        self.assertFalse(bad.exists())
        with self.assertRaisesRegex(ValueError,'unpinned'):acquire(self.registry,'1'*64,bad,self.fetch)
        self.record['url']='https://example.invalid/x';self.write_registry()
        with self.assertRaisesRegex(ValueError,'source URL'):acquire(self.registry,self.pin,bad,self.fetch)
    def test_malformed_markup_and_redirect(self):
        for suffix in [b'<!-- broken',b'<!-- a <!-- nested --> b -->',b'-->']:
            with self.assertRaisesRegex(ValueError,'comment'): clean_markdown(self.raw+suffix)
        with self.assertRaisesRegex(ValueError,'redirect'):NoRedirect().redirect_request(None,None,None,None,None,None)
    def test_pending_rights_and_path_refusal(self):
        self.record['rights_status']='APPROVED';self.write_registry()
        with self.assertRaisesRegex(ValueError,'pending rights'):acquire(self.registry,self.pin,self.root/'bad',self.fetch)
        self.record['rights_status']='PENDING_INDEPENDENT_REVIEW';self.record['path']='src/../file.md';self.write_registry()
        with self.assertRaisesRegex(ValueError,'source path'):acquire(self.registry,self.pin,self.root/'bad',self.fetch)
    def test_duplicate_registry_json_key(self):
        s=self.registry.read_text().replace('"lang":"fr"','"lang":"fr","lang":"en"');self.registry.write_text(s);self.pin=digest(self.registry.read_bytes())
        with self.assertRaisesRegex(ValueError,'duplicate JSON key'):acquire(self.registry,self.pin,self.root/'bad',self.fetch)

if __name__=='__main__':unittest.main(verbosity=2)
