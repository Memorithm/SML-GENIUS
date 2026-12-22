"""Prepare blind inputs, consensus and exclusions before the CPU experiment."""
from collections import Counter
import hashlib
from pathlib import Path
import re
import runpy
import sys

ROOT = Path(__file__).resolve().parent
previous = runpy.run_path(str(ROOT / "prepare_evidence.py"))
key = previous["key"]


def rows(name):
    result = {}
    for line in (ROOT / f"diagnosis-{name}.tsv").read_text().splitlines():
        ident, *data = line.split("\t")
        if not re.fullmatch("(en|fr)[0-9]{3}", ident) or ident in result:
            raise ValueError("ambiguous identifier")
        result[ident] = data
    return result


def consensus():
    cases, author, blind = map(rows, ("cases", "author", "blind"))
    if not cases.keys() == author.keys() == blind.keys() or len(cases) != 96:
        raise ValueError("unmatched annotations")
    for name, row in cases.items():
        lang, family, a, b, c, h = row
        y, focal, control = author[name]
        vote, index, quality = blind[name]
        if (lang != name[:2] or family not in ("roles", "cause", "rephrase", "negation")
                or not {y, vote} <= {"0", "1", "2"} or not quality
                or not {index, focal, control} <= {"1", "2", "3"} or focal == control):
            raise ValueError("invalid annotation")
        if (y, focal, "ok") != (vote, index, quality):
            continue
        # Prespecified before inference. The non-decisive control of en030
        # duplicated a prior text in the extended whole-sentence scan.
        if name == "en030":
            continue
        if (not h.strip() or len({a, b, c}) != 3 or
                not all(re.fullmatch(r"[^.?!]+[.?!]", s) and s == s.strip() for s in (a, b, c))):
            raise ValueError("need three separate sentences")
        yield (name, lang, family, int(y), int(focal), int(control), (a, b, c), h)


def materialize():
    texts, labels = [], []
    for name, lang, family, y, f, ctrl, sentences, hypothesis in consensus():
        texts.append(" ".join(sentences) + "\t" + hypothesis + "\n")
        labels.append(f"{name}\t{lang}\t{family}\t{y}\t{f}\t{ctrl}\n")
    return {"diagnosis.input": "".join(texts), "diagnosis.meta": "".join(labels)}


def verify():
    for line in (ROOT / "diagnosis.sha256").read_text().splitlines():
        pin, name = line.split("  ")
        if hashlib.sha256((ROOT / name).read_bytes()).hexdigest() != pin:
            raise ValueError("unsealed source")
    for name, expected in materialize().items():
        if expected.encode() != (ROOT / name).read_bytes():
            raise ValueError("inconsistent consensus")
    if len(list(consensus())) != 90:
        raise ValueError("unexpected consensus size")


def novelty(source, decoder):
    reader = runpy.run_path(decoder)
    reader["EXPORTS"]["fresh.pq"] = (
        550152, "ef9a7b25d97390a62aeda7abe26aec8640600f50b818eaeb9107097d60ac6620"
    )
    blocked = previous["past"](source, reader["read_columns"])
    for line in (ROOT / "evidence.sha256").read_text().splitlines():
        pin, name = line.split()
        if name.endswith(".input"):
            data = Path(name).read_bytes()
            if hashlib.sha256(data).hexdigest() != pin:
                raise ValueError("unknown historical source")
            for row in data.decode().splitlines():
                blocked.update(map(key, row.split("\t")))
    seen, sentences = set(), set()
    for name, _, _, _, _, _, s, h in consensus():
        keys = set(map(key, s))
        if len(keys) != 3 or not blocked.isdisjoint(keys) or not sentences.isdisjoint(keys):
            raise ValueError("duplicate or contaminated sentence " + name)
        sentences.update(keys)
        premises = [" ".join(s)] + [" ".join(s[:i] + s[i+1:]) for i in range(3)]
        for p in premises:
            pair = (key(p), key(h))
            if pair in seen or not blocked.isdisjoint(pair):
                raise ValueError("duplicate or contaminated case " + name)
            seen.add(pair)
    print("history_normalized", len(blocked - {None}), "unique_full_and_deletions", len(seen), "unique_sentences", len(sentences))


if __name__ == "__main__":
    verify()
    accepted = list(consensus())
    print("consensus", len(accepted), "by_language", dict(Counter(r[1] for r in accepted)))
    if len(sys.argv) == 3:
        novelty(Path(sys.argv[1]), sys.argv[2])
    elif len(sys.argv) != 1:
        raise SystemExit(2)
