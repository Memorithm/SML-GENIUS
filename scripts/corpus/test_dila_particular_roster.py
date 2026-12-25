#!/usr/bin/env python3
"""Synthetic full-roster and profile guard, including oversized refusal."""
import hashlib
import json
from pathlib import Path
import tempfile
import zipfile
import unittest
from dila_particular_roster import run,URL,SOURCE
from dila_xml_stage import stage,canon,MAX_XML

H=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
PUB="Direction de l'information légale et administrative"
def xml(id,section,extra=""):
    return f'<Publication xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier>{id}</dc:identifier><dc:language>Fr</dc:language><dc:publisher>{PUB}</dc:publisher><dc:rights>https://www.service-public.gouv.fr/a-propos/mentions-legales</dc:rights><{section}><Paragraphe>{"Texte français de contrôle synthétique. "*20}</Paragraphe></{section}><Reference>DO_NOT_EXTRACT</Reference>{extra}</Publication>'.encode()
class Particular(unittest.TestCase):
    def test_complete_source_and_cold_replay(self):
        with tempfile.TemporaryDirectory(prefix="dila-part-roster-fixture-") as td:
            p=Path(td);a=p/"vosdroits-latest.zip";hdr=p/"headers.txt"
            hdr.write_text("HTTP/1.1 200 OK\nLast-Modified: Thu, 24 Dec 2026 10:18:09 GMT\n")
            with zipfile.ZipFile(a,"w",zipfile.ZIP_DEFLATED) as z:
                z.writestr("F1.xml",xml("F1","Introduction"))
                z.writestr("F2.xml",xml("F2","QuestionReponse"))
                z.writestr("F3.xml",b"x"*(MAX_XML+1))
                z.writestr("F4.xml",b"<!DOCTYPE x>"+xml("F4","Texte"))
                z.writestr("F5.xml",("<!DOCTYPE Publication>"+xml("F5","Texte").decode()).encode("utf-16"))
            roster=p/"roster";run(a,H(a),hdr,H(hdr),roster)
            idx=roster/"source-index.jsonl";ev=roster/"source-evidence.json"
            evidence=json.loads(ev.read_text());self.assertEqual((evidence["download"],evidence["source"],evidence["document_count"]),(URL,SOURCE,5))
            r=stage(a,H(a),idx,H(idx),ev,H(ev),p/"one");rr=stage(a,H(a),idx,H(idx),ev,H(ev),p/"two")
            self.assertEqual(r,rr);self.assertEqual((r["counts"]["accepted_unreviewed"],r["counts"]["refused"]),(2,3))
            self.assertFalse(r["admitted"]);self.assertFalse(r["rights_review_minted"])
            text=(p/"one"/"dila-0000.jsonl").read_text();self.assertNotIn("DO_NOT_EXTRACT",text)
            self.assertIn("dila-part-F2",text)
            ledger=[json.loads(line) for line in (p/"one"/"source-ledger.jsonl").read_text().splitlines()]
            self.assertEqual(ledger[2]["reason"],"xml cap before parse")
            self.assertEqual(ledger[4]["reason"],"xml shape or doctype")
            self.assertFalse(json.loads(idx.read_bytes().splitlines()[4])["metadata_observed"])
            # Deliberately incomplete index, re-pinned evidence: cannot silently drop a source file.
            idx.write_bytes(b"\n".join(idx.read_bytes().splitlines()[:-1])+b"\n")
            evidence["index_sha256"]=H(idx);evidence["document_count"]=4;ev.write_bytes(canon(evidence))
            with self.assertRaisesRegex(ValueError,"incomplete particular source roster"):
                stage(a,H(a),idx,H(idx),ev,H(ev),p/"bad")
            self.assertFalse((p/"bad").exists())
            with self.assertRaisesRegex(ValueError,"input pin mismatch"):
                run(a,"a"*64,hdr,H(hdr),p/"bad-roster")
            self.assertFalse((p/"bad-roster").exists())
if __name__=="__main__":unittest.main(verbosity=2)
