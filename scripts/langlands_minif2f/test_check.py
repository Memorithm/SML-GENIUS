"""Controls for the miniF2F verifier. No benchmark tasks needed."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check


class CheckerTests(unittest.TestCase):
    def test_strict_panel(self):
        raw = b'{"id":"a"}\n{"id":"b"}\n'
        first = b'{"id":"a","action":"rfl"}\n'
        second = b'{"id":"b","action":null}\n'
        with patch.object(check, "N", 2), patch.object(check, "TASKS", {"valid": check.digest(raw)}):
            split, panel = check.read_panel(raw, second + first)
            self.assertEqual((split, [a for _, a in panel]), ("valid", ["rfl", None]))
            for invalid in (
                first, first + first, first + second + second,
                b'{"id":"a","action":null,"action":"rfl"}\n' + second,
                b'{"id":"a","action":"rfl","proof":"ok"}\n' + second,
                first.replace(b"rfl", b"sorry") + second,
                first.replace(b"rfl", b"native_decide") + second,
                first.replace(b"rfl", b"rfl\\naxiom bad : False") + second,
            ):
                with self.assertRaises(ValueError):
                    check.read_panel(raw, invalid)
            with self.assertRaises(ValueError):
                check.read_panel(raw + b" ", first + second)

    def test_axiom_allowlist(self):
        self.assertEqual(check.axiom_report("a", "'a' does not depend on any axioms"), [])
        self.assertEqual(check.axiom_report("a", "'a' depends on axioms: [propext, Quot.sound]"),
                         ["Quot.sound", "propext"])
        for bad in ("'a' depends on axioms: [sorryAx]", "'a' depends on axioms: [other]",
                    "'b' does not depend on any axioms", "'a' depends on axioms: [propext, fake]"):
            self.assertIsNone(check.axiom_report("a", bad))

    def test_replay_and_cache(self):
        task = dict(id="a", statement="theorem a : True ", sha256="fake")
        cache = {}
        controls = [("ok", {"sml_check_lean": []}), ("failed", {}), ("ok", {"a": []})]
        sequence = (controls + [("failed", {"a": []})] + controls + [("ok", {"a": []})]
                    + controls + controls + [("failed", {})])
        with patch.object(check, "invoke", side_effect=sequence) as invoke:
            for action, expected, hits in [
                ("exact True.intro", "failed", 0), ("exact True.intro", "verified", 0),
                ("exact True.intro", "verified", 1), ("assumption", "failed", 0),
            ]:
                rows, cached = check.verify([(task, action)], None, None, None, 4096, cache)
                self.assertEqual((rows[0]["status"], cached), (expected, hits))
            self.assertEqual(invoke.call_count, len(sequence))

    def test_incomplete_screen(self):
        task = dict(id="a", statement="theorem a : True ", sha256="fake")
        sequence = [("ok", {"sml_check_lean": []}), ("failed", {}), ("failed", {})]
        with patch.object(check, "invoke", side_effect=sequence), self.assertRaises(ValueError):
            check.verify([(task, "rfl")], None, None, None, 4096, {})

    @unittest.skipUnless(os.environ.get("LEAN24"), "set LEAN24 for the real Lean control")
    def test_lean_continues_after_many_errors(self):
        lean = Path(os.environ["LEAN24"]).resolve(strict=True)
        self.assertEqual(check.digest(lean.read_bytes()), check.LEAN)
        batch = []
        for i in range(244):
            goal = "True" if i in (0, 243) else "False"
            batch.append((dict(id=f"p{i}", statement=f"theorem p{i} : {goal} "), "exact True.intro"))
        with tempfile.TemporaryDirectory() as work:
            state, reports = check.invoke(lean, {}, Path(work), *check.script(batch, b""), 30)
        self.assertEqual(state, "failed")
        self.assertEqual(reports, {f"p{i}": [] if i in (0, 243) else None for i in range(244)})


if __name__ == "__main__":
    unittest.main()
