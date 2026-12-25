import csv
import hashlib
import tempfile
import unittest
from pathlib import Path
from a27_split_audit import audit, verify, FIELDS, IDENTITY, LANES, ROLES


def fixture():
    rows = []
    for i, role in enumerate(("SEEN", *ROLES)):
        for lane in (("HISTORY",) if role == "SEEN" else LANES):
            key = lane + role
            row = {k: key + k for k in IDENTITY}
            row.update(lane=lane, role=role, start=f"202{i}-01-01", end=f"202{i}-02-01",
                       rights_review="EXCLUDED" if i == 0 else "APPROVED")
            for k in FIELDS:
                if k.endswith("_sha256"):
                    row[k] = hashlib.sha256((key+k).encode()).hexdigest()
            rows.append(row)
    return rows


class Admission(unittest.TestCase):
    def test_pinned_metadata_never_authorizes(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "projection.tsv"
            with path.open("w", newline="") as f:
                out = csv.DictWriter(f, fieldnames=FIELDS, delimiter="\t")
                out.writeheader()
                out.writerows(fixture())
            sha = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertFalse(verify(path, sha)["training_authorized"])
            path.write_bytes(path.read_bytes() + b"\n")
            with self.assertRaises(ValueError):
                verify(path, sha)

    def test_identity_conflicts(self):
        for k in IDENTITY:
            for prev in (0, 1, 4):
                rows = fixture()
                rows[-1][k] = rows[prev][k]
                with self.subTest(field=k, prev=prev), self.assertRaises(ValueError):
                    audit(rows)
        rows = fixture()
        rows[-1]["normalized_sha256"] = rows[1]["content_sha256"]
        with self.assertRaises(ValueError):
            audit(rows)

    def test_incomplete_or_uncleared(self):
        for field, value in [("rights_review", "PENDING"), ("near_duplicate_group", "-"),
                             ("start", "2022-01-01"), ("end", "2000-01-01"),
                             ("provenance_sha256", "0" * 64), ("source", "unknown")]:
            rows = fixture()
            rows[-1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                audit(rows)
        for i in range(len(fixture())):
            rows = fixture()
            del rows[i]
            with self.assertRaises(ValueError):
                audit(rows)


if __name__ == "__main__":
    unittest.main()
