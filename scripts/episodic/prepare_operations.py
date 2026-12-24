"""Private numeric DROP slice. Run with pyarrow and the two pinned parquets.
No examples, labels or learned weights belong in version control.
"""
import hashlib
import re
import sys
import unicodedata
from pathlib import Path
import pyarrow.parquet as pq

# https://huggingface.co/datasets/ucinlp/drop/tree/95cda593fae71b60b5b19f82de3fcf3298c1239c/data
PINS = {
    "train": "abb5e578c2156a61f83b56c066a922ec1c7c5140638a3f0f2a7c348fafe1cb35",
    "validation": "7f9a3bdbb1b5909abfa25cbab693f89f47568c98e6e03473500d604f044c8f68",
}


def clean(s):
    return " ".join(s.split())


def key(s):
    normalized = unicodedata.normalize("NFKC", s).casefold()
    return hashlib.sha256(" ".join(re.findall(r"\w+", normalized)).encode()).digest()


def prepare(src, dest):
    sections, contexts, ids = set(), set(), set()
    for split, expected in PINS.items():
        path = src / f"drop-{split}.pq"
        if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            raise ValueError(f"{split} digest")
        out = dest / f"{split}.tsv"
        numeric = overlap = written = 0
        with out.open("x", encoding="utf-8", newline="") as target:
            for batch in pq.ParquetFile(path).iter_batches(batch_size=512):
                for row in batch.to_pylist():
                    s, i = row["section_id"], row["query_id"]
                    p, q = map(clean, (row["passage"], row["question"]))
                    pk = key(p)
                    if split == "train":
                        # Block every TRAIN passage, even unused items.
                        sections.add(s)
                        contexts.add(pk)
                        ids.add(i)
                    a = row["answers_spans"]
                    if set(a["types"]) != {"number"} or len(set(a["spans"])) != 1:
                        continue
                    if not re.fullmatch(r"[0-9]{1,6}", a["spans"][0]):
                        continue
                    numeric += 1
                    if split != "train" and (s in sections or pk in contexts or i in ids):
                        overlap += 1
                        continue
                    print(q, p, int(a["spans"][0]), sep="\t", file=target)
                    written += 1
        print(split, "numeric", numeric, "overlap", overlap, "kept", written,
              "sha256", hashlib.sha256(out.read_bytes()).hexdigest())


if __name__ == "__main__":
    prepare(Path(sys.argv[1]), Path(sys.argv[2]))
