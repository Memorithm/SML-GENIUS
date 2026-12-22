"""Only deterministic offline fixtures. No sealed answers or model access."""
import runpy
import unittest
from pathlib import Path
from collections import Counter

ROOT=Path(__file__).resolve().parent
prepare=runpy.run_path(str(ROOT/"prepare_a1.py"))
review=runpy.run_path(str(ROOT/"review_a1.py"))
generate=runpy.run_path(str(ROOT/"a1_contrasts.py"))["generate"]


class Curriculum(unittest.TestCase):
    def test_duplicates(self):
        for rows in ([("À qui ?", "Léa.",0),("à qui","léa",1)], []):
            with self.assertRaises(ValueError):
                prepare["split"](rows,2)

    def test_contrasts(self):
        for lang in ("fr","en"):
            rows=list(generate(lang))
            self.assertEqual(len(set((p,h) for p,h,_ in rows)),20000)
            self.assertEqual(len(rows),20000)
            for start in range(0,len(rows),2000):
                group=rows[start:start+2000]
                self.assertEqual(sorted(Counter(y for _,_,y in group).values()),[666,667,667])
                self.assertEqual(len({h for _,h,_ in group[:3]}),1)

    def test_paired_losses(self):
        c=Counter()
        for row in [(1,0,1),(2,2,1),(0,0,0),(2,0,1)]:
            review["count"](c,*row)
        self.assertEqual(dict(c),dict(n=4,full=2,a1=2,gain=1,loss=1,firm=1,right=1))
        self.assertEqual(len(review["history"]()),25)
        self.assertEqual(len(review["manifest"]("a1")),8)


if __name__=="__main__":
    unittest.main()
