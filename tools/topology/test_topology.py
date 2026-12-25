"""Tests de l'outil d'analyse topologique (bibliothèque standard seulement).

    python3 -m unittest discover -s tools/topology -p 'test_*.py'
"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import analyze  # noqa: E402
import extract  # noqa: E402
import history  # noqa: E402
import layers  # noqa: E402


class Parsing(unittest.TestCase):
    def test_nested_use_trees_are_followed(self):
        text = "use crate::{a, b::{c, d}, e::f};\nuse crate::g::h;"
        self.assertEqual(set(extract.refs(text, r"crate")), {"a", "b", "e", "g"})

    def test_test_module_is_stripped(self):
        text = "use crate::a;\n#[cfg(test)]\nmod tests {\n use crate::b;\n}\n"
        self.assertNotIn("crate::b", extract.strip_tests(text))

    def test_comments_are_stripped_but_urls_kept(self):
        text = 'let u = "https://x"; // use crate::gone\n/* crate::gone2 */'
        out = extract.strip_comments(text)
        self.assertIn("https://x", out)
        self.assertNotIn("gone", out)

    def test_cargo_commands_join_continuations_and_skip_foreign_packages(self):
        text = "cargo run -p sml-core \\\n  --bin x -- --y\ncargo run -p scirust-simd --example z\nrustc --test r.rs"
        cmds = extract.cargo_commands(text)
        self.assertEqual(len(cmds), 1)
        self.assertIn("--bin x", cmds[0][1])


class Analysis(unittest.TestCase):
    def test_filter_matching(self):
        names = ["posit::tests::round_trip", "posit", "lesson::grade"]
        self.assertTrue(analyze._filter_matches("round_trip", names))
        self.assertTrue(analyze._filter_matches("posit::tests::round", names))
        self.assertFalse(analyze._filter_matches("nothing_here", names))

    def test_tarjan_finds_cycles(self):
        adj = {"a": {"b"}, "b": {"a"}, "c": {"a"}}
        import collections
        graph = collections.defaultdict(set, adj)
        self.assertEqual(analyze.tarjan(["a", "b", "c"], graph), [["a", "b"]])

    def test_issue_diff_ignores_accepted(self):
        base = [{"key": "x"}, {"key": "y"}]
        head = [{"key": "y"}, {"key": "z"}, {"key": "w", "accepted": "ok"}]
        d = history.issue_diff(base, head)
        self.assertEqual([i["key"] for i in d["new"]], ["z"])
        self.assertEqual([i["key"] for i in d["resolved"]], ["x"])


class Layers(unittest.TestCase):
    def test_layer_tokens(self):
        ids = {t[0] for t in layers.tokens("SML-NIR-00-NATIVE-ENTRY")} | {t[0] for t in layers.tokens("a27-r3-read")}
        self.assertTrue({"NIR-0", "A27", "R3"} <= ids)

    def test_units_and_versions_are_not_layers(self):
        ids = {t[0] for t in layers.tokens("q4_f32_sha256_utf8_v2")}
        self.assertEqual(ids, set())


if __name__ == "__main__":
    unittest.main()
