#!/usr/bin/env python3
"""Authored parquet, conflicting source metadata, and exact segment reconstruction."""
import json
from pathlib import Path
import tempfile
import unittest
import pyarrow as pa
import pyarrow.parquet as pq
from common_corpus_scientific_stage import run as source, H
from common_corpus_prose_segments import run as segment, split

S=lambda p:H(p.read_bytes())
def doc(id,collection="OpenAlex",license="CC-By",creator="Synthetic author"):
    text=("This is an independently authored synthetic fixture for testing exact article boundaries. "
          "The parser preserves every permitted character and every paragraph without guessing at source rights.\n\n")*80
    return dict(identifier=f"https://openalex.org/{id}",collection=collection,license=license,creator=creator,date="2025",title=id,language="English",text=text)
def work(id,license):
    return {"id":f"https://openalex.org/{id}","doi":"https://doi.org/10.0000/fixture","is_retracted":False,"primary_topic":{"field":{"display_name":"Engineering"}},"best_oa_location":{"license":license,"version":"publishedVersion"}}
class Corpus(unittest.TestCase):
    def test_metadata_conflict_and_exact_segments(self):
        with tempfile.TemporaryDirectory(prefix="cc-source-fixture-") as td:
            p=Path(td);a=p/"test.parquet";stage=p/"stage";oa=p/"metadata";oa.mkdir()
            pq.write_table(pa.Table.from_pylist([doc("W1"),doc("W2"),doc("W3","Wikipedia"),doc("W4",license="CC-By-NC"),doc("W5",creator=None)]),a)
            r=source(a,"a"*40,"common_corpus_1/subset_18_7.parquet",S(a),a.stat().st_size,stage)
            self.assertEqual((r["counts"]["source_rows"],r["counts"]["profile_rows"],r["counts"]["staged_source_records"],r["counts"]["outside_profile"],r["counts"]["refused"]),(5,3,2,2,1))
            self.assertFalse(r["admitted"]);self.assertFalse(r["domain_review_minted"])
            original=[json.loads(line) for l in r["shards"] for line in (stage/l["name"]).read_text().splitlines()]
            self.assertEqual({d["metadata"]["url"] for d in original},{"https://openalex.org/W1","https://openalex.org/W2"})
            self.assertTrue(all(d["metadata"]["license"]=="CC-By-UNVERSIONED" for d in original))
            batch=oa/"batch-00.json";batch.write_text(json.dumps({"results":[work("W1","cc-by"),work("W2","cc-by-nc")]}))
            summary=oa/"summary.json";m={"full_requested":2,"received_exact_ID":2,"unexpected_returned_IDs_quarantined":0,"batch_receipts":[{"batch":0,"requested":2,"matched":2,"unexpected":0,"sha256":S(batch)}]}
            summary.write_text(json.dumps(m))
            out=p/"segments";segment(stage,S(stage/"receipt.json"),oa,S(summary),out)
            result=json.loads((out/"receipt.json").read_text())
            self.assertEqual(result["counts"]["eligible_originals"],1)
            self.assertEqual(result["counts"]["conflicting_or_unknown_license"],1)
            self.assertFalse(result["admitted"]);self.assertFalse(result["rights_review_minted"])
            pieces=[json.loads(line) for l in result["shards"] for line in (out/l["name"]).read_text().splitlines()]
            chosen=next(d for d in original if d["metadata"]["url"].endswith("W1"))
            self.assertEqual("".join(d["text"] for d in pieces),chosen["text"])
            self.assertTrue(all(d["metadata"]==chosen["metadata"] for d in pieces))
            self.assertGreater(len(pieces),1)
            m["received_exact_ID"]=1;summary.write_text(json.dumps(m))
            with self.assertRaisesRegex(ValueError,"metadata total mismatch"):
                segment(stage,S(stage/"receipt.json"),oa,S(summary),p/"bad")
            self.assertFalse((p/"bad").exists())
            with self.assertRaisesRegex(ValueError,"source size or digest"):
                source(a,"a"*40,"common_corpus_1/subset_18_7.parquet","b"*64,a.stat().st_size,p/"bad-source")
            self.assertFalse((p/"bad-source").exists())
    def test_no_loss_at_word_boundaries(self):
        for text in ["  "+"Mots de contrôle. "*1600+"\n\n","Hello world. "*402,"abc","  texte\n"]:
            self.assertEqual("".join(split(text)),text)
if __name__=="__main__":unittest.main(verbosity=2)
