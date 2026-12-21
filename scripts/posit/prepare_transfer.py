"""Convert external transfer data, after the candidate and decision rule are frozen."""
from pathlib import Path
import hashlib
import re
import sys


def prepare(source, read_columns):
    """Use a supplied Parquet reader only after validating frozen source bytes."""
    for filename, digest in {
        "snli.pq": "4696deda851c4d2385f26b58f2e13f9ed9f08ea7b42a3f4c2b97a9d08448878c",
        "hans.tsv": "c55b62feef9913070e88f38938dc2492018c945ac81f70139346472494124e79",
    }.items():
        if hashlib.sha256((source / filename).read_bytes()).hexdigest() != digest:
            raise ValueError(f"source mismatch {filename}")


    def norm(t):
        return " ".join(re.findall(r"\w+", t.casefold()))


    seen = {norm(line.split("\t")[0]) for lang in ("fr", "en")
            for line in Path("train-"+lang+".input").read_text(encoding="utf-8").splitlines()}


    def save(stem, rows):
        count = excluded = 0
        with open(stem+".input", "x", encoding="utf-8") as x, open(stem+".gold", "x", encoding="utf-8") as y:
            for p, h, label in rows:
                if label == -1 or norm(p) in seen:
                    excluded += 1
                    continue
                print(" ".join(p.split()), " ".join(h.split()), sep="\t", file=x)
                print(label, file=y)
                count += 1
        print(stem, count, "excluded", excluded, hashlib.sha256(Path(stem+".input").read_bytes()).hexdigest())


    d = read_columns(source / "snli.pq")
    save("snli", zip(d["premise"], d["hypothesis"], d["label"]))
    hans = [row.split("\t") for row in (source / "hans.tsv").read_text(encoding="utf-8").splitlines()[1:]]
    for group in sorted({r[8] for r in hans}):
        save("hans-"+group, [(r[5], r[6], {"entailment": 0, "non-entailment": 1}[r[0]])
                             for r in hans if r[8] == group])


if __name__ == "__main__":
    import pyarrow.parquet as pq

    prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
