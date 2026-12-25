#!/usr/bin/env python3
"""Actual native staged R0/R1/R3/R4 integration; authored fixtures only."""
import ast
import csv
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

if len(sys.argv) != 8:
    raise SystemExit("usage: test_corpus_global_fixture.py FACTORY INDEX LID ORACLE COHORT ADAPTER LANGUAGE_FIXTURE")
FACTORY, INDEX, LID, ORACLE, COHORT, ADAPTER, LANG_FIXTURE = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
H = lambda b: hashlib.sha256(b).hexdigest()
S = lambda p: H(p.read_bytes())
def ident(doc):
    return H(b"SML_CORPUS_INDEX_KEY_V1\0\x00" + doc.encode())
def run(args, ok=True):
    p = subprocess.run([str(x) for x in args], text=True, capture_output=True, timeout=90)
    assert (p.returncode == 0) == ok, (args, p.returncode, p.stdout, p.stderr)
    return p.stdout + p.stderr
def rows(p):
    with p.open() as f:
        return list(csv.DictReader(f, delimiter="\t"))
def verify_cohort(out):
    n = out / "native-manifest.tsv"; d = out / "cohort"
    args = [COHORT, "--bind-native", n, S(n), S(d / "POLICY.txt")]
    for role in ("TRAIN", "DEV", "TEST", "SEEN"):
        f = d / (role + ".tsv"); args += [f, S(f)]
    assert "SML_COHORT_NATIVE_MANIFEST_MATCH" in run(args)
# Reuse authored R3 fixture text by literal extraction, without executing its test.
texts = {}
for stmt in ast.parse(LANG_FIXTURE.read_text()).body:
    if isinstance(stmt, ast.Assign) and len(stmt.targets) == 1 and isinstance(stmt.targets[0], ast.Name) and stmt.targets[0].id in {"fdev", "edev", "fheld", "eheld"}:
        texts[stmt.targets[0].id] = ast.literal_eval(stmt.value)
assert set(texts) == {"fdev", "edev", "fheld", "eheld"}
with tempfile.TemporaryDirectory(prefix="sml-corpus-global-fixture-") as td:
    root = Path(td); stage = root / "candidates"; docs = []
    def add(id, text, lang, family=None, author=None, approved=True):
        docs.append({"id": id, "text": text, "media": [],
                     "metadata": {"source": "authored-fixture", "revision": "d" * 40,
                     "url": "https://example.invalid/" + id, "title": id, "creator": "Synthetic author",
                     "author_group": author or "author-" + id, "source_family": family or "family-" + id,
                     "translation_group": "translation-" + id, "language": lang, "domain": "technical",
                     "license": "CC0-1.0" if approved else "NC-FIXTURE"}})
    for i, t in enumerate(texts["fdev"]):
        add(f"a{i}", t, "fr")
    for i, t in enumerate(texts["edev"]):
        add(f"b{i}", t, "en")
    for i, t in enumerate(texts["fheld"]):
        add(f"c{i}", t, "fr")
    add("bridge-denied", texts["eheld"][0], "en", family="family-a0", author="author-b0", approved=False)
    add("copy-approved", texts["fdev"][0], "fr")
    add("duplicate-denied", texts["fdev"][0], "fr", approved=False)
    add("wrong-language", texts["fheld"][0], "en")
    # Two distinct input shards; output candidate root includes all originals.
    shard_paths = []
    for i, chunk in enumerate((docs[::2], docs[1::2])):
        p = root / f"shard-{i}.jsonl"
        p.write_text("".join(json.dumps(x, ensure_ascii=False) + "\n" for x in chunk))
        shard_paths += [p, S(p)]
    run([sys.executable, "-B", ADAPTER, "--shard", *shard_paths[:2], "--shard", *shard_paths[2:], "--out", stage])
    candidate = stage / "candidates.tsv"
    candidates = rows(candidate)
    assert len(candidates) == len(docs) == 16
    by_id = {r["document"]: r for r in candidates}
    # Native language inference; one deliberately misdeclared text must abstain/refuse.
    obs_out = root / "obs"
    run([LID, "check", stage, S(candidate), obs_out, 100, 1048576])
    observations = obs_out / "observations.tsv"
    detected = {r["document"]: r for r in rows(observations)}
    assert detected["wrong-language"]["status"] == "LANGUAGE_ABSTAIN_OR_MISMATCH"
    assert all(r["status"] == "LANGUAGE_MATCH_PENDING_RIGHTS_AND_DOMAIN" for id, r in detected.items() if id != "wrong-language")
    # True exact independent near oracle identifies duplicates from actual body text.
    proposal = root / "proposals.tsv"
    proposal.write_text("left_document_sha256\tright_document_sha256\n")
    exact = root / "exact.tsv"
    print(run([ORACLE, stage, S(candidate), proposal, S(proposal), exact]).strip())
    assert len(rows(exact)) >= 3
    # Native R1 index from two separate candidate segments, merged globally.
    lines = candidate.read_text().splitlines(keepends=True)
    segments = []
    for i, part in enumerate((lines[1::2], lines[2::2])):
        sub = root / f"seg-input-{i}"; sub.mkdir()
        (sub / "candidates.tsv").write_text(lines[0] + "".join(part))
        for line in part:
            rel = line.split("\t")[1]; dst = sub / rel; dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(stage / rel, dst)
        seg = root / f"seg-out-{i}"
        run([INDEX, "build-candidates", sub, S(sub / "candidates.tsv"), seg, 100, 1048576])
        segments += [seg / "index.bin", S(seg / "index.bin")]
    idx = root / "merged"
    run([INDEX, "merge", idx, 100000, *segments])
    body_root = root / "body-hash"; body_root.mkdir()
    for r in candidates:
        shutil.copyfile(stage / r["path"], body_root / (ident(r["document"]) + ".txt"))
    roles = root / "roles.tsv"
    roles.write_text("document_sha256\trole\n" + "".join(f"{i}\tNEW\n" for i in sorted(ident(r["document"]) for r in candidates)))
    recon_out = root / "recon"
    run([INDEX, "reconcile", idx / "index.bin", S(idx / "index.bin"), roles, S(roles), exact, S(exact), body_root, recon_out])
    recon = recon_out / "reconciliation.tsv"
    # Synthetic rights reviewer and synthetic history ONLY.
    rights = root / "rights.tsv"
    rights.write_text("row_sha256\tlicense\trights_review\tpersonal_review\treviewer\tevidence\n" + "".join(
        f"{H(line.encode())}\tCC0-1.0\tCC0_REVIEWED\tCLEAR\tsynthetic-reviewer\tfixture-only\n"
        for line in candidate.read_text().splitlines()[1:] if line.endswith("\tCC0-1.0")))
    policy = H(subprocess.check_output([str(FACTORY), "--policy"]))
    seen = root / "seen.tsv"
    bridge = by_id["bridge-denied"]; body = (stage / bridge["path"]).read_bytes()
    norm_sha = H(" ".join(body.decode().lower().split()).encode())
    seen.write_text(f"SML_COHORT_METADATA_V1\tSEEN\t{policy}\n" +
        "document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes\n" +
        f"historical-bridge\told-family\told-author\t{H(body)}\t{norm_sha}\told-near\tOWNED_REVIEWED\t{len(body)}\n")
    def execute(dest, o=observations, r=recon, h=seen, ok=True):
        result = run([FACTORY, "--global-fixture", stage, candidate, S(candidate),
                      rights, S(rights), h, S(h), dest, o, S(o), r, S(r)], ok)
        assert dest.exists() == ok, result
        return result
    out = root / "out"; print(execute(out).strip())
    verify_cohort(out)
    alias = {r["document"]: r for r in rows(out / "global-aliases.tsv")}
    assert len(alias) == 16
    assert {alias[x]["component"] for x in ("a0", "b0", "bridge-denied", "copy-approved", "duplicate-denied")} == {alias["a0"]["component"]}
    assert alias["bridge-denied"]["role"] == alias["duplicate-denied"]["role"] == alias["wrong-language"]["role"] == "WITHHELD"
    assert alias["a0"]["role"] == alias["b0"]["role"] == "TRAIN"  # exposure only through denied bridge
    assert alias["copy-approved"]["approved_representative"] == "a0"
    assert len(rows(out / "duplicates.tsv")) == 1
    assert len(rows(out / "rejected.tsv")) == 3
    native = rows(out / "native-manifest.tsv")
    assert all(r["role"] in ("TRAIN", "DEV") for r in native)
    assert len(native) + len(list((out / "evaluator-only-test/docs").glob("*.txt"))) == 12
    rec = dict(line.split("\t") for line in (out / "global-receipt.tsv").read_text().splitlines())
    assert rec["history_coverage_verified"] == rec["production_admitted"] == rec["training_started"] == "false"
    seals = {p.relative_to(out): S(p) for p in out.rglob("*") if p.is_file()}
    assert "REUSED" in execute(out)
    assert seals == {p.relative_to(out): S(p) for p in out.rglob("*") if p.is_file()}
    # Independently re-pinned negative controls still fail.
    bad = root / "bad"; t = root / "bad.tsv"
    t.write_text("\n".join(observations.read_text().splitlines()[:-1]) + "\n")
    assert "language roster incomplete" in execute(bad, o=t, ok=False)
    badlines = recon.read_text().splitlines()
    for i, line in enumerate(badlines):
        if line.startswith(ident("b0") + "\t"):
            cells = line.split("\t"); cells[1] = ident("b0"); badlines[i] = "\t".join(cells)
    # Force different component even if b0 happens to be the component's minimum.
    if "\n".join(badlines) + "\n" == recon.read_text():
        cells = badlines[1].split("\t"); cells[1] = "a" * 64; badlines[1] = "\t".join(cells)
    t.write_text("\n".join(badlines) + "\n")
    assert "independent complete graph" in execute(bad, r=t, ok=False)
    t.write_text(recon.read_text().replace("\t0\tPENDING_REVIEW", "\t2\tPRESERVE_HISTORY", 1))
    assert "cannot reassign roles" in execute(bad, r=t, ok=False)
    t.write_text(seen.read_text().replace(f"\t{len(body)}\n", "\t1\n"))
    assert "partial exposure roster" in execute(bad, h=t, ok=False)
    print("CORPUS_R4_GLOBAL_NATIVE_FIXTURE_OK originals=16 approved_representatives=12 denied=3 duplicates=1 complete_bounded_graph=true denied_bridge_history_propagated=true native_cohort_bound=true idempotent=true negative_controls=4 training_started=false")
