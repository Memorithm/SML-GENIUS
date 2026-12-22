"""Offline checks for the split. No model or target-dependent filters."""
from pathlib import Path
import runpy
import unittest

protocol = runpy.run_path(str(Path(__file__).with_name("prepare_abstention.py")))
key = protocol["key"]
select = protocol["select"]


class Split(unittest.TestCase):
    def test_either_column_in_either_language_excludes_the_whole_item(self):
        for i in range(4):
            texts = ["first", "second", "third", "fourth"]
            texts[i] = "État_DU réseau."
            self.assertFalse(select([("x", texts, (1, 1))], {None, key("e\u0301tat du RÉSEAU")}))

    def test_labels_never_control_sampling_and_pairs_are_unique_in_both_languages(self):
        data = [("a", "b", "c", "d"), ("a", "b", "e", "f"),
                ("g", "h", "c", "d"), ("a", "f", "g", "h"), ("e", "f", "g", "i")]
        for label in range(3):
            rows = [("test", t, (label, label)) for t in data]
            self.assertEqual([r[1] for r in select(rows, {None}, 2)], [data[0], data[4]])
            with self.assertRaises(ValueError):
                select(rows, {None}, 4)

    def test_both_languages_and_all_held_out_groups_are_pinned(self):
        manifest = Path(__file__).with_name("abstention.sha256")
        files = {line.split()[1] for line in manifest.read_text().splitlines()}
        expected = {f"{p}-{l}.{ext}" for p in ("unseen", "dev-sick", "dev-rte3")
                    for l in ("en", "fr") for ext in ("input", "gold")}
        self.assertEqual(files, expected | {"unseen.groups"})
        self.assertEqual(sum(protocol["QUOTAS"].values()), 50000)


if __name__ == "__main__":
    unittest.main()
