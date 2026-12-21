"""Offline corpus conversion only. Run in a private, fresh output directory.
Inputs pinned below. No learning, scoring or model code. The default CLI uses pyarrow 19.0.1.
"""
import hashlib
from pathlib import Path
import re
import sys
import zipfile


def prepare(source, read_columns):
    """Use a supplied Parquet reader only after validating frozen source bytes."""
    expected = {
        "en-train.pq": "6be63cec9ec932a5790de82caee7ee4d00e5a50ef19b79f23b740732da143424",
        "fr-train.pq": "e05c0cac22eba1d8c00ea0558b225af5d741671066abc9bcbc98584930f14b90",
        "XNLI.zip": "4ba1d5e1afdb7161f0f23c66dc787802ccfa8a25a3ddd3b165a35e50df346ab1",
    }
    for name, digest in expected.items():
        if hashlib.sha256((source / name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"source mismatch {name}")


    def norm(t):
        return " ".join(re.findall(r"\w+", t.casefold()))


    def line(p, h):
        return " ".join(p.split()) + "\t" + " ".join(h.split())


    def save(stem, rows):
        with open(stem+".input", "x", encoding="utf-8") as x, open(stem+".gold", "x", encoding="utf-8") as y:
            for text, label in rows:
                print(text, file=x)
                print(label, file=y)
        print(stem, len(rows), hashlib.sha256(Path(stem+".input").read_bytes()).hexdigest())


    langs = ("en", "fr")
    labels = ("entailment", "neutral", "contradiction")
    blocked = set()
    with zipfile.ZipFile(source / "XNLI.zip") as z:
        external = {lang: {} for lang in langs}
        for raw in z.open("XNLI-1.0/xnli.test.tsv"):
            fields = raw.decode("utf-8").rstrip("\r\n").split("\t")
            lang = fields[0]
            if lang not in langs:
                continue
            p, h, key = fields[6], fields[7], fields[9]
            if key in external[lang]:
                raise ValueError("duplicate XNLI pair ID")
            external[lang][key] = (line(p, h), labels.index(fields[1]))
            blocked.add(norm(p))
        keys = sorted(external["en"])
        if len(keys) != 5010 or keys != sorted(external["fr"]):
            raise ValueError("unaligned XNLI")
        for lang in langs:
            save("xnli-"+lang, [external[lang][i] for i in keys])

    en, fr = [read_columns(source / (lang+"-train.pq")) for lang in langs]
    if en["label"] != fr["label"] or len(en["label"]) != 392702:
        raise ValueError("unaligned translations")
    # Sample by premise and fixed row index, never by outcome or text length.
    def rank(i):
        return hashlib.sha256(f"SML-G25-holdout-v1/{i}".encode()).digest()


    order = sorted(range(len(en["label"])), key=rank)
    premises = [(norm(a), norm(b)) for a, b in zip(en["premise"], fr["premise"])]
    held = []
    for i in order:
        a, b = premises[i]
        if a in blocked or b in blocked:
            continue
        held.append(i)
        blocked.update((a, b))
        if len(held) == 100000:
            break
    if len(held) != 100000:
        raise ValueError("insufficient disjoint groups")
    train = [i for i in order if not any(t in blocked for t in premises[i])]
    for j, (lang, d) in enumerate(zip(langs, (en, fr))):
        def row(i):
            return line(d["premise"][i], d["hypothesis"][i]), d["label"][i]
        save("train-"+lang, [row(i) for i in train])
        save("held-"+lang, [row(i) for i in held[j::2]])


if __name__ == "__main__":
    import pyarrow.parquet as pq

    prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
