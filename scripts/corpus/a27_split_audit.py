"""Veto obvious leakage before a native corpus or curriculum review.

Consumes an independently pinned, metadata-only projection, including the
SEEN register. Never opens documents, generates a manifest or admits a run.
"""
import argparse
import collections
import csv
import datetime
import hashlib
import io
import json
from pathlib import Path
import re

ROLES = ("TRAIN", "DEV", "TEST")
LANES = ("ANF", "MSB")
IDENTITY = ("document", "source_family", "source", "author_group", "content_sha256",
            "normalized_sha256", "near_duplicate_group")
FIELDS = ("lane", "role", *IDENTITY, "start", "end", "provenance_sha256",
          "rights_review", "rights_sha256")


def need(ok, what):
    if not ok:
        raise ValueError(what)


def pin(s):
    return isinstance(s, str) and re.fullmatch("[0-9a-f]{64}", s) and s != "0" * 64


def audit(rows):
    counts = collections.Counter()
    owners = {}
    periods = {}
    for i, record in enumerate(rows, 2):
        need(set(record) == set(FIELDS) and all(isinstance(v, str) and v == v.strip()
             and v.casefold() not in ("", "-", "?", "unknown", "none", "n/a", "null")
             for v in record.values()), f"missing metadata at row {i}")
        lane, role = record["lane"], record["role"]
        seen = role == "SEEN"
        need((seen and lane == "HISTORY") or (role in ROLES and lane in LANES),
             f"role at row {i}")
        for key in FIELDS:
            if key.endswith("_sha256"):
                need(pin(record[key]), f"{key} at row {i}")
        need(record["rights_review"] == ("EXCLUDED" if seen else "APPROVED"),
             f"rights at row {i}")
        # A document hash in one export may be a normalized hash elsewhere.
        for key in IDENTITY:
            category = "hash" if key.endswith("_sha256") else key
            value = (category, record[key])
            owner = owners.setdefault(value, (role, i))
            need(owner[0] == role, f"{category} crosses splits at row {i}")
            if not seen and category in {"hash", "document", "near_duplicate_group"}:
                need(owner[1] == i, f"duplicate {category} at row {i}")
        start, end = (datetime.date.fromisoformat(record[k]) for k in ("start", "end"))
        need(start <= end, f"period at row {i}")
        if not seen:
            lo, hi = periods.setdefault(role, (start, end))
            periods[role] = min(lo, start), max(hi, end)
        counts[lane + "/" + role] += 1
    need(counts["HISTORY/SEEN"], "missing SEEN register")
    for lane in LANES:
        need(all(counts[lane + "/" + role] for role in ROLES), f"incomplete {lane}")
    for left, right in zip(ROLES, ROLES[1:]):
        need(periods[left][1] < periods[right][0], "overlapping or reversed periods")
    return dict(counts=dict(counts), metadata_only=True, training_authorized=False)


def verify(path, expected):
    data = path.read_bytes()
    need(pin(expected) and hashlib.sha256(data).hexdigest() == expected, "projection pin")
    src = csv.DictReader(io.StringIO(data.decode("utf-8")), delimiter="\t", quoting=csv.QUOTE_NONE)
    need(tuple(src.fieldnames or ()) == FIELDS, "projection schema")
    return audit(src)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("metadata", type=Path)
    parser.add_argument("independent_sha256")
    args = parser.parse_args()
    print(json.dumps(verify(args.metadata, args.independent_sha256), sort_keys=True))
