"""A1. Existing train replay + controlled contrasts. No answer-based test selection."""
from pathlib import Path
import hashlib
import runpy
import sys


ROOT = Path(__file__).resolve().parent
prior = runpy.run_path(str(ROOT / "prepare_abstention.py"))
key, sha = prior["key"], prior["sha"]


def split(rows, total):
    rows = sorted(rows, key=lambda x: sha(("a1-order/" + x[0] + "\t" + x[1]).encode()))
    if len(rows) != total or len(set((key(p), key(h)) for p, h, _ in rows)) != total:
        raise ValueError("wrong count or repeated normalized pair")
    return rows


def write(stem, rows, total):
    rows = split(rows, total)
    with open(stem+".input", "x", encoding="utf-8") as x, open(stem+".gold", "x", encoding="utf-8") as y:
        for p, h, label in rows:
            if label not in range(3) or any(not t.strip() or len(t.encode()) > 8192 for t in (p, h)):
                raise ValueError("invalid row")
            print(p, h, sep="\t", file=x)
            print(label, file=y)
    print(stem, total, "premises", len({key(p) for p, _, _ in rows}))


def prepare(source, decode):
    history = {None}
    for group in ("corpora", "extra", "paired", "abstention", "evidence", "diagnosis"):
        for spec in (ROOT / (group + ".sha256")).read_text().splitlines():
            pin, path = spec.split()
            if path.endswith(".input") or path.startswith("train-"):
                data = Path(path).read_bytes()
                if sha(data) != pin:
                    raise ValueError("prior source mismatch")
                if path.endswith(".input") and not path.startswith("train-"):
                    for line in data.decode().splitlines():
                        history.update(map(key, line.split("\t")))
    for line in (ROOT / "diagnosis-cases.tsv").read_text().splitlines():
        history.update(map(key, line.split("\t")[3:]))
    for _, texts, _ in prior["development"](source):
        history.update(map(key, texts))
    excluded = set(history)
    train = {}
    for lang in ("fr", "en"):
        raw = Path("train-"+lang+".input").read_text().splitlines()
        gold = Path("train-"+lang+".gold").read_text().splitlines()
        if len(raw) != len(gold) or len(raw) != 82896:
            raise ValueError("training sizes")
        train[lang] = [(*line.split("\t"), int(y)) for line,y in zip(raw,gold)]
        for p,h,_ in train[lang]:
            excluded.update((key(p), key(h)))
    # Replay identical semantic groups across translations. No targets used by filtering.
    replay = {lang: [] for lang in train}
    seen = set()
    for i in sorted(range(82896), key=lambda i: sha(f"a1-replay/{i}".encode())):
        keys = [key(t) for rows in train.values() for t in rows[i][:2]]
        if len(set(keys)) != 4 or not history.isdisjoint(keys) or not seen.isdisjoint(keys[1::2]):
            continue
        seen.update(keys[1::2])
        for lang in train:
            replay[lang].append(train[lang][i])
        if len(replay["en"]) == 30000:
            break
    if len(replay["en"]) != 30000:
        raise ValueError("replay support")
    generate = runpy.run_path(str(ROOT / "a1_contrasts.py"))["generate"]
    for lang in train:
        synthetic = list(generate(lang))
        if len(synthetic) != 20000:
            raise ValueError("contrast count")
        for p, h, _ in synthetic:
            if key(p) in excluded or key(h) in excluded:
                raise ValueError("contaminated contrast")
        write("a1-train-"+lang, replay[lang]+synthetic, 50000)
        for p,h,_ in synthetic:
            excluded.update((key(p),key(h)))
    # Examination only. Reserve fields from all old TRAIN, development and test pairs.
    pins = {name: pin for pin, name, _ in prior["sources"]() if name.endswith(".parquet")}
    for family in ("wanli",):
        name, = [name for name in pins if name.startswith("fr_"+family+"-")]
        data = decode(source / name, pins)
        exam = {"en": [], "fr": []}
        for i in sorted(range(25000), key=lambda i: sha(f"a1-exam/{family}/{i}".encode())):
            texts = [" ".join(data[f][i].split()) for f in
                     ("premise_original", "hypothesis_original", "premise", "hypothesis")]
            keys = list(map(key, texts))
            if len(set(keys)) != 4 or not excluded.isdisjoint(keys) or max(len(t.encode()) for t in texts)>8192:
                continue
            excluded.update(keys)
            for j, lang in enumerate(exam):
                exam[lang].append((*texts[2*j:2*j+2], data["label"][i]))
            if len(exam["en"]) == 1000:
                break
        for lang in exam:
            write("a1-"+family+"-"+lang, exam[lang], 1000)


if __name__ == "__main__":
    source, decoder = map(Path, sys.argv[1:])
    sys.argv[1:] = ["--self-test"]
    prepare(source, runpy.run_path(str(decoder))["decode"])
