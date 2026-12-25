"""Harness invariants. Does not require the two private images."""
from collections import defaultdict
from pathlib import Path
import tempfile
import unittest

from reader_contract import Case, cases, digest, grade, paired, parse, session, verified


def row(text, refs="", size=0, op="infer"):
    return f"13\t1\t{size}\t0\t{op}\t0\t{refs}\t{text}"


class Contract(unittest.TestCase):
    def setUp(self):
        self.n = Case("roles", "en", "N", ("R helps S.",), "R helps S.", "0", (0,))
        self.q = Case("fact", "en", "Q", ("Blue.", "Green."), "First?", "blue", (0,))
        self.empty = Case("empty", "fr", "N", (), "Un fait.", "-", ())

    def test_blind_counterfactuals(self):
        panel = list(cases())
        pairs = defaultdict(list)
        for c in panel:
            if c.pair:
                pairs[c.pair].append(c)
            for record in c.journal().splitlines():
                self.assertEqual(len(record.split("\t")), 3)
        self.assertEqual((len(panel), len(pairs)), (516, 144))
        for a,b in pairs.values():
            self.assertEqual(a.query,b.query)
            self.assertNotEqual(a.expected,b.expected)
            self.assertNotEqual(a.facts,b.facts)
            self.assertEqual(a.support,b.support)
            self.assertEqual(a.journal().splitlines()[-1], b.journal().splitlines()[-1])
            if a.family.endswith("-far"):
                self.assertGreater(sum(len(x.encode()) for x in a.facts), 2048)
        self.assertEqual([x.kind for x in panel if x.retained], ["Q"]*12)
        for i,c in enumerate(panel):
            if c.retained:
                self.assertEqual((panel[i-1].kind,panel[i-1].facts), ("R",c.facts))
                self.assertEqual(panel[i+1].facts,())
                self.assertEqual(len(c.journal().splitlines()),1)

    def test_alias_or_paired_change(self):
        good = row("0","0:17:0",10)
        bad = row("1","0:17:0",10)
        d = paired([self.n]*3, [good,bad,good], [bad,good,good.replace("13\t","44\t")])
        self.assertEqual([d["all"][k] for k in ("changed","strict_gains","strict_losses")],
                         [2,1,1])

    def test_empty_is_not_open(self):
        self.assertTrue(grade(self.empty,row("-"))["strict"])
        for text in "012":
            self.assertTrue(grade(self.empty,row(text))["class_on_missing"])
        self.assertTrue(grade(self.empty,row("-","0:17:0",10))["dirty_refusal"])

    def test_missing_receipt_and_misattribution(self):
        self.assertTrue(grade(self.n,row("0"))["no_receipt"])
        self.assertFalse(grade(self.n,row("0"))["strict"])
        self.assertTrue(grade(self.n,row("0","0:17:0",10))["strict"])
        for ref in ("0:17:1","1:17:1","0:30:0","3:56:3"):
            self.assertTrue(grade(self.n,row("0",ref,10))["address_mismatch"])
        for bad in ("0:17:0,0:17:0","0:17:0,1:30:1","1:30:1"):
            self.assertFalse(grade(self.q,row("blue [#0]",bad,10))["strict"])
        for size in (0,1025):
            self.assertFalse(grade(self.n,row("0","0:17:0",size))["strict"])
        self.assertEqual(session(1),30)

    def test_context_renumbering(self):
        second = Case("fact", "en", "Q", ("Blue.", "Green."), "Second?", "green", (1,))
        for address, cite in (("0:30:1", "[#0]"), ("1:30:1", "[#1]"),
                              ("0:30:1", "[2026-03-02 #0]")):
            self.assertTrue(grade(second,row("Green "+cite,address,6))["strict"])
        for address in ("0:17:1", "0:30:0", "0:17:0", "0:30:1,0:17:0",
                        "0:30:1,1:30:1", "5:30:1"):
            self.assertFalse(grade(second,row("Green [#0]",address,6))["strict"])
        self.assertFalse(grade(second,row("Green [#1]","0:30:1",6))["strict"])

    def test_citations(self):
        for citation in ("[#0]","[2026-03-02 #0]"):
            self.assertTrue(grade(self.q,row("Blue "+citation,"0:17:0",5,"span"))["strict"])
        self.assertFalse(grade(self.q,row("Blue [#1]","0:17:0",5,"span"))["strict"])

    def test_transport_and_pins(self):
        ok = (row("-")+"\n").encode()
        self.assertEqual(len(parse(ok,1)),1)
        for msg in (ok+ok,ok[:-1],b"bad\n",b""):
            with self.assertRaises(ValueError):
                parse(msg,1)
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)/"file"
            p.write_bytes(ok)
            verified(p,digest(ok))
            p.write_bytes(ok+b".")
            with self.assertRaises(ValueError):
                verified(p,digest(ok))


if __name__ == "__main__":
    unittest.main()
