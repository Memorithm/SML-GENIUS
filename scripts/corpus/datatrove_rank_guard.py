#!/usr/bin/env python3
"""Bounded offline guard for positional dedup artifacts (R0 reference).

The actual DataTrove worker must provide the ordered reader roster and an
independently observed successful rank completion. No missing artifact is
interpreted as an empty rank. This is not a DataTrove execution or attestation.
"""
import hashlib
import json
import re
import struct

MAX_RANKS = 64
MAX_DOCS = 1024
HEX = re.compile(r"[0-9a-f]{64}\Z")
REV = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})\Z")
TOKEN = re.compile(r"[A-Za-z0-9_.:-]{1,160}\Z")


def require(ok, label):
    if not ok:
        raise ValueError(label)


def canonical(value):
    return json.dumps(value, ensure_ascii=True, sort_keys=True,
                      separators=(",", ":"), allow_nan=False).encode("ascii")


def digest(value):
    return hashlib.sha256(value).hexdigest()


def is_sha(value):
    return isinstance(value, str) and HEX.fullmatch(value) is not None


def roster(config, ranks):
    """Freeze ranks in actual reader order, not alphabetical ID order."""
    require(isinstance(config, dict) and set(config) == {
        "datatrove_revision", "config_sha256", "reader_sha256"
    }, "config shape")
    require(isinstance(config["datatrove_revision"], str)
            and REV.fullmatch(config["datatrove_revision"]), "revision")
    require(all(is_sha(config[x]) for x in ("config_sha256", "reader_sha256")), "config pins")
    require(isinstance(ranks, list) and 1 <= len(ranks) <= MAX_RANKS, "rank count")
    ids = set()
    count = 0
    for n, rank in enumerate(ranks):
        require(isinstance(rank, dict) and set(rank) == {"rank", "shards", "documents"}, "rank shape")
        require(type(rank["rank"]) is int and rank["rank"] == n, "rank order")
        shards, docs = rank["shards"], rank["documents"]
        require(isinstance(shards, list) and len(shards) <= MAX_DOCS
                and all(is_sha(x) for x in shards), "shard order")
        require(isinstance(docs, list) and len(docs) <= MAX_DOCS, "document order")
        for doc in docs:
            require(isinstance(doc, dict) and set(doc) == {"id", "record_sha256", "shard"}, "document shape")
            require(isinstance(doc["id"], str) and TOKEN.fullmatch(doc["id"]) and doc["id"] not in ids, "document id")
            require(is_sha(doc["record_sha256"]), "record pin")
            require(type(doc["shard"]) is int and 0 <= doc["shard"] < len(shards), "shard ordinal")
            ids.add(doc["id"])
            count += 1
            require(count <= MAX_DOCS, "document bound")
    return {"schema": "SML_DATATROVE_RANK_ROSTER_R0", "config": config, "ranks": ranks}


def verify_roster(expected, roster_pin, observed):
    normalized = roster(expected["config"], expected["ranks"])
    require(expected == normalized and is_sha(roster_pin)
            and digest(canonical(expected)) == roster_pin, "roster pin")
    require(observed == normalized, "ordered reader/rank roster changed")
    return normalized


def decode_removals(raw, doc_count):
    require(isinstance(raw, bytes) and len(raw) % 4 == 0
            and len(raw) <= 4 * doc_count, "removal size")
    values = tuple(x[0] for x in struct.iter_unpack("<I", raw))
    require(all(0 <= n < doc_count for n in values), "removal out of bounds")
    require(all(a < b for a, b in zip(values, values[1:])), "removals not strictly ordered")
    return values


def make_receipt(roster_pin, rank, removals, *, completed):
    """Only call after authentic success of this rank; never synthesize on absence."""
    require(completed is True and is_sha(roster_pin), "rank incomplete")
    count = len(rank["documents"])
    values = decode_removals(removals, count)
    return {"schema": "SML_DATATROVE_RANK_RECEIPT_R0", "roster_sha256": roster_pin,
            "rank": rank["rank"], "rank_sha256": digest(canonical(rank)),
            "input_count": count, "removal_count": len(values),
            "removal_sha256": digest(removals), "completed": True,
            "status": "removed" if values else "explicit_empty"}


def verify_filter(expected, roster_pin, observed, receipts, removals, retained):
    """Verify ALL expected ranks, including explicit zero-byte removal artifacts.

    ``retained`` contains each actual filtered output record's exact identity
    in reader order, not an internally generated prediction of that output.
    Caller must independently measure it from the real output before admission.
    """
    frozen = verify_roster(expected, roster_pin, observed)
    ranks = frozen["ranks"]
    domain = set(range(len(ranks)))
    for mapping in (receipts, removals, retained):
        require(isinstance(mapping, dict) and set(mapping) == domain, "missing or extra rank artifact")
        require(all(type(k) is int for k in mapping), "rank keys")
    verified = []
    for rank in ranks:
        n = rank["rank"]
        raw = removals[n]
        receipt = make_receipt(roster_pin, rank, raw, completed=True)
        require(receipts[n] == receipt, "receipt mismatch or not completed")
        indices = set(decode_removals(raw, len(rank["documents"])))
        wanted = [doc for i, doc in enumerate(rank["documents"]) if i not in indices]
        require(retained[n] == wanted, "retained identities or order differ")
        verified.extend(doc["id"] for doc in wanted)
    return {"roster_sha256": roster_pin, "retained_ids": verified,
            "rank_count": len(ranks), "dedup_output_verified": True,
            "rights_admitted": False, "training_started": False}
