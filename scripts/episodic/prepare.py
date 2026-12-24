"""Lesson files for the episodic reader, from public sets kept outside of the repository.

Usage: prepare.py SOURCES NEW_DIR

SOURCES holds the downloaded sets: `qa/squad-train.pq`, `qa/frqa-train.pq`
(frenchQA), `nli/{en,fr}-{train,validation}.pq` (XNLI), `hans/hans_train.tsv`,
`nliext/SICK_train_fr.tsv` and `ud/{en_ewt,fr_gsd,fr_sequoia}.{train,dev}.pq`.
Test files are never opened here. Their licences are listed in
`docs/SML-TUTOR-EPISODIC.md`; several exclude commercial use.
Needs pandas with a parquet reader.
"""
from pathlib import Path
import collections, csv, random, sys

import pandas as pd

src, out = Path(sys.argv[1]), Path(sys.argv[2])


def flat(s):
    return " ".join(str(s).replace("\t", " ").split())


def save(name, rows):
    with open(out / name, "w", encoding="utf-8") as f:
        for r in rows:
            f.write("\t".join(map(str, r)) + "\n")


def question(q, context, answers):
    """Question, passage, first and last byte of the answer once spaces are single."""
    text, at = answers["text"][0], int(answers["answer_start"][0])
    if context[at:at + len(text)] != text:
        at = context.find(text)
        if at < 0 or not text.strip():
            return None
    at += len(text) - len(text.lstrip())
    head = " ".join(context[:at].split())
    if head and context[at - 1].isspace():
        head += " "
    low = len(head.encode())
    return flat(q), " ".join(context.split()), low, low + len(" ".join(text.split()).encode())


def questions(frame):
    return [r for r in map(question, frame.question, frame.context, frame.answers) if r]


def reader():
    """Titles (English) and passages (French) of the development part are held out."""
    rnd = random.Random(7)
    en, fr = pd.read_parquet(src / "qa/squad-train.pq"), pd.read_parquet(src / "qa/frqa-train.pq")
    titles = sorted(set(en.title))
    rnd.shuffle(titles)
    held = en.title.isin(set(titles[:len(titles) // 20]))
    save("qa-en.train", questions(en[~held]))
    save("qa-en.dev", questions(en[held]))
    texts = sorted(set(fr.context))
    rnd.shuffle(texts)
    told = fr.title.isin(["pragnakalp/squad_v2_french_translated", "piaf"]) & fr.answers.map(lambda a: len(a["text"]) > 0)
    held = fr.context.isin(set(texts[:len(texts) // 40]))
    save("qa-fr.train", questions(fr[told & ~held]))
    save("qa-fr.dev", questions(fr[told & held]))
    return sorted(set(map(flat, en.context)) | set(map(flat, fr.context)))


def judge(texts):
    """Entailment pairs, and the monolingual and aligned rows of the signature lesson."""
    en, fr = (pd.read_parquet(src / f"nli/{l}-train.pq") for l in ("en", "fr"))
    for l, d in (("en", en), ("fr", fr)):
        e = d.sample(frac=1, random_state=3)
        save(f"x-{l}.train", zip(e.label, map(flat, e.premise), map(flat, e.hypothesis)))
        d = pd.read_parquet(src / f"nli/{l}-validation.pq")
        save(f"x-{l}.dev", zip(d.label, map(flat, d.premise), map(flat, d.hypothesis)))
    pairs = {(flat(a), flat(b)) for c in ("premise", "hypothesis") for a, b in zip(en[c], fr[c])}
    save("corpus.tsv", [("M", t, "") for t in texts] + [("B", a, b) for a, b in sorted(pairs)])
    rnd = random.Random(7)
    with open(src / "hans/hans_train.tsv", encoding="utf-8") as f:
        hans = rnd.sample(list(csv.DictReader(f, delimiter="\t")), 3000)
    plain = lambda s: (s[0].upper() + s[1:]).replace(" .", ".").replace(" ,", ",")
    save("hans-train.tsv", [(int(r["gold_label"] != "entailment"), plain(r["sentence1"]), plain(r["sentence2"])) for r in hans])
    with open(src / "nliext/SICK_train_fr.tsv", encoding="utf-8") as f:
        sick = rnd.sample(list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE)), 1500)
    label = {"ENTAILMENT": 0, "NEUTRAL": 1, "CONTRADICTION": 2}
    for l, a, b in (("en", "original_SICK_sentence_A", "original_SICK_sentence_B"), ("fr", "sentence_A", "sentence_B")):
        save(f"sick-{l}-train.tsv", [(label[r["entailment_label"]], flat(r[a]), flat(r[b])) for r in sick])


FINE = {"nsubj:pass", "obl:agent", "acl:relcl", "aux:pass"}


def category(upos, feats):
    f = dict(x.split("=", 1) for x in (feats or "").split("|") if "=" in x)
    if upos in ("VERB", "AUX"):
        form = f.get("VerbForm", "Fin")
        return f"{upos}." + (("Ppart" if f.get("Tense") == "Past" else "Ger") if form == "Part" else form)
    if upos == "PRON" and f.get("PronType") == "Rel":
        return "PRON.Rel"
    if upos in ("PART", "ADV") and f.get("Polarity") == "Neg":
        return upos + ".Neg"
    return upos


def trees(names, target):
    """One word per row, `form category head relation`; French contractions stay whole."""
    with open(out / target, "w", encoding="utf-8") as o:
        for name in names:
            d = pd.read_parquet(src / f"ud/{name}.pq")
            for r in d.itertuples():
                form = list(r.tokens)
                tags = [category(u, f) for u, f in zip(r.upos, r.feats)]
                head = [int(h) for h in r.head]
                rel = [x if x in FINE else x.split(":")[0] for x in r.deprel]
                owner = list(range(len(form)))
                for m in r.mwt if target.startswith("fr") else ():
                    a, b = map(int, m["id"].split("-"))
                    owner[a - 1:b] = [a - 1] * (b - a + 1)
                    ext = next(k for k in range(a - 1, b) if not a <= head[k] <= b)
                    form[a - 1], head[a - 1], rel[a - 1] = m["form"], head[ext], rel[ext]
                keep = [k for k in range(len(form)) if owner[k] == k]
                rank = {k: i + 1 for i, k in enumerate(keep)}
                for k in keep:
                    h = rank[owner[head[k] - 1]] if head[k] else 0
                    o.write(f"{''.join(form[k].split())}\t{tags[k]}\t{0 if h == rank[k] else h}\t{rel[k]}\n")
                o.write("\n")


def parser():
    trees(["en_ewt.train"], "en.train")
    trees(["en_ewt.dev"], "en.dev")
    trees(["fr_gsd.train", "fr_sequoia.train"], "fr.train")
    trees(["fr_gsd.dev"], "fr.dev")
    seen = collections.defaultdict(collections.Counter)
    for lang, names in (("en", ["en_ewt"]), ("fr", ["fr_gsd", "fr_sequoia"])):
        for name in names:
            d = pd.read_parquet(src / f"ud/{name}.train.pq")
            for r in d.itertuples():
                for word, lemma, upos in zip(r.tokens, r.lemmas, r.upos):
                    c = {"VERB": "V", "AUX": "V", "NOUN": "N", "ADJ": "A"}.get(upos)
                    if c and lemma and word.isalpha() and lemma.replace("-", "").isalpha():
                        seen[lang, word.lower(), c][lemma.lower()] += 1
    rows = ((k, *v.most_common(1)[0], sum(v.values())) for k, v in sorted(seen.items()))
    save("forms.tsv", [(*k, lemma) for k, lemma, n, total in rows if n / total >= .6 and lemma != k[1]])


if __name__ == "__main__":
    out.mkdir()
    judge(reader())
    parser()
