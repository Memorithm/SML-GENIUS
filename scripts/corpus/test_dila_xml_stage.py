#!/usr/bin/env python3
"""Synthetic pinned ZIP, source identity and disposition controls."""
import json,pathlib,tempfile,zipfile,unittest,hashlib
from dila_xml_stage import stage,canon,h,read_xml
PUB="Direction de l'information légale et administrative"
NS='http://purl.org/dc/elements/1.1/'
def xml(id,prose):return f'<Publication xmlns:dc="{NS}"><dc:identifier>{id}</dc:identifier><dc:language>Fr</dc:language><dc:publisher>{PUB}</dc:publisher><dc:rights>https://www.service-public.gouv.fr/a-propos/mentions-legales</dc:rights><Introduction><Paragraphe>{prose}</Paragraphe></Introduction><Reference>EXCLUDED_REFERENCE</Reference></Publication>'.encode()
class Dila(unittest.TestCase):
 def setUp(self):
  self.t=tempfile.TemporaryDirectory(prefix='dila-adapter-fixture-');self.root=pathlib.Path(self.t.name);self.archive=self.root/'vosdroits-latest.zip';self.index=self.root/'index.jsonl';self.evidence=self.root/'evidence.json';self.raw={'F1':xml('F1','Texte français autorisé comme fixture. '*20),'F2':xml('F2','Une seconde fiche de test. '*25),'F3':xml('F3','petit'),'F4':b'<Publication><broken>'};self.rebuild()
 def tearDown(self):self.t.cleanup()
 def rebuild(self):
  with zipfile.ZipFile(self.archive,'w',zipfile.ZIP_DEFLATED) as z:
   for i,x in self.raw.items():z.writestr(i+'.xml',x)
  rows=[{'id':i,'sha256':h(x),'language':'Fr','publisher':PUB,'source_url':'https://entreprendre.service-public.gouv.fr/vosdroits/'+i,'title':i,'source_date':'modified 2026-12-24'} for i,x in self.raw.items()];self.index.write_bytes(b''.join(canon(x)+b'\n' for x in rows));self.manifest={'archive_sha256':h(self.archive.read_bytes()),'index_sha256':h(self.index.read_bytes()),'publisher':'DILA','license':'Licence Ouverte 2.0 synthetic evidence','status':'candidate-not-admitted','download':'https://lecomarquage.service-public.gouv.fr/test.zip','source':'https://www.data.gouv.fr/datasets/synthetic','archive_bytes':self.archive.stat().st_size,'document_count':len(rows),'members':len(rows),'expanded_bytes':sum(len(v) for v in self.raw.values()),'retrieved':'2026-12-24','archive_last_modified':'2026-12-24T10:18:25Z','response_headers_sha256':'c'*64};self.evidence.write_bytes(canon(self.manifest))
 def apply(self,name,pin=None):return stage(self.archive,pin or h(self.archive.read_bytes()),self.index,h(self.index.read_bytes()),self.evidence,h(self.evidence.read_bytes()),self.root/name)
 def test_valid_and_refused_cold_replay(self):
  a=self.apply('a');b=self.apply('b');self.assertEqual(a,b);self.assertEqual(a['counts']['accepted_unreviewed'],2);self.assertEqual(a['counts']['refused'],2);self.assertFalse(a['admitted']);self.assertFalse(a['rights_review_minted']);data=b''.join((self.root/'a'/x['name']).read_bytes() for x in a['shards']);self.assertNotIn(b'EXCLUDED_REFERENCE',data);self.assertEqual(len(data.splitlines()),2)
 def test_pin_and_metadata_reject(self):
  with self.assertRaisesRegex(ValueError,'source evidence mismatch'):self.apply('bad',pin='a'*64)
  old=self.archive.read_bytes();self.archive.write_bytes(old+b'x')
  with self.assertRaisesRegex(ValueError,'pinned input'):self.apply('tamper',pin=h(old))
  self.assertFalse((self.root/'tamper').exists());self.archive.write_bytes(old)
  self.assertFalse((self.root/'bad').exists());self.manifest['archive_last_modified']='';self.evidence.write_bytes(canon(self.manifest))
  with self.assertRaisesRegex(ValueError,'date evidence'):self.apply('bad-date')
  self.assertFalse((self.root/'bad-date').exists())
 def test_doc_identity_mismatch(self):
  self.raw['F2']=xml('F99','Texte de contrôle. '*20);self.rebuild();r=self.apply('mismatch');self.assertEqual(r['counts']['accepted_unreviewed'],1);self.assertEqual(r['counts']['refused'],3)
 def test_doctype_is_quarantined(self):
  self.raw['F2']=b'<!DOCTYPE test>'+self.raw['F2'];self.rebuild();r=self.apply('doctype');self.assertEqual(r['counts']['refused'],3)
 def test_utf16_dtd_refused_before_prose(self):
  # Harmless synthetic internal entity that previously bypassed the byte scan.
  entity='<!DOCTYPE Publication [<!ENTITY fixture "'+('Texte synthétique de contrôle. '*20)+'">]>'
  plain=xml('F2','&fixture;').decode('utf-8')
  for encoding,bom in [('utf-16-le',b'\xff\xfe'),('utf-16-be',b'\xfe\xff')]:
   with self.subTest(encoding=encoding):
    raw=bom+('<?xml version="1.0" encoding="UTF-16"?>'+entity+plain).encode(encoding)
    with self.assertRaisesRegex(ValueError,'xml shape or doctype'):read_xml(raw)
    self.raw['F2']=raw;self.rebuild();r=self.apply('unsafe-'+encoding)
    self.assertEqual((r['counts']['accepted_unreviewed'],r['counts']['refused']),(1,3))
    safe=bom+xml('F2','Texte français de contrôle. '*20).decode('utf-8').encode(encoding)
    self.assertEqual(read_xml(safe)[1],read_xml(xml('F2','Texte français de contrôle. '*20))[1])
if __name__=='__main__':unittest.main(verbosity=2)
