#!/usr/bin/env python3
"""Synthetic positional-removal and interrupted-stage witness, no DataTrove run."""
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import struct
import unittest
from datatrove_rank_guard import canonical, digest, roster, make_receipt, verify_filter


def doc(id, shard=0):
    return {"id": id, "record_sha256": digest(id.encode()), "shard": shard}


class RankGuard(unittest.TestCase):
    def setUp(self):
        cfg = {"datatrove_revision": "a" * 40, "config_sha256": "b" * 64,
               "reader_sha256": "c" * 64}
        self.frozen = roster(cfg, [
            {"rank": 0, "shards": ["d" * 64],
             "documents": [doc("keeper"), doc("copy"), doc("unique")]},
            {"rank": 1, "shards": ["e" * 64], "documents": [doc("other")]},
            {"rank": 2, "shards": [], "documents": []},
        ])
        self.pin = digest(canonical(self.frozen))
        self.removals = {0: struct.pack("<I", 1), 1: b"", 2: b""}
        self.receipts = {r["rank"]: make_receipt(self.pin, r, self.removals[r["rank"]], completed=True)
                         for r in self.frozen["ranks"]}
        self.retained = {0: [doc("keeper"), doc("unique")], 1: [doc("other")], 2: []}

    def verify(self, **kw):
        args = dict(expected=self.frozen, roster_pin=self.pin, observed=self.frozen,
                    receipts=self.receipts, removals=self.removals, retained=self.retained)
        args.update(kw)
        return verify_filter(**args)

    def test_explicit_empty_and_interrupted_resume(self):
        result = self.verify()
        self.assertEqual(result["retained_ids"], ["keeper", "unique", "other"])
        self.assertFalse(result["rights_admitted"])
        interrupted = {0: self.receipts[0]}
        with self.assertRaisesRegex(ValueError, "missing"):
            self.verify(receipts=interrupted)
        resumed = dict(interrupted)
        resumed.update({1: self.receipts[1], 2: self.receipts[2]})
        self.assertEqual(self.verify(receipts=resumed), result)

    def test_killed_fixture_worker_and_cold_resume(self):
        # The child deliberately dies after the first rank receipt, before
        # later ranks or a final result exist. This is a local fixture, not
        # an actual DataTrove restart or crash-durable filesystem proof.
        with tempfile.TemporaryDirectory(prefix="rank-guard-kill-") as temp:
            path = Path(temp)
            code = ("import os,signal,sys,pathlib; "
                    "pathlib.Path(sys.argv[1]).write_text(sys.stdin.read()); "
                    "os.kill(os.getpid(), signal.SIGKILL)")
            child = subprocess.run([sys.executable, "-c", code, str(path / "0.json")],
                                   input=json.dumps(self.receipts[0]), text=True, timeout=5)
            self.assertEqual(child.returncode, -9)
            persisted = {int(f.stem): json.loads(f.read_text()) for f in path.glob("*.json")}
            self.assertEqual(set(persisted), {0})
            with self.assertRaisesRegex(ValueError, "missing"):
                self.verify(receipts=persisted)
            for i in (1, 2):
                rank = self.frozen["ranks"][i]
                (path / f"{i}.json").write_text(json.dumps(make_receipt(
                    self.pin, rank, self.removals[i], completed=True)))
            resumed = {int(f.stem): json.loads(f.read_text()) for f in path.glob("*.json")}
            self.assertEqual(self.verify(receipts=resumed), self.verify())

    def test_missing_empty_artifact_is_not_success(self):
        missing = dict(self.removals)
        del missing[1]
        with self.assertRaisesRegex(ValueError, "missing"):
            self.verify(removals=missing)
        with self.assertRaisesRegex(ValueError, "incomplete"):
            make_receipt(self.pin, self.frozen["ranks"][1], b"", completed=False)

    def test_reordered_reader_would_delete_keeper(self):
        reordered = copy.deepcopy(self.frozen)
        reordered["ranks"][0]["documents"] = [doc("unique"), doc("keeper"), doc("copy")]
        with self.assertRaisesRegex(ValueError, "ordered"):
            self.verify(observed=reordered)
        with self.assertRaisesRegex(ValueError, "retained"):
            self.verify(retained={0: [doc("unique"), doc("copy")], 1: [doc("other")], 2: []})

    def test_rank_config_and_removal_mutations(self):
        reordered = copy.deepcopy(self.frozen)
        reordered["config"]["reader_sha256"] = "f" * 64
        with self.assertRaisesRegex(ValueError, "ordered"):
            self.verify(observed=reordered)
        reordered = copy.deepcopy(self.frozen)
        reordered["ranks"][0]["shards"] = ["f" * 64]
        with self.assertRaisesRegex(ValueError, "ordered"):
            self.verify(observed=reordered)
        with self.assertRaisesRegex(ValueError, "receipt"):
            self.verify(removals={0: struct.pack("<I", 0), 1: b"", 2: b""})
        with self.assertRaisesRegex(ValueError, "out of bounds"):
            self.verify(removals={0: struct.pack("<I", 3), 1: b"", 2: b""})
        with self.assertRaisesRegex(ValueError, "strictly ordered"):
            self.verify(removals={0: struct.pack("<II", 1, 1), 1: b"", 2: b""})
        swapped = dict(self.receipts)
        swapped[1] = self.receipts[2]
        with self.assertRaisesRegex(ValueError, "receipt"):
            self.verify(receipts=swapped)

    def test_duplicate_id_across_ranks(self):
        bad = copy.deepcopy(self.frozen)
        bad["ranks"][1]["documents"] = [doc("keeper")]
        with self.assertRaisesRegex(ValueError, "document id"):
            roster(bad["config"], bad["ranks"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
