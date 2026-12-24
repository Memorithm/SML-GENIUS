#!/usr/bin/env python3
"""Derive SMD-1 v1.2 from a v1.1 build directory by applying the rights triage.

    python3 smd_v1_2_apply.py V11_DIR V12_DIR QUARANTINE.tsv RELABEL.tsv
    python3 smd_v1_2_apply.py V12_DIR V13_DIR SEEN_OVERLAP_DEV_TEST.tsv EMPTY_RELABEL.tsv v1.3

- Every document listed in QUARANTINE.tsv (ROUGE or ORANGE) leaves TRAIN, DEV and TEST.
- RELABEL.tsv changes a rights label (only toward a more demanding accepted label).
- Document files are hard-linked (same bytes, same SHA-256); manifests, cohort
  tables, policy and nested subsets are rewritten; provenance gets the triage.
- TEST stays evaluator-only: only file names and cohort rows are touched, never read.
"""
import csv, gzip, hashlib, json, os, sys
from pathlib import Path

MIB = 1 << 20
POLICY = """SMD1_MULTIDISCIPLINE_V1_2
Grouping keys: document, source_family, author_group, content_sha256, normalized_sha256 (NFKC+casefold+whitespace), near_duplicate_group (MinHash 32 perm, word 5-shingles, LSH 8x4).
Connected components over all keys are assigned whole to one split. Components > 2 MiB stay TRAIN.
Rights labels: automated mapping of upstream licence metadata, then the v1.2 rights triage
(docs/SML-CORPUS-SMD-1-RIGHTS-AUDIT.md): documents whose rights are not usable commercially (ROUGE)
or not established (ORANGE) are removed from every split.
TEST is evaluator-only and is never listed in the native manifest. SEEN must be supplied by the owner.
"""


def main() -> None:
    src, dst, qpath, rpath = (Path(a) for a in sys.argv[1:5])
    version = sys.argv[5] if len(sys.argv) > 5 else "v1.2"
    policy = POLICY if version == "v1.2" else POLICY.replace("SMD1_MULTIDISCIPLINE_V1_2", "SMD1_MULTIDISCIPLINE_V1_3").replace(
        "SEEN must be supplied by the owner.\n",
        "SEEN: docs/corpus/smd1/SEEN-v1.3.tsv.gz, historical SML exposure reconstructed in\n"
        "docs/SML-CORPUS-SMD-1-SEEN-INVENTORY.md. v1.3 removes every DEV and TEST document sharing a\n"
        "cohort key with it; TRAIN keeps such documents as re-exposure.\n")
    if dst.exists() and any(dst.iterdir()):
        raise SystemExit("output directory must be new or empty")
    def table(p: Path):
        return csv.DictReader(gzip.open(p, "rt") if p.suffix == ".gz" else p.open(), delimiter="\t")

    quarantine = {r["doc_id"]: r for r in table(qpath)}
    relabel = {r["doc_id"]: r["nouveau"] for r in table(rpath)}
    for sub in ("data/train", "data/dev", "evaluator-only-test/docs", "cohort"):
        (dst / sub).mkdir(parents=True, exist_ok=True)
    # documents (hard links)
    kept = {"TRAIN": 0, "DEV": 0, "TEST": 0}
    for sub in ("data/train", "data/dev", "evaluator-only-test/docs"):
        for p in sorted((src / sub).iterdir()):
            if p.stem in quarantine:
                continue
            os.link(p, dst / sub / p.name)
    # native manifests: same order as v1.1, rows removed, labels updated
    header, *rows = (src / "native-manifest.tsv").read_text().splitlines()
    out_rows = []
    for row in rows:
        role, path, size, sha, label = row.split("\t")
        doc = Path(path).stem
        if doc in quarantine:
            continue
        out_rows.append("\t".join([role, path, size, sha, relabel.get(doc, label)]))
        kept[role] += 1
    (dst / "native-manifest.tsv").write_text("\n".join([header, *out_rows]) + "\n")
    # policy + cohort
    (dst / "cohort" / "POLICY.txt").write_text(policy)
    policy_sha = hashlib.sha256(policy.encode()).hexdigest()
    for role in ("TRAIN", "DEV", "TEST"):
        lines = (src / "cohort" / f"{role}.tsv").read_text().splitlines()
        magic, _, _ = lines[0].split("\t")
        body = [f"{magic}\t{role}\t{policy_sha}", lines[1]]
        for line in lines[2:]:
            f = line.split("\t")
            if f[0] in quarantine:
                continue
            if f[0] in relabel:
                f[6] = relabel[f[0]]
            body.append("\t".join(f))
        if role == "TEST":
            kept["TEST"] = len(body) - 2
        (dst / "cohort" / f"{role}.tsv").write_text("\n".join(body) + "\n")
    # provenance with triage
    with gzip.open(src / "provenance.jsonl.gz", "rt") as fi, gzip.open(dst / "provenance.jsonl.gz", "wt") as fo:
        for line in fi:
            d = json.loads(line)
            if d["doc_id"] in quarantine:
                continue
            if d["doc_id"] in relabel:
                d["label_v1_1"] = d["label"]
                d["label"] = relabel[d["doc_id"]]
            fo.write(json.dumps(d, ensure_ascii=False) + "\n")
    # nested subsets (same rule as smd_v1_build.subset_manifests)
    train = [r for r in out_rows if r.startswith("TRAIN\t")]
    dev = [r for r in out_rows if r.startswith("DEV\t")]
    pins = {}
    for name, target in (("064mib", 64), ("512mib", 512), ("1gib", 1024)):
        acc = cut = 0
        for cut, row in enumerate(train, 1):
            acc += int(row.split("\t")[2])
            if acc >= target * MIB:
                break
        body = ("\n".join([header, *train[:cut], *dev]) + "\n").encode()
        (dst / f"native-manifest-{name}.tsv").write_bytes(body)
        pins[f"native-manifest-{name}.tsv"] = {"sha256": hashlib.sha256(body).hexdigest(), "train_files": cut, "train_bytes": acc}
    (dst / "subsets.json").write_text(json.dumps(pins, indent=1, sort_keys=True) + "\n")
    full = (dst / "native-manifest.tsv").read_bytes()
    stats = {"kept_docs": kept, "train_bytes": sum(int(r.split("\t")[2]) for r in train),
             "dev_bytes": sum(int(r.split("\t")[2]) for r in dev), "quarantined": len(quarantine),
             "relabelled": len(relabel), "native_manifest_sha256": hashlib.sha256(full).hexdigest(),
             "policy_sha256": policy_sha, "subsets": pins}
    (dst / f"stats-{version}.json").write_text(json.dumps(stats, indent=1) + "\n")
    print(json.dumps(stats, indent=1))


if __name__ == "__main__":
    main()
