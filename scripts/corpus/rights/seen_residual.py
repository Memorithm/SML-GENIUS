#!/usr/bin/env python3
"""Residual SEEN check of SMD-1 DEV/TEST against corpora that exist only on the training host.

    python3 -I seen_residual.py SMD_DIR OUT_DIR LABEL=PATH [LABEL=PATH ...]

Each PATH is a file or a directory (walked recursively; regular files only, symlinks refused).
Every DEV/TEST document of SMD_DIR is compared with every source, whatever its own SMD source:
  exact     the document's SHA-256 equals a source file's SHA-256, or its whitespace-normalised
            text equals the normalised text of a whole source file, of one source line (a record
            in an aggregate corpus), of one string value of a JSON-lines record, or of one string
            cell of a Parquet shard (decoded with pyarrow; .gz files are decompressed; any other
            binary file is refused);
  lines     share of the document's distinct long lines (whitespace-collapsed, >= 60 chars,
            >= 30 alphanumeric) found anywhere in the source (union, conservative). A line is
            boilerplate (licence headers, generated banners) when it occurs in >= 32 source records
            (a line, a JSON value or a Parquet cell) or in >= 8 SMD-1 documents of any role
            (TRAIN included); it leaves both sides of the ratio, so an Apache or MIT header alone
            cannot make a code file "seen". Exact matches are never discounted.
A document is a residual collision when exact, or lines >= 0.5 over >= 8 non-boilerplate long
lines.
Output: residual.tsv (doc_id, role, source, long_lines, label, containment, exact) for documents
with any shared line, and residual-summary.json. Prints SMD1_SEEN_RESIDUAL verdict=CLEAN|FOUND, or
verdict=REFUSED (exit 2) when no source is given or a source supplies no readable bytes: an absent
or empty corpus can never pass as clean.
TEST text is read only to hash it; nothing from it is written.
"""
import collections, gzip, hashlib, json, os, re, stat, sys
from pathlib import Path

SMD, OUT = Path(sys.argv[1]), Path(sys.argv[2])
SOURCES = [a.split("=", 1) for a in sys.argv[3:]]
def refuse(reason):
    print(f"SMD1_SEEN_RESIDUAL verdict=REFUSED reason={reason}")
    sys.exit(2)
if not SOURCES or any(len(s) != 2 or not s[0] or not s[1] for s in SOURCES):
    refuse("no-source-or-malformed-LABEL=PATH")
WS = re.compile(r"\s+")
def norm_line(l):
    l = WS.sub(" ", l).strip()
    return l if len(l) >= 60 and sum(c.isalnum() for c in l) >= 30 else None
prov = {}
for line in gzip.open(SMD / "provenance.jsonl.gz", "rt"):
    d = json.loads(line); prov[d["doc_id"]] = d
docs = []
for role in ("DEV", "TEST"):
    for line in (SMD / "cohort" / f"{role}.tsv").read_text().splitlines()[2:]:
        docs.append(line.split("\t", 1)[0])
BOILERPLATE, SMD_COMMON = 32, 8
index, doc_lines, by_sha, by_norm = collections.defaultdict(list), {}, {}, {}
for doc in docs:
    sub = "data/dev" if prov[doc]["role"] == "DEV" else "evaluator-only-test/docs"
    raw = (SMD / sub / f"{doc}.txt").read_bytes()
    by_sha[hashlib.sha256(raw).hexdigest()] = doc
    text = raw.decode("utf-8", errors="replace")
    by_norm[hashlib.sha256(WS.sub(" ", text).strip().encode()).hexdigest()] = doc
    ls = {n for n in map(norm_line, text.splitlines()) if n}
    doc_lines[doc] = ls
    for l in ls: index[l].append(doc)
# Lines shared by many SMD-1 documents (all roles) are boilerplate whatever the source says.
in_smd = collections.Counter()
for d in docs:
    for l in doc_lines[d]: in_smd[l] += 1
for f in sorted((SMD / "data" / "train").glob("*.txt")):
    hit = {n for n in map(norm_line, f.read_text(encoding="utf-8", errors="replace").splitlines()) if n and n in index}
    for n in hit: in_smd[n] += 1
smd_common = {n for n, c in in_smd.items() if c >= SMD_COMMON}
def files(path):
    p = Path(path)
    st = os.lstat(p)
    if stat.S_ISLNK(st.st_mode): raise SystemExit(f"symlink refused: {p}")
    if stat.S_ISREG(st.st_mode): yield p; return
    for root, dirs, names in os.walk(p, followlinks=False):
        dirs.sort()
        for n in sorted(names):
            q = Path(root) / n
            if stat.S_ISREG(os.lstat(q).st_mode): yield q
found = collections.defaultdict(lambda: collections.defaultdict(set))
exact = collections.defaultdict(set)
read, nfiles = collections.Counter(), collections.Counter()
freq = collections.defaultdict(collections.Counter)  # label -> indexed line -> records containing it
def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for v in value.values(): yield from strings(v)
    elif isinstance(value, list):
        for v in value: yield from strings(v)
def match_text(label, text):
    # one record: its long lines feed containment, its whole normalised text the exact match
    hit = set()
    for l in text.splitlines():
        n = norm_line(l)
        if n and n in index: hit.add(n)
    for n in hit:
        freq[label][n] += 1
        for doc in index[n]: found[doc][label].add(n)
    if len(text) >= 100:
        d = by_norm.get(hashlib.sha256(WS.sub(" ", text).strip().encode()).hexdigest())
        if d: exact[d].add(label)
def parquet_strings(f, label):
    # Parquet shards (Hugging Face sources) are compressed: decode every string cell instead of
    # reading raw bytes, which would never match and would still count as "read".
    try:
        import pyarrow.parquet as pq
    except ImportError:
        refuse(f"pyarrow-needed-for-parquet:{label}")
    for batch in pq.ParquetFile(f).iter_batches(batch_size=512):
        for column in batch.columns:
            for value in strings(column.to_pylist()):
                read[label] += len(value.encode("utf-8", errors="replace"))
                match_text(label, value)
                if len(value) >= 100:
                    d = by_sha.get(hashlib.sha256(value.encode("utf-8", errors="replace")).hexdigest())
                    if d: exact[d].add(label)
for label, path in SOURCES:
    if not os.path.lexists(path): refuse(f"missing-source:{label}")
    for f in files(path):
        h = hashlib.sha256()
        block = []
        nfiles[label] += 1
        with open(f, "rb") as fh:
            magic = fh.read(8192)
        if magic[:4] == b"PAR1":
            parquet_strings(f, label)
            continue
        if b"\0" in magic and magic[:2] != b"\x1f\x8b":
            refuse(f"undecodable-binary-file:{label}:{f.name}")
        with (gzip.open(f, "rb") if magic[:2] == b"\x1f\x8b" else open(f, "rb")) as fh:
            for raw in fh:
                h.update(raw); read[label] += len(raw)
                t = raw.decode("utf-8", errors="replace")
                match_text(label, t)
                if t.lstrip().startswith(("{", "[")):
                    try:
                        record = json.loads(t)
                    except ValueError:
                        record = None
                    for value in strings(record):
                        if "\n" in value or len(value) >= 100: match_text(label, value)
                if len(block) < 4096: block.append(t)
        if h.hexdigest() in by_sha: exact[by_sha[h.hexdigest()]].add(label)
        whole = hashlib.sha256(WS.sub(" ", "".join(block)).strip().encode()).hexdigest()
        if whole in by_norm: exact[by_norm[whole]].add(label)
for label, _ in SOURCES:
    if nfiles[label] == 0 or read[label] == 0: refuse(f"empty-source:{label}")
OUT.mkdir(parents=True, exist_ok=True)
hits = set()
boiler = {label: smd_common | {n for n, c in freq[label].items() if c >= BOILERPLATE} for label, _ in SOURCES}
with open(OUT / "residual.tsv", "w") as fo:
    fo.write("doc_id\trole\tsource\tlong_lines\tboilerplate_lines\tlabel\tcontainment\texact\n")
    for doc in sorted(set(found) | set(exact)):
        for label in sorted(set(found[doc]) | exact[doc]):
            informative = doc_lines[doc] - boiler[label]
            shared = found[doc][label] - boiler[label]
            r = len(shared) / len(informative) if informative else 0.0
            bad = label in exact[doc] or (r >= 0.5 and len(informative) >= 8)
            if bad: hits.add(doc)
            fo.write(f"{doc}\t{prov[doc]['role']}\t{prov[doc]['source']}\t{len(doc_lines[doc])}\t"
                     f"{len(doc_lines[doc]) - len(informative)}\t{label}\t{r:.3f}\t{int(label in exact[doc])}\n")
summary = {"documents_checked": len(docs), "bytes_read": dict(read), "files_read": dict(nfiles),
           "collisions": collections.Counter(prov[d]["role"] + "|" + prov[d]["source"] for d in hits),
           "documents_with_any_shared_line": len(set(found) | set(exact)),
           "boilerplate_lines": {label: len(b) for label, b in boiler.items()}, "smd_common_lines": len(smd_common)}
(OUT / "residual-summary.json").write_text(json.dumps(summary, indent=1) + "\n")
print(json.dumps(summary, indent=1))
print(f"SMD1_SEEN_RESIDUAL verdict={'FOUND' if hits else 'CLEAN'} collisions={len(hits)}")
