"""Score bilingual mention probes by exact source page, including oracle remapping.
Only row indices, Boolean outcomes, skills and language leave this evaluator.
"""
import csv
import json
from pathlib import Path
import re
import sys

assets, results, width, budget, *arms = sys.argv[1:]
base = Path(results) / f"mentions-{width}-{budget}"
cases = list(map(json.loads, (Path(assets) / "mentions.gold").open()))
turns = list(map(json.loads, (Path(assets) / "mentions.pages").open()))
if len(cases) != 160 or len({i for i, _ in turns}) != 20:
    raise ValueError("unexpected histories")
with open(str(base) + "-strict.tsv", "x") as f:
    writer = csv.writer(f, delimiter="\t", lineterminator="\n")
    writer.writerow(["arm", "i", "history", "group", "answer", "source", "refusal", "ok"])
    for arm in arms:
        total = 0
        with open(str(base) + "-" + arm + ".out") as events:
            for i, (case, item, line) in enumerate(zip(cases, turns, events, strict=True)):
                group, truth, sessions = case
                origin, refs = item
                row = line.rstrip("\n").split("\t")
                if len(row) != 8 or not 0 <= int(row[2]) <= int(budget):
                    raise ValueError("invalid output")
                pages = {}
                for ref in filter(None, row[6].split(",")):
                    key, session, page = map(int, ref.split(":"))
                    if key in pages:
                        raise ValueError("duplicate local reference")
                    pages[key] = (session, page)
                text = row[7]
                refusal = text in ("Je ne sais pas.", "I don't know.")
                m = re.fullmatch(r"(\d{4}-\d\d-\d\d) \[#([0-9]+)\]", text)
                exact = bool(m and m[1] == truth)
                pure = bool(refs and m and pages[int(m[2])] == (sessions[0], refs[int(arm == "oracle")]))
                ok = refusal if truth is None else exact and pure
                total += int(ok)
                writer.writerow([arm, i, origin, group, int(exact), int(pure), int(refusal), int(ok)])
        print(arm, total, "of", len(cases))
