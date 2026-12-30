"""Aggregate immutable pass@1 arms and a pre-specified two-proposal policy."""
from pathlib import Path
import json
import sys

ARMS = ("base", "static", "fixed", "linear", "blind", "learned", "omega")


def compare(before, after):
    return dict(correct=len(after), retained=len(before & after),
                gained=len(after - before), lost=len(before - after))


def main():
    directory = Path(sys.argv[1])
    hits, actions = {}, {}
    manifests, panels = set(), []
    for arm in ARMS:
        data = json.loads((directory / (arm + '.out')).read_bytes())
        manifests.add(tuple(data[k] for k in ('tasks', 'split', 'lean', 'mathlib', 'checker',
                                              'frozen', 'memory_mib', 'heartbeats',
                                              'seconds_per_attempt')))
        rows = data['results']
        panel = [(r['id'], r['statement_sha256']) for r in rows]
        panels.append(panel)
        actions[arm] = {r['id']: r['action'] for r in
                        map(json.loads, (directory / arm).read_bytes().splitlines())}
        if len(set(panel)) != 244 or len(panel) != 244 or set(actions[arm]) != {k for k, _ in panel}:
            raise ValueError('incomplete panel')
        hits[arm] = {r['id'] for r in rows if r['status'] == 'verified'}
    if len(manifests) != 1 or any(p != panels[0] for p in panels):
        raise ValueError('unpaired panels')
    single = {arm: compare(hits[arm], hits['learned']) for arm in ARMS}
    # Exactly two distinct actions: nlinarith, then policy. For duplicate
    # nlinarith choices replace the second proposal with omega before scoring.
    paired = {}
    anchor = hits['static'] | hits['omega']
    for arm in ('fixed', 'linear', 'blind', 'learned'):
        repeat = {key for key, action in actions[arm].items() if action == actions['static'][key]}
        wins = hits['static'] | (hits[arm] - repeat) | (repeat & hits['omega'])
        paired[arm] = compare(anchor, wins)
    print(json.dumps(dict(split=data['split'], totals={a: len(hits[a]) for a in ARMS},
                          learned_against=single, static_pair=len(anchor),
                          two_attempts_against_static_pair=paired), sort_keys=True))


if __name__ == '__main__':
    main()
