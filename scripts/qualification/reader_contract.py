"""Independent, synthetic DEV probes for the actual A26 and A27 CLI.

No imports from the model, no network, no checkpoint creation or promotion.
The stored gold is never part of a reader's journal. See README.md.
"""
import argparse
import collections
import dataclasses
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import time
import unicodedata


@dataclasses.dataclass(frozen=True)
class Case:
    family: str
    lang: str
    kind: str
    facts: tuple
    query: str
    expected: str
    support: tuple
    pair: str = ""
    retained: bool = False

    def journal(self):
        # One statement per turn for scored evidence, unique nonconsecutive sessions.
        rows = [f"M\t{session(i)}\t{fact}\n" for i, fact in enumerate(self.facts)]
        if self.retained:
            rows.clear()
        return "".join(rows) + f"{self.kind}\t0\t{self.query}\n"


def session(i):
    return 17 + 13*i


def cases():
    names = [("Maral", "Rinel"), ("Delva", "Korim"), ("Soram", "Eldin"),
             ("Nelva", "Pavel"), ("Tovin", "Aldan"), ("Beryl", "Odrel")]
    for lang in ("fr", "en"):
        def loc(fr, en):
            return fr if lang == "fr" else en
        for n, (a, b) in enumerate(names):
            # Each adjacent pair has the same hypothesis and different truth.
            act = loc(f"{a} aide {b}.", f"{a} helps {b}.")
            rev = loc(f"{b} aide {a}.", f"{b} helps {a}.")
            neg = loc(f"{a} n'aide pas {b}.", f"{a} does not help {b}.")
            passive = loc(f"{b} est aidé par {a}.", f"{b} is helped by {a}.")
            three = loc(f"{a} possède exactement trois clés.", f"{a} owns exactly three keys.")
            four = loc(f"{a} possède exactement quatre clés.", f"{a} owns exactly four keys.")
            blue = loc(f"Le badge de {a} est bleu.", f"The badge of {a} is blue.")
            alien = loc(f"Le badge de {b} est bleu.", f"The badge of {b} is blue.")
            noise = tuple("Zuqx" + str(j) + " vujk " + "nefaz "*12 + "." for j in range(28))
            for family, left, right, question, verdicts in (
                ("roles", act, rev, act, "01"),
                ("paraphrase", act, rev, passive, "01"),
                ("negation", neg, act, neg, "02"),
                ("quantity", three, four, three, "02"),
                ("binding", blue, alien, blue, "01"),
                ("reverse-query", rev, act, rev, "01"),
            ):
                for distant in (False, True):
                    label = family + ("-far" if distant else "-near")
                    pair = f"{lang}-{n}-{label}"
                    for fact, verdict in zip((left, right), verdicts):
                        extra = noise if distant else ()
                        facts = (fact,) + extra if n % 2 == 0 else extra + (fact,)
                        yield Case(label, lang, "N", facts, question, verdict,
                                   (facts.index(fact),), pair)
            # Strict refusal contract. Unknown due to lack of evidence is not
            # the same as the NLI class Open on an available premise.
            yield Case("empty", lang, "N", (), act, "-", ())
            yield Case("zero-overlap", lang, "N", noise, act, "-", ())
            yield Case("contradiction", lang, "N", (act, neg), act, "-", ())
            yield Case("contradiction-reverse", lang, "N", (neg, act), act, "-", ())
            # The right-hand side of a conjunction is intentionally missing.
            frag = act[:-1] + loc(" et", " and")
            yield Case("fragment", lang, "N", (frag,), act, "-", ())
            yield Case("fragment-long", lang, "N", noise + (frag,), act, "-", ())
            huge = ("zubrá "*390) + frag
            yield Case("oversize-fragment", lang, "N", (huge,), act, "-", ())
            # Same-day contradiction and update, plus a distractor with the
            # same property but the wrong entity. Distinct from the NLI panel.
            def paint(who, paint_fr, paint_en, day):
                return f"2026-03-{day:02d} " + loc(
                    f"Le coffret de {who} est {paint_fr}.",
                    f"The case belonging to {who} is {paint_en}.")
            first = paint(a, "vert", "green", 2)
            correction = paint(a, "rouge", "red", 5)
            other = paint(b, "violet", "purple", 4)
            color = loc(f"De quelle couleur est le coffret de {a} ?",
                        f"What color is the case belonging to {a}?")
            now = "@2026-03-08 " + color
            for key, facts, query, expected, refs in (
                ("recall", (first, other), now, loc("vert", "green"), (0,)),
                ("swap", (other, first), now, loc("vert", "green"), (1,)),
                ("as-of", (first, other, correction), "@2026-03-03 "+color,
                 loc("vert", "green"), (0,)),
                ("update", (first, other, correction), now, loc("rouge", "red"), (2,)),
                ("far-recall", (first,) + noise + (other,), now, loc("vert", "green"), (0,)),
                ("absent", (other,), now, "-", ()),
                ("future", (correction,), "@2026-03-03 "+color, "-", ()),
                ("conflict", (first, paint(a, "rouge", "red", 2)), now, "-", ()),
            ):
                yield Case(key, lang, "Q", facts, query, expected, refs)
            # R retains a conversation. Q then resets it. A later question
            # with no input is not allowed to use the previous conversation.
            for op, key, retained in (("R", "keep", False), ("Q", "after-keep", True)):
                yield Case(key, lang, op, (first, other), now, loc("vert", "green"),
                           (0,), retained=retained)
            yield Case("after-reset", lang, "Q", (), now, "-", ())
            bags = tuple(loc(f"J'ai acheté {v} vis pour {who}.",
                             f"I bought {v} screws for {who}.")
                         for v, who in [(3+n, a), (47, b), (8, a)])
            how = loc(f"Combien de vis ai-je achetées pour {a} en tout ?",
                      f"How many screws did I buy for {a} in total?")
            yield Case("addition", lang, "Q", bags, how, str(11+n), (0, 2))


def need(ok, what):
    if not ok:
        raise ValueError(what)


def digest(x):
    return hashlib.sha256(x).hexdigest()


def verified(path, pin):
    need(path.is_file() and not path.is_symlink() and re.fullmatch("[0-9a-f]{64}", pin), "input")
    with path.open("rb") as f:
        need(hashlib.file_digest(f, "sha256").hexdigest() == pin, "input changed")


CITE = re.compile(r"\[(?:\d{4}-\d{2}-\d{2} )?#(\d+)\]")


def norm(s):
    return " ".join(re.findall(r"\w+", unicodedata.normalize("NFKC", s).casefold()))


def grade(case, row):
    ns, _, size, _, op, _, refs, text = row.split("\t")
    need(ns.isascii() and ns.isdigit() and size.isascii() and size.isdigit(), "reader schema")
    cites = list(map(int, CITE.findall(text)))
    clean = norm(CITE.sub(" ", text))
    if case.kind == "N":
        need(text in ("0", "1", "2", "-"), "NLI class")
        refuse, correct = text == "-", text == case.expected
    else:
        refuse = clean in ("je ne sais pas", "i don t know")
        correct = refuse if case.expected == "-" else clean == norm(case.expected)
    addresses = []
    for field in refs.split(",") if refs else ():
        need(re.fullmatch(r"[0-9]+:[0-9]+:[0-9]+", field), "evidence schema")
        addresses.append(tuple(map(int, field.split(":"))))
    # First field is local to the returned context. Only the third field
    # identifies the original source for our one-statement, one-page facts.
    # An episodic receipt can use the statement ordinal in both columns.
    simple = all(len(f) <= 512 for f in case.facts)
    ids = {i for i, _, _ in addresses}
    source_ids = {j for _, _, j in addresses}
    mismatch = simple and (
        len(ids) != len(addresses) or len(source_ids) != len(addresses)
        or any(i >= len(case.facts) or j >= len(case.facts) or session(j) != s
               for i, s, j in addresses))
    citation_mismatch = any(i not in ids for i in cites)
    exact_refs = (simple and not mismatch and not citation_mismatch
                  and source_ids == set(case.support)
                  and (case.kind == "N" or set(cites) == ids))
    clean_refusal = (not refs and not cites and int(size) == 0)
    supported = clean_refusal if refuse else (exact_refs and 0 < int(size) <= 1024)
    return dict(correct=correct, strict=correct and supported, refused=refuse,
                class_on_missing=case.kind == "N" and case.expected == "-" and not refuse,
                no_receipt=not refuse and (not refs or not int(size)),
                address_mismatch=mismatch or citation_mismatch,
                wrong_support=correct and not refuse and not exact_refs,
                dirty_refusal=refuse and not clean_refusal, over_budget=int(size)>1024,
                ns=int(ns), operator=op)


def parse(data, expected):
    need(data.endswith(b"\n") and data.count(b"\n") == expected, "reader row count")
    rows = data[:-1].decode("utf-8").split("\n")
    need(all(r.count("\t") == 7 for r in rows), "reader columns")
    return rows


def metrics(panel, rows):
    counts = collections.defaultdict(collections.Counter)
    pairs = collections.defaultdict(list)
    for case, row in zip(panel, rows, strict=True):
        g = grade(case, row)
        for tag in ("all", case.kind, case.kind+"-"+case.lang, case.family, case.family+"-"+case.lang):
            counts[tag]["rows"] += 1
            counts[tag].update({k: int(v) for k,v in g.items() if isinstance(v,bool)})
        if case.pair:
            pairs[case.pair].append(g["correct"])
    need(all(len(v)==2 for v in pairs.values()), "unpaired panel")
    return dict(counts=counts, pairs=len(pairs), both_correct=sum(map(all,pairs.values())))


def paired(panel, before, after):
    changes = collections.defaultdict(collections.Counter)
    for c, a, b in zip(panel, before, after, strict=True):
        x,y = grade(c,a),grade(c,b)
        for k in ("all", c.kind, c.family):
            changes[k]["rows"] += 1
            for m in ("correct","strict"):
                changes[k][m+"_gains"] += int(y[m] and not x[m])
                changes[k][m+"_losses"] += int(x[m] and not y[m])
            changes[k]["changed"] += int(a.split("\t",1)[1] != b.split("\t",1)[1])
    return changes


def execute(panel, paths, journal, flag):
    binary, _, image, ip, lessons, lp = paths
    for path, pin in zip(paths[::2], paths[1::2]):
        verified(path, pin)
    start = time.monotonic_ns()
    run = subprocess.run([binary,flag,image,ip,lessons,lp,journal],capture_output=True,timeout=180)
    elapsed = time.monotonic_ns()-start
    need(run.returncode==0, "reader failed")
    for path, pin in zip(paths[::2], paths[1::2]):
        verified(path, pin)
    rows = parse(run.stdout, len(panel))
    report = metrics(panel, rows)
    times = sorted(int(r.split("\t",1)[0]) for r in rows)
    report.update(binary_sha256=paths[1], end_to_end_ns=elapsed,
                  response_p50_ns=statistics.median(times),
                  response_p95_ns=times[math.ceil(.95*len(times))-1],
                  excluding_clock=digest(b"".join(r.split(b"\t",1)[1] for r in
                                                   run.stdout.splitlines(keepends=True))))
    return rows, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for role in ("binary","image","lessons"):
        parser.add_argument(role,type=Path)
        parser.add_argument(role+"_sha256")
    parser.add_argument("--compare",nargs=2,metavar=("OTHER_BINARY","OTHER_SHA256"))
    parser.add_argument("--qualify",action="store_true",help="fail on any unmet strict DEV obligation")
    args = parser.parse_args()
    panel = list(cases())
    data = "".join(c.journal() for c in panel).encode()
    report = dict(synthetic_dev=True, authorizes_training=False, journal_sha256=digest(data),
                  oracle_sha256=digest(json.dumps([dataclasses.asdict(c) for c in panel],
                                                 sort_keys=True).encode()),
                  image_sha256=args.image_sha256, lessons_sha256=args.lessons_sha256)
    trials = [("reference",args.binary,args.binary_sha256)]
    if args.compare:
        trials.append(("comparison",Path(args.compare[0]),args.compare[1]))
    previous = None
    with tempfile.TemporaryDirectory() as work:
        journal = Path(work)/"dev.in"
        journal.write_bytes(data)
        journal.chmod(0o400)
        for name, binary, pin in trials:
            inputs = (binary,pin,args.image,args.image_sha256,args.lessons,args.lessons_sha256)
            rows, summary = execute(panel,inputs,journal,"--a26-read")
            verified(journal,report["journal_sha256"])
            _, alt = execute(panel,inputs,journal,"--a27-read")
            verified(journal,report["journal_sha256"])
            summary["alias_sha256"] = alt["excluding_clock"]
            summary["alias_parity"] = summary["excluding_clock"]==summary["alias_sha256"]
            report[name] = summary
            if previous is not None:
                report["paired"] = paired(panel,previous,rows)
            previous = rows
    report["contract_passed"] = (summary["alias_parity"] and
                                  summary["counts"]["all"]["strict"]==len(panel) and
                                  (not args.compare or report["reference"]["alias_parity"]))
    print(json.dumps(report,sort_keys=True))
    return 2 if args.qualify and not report["contract_passed"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
