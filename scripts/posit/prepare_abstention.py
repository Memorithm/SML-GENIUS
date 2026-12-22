"""Frozen bilingual split. No model calls, no label-based sampling."""
import hashlib
from pathlib import Path
import re
import sys
import unicodedata

ROOT = Path(__file__).parent
# English original paired with French, not two independent observations.
QUOTAS = {"anli": 12000, "wanli": 23000, "fever": 15000}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def key(text):
    # Filter either role, including compatibility forms, case and punctuation.
    words = re.findall(r"[^\W_]+", unicodedata.normalize("NFKC", text).casefold())
    if not words:
        return None
    return hashlib.sha256(" ".join(words).encode()).digest()


def sources():
    return [line.split() for line in (ROOT / "abstention-sources.tsv").read_text().splitlines()]


def prior(read_columns, source):
    blocked = {None}
    for manifest in ("corpora", "extra", "paired"):
        for line in (ROOT / (manifest + ".sha256")).read_text().splitlines():
            pin, path = line.split()
            if path.endswith(".input"):
                data = Path(path).read_bytes()
                if sha(data) != pin:
                    raise ValueError("unverified prior inputs")
                for row in data.decode().splitlines():
                    blocked.update(key(s) for s in row.split("\t"))
    # Include the unseen translation of earlier single-language controls and
    # even the unused portions of the original MultiNLI and SNLI exports.
    for name in ("en-train.pq", "fr-train.pq", "fresh.pq", "snli.pq"):
        for col, values in read_columns(source / name).items():
            if col in ("premise", "hypothesis"):
                blocked.update(map(key, values))
    return blocked


def table(path, width, n):
    rows = [s.split("\t") for s in path.read_text(encoding="utf-8").splitlines()[1:]]
    if len(rows) != n or any(len(row) != width for row in rows):
        raise ValueError("invalid calibration input")
    return rows


def development(source):
    for split, n in (("train", 4439), ("dev", 495)):
        for row in table(source / f"SICK_{split}_fr.tsv", 10, n):
            y = ("ENTAILMENT", "NEUTRAL", "CONTRADICTION").index(row[3])
            yield "sick", (row[6], row[7], row[1], row[2]), (y, y)
    en, fr = [table(source / f"RTE3-{lang}-dev-set-3class.tsv", 8, 800) for lang in ("EN", "FR")]
    for a, b in zip(en, fr):
        if a[0] != b[0] or (a[1], b[1]) != ("en", "fr"):
            raise ValueError("RTE alignment")
        # A few manual translations have different targets. Keep each annotation.
        yield "rte3", (a[2], a[3], b[2], b[3]), (int(a[4]), int(b[4]))


def select(rows, blocked, limit=None):
    seen_pairs, seen_text = set(), set()
    first, repeat = [], []
    for family, raw, y in rows:
        text = tuple(" ".join(s.split()) for s in raw)
        keys = tuple(map(key, text))
        if (len(set(keys)) != 4 or not blocked.isdisjoint(keys)
                or max(len(s.encode()) for s in text) > 8192):
            continue
        if keys[:2] in seen_pairs or keys[2:] in seen_pairs:
            continue
        seen_pairs.update((keys[:2], keys[2:]))
        if limit is None or seen_text.isdisjoint(keys):
            first.append((family, text, y))
            seen_text.update(keys)
        else:
            repeat.append((family, text, y))
    result = (first + repeat)[:limit]
    if limit is not None and len(result) != limit:
        raise ValueError("not enough new pairs")
    return result


def emit(stem, rows):
    for j, lang in enumerate(("en", "fr")):
        name = f"{stem}-{lang}"
        with open(name+".input", "x", encoding="utf-8") as x, open(name+".gold", "x", encoding="utf-8") as g:
            for _, texts, labels in rows:
                if labels[j] not in (0, 1, 2):
                    raise ValueError("invalid label")
                print(*texts[2*j:2*j+2], sep="\t", file=x)
                print(labels[j], file=g)
        print(name, "rows", len(rows), "premises", len({key(t[2*j]) for _, t, _ in rows}))


def prepare(source, read_columns):
    for pin, name, _ in sources():
        if sha((source / name).read_bytes()) != pin:
            raise ValueError("abstention source mismatch")
    blocked = prior(read_columns, source)
    dev = list(development(source))
    selected = select(dev, blocked)
    for family in ("sick", "rte3"):
        emit("dev-"+family, [row for row in selected if row[0] == family])
    # Even excluded development records are forbidden at test time.
    for _, texts, _ in dev:
        blocked.update(map(key, texts))
    test = []
    for family, quota in QUOTAS.items():
        name, = [n for _, n, _ in sources() if n.startswith(f"fr_{family}-")]
        data = read_columns(source / name)
        fields = ("premise_original", "hypothesis_original", "premise", "hypothesis")
        if any(len(data[k]) != 25000 for k in (*fields, "label")):
            raise ValueError("source size")
        order = sorted(range(25000), key=lambda i: sha(f"abstain-v1/{family}/{i}".encode()))
        chosen = select(((family, tuple(data[k][i] for k in fields), (data["label"][i],)*2)
                         for i in order), blocked, quota)
        for _, texts, _ in chosen:
            blocked.update(map(key, texts))
        test.extend(chosen)
    # Interleave families for the CPU timing. No label participates in the order.
    test = [r for _, r in sorted(enumerate(test), key=lambda p: sha(f"timing-v1/{p[0]}".encode()))]
    emit("unseen", test)
    with open("unseen.groups", "x", encoding="utf-8") as f:
        for family, _, _ in test:
            print(family, file=f)


if __name__ == "__main__":
    import pyarrow.parquet as pq

    prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
