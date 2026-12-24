"""Journals for public inference sets, read by `--a23-read` and `--episodic-read`.

Usage: external.py HANS_EVAL.tsv SICK_TEST_FR.tsv FRACAS.tsv XNLI_EN.parquet XNLI_FR.parquet OUT
       external.py score GOLD REFERENCE_OUT NEW_OUT

The sets stay outside of the repository. Both readers get the same bytes. A
source line cannot end with a question mark or hold an equals sign in A23, so
these two characters are replaced for both.
"""
import collections, csv, sys


def rows(path):
    return csv.DictReader(open(path, encoding="utf-8"), delimiter="\t", quoting=csv.QUOTE_NONE)


def clean(s):
    s = " ".join(str(s).split()).replace("=", "≡")
    return s[:-1].rstrip() + "." if s.endswith("?") else s


def write(out, name, items):
    with open(f"{out}/{name}.in", "w") as f, open(f"{out}/{name}.gold", "w") as g:
        for premise, hypothesis, label, family in items:
            f.write(f"M\t0\t{clean(premise)}\nN\t0\t{clean(hypothesis)}\n")
            g.write(f"{label}\t{family}\n")


def sentence(s):
    return (s[0].upper() + s[1:]).replace(" .", ".").replace(" ,", ",")


def prepare(hans, sick, fracas, english, french, out):
    import pandas as pd

    write(out, "hans", ((sentence(r["sentence1"]), sentence(r["sentence2"]), int(r["gold_label"] != "entailment"),
                         f"{r['gold_label']}/{r['heuristic']}/{r['subcase']}") for r in rows(hans)))
    label = {"ENTAILMENT": 0, "NEUTRAL": 1, "CONTRADICTION": 2}
    s = list(rows(sick))
    write(out, "sick-en", ((r["original_SICK_sentence_A"], r["original_SICK_sentence_B"], label[r["entailment_label"]], "all") for r in s))
    write(out, "sick-fr", ((r["sentence_A"], r["sentence_B"], label[r["entailment_label"]], "all") for r in s))
    f = [r for r in csv.DictReader(open(fracas, encoding="utf-8"), delimiter="\t") if r["label"] in "012"]
    write(out, "fracas-en", ((r["premises_original"], r["hypothesis_original"], r["label"], r["topic"]) for r in f))
    write(out, "fracas-fr", ((r["premises"], r["hypothesis"], r["label"], r["topic"]) for r in f))
    for name, path in ("xnli-en", english), ("xnli-fr", french):
        d = pd.read_parquet(path)
        write(out, name, zip(d.premise, d.hypothesis, d.label, ["all"] * len(d)))


def score(gold, reference, new):
    """HANS has two classes: open and contradicted both count as no entailment."""
    g = [line.split("\t") for line in open(gold).read().splitlines()]
    binary = {y for y, _ in g} <= {"0", "1"}

    def read(path):
        v = [line.split("\t")[-1] for line in open(path).read().splitlines()]
        assert len(v) == len(g)
        return [("0" if a == "0" else "1") if binary else a for a in v]

    a, b = read(reference), read(new)
    count = collections.defaultdict(lambda: [0] * 5)
    for (y, family), r, n in zip(g, a, b):
        for key in ("all", f"label {y}", family) if family != "all" else ("all", f"label {y}"):
            c = count[key]
            c[0] += 1
            c[1] += r == y
            c[2] += n == y
            c[3] += n == y != r
            c[4] += r == y != n
    print("family", "n", "ref", "new", "gain", "loss", sep="\t")
    for key, c in sorted(count.items()):
        print(key, *c, sep="\t")


if sys.argv[1] == "score":
    score(*sys.argv[2:])
else:
    prepare(*sys.argv[1:])
