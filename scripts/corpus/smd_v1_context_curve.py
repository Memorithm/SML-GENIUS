#!/usr/bin/env python3
"""Data-side diagnostic for SMD-1: how much TRAIN data can a byte model with a
k-byte context absorb before DEV bits/byte stop improving?

Count models only (no SML weights): order 1 and 2 exact, orders 3/4/6 hashed
into 2^20 contexts, each interpolated Witten-Bell style with the next lower
order. Documents are scored independently (no cross-document context).
DEV is read once per size; TEST is never touched.

Usage: python3 -I scripts/corpus/smd_v1_context_curve.py OUT_DIR [MANIFEST ...]
OUT_DIR is the smd_v1_build.py output; each manifest is a nested TRAIN prefix
(default: 064mib, 512mib, 1gib, full).
"""
from __future__ import annotations

import json
import sys
import time
from pathlib import Path

import numpy as np

HASH_BITS = 20
ORDERS = (1, 2, 3, 4, 6)


def read_manifest(path: Path):
    rows = [r.split("\t") for r in path.read_text().splitlines()[1:]]
    return [r[1] for r in rows if r[0] == "TRAIN"], [r[1] for r in rows if r[0] == "DEV"]


def ctx_index(buf: np.ndarray, k: int) -> np.ndarray:
    """Context id for every position i >= k (predicting buf[i])."""
    n = len(buf)
    if k <= 2:
        idx = np.zeros(n - k, dtype=np.uint64)
        for j in range(1, k + 1):
            idx = (idx << np.uint64(8)) | buf[k - j:n - j].astype(np.uint64)
        return idx
    h = np.zeros(n - k, dtype=np.uint64)
    for j in range(1, k + 1):
        h = (h * np.uint64(0x100000001B3)) ^ buf[k - j:n - j].astype(np.uint64)
    h ^= h >> np.uint64(29)
    h *= np.uint64(0x9E3779B97F4A7C15)
    return h >> np.uint64(64 - HASH_BITS)


def rows_for(k: int) -> int:
    return 256 ** k if k <= 2 else 1 << HASH_BITS


class Model:
    def __init__(self):
        self.counts = {k: np.zeros(rows_for(k) * 256, dtype=np.uint32) for k in ORDERS}
        self.uni = np.zeros(256, dtype=np.uint64)

        self.pending: dict = {k: [] for k in ORDERS}
        self.pending_len = 0

    def add(self, doc: bytes):
        buf = np.frombuffer(doc, dtype=np.uint8)
        self.uni += np.bincount(buf, minlength=256).astype(np.uint64)
        for k in ORDERS:
            if len(buf) > k:
                self.pending[k].append(ctx_index(buf, k) * np.uint64(256) + buf[k:].astype(np.uint64))
        self.pending_len += len(buf)
        if self.pending_len >= 48 * 1024 * 1024:
            self.flush()

    def flush(self):
        for k in ORDERS:
            if self.pending[k]:
                idx = np.concatenate(self.pending[k]).astype(np.int64)
                self.counts[k] += np.bincount(idx, minlength=len(self.counts[k])).astype(np.uint32)
                self.pending[k] = []
        self.pending_len = 0

    def finalize(self):
        self.flush()
        self.tot, self.types = {}, {}
        for k in ORDERS:
            m = self.counts[k].reshape(-1, 256)
            self.tot[k] = m.sum(axis=1, dtype=np.uint64).astype(np.float64)
            self.types[k] = np.count_nonzero(m, axis=1).astype(np.float64)

    def bits(self, doc: bytes) -> dict:
        buf = np.frombuffer(doc, dtype=np.uint8)
        start = max(ORDERS)
        y = buf[start:].astype(np.int64)
        p = (self.uni[y] + 0.5) / (self.uni.sum() + 128.0)
        out = {}
        for k in ORDERS:
            c = ctx_index(buf, k)[start - k:].astype(np.int64)
            cy = self.counts[k][c * 256 + y].astype(np.float64)
            n, t = self.tot[k][c], self.types[k][c]
            p = np.where(n > 0, (cy + t * p) / (n + t), p)
            out[k] = float(-np.log2(p).sum())
        return out, len(y)


def main():
    out = Path(sys.argv[1])
    names = sys.argv[2:] or ["native-manifest-064mib.tsv", "native-manifest-512mib.tsv",
                             "native-manifest-1gib.tsv", "native-manifest.tsv"]
    data = out / "data"
    _, dev = read_manifest(out / names[0])
    dev_docs = [(data / p).read_bytes() for p in dev]
    model, seen, results = Model(), 0, []
    for name in names:
        train, dev2 = read_manifest(out / name)
        assert dev2 == dev, "subsets must share the same DEV"
        t0 = time.time()
        train_bytes = 0
        for p in train[seen:]:  # nested prefixes: only add the new suffix
            model.add((data / p).read_bytes())
        seen = len(train)
        train_bytes = sum((data / p).stat().st_size for p in train)
        model.finalize()
        tot, events = {k: 0.0 for k in ORDERS}, 0
        for d in dev_docs:
            b, n = model.bits(d)
            events += n
            for k in ORDERS:
                tot[k] += b[k]
        row = {"manifest": name, "train_bytes": train_bytes, "dev_events": events,
               **{f"order{k}_bpb": round(tot[k] / events, 4) for k in ORDERS},
               "seconds": round(time.time() - t0, 1)}
        print(json.dumps(row), flush=True)
        results.append(row)
    (out / "context-curve.json").write_text(json.dumps(results, indent=1))


if __name__ == "__main__":
    main()
