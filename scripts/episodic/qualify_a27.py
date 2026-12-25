"""Read-only qualification helpers. Use only on previously opened diagnostics.

python3 qualify_a27.py date LONG_JSON HISTORICAL_IN NEW_IN
python3 qualify_a27.py compare GOLD_JSONL REFERENCE_ROWS CANDIDATE_ROWS
python3 qualify_a27.py parity REFERENCE_ROWS [OTHER_ROWS ...]
All rows must be in the original journal order. One timestamp is excluded.
"""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import re
import tempfile
import unicodedata

REFERENCE = re.compile(r"\[(?:\d{4}-\d{2}-\d{2} )?#\d+\]")
LONG_SOURCE = "d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442"
LONG_ORIGINAL = "e64d4c156c0f38fd74302b514103d8336c571b55b1a9ef741f4383d420a68534"
LONG_DATED = "fbdaaa26d777649e8012807750968f60f90feb179793d79242b3561a4500379a"


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def date_query(i, item, line):
    role, index, body = line.removesuffix("\n").split("\t")
    text = "".join(" " if unicodedata.category(c) == "Cc" else c for c in item["question"])
    question = " ".join(text.replace("=", "≡").split())
    require(role == "Q" and index == str(i) and question == body
            and body and not body.startswith("@"), "question join")
    stamp = item["question_date"].split()[0]
    require(re.fullmatch(r"[0-9]{4}/[0-9]{2}/[0-9]{2}", stamp), "question_date")
    day = datetime.date.fromisoformat(stamp.replace("/", "-"))
    return f"Q\t{i}\t@{day} {question}\n"


def make_dated(source, journal, out):
    require(digest(source) == LONG_SOURCE and digest(journal) == LONG_ORIGINAL, "input pin")
    with source.open(encoding="utf-8") as f:
        items = json.load(f)
    require(len(items) == len({x["question_id"] for x in items}) == 500, "questions")
    count = 0
    with tempfile.TemporaryFile(mode="w+b") as result, journal.open("rb") as src:
        for line in src:
            if line.startswith(b"Q\t"):
                line = date_query(count, items[count], line.decode()).encode()
                count += 1
            result.write(line)
        require(count == 500, "question count")
        result.seek(0)
        require(hashlib.file_digest(result, "sha256").hexdigest() == LONG_DATED, "dated pin")
        result.seek(0)
        with out.open("xb") as target:
            while chunk := result.read(1024 * 1024):
                target.write(chunk)
    return dict(rows=count, sha256=LONG_DATED, historical=True)


def norm(s):
    return " ".join(re.findall(r"\w+", unicodedata.normalize("NFKC", str(s)).casefold()))


def exact(case, response):
    group, truth, *_ = case
    cleaned = norm(REFERENCE.sub(" ", response).removeprefix("> "))
    refuse = cleaned in ("je ne sais pas", "i don t know")
    if group == "absent" or group.endswith("-absent") or truth is None:
        return refuse and REFERENCE.search(response) is None
    alternatives = truth if isinstance(truth, list) else [truth]
    return not refuse and any(cleaned == norm(t) for t in alternatives)


def rows(path):
    with path.open("rb") as f:
        for line in f:
            fields = line.rstrip(b"\n").split(b"\t")
            require(line.endswith(b"\n") and len(fields) == 8 and
                    fields[0].isdigit() and fields[2].isdigit(), "reader schema")
            yield line.split(b"\t", 1)[1]


def parity(reference, other, *more):
    checks = hashlib.sha256()
    n = 0
    for group in zip(*(rows(p) for p in (reference, other, *more)), strict=True):
        n += 1
        require(len(set(group)) == 1, f"non-timing difference at row {n}")
        checks.update(group[0])
    require(n, "empty comparison")
    return dict(rows=n, output_sha256=checks.hexdigest())


def compare(gold, reference, candidate):
    """Exact-match QA only. Citation presence does not certify entailment."""
    counts = {}
    with gold.open(encoding="utf-8") as f:
        for line, a, b in zip(f, rows(reference), rows(candidate), strict=True):
            case = json.loads(line)
            require(isinstance(case[0], str) and case[0] != "all"
                    and (isinstance(case[1], (str, list, type(None))) or
                         (type(case[1]) is int and case[0] in {
                             "knowledge-update", "multi-session", "single-session-user",
                             "single-session-assistant", "temporal-reasoning",
                             "absent", "single-session-preference"})), "QA gold only")
            x, y = (exact(case, obs.decode().rstrip("\n").split("\t")[-1]) for obs in (a, b))
            for k in ("all", case[0]):
                v = counts.setdefault(k, dict(n=0, ref=0, trial=0, gains=0, losses=0))
                v["n"] += 1
                v["ref"] += x
                v["trial"] += y
                v["gains"] += y > x
                v["losses"] += x > y
    require(counts, "empty comparison")
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    handlers = {"date": make_dated, "compare": compare, "parity": parity}
    parser.add_argument("task", choices=handlers)
    parser.add_argument("paths", type=Path, nargs="+")
    args = parser.parse_args()
    print(json.dumps(handlers[args.task](*args.paths), sort_keys=True))
