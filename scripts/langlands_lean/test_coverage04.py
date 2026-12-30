"""Technical checks only. No panel or Lean installation is needed."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import coverage04 as c
import archive04


def goal(i):
    name = f'sml_fresh_{i}'
    statement = f'theorem {name} : {i} = {i} '
    return dict(id=name, statement=statement, split='valid',
                sha256=c.digest(statement.encode()))


class CoverageTests(unittest.TestCase):
    def test_refuse_unpinned_input_and_cache_before_running(self):
        with patch.object(c.check, 'environment') as setup:
            for fresh in (False, True):
                with self.assertRaisesRegex(ValueError, 'roster'):
                    c.run(b'', None, None, None, None, fresh)
            with self.assertRaisesRegex(ValueError, 'cache prohibited'):
                c.run(b'', None, None, None, Path('cache'), True)
            setup.assert_not_called()
        with tempfile.TemporaryDirectory() as work:
            path = Path(work)
            (path / 'base.out').write_bytes(b'{}')
            with self.assertRaisesRegex(ValueError, 'untrusted DEV receipt'):
                c.imported(path, b'', {})

    def test_valid_hash_is_not_enough_for_malformed_roster(self):
        for bad in [goal(0), dict(goal(23), split='train'), dict(goal(23), sha256='wrong')]:
            raw = b''.join(c.encode(goal(i)) for i in range(23)) + c.encode(bad)
            with patch.object(c, 'FRESH', c.digest(raw)), self.assertRaises(ValueError):
                c.roster(raw, True)

    def test_singleton_failure_classes(self):
        group = [(goal(1), c.ACTIONS[0])]
        for state in ('timeout', 'oracle_error'):
            saved = []
            c.screen(group, lambda *_: (state, {}), lambda _, status, *_args: saved.append(status))
            self.assertEqual(saved, [state])

    def test_receipt_binds_goal_action_prelude_and_axioms(self):
        task = goal(0)
        source, _ = c.script([(task, c.ACTIONS[0])], True)
        row = dict(id=task['id'], statement_sha256=task['sha256'], status='verified',
                   proof_sha256=c.digest(source.encode()), axioms=['propext'])
        c.validate(task, c.ACTIONS[0], row, True)
        for action, fresh, diff in [
                (c.ACTIONS[1], True, {}), (c.ACTIONS[0], False, {}),
                (c.ACTIONS[0], True, dict(axioms=['sorryAx'])),
                (c.ACTIONS[0], True, dict(statement_sha256='wrong')),
                (c.ACTIONS[0], True, dict(status='failed'))]:
            with self.subTest(diff=diff, action=action, fresh=fresh), self.assertRaises(ValueError):
                c.validate(task, action, dict(row, **diff), fresh)

    def test_broken_screen_splits_and_no_batch_grants_credit(self):
        group = [(goal(i), c.ACTIONS[3]) for i in range(4)]
        names = [task['id'] for task, _ in group]
        calls = iter([
            ('timeout', {}),
            ('failed', {names[0]: [], names[1]: None}),
            ('failed', {names[0]: None}),
            ('failed', {names[2]: None}),  # incomplete, recover both in isolation
            ('ok', {names[2]: []}),
            ('ok', {}),
        ])
        result = {}

        def save(items, status, source, axioms=None):
            for task, _ in items:
                result[task['id']] = (status, source)

        c.screen(group, lambda *_: next(calls), save)
        self.assertEqual([result[n] for n in names], [
            ('failed', 'isolated'), ('failed', 'screen'),
            ('verified', 'isolated'), ('oracle_error', 'isolated')])

    def test_unresolved_union_bound_counts_each_goal_once(self):
        rows = []
        for statuses in [['timeout', 'oracle_error'], ['failed'], ['verified', 'timeout'],
                         ['verified', 'verified']]:
            statuses.extend(['failed'] * (6 - len(statuses)))
            rows.append(dict(status=statuses, solved=[s == 'verified' for s in statuses]))
        report = c.summary(dict(rows=rows))
        self.assertEqual(report['denominator'], 4)
        self.assertEqual(report['verified_union'], 2)
        self.assertEqual(report['unresolved_outside_union'], 1)
        self.assertEqual(report['upper_if_unresolved'], 3)
        self.assertEqual(report['by_action']['omega']['oracle_error'], 1)

    def test_controls_require_both_results(self):
        with self.assertRaisesRegex(ValueError, 'negative control'):
            c.controls(lambda *_: ('ok', {'sml_check_lean': []}))
        with self.assertRaisesRegex(ValueError, 'positive control'):
            c.controls(lambda *_: ('failed', {}))

    def test_restart_after_interruption(self):
        raw = b''.join(c.encode(goal(i)) for i in range(24))
        screens = []

        def mock_lean(lean, env, cwd, src, prints, timeout, memory):
            self.assertIn('set_option autoImplicit false\n', src)
            self.assertIn('set_option maxHeartbeats 1000000\n', src)
            self.assertEqual(memory, 8192)
            self.assertEqual(timeout, min(145, 30 * len(prints)))
            names = list(prints.values())
            if names == ['sml_check_lean']:
                return 'ok', {names[0]: []}
            if names == ['sml_check_bad']:
                return 'failed', {names[0]: None}
            if len(names) == 1:
                return 'ok', {names[0]: ['propext']}
            screens.append(src)
            if len(screens) == 2:
                raise InterruptedError()
            results = dict.fromkeys(names)
            results[names[0]] = []
            return 'failed', results

        with tempfile.TemporaryDirectory() as work, patch.object(c, 'FRESH', c.digest(raw)), \
                patch.object(c.check, 'environment', return_value={}), \
                patch.object(c.check, 'invoke', side_effect=mock_lean), redirect_stdout(io.StringIO()):
            out = Path(work)
            with self.assertRaises(InterruptedError):
                c.run(raw, out, None, None, None, True)
            self.assertFalse((out / 'matrix.json').exists())
            c.run(raw, out, None, None, None, True)
            self.assertEqual(len(screens), 7)
            self.assertEqual(screens.count(screens[0]), 1)
            report = json.loads((out / 'report.json').read_bytes())
            self.assertEqual(report['new'], 144)
            self.assertEqual(report['verified_union'], 1)
            self.assertEqual(report['cost']['isolated_calls'], 6)
            for filename in ['matrix.json', 'receipts.jsonl']:
                self.assertEqual(report[Path(filename).stem], c.digest((out / filename).read_bytes()))
            archive = archive04.pack(out)
            for name, blob in archive04.unpack(raw, archive).items():
                self.assertEqual(blob, (out / name).read_bytes())
            archive['certificates'][0]['proof_sha256'] = '0' * 64
            with self.assertRaisesRegex(ValueError, 'proof script mismatch'):
                archive04.unpack(raw, archive)
            checkpoint = out / 'checkpoint.json'
            obj = json.loads(checkpoint.read_bytes())
            obj['fresh'].pop()
            checkpoint.write_bytes(c.encode(obj))
            with self.assertRaisesRegex(ValueError, 'stale checkpoint'):
                c.run(raw, out, None, None, None, True)


if __name__ == '__main__':
    unittest.main()
