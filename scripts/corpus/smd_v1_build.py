#!/usr/bin/env python3
"""SMD-1: build a multidisciplinary, licence-filtered FR+EN corpus in the
native SML TRAIN/DEV manifest format (``role\tpath\tbytes\tsha256\trights_review``).

The output is consumed unchanged by ``FrozenManifest::load``
(crates/sml-core/src/next_byte_eval.rs) and by
``sml-sparse-gradient-stream-fit``. Companion cohort metadata follows
``SML_COHORT_METADATA_V1`` (docs/SML-TUTOR-PROSPECTIVE-COHORT-METADATA.md).

Nothing here authorises training: rights labels are an *automated mapping*
of upstream per-document licence metadata and must be reviewed by the owner.
TEST is written outside the data root and must stay evaluator-only.

Usage:
    python3 -I scripts/corpus/smd_v1_build.py OUT_DIR [--scale 1.0] [--workers N]

Requirements: Python >= 3.11, numpy, pyarrow, curl on PATH, network access to
huggingface.co. Only the pinned dataset revisions below are read.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
import unicodedata
import zlib
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

SCHEMA = "SMD1_MULTIDISCIPLINE_V1"
HF = "https://huggingface.co/datasets"
MIN_DOC = 2048  # also satisfies the A5 roster lower bound
MAX_DOC = 256 * 1024  # A5 upper bound; stream-fit accepts up to 2 MiB
MAX_NATIVE_FILES = 100_000  # sml-sparse-gradient-stream-fit MAX_FILES
MIB = 1024 * 1024

LABEL_PD = "PUBLIC_DOMAIN_REVIEWED"
LABEL_CC0 = "CC0_REVIEWED"
LABEL_BY = "CC_BY_ATTRIBUTION_REVIEWED"
LABEL_ETALAB = "FR_OPEN_LICENSE_V2_ATTRIBUTION_REVIEWED"
LABEL_MIT = "MIT_ATTRIBUTION_REVIEWED"
LABEL_APACHE = "APACHE_2_0_ATTRIBUTION_REVIEWED"


# --------------------------------------------------------------------------
# Licence mapping. Anything not explicitly mapped is rejected (SA, NC, ND,
# "various", unknown, BSD, Unlicense...), because the native loader only
# accepts the seven reviewed labels.
# --------------------------------------------------------------------------
def label_common_pile(lic: str | None) -> str | None:
    if not lic:
        return None
    low = lic.lower()
    if any(x in low for x in ("share-alike", "sharealike", "non-commercial", "noncommercial", "no deriv", "noderiv")):
        return None
    if low.startswith("public domain"):
        return LABEL_PD
    if low.startswith("creative commons zero"):
        return LABEL_CC0
    if low.startswith("creative commons - attribution -"):
        return LABEL_BY
    return None


def label_pes2o(lic: str | None) -> str | None:
    return {"CCBY": LABEL_BY, "CC0": LABEL_CC0, "pd": LABEL_PD}.get(lic or "")


def label_stack(meta: dict) -> str | None:
    raw = meta.get("detected_licenses")
    try:
        lics = json.loads(raw.replace("'", '"')) if isinstance(raw, str) else list(raw or [])
    except (ValueError, AttributeError):
        return None
    if not lics:
        return None
    if all(x == "MIT" for x in lics):
        return LABEL_MIT
    if all(x == "Apache-2.0" for x in lics):
        return LABEL_APACHE
    return None


def label_common_corpus(lic: str | None) -> str | None:
    return {
        "Public Domain": LABEL_PD,
        "Publc Domain": LABEL_PD,
        "CC0": LABEL_CC0,
        "CC-By": LABEL_BY,
        "Licence ouverte": LABEL_ETALAB,
    }.get(lic or "")


# --------------------------------------------------------------------------
# Text hygiene
# --------------------------------------------------------------------------
_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\u2028\u2029\ufeff\ufffd]")
_WS = re.compile(r"\s+")
_WORD = re.compile(r"[^\W\d_]+", re.UNICODE)
_BLANKS = re.compile(r"\n{3,}")
_BR = re.compile(r"<br\s*/?>", re.I)
_TAG = re.compile(r"</?(?:p|i|b|u|em|strong|sup|sub|div|span|font|center|small|big)(?:\s[^<>]*)?>", re.I)

FR_SW = frozenset("le la les des et est une un du dans que qui pour pas sur au aux avec ce il elle sont par plus ne se en de".split())
EN_SW = frozenset("the and of to is in that for it with as was on are be by this which from or an at not have".split())


def clean(text: str, prose: bool = True) -> str:
    if prose:
        text = _TAG.sub("", _BR.sub("\n", text))
    text = unicodedata.normalize("NFC", text.replace("\r\n", "\n").replace("\r", "\n"))
    text = _CTRL.sub("", text)
    text = "\n".join(line.rstrip() for line in text.split("\n"))
    return _BLANKS.sub("\n\n", text).strip() + "\n"


def normalized(text: str) -> str:
    return _WS.sub(" ", unicodedata.normalize("NFKC", text).casefold()).strip()


def lang_scores(text: str) -> tuple[int, int, list[str]]:
    words = [w.lower() for w in _WORD.findall(text[:20000])]
    fr = sum(w in FR_SW for w in words)
    en = sum(w in EN_SW for w in words)
    return fr, en, words


def prose_ok(text: str, lang: str) -> bool:
    """Language agreement + cheap OCR / boilerplate screen for prose."""
    fr, en, words = lang_scores(text)
    if len(words) < 200:
        return False
    if lang == "fr" and not (fr > 1.5 * en and fr >= 0.08 * len(words)):
        return False
    if lang == "en" and not (en > 1.5 * fr and en >= 0.06 * len(words)):
        return False
    sample = text[:20000]
    nonspace = sum(not c.isspace() for c in sample)
    alpha = sum(c.isalpha() for c in sample)
    if nonspace == 0 or alpha / nonspace < 0.70:
        return False
    singles = sum(len(w) == 1 for w in words) / len(words)
    mean = sum(map(len, words)) / len(words)
    return singles <= 0.20 and 3.0 <= mean <= 9.0


def code_ok(text: str) -> bool:
    lines = text.split("\n")
    if len(lines) < 20:
        return False
    longest = max(map(len, lines))
    return longest <= 1000 and "\x00" not in text


def chunks(text: str) -> list[str]:
    """Split at paragraph / line boundaries into UTF-8 pieces <= MAX_DOC bytes."""
    data = text.encode()
    if len(data) <= MAX_DOC:
        return [text]
    out, start = [], 0
    while start < len(data):
        end = min(start + MAX_DOC, len(data))
        if end < len(data):
            cut = data.rfind(b"\n\n", start + MAX_DOC // 2, end)
            if cut < 0:
                cut = data.rfind(b"\n", start + MAX_DOC // 2, end)
            if cut < 0:
                cut = end
                while cut > start and (data[cut] & 0xC0) == 0x80:
                    cut -= 1
            end = cut + (1 if data[cut:cut + 1] == b"\n" else 0)
        piece = data[start:end].decode()
        if len(piece.encode()) < MIN_DOC and out:
            merged = out[-1] + piece
            if len(merged.encode()) <= MAX_DOC:
                out[-1] = merged
        else:
            out.append(piece)
        start = end
    return [p if p.endswith("\n") else p + "\n" for p in out]


def slug(value: str | None) -> str:
    if not value:
        return ""
    s = unicodedata.normalize("NFKD", str(value)).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z0-9]+", " ", s).strip()


def first_author(value) -> str:
    if isinstance(value, list):
        value = value[0] if value else ""
    s = str(value or "")
    s = re.split(r"\s*(?:;|\||,\s+and\s+|\band\b|&)\s*", s)[0]
    s = slug(s)
    return "" if s in ("", "none", "unknown", "anonymous", "various") else s


def key(prefix: str, raw: str) -> str:
    return f"{prefix}-{hashlib.sha256(raw.encode()).hexdigest()[:24]}"


# --------------------------------------------------------------------------
# Sources
# --------------------------------------------------------------------------
@dataclass
class Source:
    name: str
    repo: str
    rev: str
    files: list[str]
    budget_mib: float
    max_files: int
    lang: str
    kind: str = "jsonl"  # jsonl | parquet
    merge_work: bool = False
    code: bool = False
    used_bytes: int = 0
    used_files: int = 0
    seen: Counter = field(default_factory=Counter)


CP = "common-pile"
SOURCES = [
    Source("arxiv", f"{CP}/arxiv_papers_filtered", "033cf7f53f9b348deec868c1a5a48484f3ee9e52",
           ["arxiv-papers-0000.json.gz", "arxiv-papers-0001.json.gz"], 360, 11000, "en"),
    Source("pubmed", f"{CP}/pubmed_filtered", "c156f0569a92d8f2edc33cebe1f72f7d3e1cae84",
           ["licensed_pubmed-0000.json.gz"], 260, 12000, "en"),
    Source("pes2o", f"{CP}/peS2o_filtered", "297747513bfb0ff1fbf61ddad3b03319d0f04597",
           ["peS2o-0000.json.gz"], 200, 7000, "en"),
    Source("doab", f"{CP}/doab_filtered", "defb24ca72ef6aba6ce0228b669eec06dcfbffbc",
           ["doab-0000.json.gz"], 220, 3000, "en", merge_work=True),
    Source("libretexts", f"{CP}/libretexts_filtered", "70388bca52b4a93515e14b1d56618fd7944988fd",
           ["libretexts-0000.json.gz"], 220, 4000, "en", merge_work=True),
    Source("pressbooks", f"{CP}/pressbooks_filtered", "1a1d3b50d77f834370f8eb4c0d174668dd1676bb",
           ["pressbooks-0000.json.gz"], 140, 3000, "en", merge_work=True),
    Source("oercommons", f"{CP}/oercommons_filtered", "506b6159dadcbc0dc67611cea024eedb04232fb2",
           ["oercommons-0000.json.gz"], 40, 4000, "en"),
    Source("gutenberg", f"{CP}/project_gutenberg_filtered", "3cdf6879c807f4e4e063f2ceb23bc268d8c29ab7",
           ["project_gutenberg-dolma-0000.json.gz"], 200, 2000, "en"),
    Source("caselaw", f"{CP}/caselaw_access_project_filtered", "50e1961a5ed8fdddcee64c9e66e1338de8953b63",
           ["CAP-Dolma-0000.json.gz"], 90, 6000, "en"),
    Source("usgpo", f"{CP}/usgpo_filtered", "b150cc22211de4d57f1b7f570097a00e65042424",
           ["usgpo-0000.json.gz"], 70, 4000, "en"),
    Source("regulations", f"{CP}/regulations_filtered", "3327364490dfc7929009226ad667eceb2441d93a",
           ["regulations-0000.json.gz"], 30, 2500, "en"),
    Source("news", f"{CP}/news_filtered", "59aaa8f104e189e6fb8033f0ed319c5c343a03b1",
           ["news-dolma-0000.json.gz"], 50, 4000, "en"),
    Source("bhl", f"{CP}/biodiversity_heritage_library_filtered", "0486ed637d0d7aaff264bc77fe21a7444e0215cd",
           ["biodiversity-heritage-library-0000.json.gz"], 30, 3000, "en"),
    Source("code-rust", f"{CP}/stackv2_edu_filtered", "c354dbe88469a1153e97c6a63ac50591849654de",
           ["stack-edu-0086.json.gz", "stack-edu-0087.json.gz"], 70, 6000, "code", code=True),
    Source("code-python", f"{CP}/stackv2_edu_filtered", "c354dbe88469a1153e97c6a63ac50591849654de",
           ["stack-edu-0080.json.gz"], 40, 3500, "code", code=True),
    Source("code-c", f"{CP}/stackv2_edu_filtered", "c354dbe88469a1153e97c6a63ac50591849654de",
           ["stack-edu-0018.json.gz"], 25, 2000, "code", code=True),
    Source("commoncorpus-fr", "PleIAs/common_corpus", "41a168bb09f9f77ab1161c1ad2dd6c82b0172d0b",
           [f"common_corpus_{d}/subset_100_{i}.parquet" for i in (1, 2, 3) for d in range(1, 11)],
           900, 22000, "fr", kind="parquet"),
]

LIBRE = {"math": "mathematiques", "stats": "mathematiques", "phys": "physique", "chem": "chimie",
         "bio": "biologie", "med": "medecine", "geo": "sciences-terre", "eng": "ingenierie",
         "socialsci": "sciences-sociales", "human": "humanites", "biz": "economie-gestion",
         "workforce": "formation-pro"}
CC_FR = {"French Open Data": "administration-fr", "Eurlex": "droit-ue", "Eurovoc": "droit-ue",
         "VoxPopuli": "debats-parlementaires", "French-PD-Newspapers": "presse-patrimoniale",
         "BNL Newspapers (1841-1879)": "presse-patrimoniale", "US-PD-Newspapers": "presse-patrimoniale",
         "German-PD-Newspapers": "presse-patrimoniale"}


def pes2o_discipline(fields) -> str:
    f = " ".join(fields or []).lower()
    for needle, name in (("medicine", "medecine"), ("biology", "biologie"), ("physics", "physique"),
                         ("chemistry", "chimie"), ("computer", "informatique"), ("mathematic", "mathematiques"),
                         ("engineering", "ingenierie"), ("environment", "sciences-terre"), ("geology", "sciences-terre"),
                         ("psychology", "sciences-sociales"), ("sociology", "sciences-sociales"),
                         ("economics", "economie-gestion"), ("business", "economie-gestion"),
                         ("education", "education"), ("agricultur", "agronomie"), ("material", "ingenierie")):
        if needle in f:
            return name
    return "sciences-pluridisciplinaires"


def describe(src: Source, rec: dict) -> dict | None:
    """Return a normalised record or None. Keys: text, lang, label, discipline,
    work, family, author, url, title, licence."""
    m = rec.get("metadata") or {}
    text = rec.get("text") or ""
    url = str(m.get("url") or rec.get("id") or "")
    n = src.name
    if n == "pes2o":
        label, lic = label_pes2o(m.get("oa_license")), m.get("oa_license")
    elif src.code:
        label, lic = label_stack(m), m.get("detected_licenses")
    else:
        label, lic = label_common_pile(m.get("license")), m.get("license")
    if label is None:
        return None
    author = first_author(m.get("authors") or m.get("author") or m.get("submitter"))
    title = str(m.get("title") or "")
    work = url
    if n == "arxiv":
        family, discipline = "arxiv-submitter:" + (slug(m.get("submitter")) or url), "sciences-exactes"
    elif n == "pubmed":
        family, discipline = "journal:" + (slug(m.get("journal")) or url), "biomedecine"
    elif n == "pes2o":
        family = "pes2o-venue:" + url
        discipline = pes2o_discipline(m.get("s2fieldsofstudy"))
        work = str(m.get("sha1") or url)
    elif n == "doab":
        work = str(m.get("book_id") or title or url)
        family, discipline = "publisher:" + (slug(m.get("publisher")) or work), "livres-academiques"
    elif n == "libretexts":
        work = str(m.get("book_url") or url)
        sub = re.match(r"https?://([a-z]+)\.libretexts", url)
        family, discipline = "book:" + work, LIBRE.get(sub.group(1) if sub else "", "manuels")
    elif n == "pressbooks":
        work = str(m.get("book_url") or url)
        family = "book:" + work
        subject = slug(m.get("subject"))
        discipline = "education" if (not subject or "education" in subject or "learning" in subject) else "manuels-ouverts"
    elif n == "oercommons":
        family, discipline = "oer:" + url, "education"
    elif n == "gutenberg":
        work = title or url
        family, discipline = "gutenberg-work:" + work, "litterature"
        lang = str(m.get("language") or "en")
        if lang not in ("en", "English", "['en']"):
            return None
    elif n == "caselaw":
        family, discipline = "cap:" + re.sub(r"/[^/]*$", "", url), "droit"
    elif n in ("usgpo", "regulations"):
        family, discipline = f"{n}:" + re.sub(r"[-/][^-/]*$", "", url), "administration-us"
    elif n == "news":
        dom = re.match(r"https?://([^/]+)", url)
        family, discipline = "site:" + (dom.group(1) if dom else url), "actualite"
    elif n == "bhl":
        family, discipline = "bhl-item:" + url, "biodiversite"
    elif src.code:
        repo = str(m.get("repo_name") or url)
        work, family, discipline = repo, "repo:" + repo, "informatique-" + n.split("-", 1)[1]
        author = slug(repo.split("/")[0])
    else:
        return None
    return dict(text=text, lang=src.lang, label=label, licence=str(lic), discipline=discipline,
                work=work, family=family, author=author, url=url, title=title)


def describe_cc(row: dict) -> dict | None:
    if row.get("language") != "French":
        return None
    label = label_common_corpus(row.get("license"))
    if label is None:
        return None
    col = row.get("collection") or ""
    ident = str(row.get("identifier") or "")
    work = re.sub(r"_\d+$", "", ident)
    creator = row.get("creator")
    creator = None if str(creator) in ("None", "") else str(creator)
    title = str(row.get("title") or "")
    discipline = CC_FR.get(col, "patrimoine-livres")
    if col == "French Open Data":
        family = "fr-open-data:" + slug(creator or work)
    elif "Newspapers" in col:
        family = "newspaper:" + slug(title or work)
    elif col == "VoxPopuli":
        family = "voxpopuli:" + work.split("-")[0]
    elif col in ("Eurlex", "Eurovoc"):
        family = col.lower() + ":" + work.split("/")[0]
    else:
        family = "work:" + work
    author = first_author(creator) if col not in ("French Open Data", "VoxPopuli") else ""
    return dict(text=row.get("text") or "", lang="fr", label=label, licence=str(row.get("license")),
                discipline=discipline, work=work, family=f"{col}|{family}", author=author,
                url=ident, title=title)


# --------------------------------------------------------------------------
# Readers
# --------------------------------------------------------------------------
def iter_jsonl(src: Source, path: str):
    url = f"{HF}/{src.repo}/resolve/{src.rev}/{path}"
    proc = subprocess.Popen(["curl", "-sSfL", "--retry", "8", "--retry-delay", "10", url], stdout=subprocess.PIPE)
    try:
        with gzip.open(proc.stdout, "rt", encoding="utf-8") as fh:
            for line in fh:
                yield json.loads(line)
    except (EOFError, OSError, json.JSONDecodeError) as err:  # truncated stream
        print(f"  [warn] {src.name}/{path}: stream ended early ({err})", file=sys.stderr)
    finally:
        proc.kill()
        proc.wait()


def iter_parquet(src: Source, path: str, cache: Path):
    import pyarrow.parquet as pq

    local = cache / path.replace("/", "__")
    if not local.exists():
        tmp = local.with_suffix(".part")
        done = subprocess.run(["curl", "-sSfL", "--retry", "8", "--retry-delay", "10", "-o", str(tmp),
                               f"{HF}/{src.repo}/resolve/{src.rev}/{path}"]).returncode == 0
        if not done:  # rate limit or network: skip this shard, keep the run alive
            print(f"  [warn] {src.name}/{path}: download failed, shard skipped", file=sys.stderr)
            tmp.unlink(missing_ok=True)
            return
        tmp.rename(local)
    pf = pq.ParquetFile(local)
    cols = ["identifier", "collection", "license", "language", "creator", "title", "text"]
    try:
        for batch in pf.iter_batches(batch_size=2048, columns=cols):
            for row in batch.to_pylist():
                yield row
    finally:
        local.unlink(missing_ok=True)  # keep the session disk bounded


# --------------------------------------------------------------------------
# Near-duplicate grouping: MinHash over word 5-shingles, LSH 8 bands x 4 rows
# --------------------------------------------------------------------------
P = np.uint64((1 << 61) - 1)
RNG = np.random.default_rng(20261224)
PERM_A = RNG.integers(1, 1 << 31, size=32, dtype=np.uint64)
PERM_B = RNG.integers(0, 1 << 31, size=32, dtype=np.uint64)


def minhash(norm: str) -> bytes:
    words = norm[:30000].split()
    if len(words) < 5:
        words = words + ["_"] * (5 - len(words))
    sh = np.fromiter((zlib.crc32(" ".join(words[i:i + 5]).encode()) for i in range(len(words) - 4)),
                     dtype=np.uint64)
    sig = ((sh[None, :] * PERM_A[:, None] + PERM_B[:, None]) % P).min(axis=1)
    return sig.astype(np.uint64).tobytes()


class DSU:
    def __init__(self):
        self.p: dict = {}

    def find(self, x):
        p = self.p
        p.setdefault(x, x)
        root = x
        while p[root] != root:
            root = p[root]
        while p[x] != root:
            p[x], x = root, p[x]
        return root

    def union(self, a, b):
        ra, rb = self.find(a), self.find(b)
        if ra != rb:
            if ra > rb:
                ra, rb = rb, ra
            self.p[rb] = ra


# --------------------------------------------------------------------------
# Main pipeline
# --------------------------------------------------------------------------
def collect(out: Path, scale: float) -> list[dict]:
    stage = out / "stage"
    cache = out / "cache"
    stage.mkdir(parents=True, exist_ok=True)
    cache.mkdir(exist_ok=True)
    docs: list[dict] = []
    seen_content: set[str] = set()
    seen_norm: set[str] = set()
    rejects = Counter()

    def emit(src: Source, d: dict, text: str):
        for idx, piece in enumerate(chunks(text)):
            data = piece.encode()
            if len(data) < MIN_DOC:
                rejects[f"{src.name}:short"] += 1
                continue
            sha = hashlib.sha256(data).hexdigest()
            norm = normalized(piece)
            nsha = hashlib.sha256(norm.encode()).hexdigest()
            if sha in seen_content or nsha in seen_norm:
                rejects[f"{src.name}:duplicate"] += 1
                continue
            if src.used_bytes >= src.budget_mib * scale * MIB or src.used_files >= src.max_files * scale:
                return False
            seen_content.add(sha)
            seen_norm.add(nsha)
            (stage / f"{sha}.txt").write_bytes(data)
            docs.append(dict(sha=sha, nsha=nsha, bytes=len(data), mh=minhash(norm), source=src.name,
                             repo=src.repo, rev=src.rev, lang=d["lang"], label=d["label"],
                             licence=d["licence"], discipline=d["discipline"], work=d["work"],
                             family=d["family"], author=d["author"] or "", url=d["url"],
                             title=d["title"][:300], chunk=idx, sections=d.get("sections") or []))
            src.used_bytes += len(data)
            src.used_files += 1
        return True

    for src in SOURCES:
        t0 = time.time()
        full = lambda: src.used_bytes >= src.budget_mib * scale * MIB or src.used_files >= src.max_files * scale
        for path in src.files:
            if full():
                break
            rows = iter_parquet(src, path, cache) if src.kind == "parquet" else iter_jsonl(src, path)
            buf_key, buf, buf_meta, buf_sections = None, [], None, []

            def flush():
                nonlocal buf, buf_meta, buf_sections
                if buf:
                    joined = "\n\n".join(buf) + "\n"
                    meta, sections = buf_meta, buf_sections
                    buf, buf_meta, buf_sections = [], None, []
                    if not prose_ok(joined, meta["lang"]):
                        rejects[f"{src.name}:quality"] += 1
                        return True
                    return emit(src, dict(meta, sections=sections), joined)
                return True

            for rec in rows:
                d = describe_cc(rec) if src.kind == "parquet" else describe(src, rec)
                if d is None:
                    rejects[f"{src.name}:licence_or_lang"] += 1
                    continue
                text = clean(d["text"], prose=not src.code)
                if src.code:
                    good = code_ok(text)
                elif src.merge_work:
                    good = len(text) >= 64
                else:
                    good = prose_ok(text, d["lang"])
                if not good:
                    rejects[f"{src.name}:quality"] += 1
                    continue
                if src.merge_work:
                    # One document = consecutive sections of one work under ONE
                    # rights label; every section's attribution is kept.
                    key_now = (d["work"], d["label"])
                    if key_now != buf_key or sum(len(x) for x in buf) >= MAX_DOC:
                        if not flush():
                            break
                        buf_key = key_now
                    if buf_meta is None:
                        buf_meta = d
                    buf_sections.append({k: d[k] for k in ("url", "author", "title", "licence")})
                    buf.append(text.rstrip("\n"))
                    continue
                if src.code:
                    head = f"// {d['work']}: {rec.get('metadata', {}).get('path', '')}\n"
                    text = head + text
                if not emit(src, d, text) or full():
                    break
            if src.merge_work:
                flush()
            rows.close()
        print(f"[{src.name}] {src.used_files} docs, {src.used_bytes / MIB:.1f} MiB in {time.time() - t0:.0f}s",
              file=sys.stderr, flush=True)
    (out / "rejects.json").write_text(json.dumps(dict(sorted(rejects.items())), indent=1))
    return docs


def group(docs: list[dict]) -> None:
    dsu = DSU()
    # near-duplicate components via LSH buckets
    nd = DSU()
    buckets: dict = {}
    for i, d in enumerate(docs):
        sig = np.frombuffer(d["mh"], dtype=np.uint64)
        for b in range(8):
            k = (b, sig[b * 4:(b + 1) * 4].tobytes())
            if k in buckets:
                nd.union(buckets[k], i)
            else:
                buckets[k] = i
    for i, d in enumerate(docs):
        d["nd"] = key("nd", docs[nd.find(i)]["sha"])
        # Code subsets share one namespace so a repository or owner seen in
        # several languages keeps a single identity (whole-repo isolation).
        space = "code" if d["source"].startswith("code-") else d["source"]
        d["family_id"] = key("sf", space + "|" + d["family"])
        d["author_id"] = key("au", space + "|" + (d["author"] or "work:" + d["work"]))
        d["doc_id"] = "smd1-" + d["sha"][:40]
        for k in ("family_id", "author_id", "nd"):
            dsu.union(("doc", i), (k, d[k]))
    comps: dict = defaultdict(list)
    for i in range(len(docs)):
        comps[dsu.find(("doc", i))].append(i)
    for members in comps.values():
        cid = min(docs[i]["sha"] for i in members)
        size = sum(docs[i]["bytes"] for i in members)
        for i in members:
            docs[i]["comp"] = cid
            docs[i]["comp_bytes"] = size
            docs[i]["comp_n"] = len(members)


def assign(docs: list[dict], dev_mib: float, test_mib: float) -> None:
    total = sum(d["bytes"] for d in docs)
    by_disc = Counter()
    for d in docs:
        by_disc[d["discipline"]] += d["bytes"]
    quota = {k: (v / total * dev_mib * MIB, v / total * test_mib * MIB) for k, v in by_disc.items()}
    got = defaultdict(lambda: [0, 0])
    comps: dict = defaultdict(list)
    for i, d in enumerate(docs):
        comps[d["comp"]].append(i)
    order = sorted(comps, key=lambda c: hashlib.sha256(("split|" + c).encode()).hexdigest())
    for c in order:
        members = comps[c]
        size = docs[members[0]]["comp_bytes"]
        disc = docs[members[0]]["discipline"]
        role = "TRAIN"
        # Large components (a whole family/library) stay in TRAIN.
        if size <= 2 * MIB:
            dq, tq = quota[disc]
            if got[disc][0] + size <= dq * 1.15:
                role = "DEV"
                got[disc][0] += size
            elif got[disc][1] + size <= tq * 1.15:
                role = "TEST"
                got[disc][1] += size
        for i in members:
            docs[i]["role"] = role


def write(out: Path, docs: list[dict]) -> dict:
    data = out / "data"
    test_dir = out / "evaluator-only-test"
    for p in (data / "train", data / "dev", test_dir / "docs", out / "cohort"):
        p.mkdir(parents=True, exist_ok=True)
    stage = out / "stage"
    train_order = sorted((d for d in docs if d["role"] == "TRAIN"),
                         key=lambda d: hashlib.sha256(("order|" + d["sha"]).encode()).hexdigest())
    dev = sorted((d for d in docs if d["role"] == "DEV"), key=lambda d: d["doc_id"])
    test = sorted((d for d in docs if d["role"] == "TEST"), key=lambda d: d["doc_id"])
    if len(train_order) + len(dev) > MAX_NATIVE_FILES:
        raise SystemExit("too many native files for sml-sparse-gradient-stream-fit")
    lines = ["role\tpath\tbytes\tsha256\trights_review"]
    for role, group_ in (("TRAIN", train_order), ("DEV", dev)):
        for d in group_:
            rel = f"{role.lower()}/{d['doc_id']}.txt"
            shutil.move(stage / f"{d['sha']}.txt", data / rel)
            lines.append(f"{role}\t{rel}\t{d['bytes']}\t{d['sha']}\t{d['label']}")
    for d in test:
        shutil.move(stage / f"{d['sha']}.txt", test_dir / "docs" / f"{d['doc_id']}.txt")
    native = ("\n".join(lines) + "\n").encode()
    (out / "native-manifest.tsv").write_bytes(native)

    policy = (
        f"{SCHEMA}\n"
        "Grouping keys: document, source_family, author_group, content_sha256, normalized_sha256 "
        "(NFKC+casefold+whitespace), near_duplicate_group (MinHash 32 perm, word 5-shingles, LSH 8x4).\n"
        "Connected components over all keys are assigned whole to one split. Components > 2 MiB stay TRAIN.\n"
        "Rights labels are an automated mapping of upstream per-document licence metadata; owner review required.\n"
        "TEST is evaluator-only and is never listed in the native manifest. SEEN must be supplied by the owner.\n"
    ).encode()
    (out / "cohort" / "POLICY.txt").write_bytes(policy)
    policy_sha = hashlib.sha256(policy).hexdigest()
    cols = "document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes"
    pins = {}
    for role, group_ in (("TRAIN", train_order), ("DEV", dev), ("TEST", test)):
        rows = sorted(group_, key=lambda d: d["doc_id"].encode())
        body = f"SML_COHORT_METADATA_V1\t{role}\t{policy_sha}\n{cols}\n" + "".join(
            f"{d['doc_id']}\t{d['family_id']}\t{d['author_id']}\t{d['sha']}\t{d['nsha']}\t{d['nd']}\t{d['label']}\t{d['bytes']}\n"
            for d in rows)
        (out / "cohort" / f"{role}.tsv").write_text(body)
        pins[role] = hashlib.sha256(body.encode()).hexdigest()

    with gzip.open(out / "provenance.jsonl.gz", "wt", encoding="utf-8") as fh:
        for d in sorted(docs, key=lambda d: d["doc_id"]):
            rec = {k: d[k] for k in ("doc_id", "role", "sha", "bytes", "lang", "discipline", "source", "repo", "rev",
                                     "licence", "label", "url", "title", "author", "work", "chunk",
                                     "family_id", "author_id", "nd")}
            if d["sections"]:
                rec["sections"] = d["sections"]
            fh.write(json.dumps(rec, ensure_ascii=False) + "\n")

    def tally(sel):
        c = defaultdict(lambda: [0, 0])
        for d in sel:
            c[d][0] += 1
        return c

    stats = {"schema": SCHEMA, "native_manifest_sha256": hashlib.sha256(native).hexdigest(),
             "policy_sha256": policy_sha, "cohort_pins": pins, "roles": {}, "by_discipline": {},
             "by_source": {}, "by_lang": {}, "by_label": {}}
    for d in docs:
        for k, v in (("roles", d["role"]), ("by_discipline", d["discipline"]), ("by_source", d["source"]),
                     ("by_lang", d["lang"]), ("by_label", d["label"])):
            slot = stats[k].setdefault(v, {"docs": 0, "bytes": 0})
            slot["docs"] += 1
            slot["bytes"] += d["bytes"]
    (out / "stats.json").write_text(json.dumps(stats, indent=1, sort_keys=True))
    return stats


def subset_manifests(out: Path) -> dict:
    """Nested TRAIN prefixes (same DEV) for scaling curves: 64 MiB, 512 MiB, 1 GiB.
    The full manifest stays native-manifest.tsv. Each prefix contains the previous one."""
    header, *rows = (out / "native-manifest.tsv").read_text().splitlines()
    train = [r for r in rows if r.startswith("TRAIN\t")]
    dev = [r for r in rows if r.startswith("DEV\t")]
    pins = {}
    for name, target in (("064mib", 64), ("512mib", 512), ("1gib", 1024)):
        acc, cut = 0, 0
        for cut, row in enumerate(train, 1):
            acc += int(row.split("\t")[2])
            if acc >= target * MIB:
                break
        if acc < target * MIB:
            continue
        body = ("\n".join([header, *train[:cut], *dev]) + "\n").encode()
        path = out / f"native-manifest-{name}.tsv"
        path.write_bytes(body)
        pins[path.name] = {"sha256": hashlib.sha256(body).hexdigest(), "train_files": cut, "train_bytes": acc}
    (out / "subsets.json").write_text(json.dumps(pins, indent=1, sort_keys=True))
    return pins


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("--scale", type=float, default=1.0, help="multiply every source budget")
    ap.add_argument("--dev-mib", type=float, default=48)
    ap.add_argument("--test-mib", type=float, default=48)
    ap.add_argument("--subsets-only", action="store_true", help="only (re)write nested subset manifests")
    a = ap.parse_args()
    if a.subsets_only:
        print(json.dumps(subset_manifests(a.out), indent=1))
        return
    if a.out.exists() and any(a.out.iterdir()):
        raise SystemExit("OUT_DIR must be new or empty")
    a.out.mkdir(parents=True, exist_ok=True)
    docs = collect(a.out, a.scale)
    group(docs)
    assign(docs, a.dev_mib, a.test_mib)
    stats = write(a.out, docs)
    subset_manifests(a.out)
    shutil.rmtree(a.out / "stage", ignore_errors=True)
    shutil.rmtree(a.out / "cache", ignore_errors=True)
    print(json.dumps({k: stats[k] for k in ("roles", "by_lang", "native_manifest_sha256")}, indent=1))


if __name__ == "__main__":
    main()
