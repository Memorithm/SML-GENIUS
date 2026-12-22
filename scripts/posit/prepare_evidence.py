"""Pin a bilingual evaluation and its byte annotations. No model or tuning."""
import csv
import hashlib
from pathlib import Path
import re
import runpy
import sys

ROOT = Path(__file__).resolve().parent
prior = runpy.run_path(str(ROOT / "prepare_abstention.py"))
key = prior["key"]
LANGS = ("en", "fr")


def sources():
    for line in (ROOT / "evidence-sources.tsv").read_text().splitlines():
        digest, filename, _ = line.split()
        yield filename, digest


def past(source, read):
    blocked = prior["prior"](read, source)
    for _, texts, _ in prior["development"](source):
        blocked.update(map(key, texts))
    for lang in LANGS:
        for line in Path(f"unseen-{lang}.input").read_text().splitlines():
            blocked.update(map(key, line.split("\t")))
    print("prior_normalized_fields", len(blocked - {None}))
    return blocked


def external(source, blocked):
    # Keep one aligned group, or neither language. No class balancing.
    seen = set()
    source_list = list(sources())
    if len(source_list) != 4:
        raise ValueError("external sources")
    for family, (name, pin) in zip(("fracas", "gqnli", "litl", "lots"), source_list):
        if prior["sha"]((source / name).read_bytes()) != pin:
            raise ValueError("unverified external family")
        shared = set()
        with (source / name).open(encoding="utf-8-sig", newline="") as f:
            for row in csv.DictReader(f, delimiter="\t"):
                if row["label"] in ("undef", ""):
                    continue
                y = int(row["label"])
                if y not in (0, 1, 2):
                    raise ValueError("class")
                p = "premises" if family == "fracas" else "premise"
                fields = (p + "_original", "hypothesis_original", p, "hypothesis")
                texts = [" ".join(row[k].split()) for k in fields]
                hashes = tuple(map(key, texts))
                pairs = (hashes[:2], hashes[2:])
                if (len(set(hashes)) != 4 or not blocked.isdisjoint(hashes)
                        or not seen.isdisjoint(pairs) or max(len(t.encode()) for t in texts) > 8192):
                    continue
                seen.update(pairs)
                shared.update(hashes)
                for i, lang in enumerate(LANGS):
                    yield lang, family, texts[2*i], texts[2*i+1], y, "-"
        # LitL and LotS belong to the same LingNLI family. They share
        # premises with different hypotheses. Deduplicate pairs across both.
        if family != "litl":
            blocked.update(shared)


def contrasts():
    for row in (ROOT / "evidence-contrasts.tsv").read_text().splitlines():
        lang, family, p, h, y, citation = row.split("\t")
        yield lang, family, p, h, int(y), citation


def bounds(p, y, citation, outside):
    if y == 1 or outside:
        if citation != "-":
            raise ValueError("unexpected annotation")
        return 0, 0
    if not citation.strip() or citation == "-" or p.count(citation) != 1:
        raise ValueError("missing or ambiguous evidence")
    start = len(p[:p.index(citation)].encode())
    return start, start + len(citation.encode())


def emit(panel, rows, blocked):
    output = {lang: [] for lang in LANGS}
    seen = set()
    for lang, family, p, h, y, citation in rows:
        if (not re.fullmatch("[a-z]+", family) or y not in (0, 1, 2)
                or any(not t.strip() or len(t.encode()) > 8192 or len(t.splitlines()) != 1
                       or any(c in t for c in "\t\r\n") for t in (p, h))):
            raise ValueError("bad row")
        pair = key(p), key(h)
        if pair in seen or not blocked.isdisjoint(pair):
            raise ValueError(f"{panel} duplicate or prior text in {lang} {family}")
        seen.add(pair)
        l, r = bounds(p, y, citation, panel == "outside")
        output[lang].append((f"{p}\t{h}", str(y), f"{family}\t{l}\t{r}"))
    for lang, data in output.items():
        if panel == "study":
            # Interleave semantic domains without consulting labels.
            data.sort(key=lambda t: hashlib.sha256(t[0].encode()).digest())
        if not data or (panel == "study" and len(data) != 50000):
            raise ValueError("incomplete panel")
        if panel == "contrast":
            if len(data) != 96:
                raise ValueError("incomplete contrast")
            for x, z in zip(data[::2], data[1::2]):
                if x[1] == z[1] or x[2].split()[0] != z[2].split()[0]:
                    raise ValueError("unmatched contrast")
        print(panel, lang, len(data), len({key(t[0].split("\t")[0]) for t in data}))
        for i, suffix in enumerate(["input", "gold", "meta"]):
            with open(f"{panel}-{lang}.{suffix}", "x", encoding="utf-8") as f:
                for t in data:
                    print(t[i], file=f)
    for pair in seen:
        blocked.update(pair)


def prepare(source, read):
    blocked = past(source, read)
    emit("contrast", contrasts(), blocked)
    emit("study", runpy.run_path(str(ROOT / "evidence_families.py"))["rows"](), blocked)
    emit("outside", external(source, blocked.copy()), blocked)


if __name__ == "__main__":
    if len(sys.argv) == 3:
        # RemoteOps can supply its approved offline decoder for the old exports.
        decoder = runpy.run_path(sys.argv[2])
        decoder["EXPORTS"]["fresh.pq"] = (
            550152, "ef9a7b25d97390a62aeda7abe26aec8640600f50b818eaeb9107097d60ac6620"
        )
        prepare(Path(sys.argv[1]), decoder["read_columns"])
    else:
        import pyarrow.parquet as pq
        prepare(Path(sys.argv[1]), lambda path: pq.read_table(path).to_pydict())
