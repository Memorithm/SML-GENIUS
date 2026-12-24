"""Paired audit after prediction. Usage: score.py GOLD REFERENCE_OUT NEW_OUT

Prints per family: cases, reference and new successes, gains and losses, then
successes that also cite every needed session. Claims use three labels.
"""
import collections, json, re, sys, unicodedata


def norm(s):
    s = re.findall(r"\w+", unicodedata.normalize("NFKC", str(s)).casefold())
    return " ".join(w for w in s if w not in ("the", "le", "la", "les"))


def grade(case, row):
    c = row.rstrip("\n").split("\t")
    text = c[7]
    if len(case) == 2:
        return text == str(case[1]), True
    owner = {e.split(":")[0]: int(e.split(":")[1]) for e in c[6].split(",") if e}
    cited = {owner[i] for i in re.findall(r"#(\d+)\]", text) if i in owner}
    plain = norm(re.sub(r" ?\[[^\]]*#\d+\]", "", text).removeprefix("> "))
    refused = plain in ("je ne sais pas", "i don t know")
    if case[1] is None:
        return refused, refused
    gold = case[1] if isinstance(case[1], list) else [case[1]]
    ok = plain in map(norm, gold) and not refused
    return ok, ok and set(case[2]) <= cited


gold, old, new = (open(p).read().splitlines() for p in sys.argv[1:4])
total = collections.defaultdict(collections.Counter)
for g, a, b in zip(map(json.loads, gold), old, new, strict=True):
    (x, xc), (y, yc) = grade(g, a), grade(g, b)
    for key in ("all", g[0][:2], g[0]):
        total[key].update(n=1, ref=x, new=y, gain=y and not x, loss=x and not y, ref_cited=xc and x, new_cited=yc and y)
print("family n ref new gain loss ref_cited new_cited")
for key, v in sorted(total.items()):
    print(key, *(int(v[k]) for k in ("n", "ref", "new", "gain", "loss", "ref_cited", "new_cited")))
