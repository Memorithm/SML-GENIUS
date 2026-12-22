from collections import Counter
from pathlib import Path
import runpy
import unittest

r = runpy.run_path(str(Path(__file__).with_name("review_diagnosis.py")))


class Diagnosis(unittest.TestCase):
    def test_blind_exclusions(self):
        p = r["P"]
        p["verify"]()
        self.assertEqual(set(p["rows"]("cases")) - {x[0] for x in p["consensus"]()},
                         {"fr019", "en009", "en027", "en030", "en042", "en046"})

    def test_matched_deletions(self):
        c = Counter()
        record = r["decode"]("002101002111002")
        r["add"](c, 0, 2, 1, record)
        self.assertEqual((c["auto_strict"], c["grounded"], c["auto_ctrl_flip"]), (1, 1, 0))
        # Contradiction missed despite the correct passage, then absent evidence.
        r["add"](c, 2, 2, 1, record)
        r["add"](c, 1, 2, 1, record)
        self.assertEqual((c["unsupported"], c["misread"], c["search_error"]), (1, 1, 0))

    def test_search_does_not_imply_causation(self):
        c = Counter()
        record = r["decode"]("002101002111002")
        for y in (0, 2):
            r["add"](c, y, 1, 3, record)
        self.assertEqual((c["missed"], c["lucky"], c["search_error"], c["repaired"]), (2, 1, 1, 0))
        other = r["decode"]("002201002221002")
        r["add"](c, 2, 1, 3, other)
        self.assertEqual((c["repaired"], c["auto_given_gain"]), (1, 1))

    def test_no_hidden_change_of_verifier(self):
        for row in ("012101002111002", "002101002112002", "00210100211100"):
            with self.assertRaises(ValueError):
                r["decode"](row)


if __name__ == "__main__":
    unittest.main()
