"""Label only gln goals on which at least one composition has a closed proof."""
import json
from pathlib import Path
import resource
import subprocess as sp
import sys
import tempfile
import time
from core import GRAPH, load, require, digest
from check import environment, PRELUDE, inspect, HEARTBEATS, ACTIONS

TAILS = ['assumption', 'omega', 'ring', 'linarith', 'nlinarith', 'simp_all']
PREFIX = 'norm_num at * <;> '
CORE = '57b499ea29ea1d21634ed7a080b6a407314c4a6a7ab12d9ef9f187f3891dba79'
LIMIT = 160


def run(lean, env, text, strict=False):
    with tempfile.TemporaryDirectory() as work:
        (Path(work) / 'Train.lean').write_text(text)
        job = sp.run([lean, '-t0', '-j1', '-DmaxErrors=10000', '-M8192']
                     + ([] if strict else ['--json']) + ['Train.lean'],
                     cwd=work, env=env, capture_output=True, timeout=3600, text=True)
    require(not job.stderr and job.returncode in ((0,) if strict else (0, 1)),
            job.stderr[:400] + ' '.join(x[:240] for x in job.stdout.splitlines()
                                        if not x.startswith('LC03 '))[:900])
    return job.stdout


def main():
    directory, lean, mathlib = [Path(p).resolve() for p in sys.argv[1:]]
    env = environment(lean, mathlib)
    start = time.monotonic()
    core = (directory / 'core.jsonl').read_bytes()
    require(digest(core) == CORE, 'original trace mismatch')
    originals = [json.loads(row) for row in core.splitlines()]
    sources = load(directory)[:LIMIT]
    for tail in TAILS:
        require(PREFIX + tail in ACTIONS, 'unknown grammar')
    intro = PRELUDE.decode() + f'set_option autoImplicit false\nset_option maxHeartbeats {HEARTBEATS}\n'
    decls = {}
    prints = {}
    goals = []
    code = intro
    for i, row in enumerate(sources):
        names = []
        for j, tail in enumerate(TAILS):
            name = f'lc03_{i}_{j}'
            names.append(name)
            decls[name] = f'theorem {name} {row["statement"]} := by {PREFIX}{tail}\n'
            code += decls[name]
            prints[code.count('\n')+1] = name
            code += f'#print axioms {name}\n'
        goals.append(names)
    messages = run(lean, env, code)
    reports, _ = inspect(messages, prints)
    # A rejected binder or unresolved notation can prevent an axiom report.
    # Exclude that whole goal, including all six possible action labels.
    complete = {n for group in goals if all(k in reports for k in group) for n in group}
    print(dict(reports=len(reports), complete=len(complete), excluded=len(decls)-len(complete)),
          flush=True)
    require(len(complete) >= len(decls)//2, 'insufficient complete TRAIN groups')
    err = {m['pos']['line'] for m in map(json.loads, messages.splitlines())
           if m['severity'] == 'error'}
    ok = [n for line, n in prints.items() if n in complete and reports[n] is not None and line-1 not in err]
    require(ok, 'empty TRAIN')
    print(dict(attempts=len(decls), candidates=len(ok), seconds=time.monotonic()-start), flush=True)
    graph = GRAPH.read_text().removeprefix('import Lean')
    graph += '\n' + GRAPH.with_name('Premises.lean').read_text().removeprefix('import Lean')
    verified = run(lean, env, intro+graph+'\n'+''.join(
        decls[name]+f'run_meta SmlTrace.emit ``{name}\nrun_meta SmlTrace.intermediate ``{name}\n' for name in ok), True)
    traces = [json.loads(l[5:]) for l in verified.splitlines() if l.startswith('LC03 ')]
    index = {x['name']: x for x in traces}
    require(len(index) == len(traces) == len(ok) and set(ok) == set(index), 'incomplete replay')
    rows, graphs = [], []
    for row, names in zip(sources, goals):
        hits = [n for n in names if n in index]
        if not hits:
            continue
        rows.append(dict(statement=row['statement'], key=row['key'], solved=[n in index for n in names]))
        for n in hits:
            obj = index[n]
            require(not any(ref['name'].startswith('lc03_') and not ref['name'].startswith(n + '.')
                            for ref in obj['refs']),
                    'cross-example reference')
            graphs.append(dict(source=row, action=PREFIX+TAILS[names.index(n)], graph=obj))
    premises = []
    for obj in originals+graphs:
        bind = obj['graph']['binders']
        for a in bind['args']:
            if a['role'] == 'hypothesis' and a['occurs'] is not None:
                premises.append(dict(key=obj['source']['key'], goal=bind['goal'],
                                     premise=a['type'], used=a['occurs']))
    # Use nontrivial subproofs first. Direct references in the original DAG
    # are eligible only if there are no unused binders in these subproofs.
    steps = [json.loads(l[5:]) for l in verified.splitlines() if l.startswith('STEP ')]
    keys = {g['graph']['name']: g['source']['key'] for g in graphs}
    for direct in (False, True):
        if direct and any(not p['used'] for p in premises):
            break
        for step in steps:
            if step['direct'] == direct:
                for ref in step['refs']:
                    premises.append(dict(key=keys[step['name']], goal=step['goal'], **ref))
        print(dict(direct=direct, steps=sum(s['direct']==direct for s in steps),
                   unused=sum(not p['used'] for p in premises)), flush=True)
    (directory/'steps.jsonl').write_text(''.join(json.dumps(s, sort_keys=True)+'\n' for s in steps))
    require(any(p['used'] for p in premises) and any(not p['used'] for p in premises),
            'no positive or no negative premise observations')
    raw = json.dumps(dict(grammar=TAILS, premises=premises, rows=rows),
                     ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode()
    graph_bytes = ''.join(json.dumps(obj, ensure_ascii=False, sort_keys=True)+'\n'
                          for obj in graphs).encode()
    (directory/'replay.jsonl').write_bytes(graph_bytes)
    (directory/'train.json').write_bytes(raw)
    print(dict(verified=len(graphs), goals=len(rows), premises=len(premises),
               used=sum(p['used'] for p in premises), train=digest(raw),
               graph=digest(graph_bytes), seconds=time.monotonic()-start,
               peak_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss))


if __name__ == '__main__':
    main()
