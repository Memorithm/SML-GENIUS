"""Extra evaluation only, never called by the trainer. Run after prepare_transfer."""
from pathlib import Path
import hashlib
import re
import sys
import zipfile


def norm(text):
    return " ".join(re.findall(r"\w+", text.casefold()))


def prepare(source, read_columns):
    for name, digest in {
        "fresh.pq": "ef9a7b25d97390a62aeda7abe26aec8640600f50b818eaeb9107097d60ac6620",
        "XNLI.zip": "4ba1d5e1afdb7161f0f23c66dc787802ccfa8a25a3ddd3b165a35e50df346ab1",
    }.items():
        if hashlib.sha256((source/name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"source mismatch {name}")
    blocked = set()
    for line in (Path(__file__).parent/"corpora.sha256").read_text().splitlines():
        sha, filename = line.split()
        if not filename.endswith(".input"):
            continue
        data = Path(filename).read_bytes()
        if hashlib.sha256(data).hexdigest() != sha:
            raise ValueError(filename)
        blocked.update(norm(row.split("\t")[0]) for row in data.decode().splitlines())

    def save(stem, rows):
        with open(stem+".input", "x", encoding="utf-8") as x, open(stem+".gold", "x", encoding="utf-8") as y:
            for p, h, label in rows:
                if label not in (0, 1, 2):
                    raise ValueError("unscored row")
                print(" ".join(p.split()), " ".join(h.split()), sep="\t", file=x)
                print(label, file=y)
        print(stem, len(rows), hashlib.sha256(Path(stem+".input").read_bytes()).hexdigest())

    labels = ("entailment", "neutral", "contradiction")
    pairs = {"en": {}, "fr": {}}
    with zipfile.ZipFile(source/"XNLI.zip") as z:
        for raw in z.open("XNLI-1.0/xnli.dev.tsv"):
            row = raw.decode("utf-8").rstrip("\r\n").split("\t")
            if row[0] in pairs:
                if row[9] in pairs[row[0]]:
                    raise ValueError("duplicate XNLI pair")
                pairs[row[0]][row[9]] = row[6], row[7], labels.index(row[1])
    ids = sorted(pairs["en"])
    if len(ids) != 2490 or ids != sorted(pairs["fr"]):
        raise ValueError("alignment")
    ids = [i for i in ids if all(norm(m[i][0]) not in blocked for m in pairs.values())]
    for lang, table in pairs.items():
        save("extra-"+lang, [table[k] for k in ids])
        blocked.update(norm(table[k][0]) for k in ids)

    # This file is officially SNLI train. SML uses it solely as an additional
    # challenge. Exclude all known normalized premises, ties by fixed index.
    data = read_columns(source/"fresh.pq")
    if len(data["label"]) != 550152:
        raise ValueError("source count")
    rows = []
    order = sorted(range(550152), key=lambda i: hashlib.sha256(f"SML-CONTEXT-1/{i}".encode()).digest())
    for i in order:
        if data["label"][i] == -1:
            continue
        p = data["premise"][i]
        key = norm(p)
        if not key or key in blocked:
            continue
        blocked.add(key)
        rows.append((p, data["hypothesis"][i], data["label"][i]))
        if len(rows) == 100000:
            break
    if len(rows) != 100000:
        raise ValueError("not enough distinct groups")
    save("fresh", rows)
    # Hand-authored counterfactuals, excluded from fitting and all corpus scores.
    checks = {}
    for line in (Path(__file__).parent/"industrial.tsv").read_text(encoding="utf-8").splitlines():
        task, premise, yes, unknown, no = line.split("\t")
        if norm(premise) in blocked:
            raise ValueError("diagnostic collision")
        blocked.add(norm(premise))
        checks.setdefault(task, []).extend((premise, h, y) for y, h in enumerate((yes, unknown, no)))
    for task, examples in checks.items():
        if len(examples) != 12:
            raise ValueError("diagnostic size")
        save("diag-"+task, examples)


if __name__ == "__main__":
    import pyarrow.parquet as pq

    prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
