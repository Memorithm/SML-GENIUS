"""Offline checks. Does not evaluate any model on the sealed pairs."""
from collections import Counter
from pathlib import Path
import runpy
import unittest

root = Path(__file__).parent
make = runpy.run_path(str(root / "prepare_evidence.py"))
bounds, key, emit = (make[k] for k in ("bounds", "key", "emit"))


class Evidence(unittest.TestCase):
    def test_exact_utf8_interval_and_uniqueness(self):
        text = "État civil. André signe."
        start, end = bounds(text, 0, "André signe.", False)
        self.assertEqual(text.encode()[start:end].decode(), "André signe.")
        for invalid in ("", "-", "André part.", "i"):
            with self.assertRaises(ValueError):
                bounds(text, 2, invalid, False)
        with self.assertRaises(ValueError):
            bounds(text, 1, text, False)
        self.assertEqual(bounds(text, 0, "-", True), (0, 0))

    def test_cross_role_reuse_and_repeated_pairs_are_rejected(self):
        row = ("en", "sample", "John works", "Jo left", 1, "-")
        for blocked in (key("JOhN works."), key("Jo ... LEFT")):
            with self.assertRaisesRegex(ValueError, "duplicate or prior"):
                emit("study", [row], {blocked})
        with self.assertRaisesRegex(ValueError, "duplicate or prior"):
            emit("study", [row, row], set())

    def test_gold_and_meta_are_separate_from_text(self):
        self.assertEqual({s.split()[1] for s in (root / "evidence.sha256").read_text().splitlines()},
                         {f"{arm}-{lang}.{fmt}" for arm in ("contrast", "study", "outside")
                          for lang in ("en", "fr") for fmt in ("input", "gold", "meta")})

    def test_minimal_pairs(self):
        contrasts = list(make["contrasts"]())
        self.assertEqual(len(contrasts), 192)
        counts = Counter()
        for a, b in zip(contrasts[::2], contrasts[1::2]):
            self.assertEqual(a[:2], b[:2])
            self.assertNotEqual(a[4], b[4])
            self.assertEqual(sum(x != y for x, y in zip(a[2:4], b[2:4])), 1)
            counts[a[:2]] += 1
        self.assertEqual(counts, {(lang, family): 16 for lang in ("en", "fr")
                                  for family in ("roles", "cause", "negation")})


if __name__ == "__main__":
    unittest.main()
