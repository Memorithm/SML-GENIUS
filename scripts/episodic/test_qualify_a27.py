import tempfile
import unittest
from pathlib import Path
from qualify_a27 import date_query, exact, parity


class Qualification(unittest.TestCase):
    def test_refusal_rules(self):
        for citation in ["[#0]", "[2024-02-29 #19]"]:
            for message in ["Je ne sais pas.", "I don't know."]:
                self.assertTrue(exact(["absent", ""], message))
                self.assertFalse(exact(["absent", ""], message + " " + citation))
                self.assertFalse(exact(["fr-absent", None], citation + message))
            self.assertTrue(exact(["sport", "tennis"], "tennis " + citation))
        self.assertFalse(exact(["sport", "tea"], "coffee [#0]"))

    def test_no_date_from_index(self):
        item = {"question": "When?", "question_date": "2024/02/29 (Thu) 12:05"}
        line = "Q\t1\tWhen?\n"
        self.assertEqual(date_query(1, item, line), "Q\t1\t@2024-02-29 When?\n")
        for i, body, day in [(0, line, "2024/02/29"), (1, line, "2023/02/29"),
                             (1, "Q\t1\tWhy?\n", "2024/02/29"),
                             (1, line, "2024/02/29x")]:
            with self.assertRaises(ValueError):
                date_query(i, dict(item, question_date=day), body)

    def test_all_output_fields_except_clock(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d) / "a", Path(d) / "b"
            row = "100\t1\t23\t0\tspan\t0\t0:1:0\ttennis [#0]\n"
            a.write_text(row)
            b.write_text("22" + row)
            self.assertEqual(parity(a, b)["rows"], 1)
            for changed in [row * 2, "", row.replace("23", "24"),
                            row.replace("span", "value"), row.replace("#0", "#1")]:
                b.write_text(changed)
                with self.assertRaises(ValueError):
                    parity(a, b)


if __name__ == "__main__":
    unittest.main()
