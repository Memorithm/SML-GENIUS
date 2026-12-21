"""One fixed SNLI challenge with two different hypotheses per unseen premise."""
import hashlib
from pathlib import Path
import re
import sys


def norm(text):
    return " ".join(re.findall(r"\w+", text.casefold()))


def prepare(source, read_columns):
    raw = source / "fresh.pq"
    if hashlib.sha256(raw.read_bytes()).hexdigest() != "ef9a7b25d97390a62aeda7abe26aec8640600f50b818eaeb9107097d60ac6620":
        raise ValueError("SNLI source")
    excluded = set()
    for manifest in ("corpora.sha256", "extra.sha256"):
        for row in (Path(__file__).parent / manifest).read_text().splitlines():
            pin, path = row.split()
            if not path.endswith(".input"):
                continue
            data = Path(path).read_bytes()
            if hashlib.sha256(data).hexdigest() != pin:
                raise ValueError(path)
            excluded.update(norm(line.split("\t")[0]) for line in data.decode().splitlines())
    d = read_columns(raw)
    if any(len(d[k]) != 550152 for k in ("premise", "hypothesis", "label")):
        raise ValueError("SNLI counts")
    groups = {}
    # Rank by index alone. Skip unlabelled rows and repeated normalized hypotheses.
    order = sorted(range(550152), key=lambda i: hashlib.sha256(f"SML-REL-2/{i}".encode()).digest())
    for i in order:
        if d["label"][i] == -1:
            continue
        p = norm(d["premise"][i])
        if not p or p in excluded:
            continue
        h = norm(d["hypothesis"][i])
        if h:
            groups.setdefault(p, {}).setdefault(h, i)

    n = 0
    with open("paired.input", "x", encoding="utf-8") as x, open("paired.gold", "x", encoding="utf-8") as y:
        for variants in groups.values():
            # Require identical displayed premises as well as normalized equality.
            choices = list(variants.values())
            rows = [i for i in choices if d["premise"][i] == d["premise"][choices[0]]]
            if len(rows) < 2:
                continue
            for i in rows[:2]:
                if d["label"][i] not in (0, 1, 2):
                    raise ValueError("label")
                print(" ".join(d["premise"][i].split()), " ".join(d["hypothesis"][i].split()), sep="\t", file=x)
                print(d["label"][i], file=y)
            n += 1
            if n == 50000:
                break
    if n != 50000:
        raise ValueError("unseen groups exhausted")
    print("paired", n * 2, "groups", n, "excluded", len(excluded))


if __name__ == "__main__":
    import pyarrow.parquet as pq

    prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
