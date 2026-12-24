#!/usr/bin/env python3
"""SMD-1 against data already seen by SML-Genius models (historical exposure, SEEN).

    python3 -I seen_overlap.py SMD_DIR RUST_SHARDS_DIR CC_SUBSET_100_1.parquet PES2O_IDS_DIR OUT_DIR [POLICY_DIR]

POLICY_DIR (optional) is the SMD release whose cohort policy heads SEEN.tsv (e.g. run on v1.2 to
list the colliding units, head SEEN.tsv with the v1.3 policy, then check v1.3 against it).
PES2O_IDS_DIR holds ids-NNNN.tsv files (paper id <TAB> anything) listed from the peS2o shards.

Reconstructed SEEN sources (upper bounds, see docs/SML-CORPUS-SMD-1-SEEN-INVENTORY.md):
  rust-thor   hongliu9903/stack_edu_rust @6b5a5345, 4 train shards: the Thor CUDA passes
              (lineage S1b -> S2a -> Rust 1 -> Rust 2) trained on a filtered subset of them.
  cc-s1b      PleIAs/common_corpus common_corpus_1/subset_100_1 (LFS 4ee719a1...), replay of the
              hf500 extract (licence classes, 128 B..8 MiB, sha dedupe, stop at 500 MiB): base of
              S1b/S2a/S5h/S6 (their TRAIN keeps only the CC0/CC-BY part; PD rows kept as SEEN anyway).
  pes2o-s5h   common-pile/peS2o_filtered @29774751 shards 0001, 0008, 0009 (S5h and S6 TRAIN).
A document collides when it shares any cohort key (document identity, content, family, author)
with a SEEN unit. Output: seen-overlap.tsv (doc_id, role, keys, sources; no text) and SEEN.tsv
in SML_COHORT_METADATA_V1 form with one row per colliding SEEN unit.
TEST documents are matched through metadata and hashes only; their text is read solely to hash it.
"""
import collections, glob, gzip, hashlib, importlib.util, json, re, sys
from pathlib import Path
import pyarrow.parquet as pq

SMD, RUST, CCP, PES, OUT = (Path(a) for a in sys.argv[1:6])
spec = importlib.util.spec_from_file_location("smd_v1_build", Path(__file__).resolve().parents[1] / "smd_v1_build.py")
b = importlib.util.module_from_spec(spec); sys.modules["smd_v1_build"] = b; spec.loader.exec_module(b)
key, slug, first_author = b.key, b.slug, b.first_author
prov = {json.loads(l)["doc_id"]: json.loads(l) for l in gzip.open(SMD / "provenance.jsonl.gz", "rt")}
coh = {}
for role in ("TRAIN", "DEV", "TEST"):
    for line in (SMD / "cohort" / f"{role}.tsv").read_text().splitlines()[2:]:
        f = line.split("\t"); coh[f[0]] = f
PDIR = Path(sys.argv[6]) if len(sys.argv) > 6 else SMD
policy = (PDIR / "cohort" / "TRAIN.tsv").read_text().split("\n", 1)[0].split("\t")[2]
WS = re.compile(r"\s+")
def nh(s): return hashlib.sha256(WS.sub(" ", s).strip().encode()).hexdigest()
def h(s): return hashlib.sha256(s.encode()).hexdigest()
def path(d):
    sub = {"TRAIN": "data/train", "DEV": "data/dev", "TEST": "evaluator-only-test/docs"}[d["role"]]
    return SMD / sub / f"{d['doc_id']}.txt"
fam_ix, au_ix = collections.defaultdict(set), collections.defaultdict(set)
for doc, f in coh.items():
    fam_ix[f[1]].add(doc); au_ix[f[2]].add(doc)
hits = collections.defaultdict(lambda: collections.defaultdict(set))   # doc -> how -> sources
seen_rows = {}
def unit(src, ident, fam, au, csha=None, nsha=None, nd=None):
    d = "seen-" + src + "-" + h(src + "|" + ident)[:32]
    seen_rows[d] = (d, fam, au, csha or h("seen-content|" + d), nsha or h("seen-norm|" + d), nd or key("nd", "seen|" + d))
def mark(src, ident, fam, au, docs_exact=()):
    touched = set(fam_ix.get(fam, ())) | set(au_ix.get(au, ())) | set(docs_exact)
    for doc in fam_ix.get(fam, ()): hits[doc]["famille"].add(src)
    for doc in au_ix.get(au, ()): hits[doc]["auteur"].add(src)
    for doc in docs_exact: hits[doc]["document"].add(src)
    # SEEN.tsv keeps only units that touch DEV or TEST (TRAIN re-exposure is listed in seen-overlap.tsv)
    if any(prov[x]["role"] != "TRAIN" for x in touched):
        if docs_exact:
            c = coh[sorted(docs_exact)[0]]
            unit(src, ident, fam, au, c[3], c[4], c[5])
        else:
            unit(src, ident, fam, au)
# ---- rust-thor ----
rust_docs = collections.defaultdict(set); rust_hash = collections.defaultdict(set)
for doc, d in prov.items():
    if d["source"] != "code-rust": continue
    m = re.match(r"https://raw\.githubusercontent\.com/([^/]+/[^/]+)/[0-9a-f]{40}(/.*)$", d["url"])
    if m: rust_docs[(m.group(1).lower(), m.group(2))].add(doc)
    t = path(d).read_text(encoding="utf-8", errors="replace")
    first, _, rest = t.partition("\n")
    rust_hash[nh(rest if first.startswith("// ") and ": /" in first else t)].add(doc)
n_rust = 0
for f in sorted(glob.glob(str(RUST / "*.parquet"))):
    for bt in pq.ParquetFile(f).iter_batches(columns=["repo_name", "path", "text"], batch_size=20000):
        for rn, p, t in zip(*(bt.column(i).to_pylist() for i in range(3))):
            n_rust += 1; rn = rn or ""; p = p if (p or "").startswith("/") else "/" + (p or "")
            exact = rust_docs.get((rn.lower(), p), set()) | rust_hash.get(nh(t or ""), set())
            mark("rust-thor", rn + p, key("sf", "code|repo:" + rn), key("au", "code|" + slug(rn.split("/")[0])), exact)
# ---- cc-s1b ----
def lic(raw):
    s = (raw or "").strip().lower()
    if s in ("public domain", "public-domain", "public domain mark", "pdm", "pdm-1.0", "public domain (us)", "public domain us"): return "PD_CLAIM"
    if s in ("cc0", "cc0-1.0", "cc0 1.0", "cc-0", "creative commons zero"): return "CC0"
    if s in ("cc-by", "cc by", "cc-by-4.0", "cc-by 4.0", "cc by 4.0", "cc-by-3.0", "cc-by 3.0", "cc by 3.0"): return "CC_BY_ATTRIBUTION"
    return None
cc_by_ident = collections.defaultdict(set)
for doc, d in prov.items():
    if d["source"] == "commoncorpus-fr": cc_by_ident[d["url"]].add(doc)
seen_sha, payload, n_cc, stop = set(), 0, 0, False
cols = ["identifier", "collection", "creator", "title", "license", "text"]
for bt in pq.ParquetFile(CCP).iter_batches(columns=cols, batch_size=5000):
    for ident, col, creator, title, l, t in zip(*(bt.column(i).to_pylist() for i in range(6))):
        if payload >= 524288000: stop = True; break
        if lic(l) is None: continue
        ident = (ident or "").strip(); tb = (t or "").encode()
        if not ident or not (128 <= len(tb) <= 8 * 1024 * 1024): continue
        s = hashlib.sha256(tb).hexdigest()
        if s in seen_sha: continue
        seen_sha.add(s); payload += len(tb); n_cc += 1
        row = b.describe_cc({"language": "French", "license": "Public Domain", "collection": col, "identifier": ident,
                             "creator": creator, "title": title, "text": ""})
        space = "commoncorpus-fr"
        fam = key("sf", space + "|" + row["family"]); au = key("au", space + "|" + (row["author"] or "work:" + row["work"]))
        mark("cc-s1b", ident, fam, au, cc_by_ident.get(ident, set()))
    if stop: break
# ---- pes2o-s5h ----
pes_by_id = collections.defaultdict(set)
for doc, d in prov.items():
    if d["source"] == "pes2o": pes_by_id[d["url"]].add(doc)
n_pes = 0
for f in sorted(glob.glob(str(PES / "ids-*.tsv"))):
    for line in open(f):
        pid = line.split("\t", 1)[0]; n_pes += 1
        if pid in pes_by_id:
            d0 = prov[sorted(pes_by_id[pid])[0]]
            mark("pes2o-s5h", pid, key("sf", "pes2o|pes2o-venue:" + pid), key("au", "pes2o|work:" + d0["work"]), pes_by_id[pid])
OUT.mkdir(parents=True, exist_ok=True)
with open(OUT / "seen-overlap.tsv", "w") as fo:
    fo.write("doc_id\trole\tsource\tbytes\tcollision\tseen_sources\n")
    for doc in sorted(hits):
        d = prov[doc]
        fo.write("\t".join([doc, d["role"], d["source"], str(d["bytes"]), "+".join(sorted(hits[doc])),
                            "+".join(sorted(set().union(*hits[doc].values())))]) + "\n")
with open(OUT / "SEEN.tsv", "w") as fs:
    fs.write(f"SML_COHORT_METADATA_V1\tSEEN\t{policy}\n")
    fs.write("document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes\n")
    for r in sorted(seen_rows.values()):
        fs.write("\t".join([*r, "OWNED_REVIEWED", "1"]) + "\n")
summary = {"seen_units_read": {"rust-thor": n_rust, "cc-s1b": n_cc, "cc_s1b_payload": payload, "pes2o-s5h": n_pes},
           "seen_rows_written": len(seen_rows), "colliding_docs": collections.Counter(prov[x]["role"] for x in hits)}
by = collections.Counter((prov[x]["role"], prov[x]["source"], "+".join(sorted(set().union(*hits[x].values())))) for x in hits)
summary["by_role_source"] = {"|".join(k): v for k, v in sorted(by.items())}
(OUT / "seen-summary.json").write_text(json.dumps(summary, indent=1) + "\n")
print(json.dumps(summary, indent=1))
