"""Regression tests for seen_residual.py on a synthetic SMD directory (no network, no real corpus).

    python3 -I scripts/corpus/rights/test_seen_residual.py
"""
import gzip, json, os, subprocess, sys, tempfile, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("seen_residual.py")
LICENCE = [
    "# Licensed under the Apache License, Version 2.0 (the \"License\");",
    "# you may not use this file except in compliance with the License.",
    "# Unless required by applicable law or agreed to in writing, software",
    "# distributed under the License is distributed on an \"AS IS\" BASIS,",
    "# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.",
    "# See the License for the specific language governing permissions and",
]


def body(tag, n):
    return [f"line {i} of document {tag} carries enough distinct alphanumeric words to be indexed"
            for i in range(n)]


class SeenResidual(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.smd = root / "smd"
        (self.smd / "cohort").mkdir(parents=True)
        (self.smd / "data/dev").mkdir(parents=True)
        (self.smd / "evaluator-only-test/docs").mkdir(parents=True)
        self.docs = {
            "dev-short": ("DEV", " ".join(body("short", 1)) + " and a few more words to pass one hundred characters"),
            "dev-code": ("DEV", "\n".join(LICENCE + body("code", 2))),
            "test-long": ("TEST", "\n".join(body("long", 10))),
        }
        with gzip.open(self.smd / "provenance.jsonl.gz", "wt") as fo:
            for doc, (role, text) in self.docs.items():
                fo.write(json.dumps({"doc_id": doc, "role": role, "source": "synthetic"}) + "\n")
                sub = "data/dev" if role == "DEV" else "evaluator-only-test/docs"
                (self.smd / sub / f"{doc}.txt").write_text(text, encoding="utf-8")
        for role in ("DEV", "TEST"):
            ids = sorted(d for d, (r, _) in self.docs.items() if r == role)
            (self.smd / "cohort" / f"{role}.tsv").write_text("header\nheader\n" + "".join(f"{d}\tx\n" for d in ids))
        self.root = root

    def tearDown(self):
        self.tmp.cleanup()

    def source(self, name, files):
        d = self.root / name
        d.mkdir()
        for fname, data in files.items():
            (d / fname).write_bytes(data if isinstance(data, bytes) else data.encode("utf-8"))
        return f"{name}={d}"

    def run_check(self, *sources):
        p = subprocess.run([sys.executable, "-I", str(SCRIPT), str(self.smd), str(self.root / "out"), *sources],
                           capture_output=True, text=True)
        return p.returncode, p.stdout.strip().splitlines()[-1]

    def test_refuses_without_source(self):
        code, last = self.run_check()
        self.assertEqual(code, 2)
        self.assertIn("verdict=REFUSED", last)

    def test_refuses_empty_or_missing_source(self):
        self.assertIn("reason=empty-source:e", self.run_check(self.source("e", {}))[1])
        self.assertIn("reason=missing-source:m", self.run_check(f"m={self.root / 'absent'}")[1])
        self.assertIn("reason=empty-source:z", self.run_check(self.source("z", {"empty.txt": ""}))[1])

    def test_refuses_undecodable_binary(self):
        code, last = self.run_check(self.source("b", {"blob.bin": b"\x00\x01\x02" * 100}))
        self.assertEqual(code, 2)
        self.assertIn("undecodable-binary-file", last)

    def test_finds_one_line_record_in_aggregate_file(self):
        flat = " ".join(self.docs["dev-short"][1].split())
        code, last = self.run_check(self.source("a", {"corpus.utf8": f"another record\n{flat}\nlast record\n"}))
        self.assertEqual(code, 0)
        self.assertIn("verdict=FOUND collisions=1", last)

    def test_finds_json_lines_value(self):
        rec = json.dumps({"id": 7, "text": self.docs["test-long"][1]})
        self.assertIn("verdict=FOUND collisions=1", self.run_check(self.source("j", {"d.jsonl": rec + "\n"}))[1])

    def test_finds_parquet_cell(self):
        try:
            import pyarrow as pa, pyarrow.parquet as pq
        except ImportError:
            self.skipTest("pyarrow absent")
        d = self.root / "p"
        d.mkdir()
        pq.write_table(pa.table({"text": ["unrelated", self.docs["dev-short"][1]]}), d / "x.parquet")
        self.assertIn("verdict=FOUND collisions=1", self.run_check(f"p={d}")[1])

    def test_licence_header_alone_is_not_a_collision(self):
        files = {f"f{i}.py": "\n".join(LICENCE + [f"print('file {i} with its own code body')"]) for i in range(40)}
        self.assertIn("verdict=CLEAN collisions=0", self.run_check(self.source("l", files))[1])

    def test_licence_header_common_in_smd_is_discounted_even_if_rare_in_source(self):
        (self.smd / "data/train").mkdir(parents=True)
        for i in range(8):
            (self.smd / "data/train" / f"t{i}.txt").write_text("\n".join(LICENCE + [f"train body {i}"]))
        files = {"one.py": "\n".join(LICENCE + body("code", 2)[:1])}
        self.assertIn("verdict=CLEAN collisions=0", self.run_check(self.source("r", files))[1])
        for i in (0, 1):  # 6 TRAIN documents + the DEV one = 7: no longer boilerplate
            (self.smd / "data/train" / f"t{i}.txt").unlink()
        self.assertIn("verdict=FOUND collisions=1", self.run_check(self.source("r2", files))[1])

    def test_copied_body_with_licence_header_is_found(self):
        files = {f"f{i}.py": "\n".join(LICENCE) for i in range(40)}
        files["copy.txt"] = "\n".join(LICENCE + body("long", 10)[:6] + ["something else entirely here"])
        self.assertIn("verdict=FOUND collisions=1", self.run_check(self.source("c", files))[1])

    def test_unrelated_source_is_clean(self):
        files = {"x.txt": "nothing shared here, just one line of text long enough to be indexed\n"}
        self.assertIn("verdict=CLEAN collisions=0", self.run_check(self.source("n", files))[1])


if __name__ == "__main__":
    unittest.main()
