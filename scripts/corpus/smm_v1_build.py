#!/usr/bin/env python3
"""SMM-1: build a corpus on metacognition, reflection and related subjects
(learning sciences, cognitive psychology, critical thinking and logic,
epistemology and philosophy of mind, judgement and decision under
uncertainty, cognitive neuroscience, scientific method, ethics and
deliberation, machine reasoning) in the native SML TRAIN/DEV manifest
format (``role\tpath\tbytes\tsha256\trights_review``).

It reuses the SMD-1 builder (``smd_v1_build.py``) for licence mapping, text
hygiene, chunking, near-duplicate grouping, cohort metadata, split assignment
and manifest writing. What it adds:

* topical selection: a bilingual weighted lexicon scores every candidate; a
  document is kept only above a per-source threshold, and its discipline is
  the lexicon group with the most hits;
* parallel shard scanning (one process per shard), merged in a fixed order so
  the output does not depend on scheduling;
* exclusion of every SMD-1 document (content hash, normalized hash and, for the
  same source, the same work), so SMD-1 and SMM-1 can be combined without one
  corpus's DEV or TEST leaking into the other's TRAIN;
* an n-gram contamination report against local evaluation files.

Nothing here authorises training: rights labels are an *automated mapping*
of upstream per-document licence metadata and must be reviewed by the owner.
TEST is written outside the data root and must stay evaluator-only.

Usage:
    python3 -I scripts/corpus/smm_v1_build.py OUT_DIR --smd1 SMD1_DIR \
        [--workers 4] [--scale 1.0] [--eval FILE ...]

SMD1_DIR holds the SMD-1 ``provenance.jsonl.gz`` and ``cohort/*.tsv``.
Requirements as for SMD-1: Python >= 3.11, numpy, pyarrow, curl, network
access to huggingface.co. Only the pinned dataset revisions below are read.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import re
import shutil
import subprocess
import sys
import time
import zlib
from collections import Counter
from concurrent.futures import ProcessPoolExecutor, as_completed
from dataclasses import dataclass
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import smd_v1_build as smd  # noqa: E402

SCHEMA = "SMM1_METACOGNITION_V1"
MIB = smd.MIB

# --------------------------------------------------------------------------
# Topical lexicon. Each group lists regular expressions matched on lower-case
# text; ``core`` hits weigh 3, the others 1. A group's hits decide the
# discipline; the weighted density per 1,000 words decides admission.
# --------------------------------------------------------------------------
GROUPS: dict[str, dict[str, list[str]]] = {
    "metacognition-autoregulation": {
        "core": [r"meta-?cogniti\w*", r"m[ée]ta-?cogniti\w*", r"self-regulat\w*", r"auto-?r[ée]gulation\w*",
                 r"self-monitor\w*", r"metamemor\w*", r"m[ée]tam[ée]moire", r"feelings? of knowing",
                 r"sentiment de savoir", r"judgments? of learning", r"confidence judgments?",
                 r"jugements? de confiance", r"self-assess\w*", r"auto-?[ée]valuation\w*", r"self-explanation\w*",
                 r"apprendre [àa] apprendre", r"learning to learn", r"error monitoring", r"self-efficacy",
                 r"sentiment d'efficacit[ée] personnelle"],
        "assoc": [r"monitoring", r"calibration", r"confidence", r"planning", r"strateg(?:y|ies)",
                  r"strat[ée]gies?", r"contr[ôo]le ex[ée]cutif", r"executive functions?"],
    },
    "reflexion-introspection": {
        "core": [r"introspecti\w*", r"self-reflecti\w*", r"reflective (?:practice|thinking|journal\w*|learning)",
                 r"r[ée]flexivit[ée]", r"pratique r[ée]flexive", r"self-knowledge", r"self-awareness",
                 r"connaissance de soi", r"conscience de soi", r"examen de conscience",
                 r"thinking about (?:one's own )?thinking", r"retour r[ée]flexif"],
        "assoc": [r"reflect(?:ion|ions|ive|ing)", r"r[ée]flexions?", r"r[ée]fl[ée]chir", r"m[ée]ditations?",
                  r"meditations?", r"contemplat\w*"],
    },
    "pensee-critique-logique": {
        "core": [r"critical thinking", r"pens[ée]e critique", r"esprit critique", r"fallac(?:y|ies)",
                 r"sophismes?", r"syllogism\w*", r"syllogismes?", r"argumentation"],
        "assoc": [r"arguments?", r"logic(?:al)?", r"logique", r"inferences?", r"inf[ée]rences?",
                  r"premises?", r"pr[ée]misses?", r"deduct\w*", r"d[ée]duct\w*", r"induct\w*", r"rhetori\w*",
                  r"rh[ée]torique", r"validity", r"reasoning", r"raisonnements?"],
    },
    "epistemologie-esprit": {
        "core": [r"epistemolog\w*", r"[ée]pist[ée]molog\w*", r"philosophy of mind", r"philosophie de l'esprit",
                 r"theory of mind", r"th[ée]orie de l'esprit", r"consciousness", r"justified true belief"],
        "assoc": [r"knowledge", r"beliefs?", r"justification", r"croyances?", r"certitudes?", r"certainty",
                  r"doubt", r"doute", r"entendement", r"understanding", r"conscience", r"v[ée]rit[ée]", r"truth",
                  r"mind", r"esprit", r"mental", r"idées?", r"ideas?", r"raison", r"pens[ée]es?", r"penser",
                  r"volont[ée]", r"[âa]me", r"facult[ée]s", r"philosoph\w*", r"intelligence"],
    },
    "psychologie-cognitive": {
        "core": [r"cognitive psycholog\w*", r"psychologie cognitive", r"working memory", r"m[ée]moire de travail",
                 r"cognitive load", r"charge cognitive", r"cognitive control"],
        "assoc": [r"cogniti(?:on|ve)", r"memory", r"m[ée]moire", r"attention", r"perception", r"recall",
                  r"psycholog\w*", r"rappel", r"encoding", r"retrieval"],
    },
    "apprentissage-education": {
        "core": [r"learning strateg\w*", r"strat[ée]gies d'apprentissage", r"formative assessment",
                 r"[ée]valuation formative", r"self-directed learning", r"deep learning approach",
                 r"study strateg\w*", r"retrieval practice", r"spaced (?:practice|repetition)"],
        "assoc": [r"learners?", r"students?", r"pupils?", r"teach\w*", r"pedagog\w*", r"p[ée]dagog\w*",
                  r"[ée]l[èe]ves?", r"apprentissages?", r"enseign\w*", r"classroom", r"instruction\w*",
                  r"feedback"],
    },
    "decision-incertitude": {
        "core": [r"cognitive bias\w*", r"biais cognitifs?", r"decision[- ]making", r"prise de d[ée]cision",
                 r"heuristics and biases", r"overconfidence", r"surconfiance", r"bounded rationality",
                 r"rationalit[ée] limit[ée]e"],
        "assoc": [r"decisions?", r"d[ée]cisions?", r"heuristic\w*", r"heuristiques?", r"bias(?:es)?",
                  r"biais", r"uncertainty", r"incertitudes?", r"judg(?:e)?ments?", r"jugements?", r"risk",
                  r"probabilit\w*"],
    },
    "neurosciences-cognitives": {
        "core": [r"prefrontal", r"pr[ée]frontal\w*", r"error-related negativity", r"anterior cingulate",
                 r"cingulaire ant[ée]rieur", r"cognitive neuroscience", r"neurosciences? cognitives?"],
        "assoc": [r"cortex", r"fmri", r"irmf", r"eeg", r"neural", r"neuronal\w*", r"brain", r"cerveau"],
    },
    "methode-scientifique": {
        "core": [r"scientific method", r"m[ée]thode scientifique", r"falsifiab\w*", r"r[ée]futabilit[ée]",
                 r"philosophy of science", r"philosophie des sciences", r"replication crisis", r"reproducibility"],
        "assoc": [r"hypothes[ie]s", r"hypoth[èe]ses?", r"experiments?", r"exp[ée]riences?", r"evidence",
                  r"m[ée]thode", r"observations?"],
    },
    "ethique-deliberation": {
        "core": [r"moral reasoning", r"raisonnement moral", r"practical wisdom", r"sagesse pratique",
                 r"moral philosoph\w*", r"philosophie morale", r"phronesis"],
        "assoc": [r"deliberat\w*", r"d[ée]lib[ée]r\w*", r"ethic\w*", r"[ée]thique", r"moral\w*", r"virtues?", r"vertus?", r"sagesse", r"wisdom",
                  r"conscience morale", r"duty", r"devoir"],
    },
    "ia-raisonnement": {
        "core": [r"uncertainty estimation", r"model calibration", r"calibrated", r"self-correct\w*",
                 r"self-verif\w*", r"chain[- ]of[- ]thought", r"chain of thought", r"metareasoning",
                 r"meta-reasoning", r"self-reflection"],
        "assoc": [r"language models?", r"neural networks?", r"machine learning", r"reinforcement learning",
                  r"agents?", r"llms?", r"reasoning"],
    },
}

# Associated terms of broad fields weigh less, so that generic lesson plans or
# experimental papers do not pass on vocabulary alone.
ASSOC_WEIGHT = {"apprentissage-education": 0.25, "methode-scientifique": 0.5, "neurosciences-cognitives": 0.5,
                "ia-raisonnement": 0.5, "metacognition-autoregulation": 0.5, "decision-incertitude": 0.5}
# Every core pattern (mostly phrases) is tried before any associated word, so
# that "cognitive bias" is not read as the word "cognitive".
_PATTERNS = [(g, w, re.compile(p)) for w, kind in ((3.0, "core"), (None, "assoc"))
             for g, v in GROUPS.items() for p in v[kind]]
_ANY = re.compile(r"\b(?:" + "|".join(rx.pattern for _, _, rx in _PATTERNS) + r")\b")
_WORDS = re.compile(r"[^\W\d_]+")
_LOOKUP: dict[str, tuple[str, float, bool]] = {}
SAMPLE = 12_000  # characters per slice
SLICES = 6


def _classify(token: str) -> tuple[str, float, bool]:
    hit = _LOOKUP.get(token)
    if hit is None:
        hit = ("", 0.0, False)
        for g, w, rx in _PATTERNS:
            if rx.fullmatch(token):
                hit = (g, w if w is not None else ASSOC_WEIGHT.get(g, 1.0), w is not None)
                break
        _LOOKUP[token] = hit
    return hit


def sample(text: str) -> str:
    """Up to SLICES evenly spaced slices, so long books are scored on their
    whole extent at a bounded cost."""
    if len(text) <= SAMPLE * SLICES:
        return text
    step = (len(text) - SAMPLE) // (SLICES - 1)
    return "\n".join(text[i * step:i * step + SAMPLE] for i in range(SLICES))


def topical(text: str) -> tuple[float, int, str]:
    """Weighted lexicon density per 1,000 words, core hits, best group."""
    low = sample(text).lower()
    words = max(1, len(_WORDS.findall(low)))
    total, core_all = 0.0, 0
    groups: Counter = Counter()
    for token in _ANY.findall(low):
        g, w, core = _classify(token)
        if g:
            total += w
            core_all += core
            groups[g] += w
    best = groups.most_common(1)[0][0] if groups else ""
    return 1000.0 * total / words, core_all, best


def language(text: str, default: str) -> str:
    fr, en, _ = smd.lang_scores(text)
    if fr > 1.5 * en:
        return "fr"
    if en > 1.5 * fr:
        return "en"
    return default


# Curated public-domain classics on reflection, method and the mind. A title
# match admits a Project Gutenberg / French public-domain book without the
# density threshold (old vocabulary scores low); quality screens still apply.
CLASSIC_TITLES = [
    r"meditations?", r"essays?\b.*montaigne", r"\bessais\b", r"discourse on (?:the )?method", r"discours de la m[ée]thode",
    r"principles of psychology", r"how we think", r"human understanding", r"conduct of the understanding",
    r"enquiry concerning", r"treatise of human nature", r"novum organum", r"advancement of learning",
    r"pens[ée]es", r"thoughts of", r"enchiridion", r"discourses of epictetus", r"letters? (?:of|from) (?:a )?stoic",
    r"moral letters", r"problems of philosophy", r"analysis of mind", r"theaetetus", r"meno\b", r"apology\b",
    r"phaedo", r"republic\b", r"nicomachean", r"system of logic", r"art of thinking",
    r"art de penser", r"recherche de la v[ée]rit[ée]", r"trait[ée] des sensations", r"l'[ée]volution cr[ée]atrice",
    r"donn[ée]es imm[ée]diates de la conscience", r"mati[èe]re et m[ée]moire", r"l'[ée]nergie spirituelle",
    r"le rire\b", r"psycholog", r"l'attention", r"la m[ée]moire", r"de l'intelligence",
    r"will to believe", r"varieties of religious experience",
    r"talks to teachers", r"the mind\b", r"self-reliance", r"walden", r"common sense", r"critique of",
    r"prolegomena", r"theory of moral sentiments", r"utilitarianism", r"on liberty",
]
_CLASSIC = re.compile("|".join(CLASSIC_TITLES), re.I)
# Devotional works are not admitted on their title ("méditations chrétiennes").
_DEVOTIONAL = re.compile(r"chr[ée]tien|d[ée]vot|j[ée]sus|\bdieu\b|sermon|\bsaints?\b|pri[èe]res?|cantiques?|catéchisme|"
                         r"[ée]vangil|pieuses?|\bpiety\b|christian|\bgod\b|prayers?|devotion|bible|gospel|church|[ée]glise",
                         re.I)

# Gallica monographs (French public domain books): titles that announce the
# domain. The text must still pass the quality screen and the lexicon.
_GALLICA_TITLE = re.compile(
    r"philosoph|psycholog|p[ée]dagog|[ée]ducation|logique|\bmorale?\b|m[ée]thode|\besprit\b|pens[ée]e|r[ée]flexion|"
    r"conscience|m[ée]moire|attention|intelligence|\braison\b|entendement|jugement|\b[âa]me\b|connaissance|"
    r"certitude|\bdoute\b|m[ée]ditation|\bessais?\b|caract[èe]re|volont[ée]|habitude|enseignement|instruction|"
    r"apprendre|sagesse|passions|sentiments|\bid[ée]es\b|sensations|facult[ée]s|maximes|\bv[ée]rit[ée]\b|"
    r"\bl'homme\b|nature humaine|[ée]tude de soi|art de penser|science|savoir|croyance|opinion|erreurs?\b", re.I)


def classic_title(title: str) -> bool:
    return bool(_CLASSIC.search(title)) and not _DEVOTIONAL.search(title)


@dataclass
class Scan:
    """One shard of one source, scanned in its own process."""

    name: str  # source name, also used by smd.describe for its metadata rules
    repo: str
    rev: str
    path: str
    lang: str
    kind: str  # jsonl | parquet
    threshold: float  # minimum weighted density per 1,000 words
    min_core: int  # minimum core hits
    merge_work: bool = False
    order: int = 0


CP = "common-pile"
REV = {
    "pes2o": "297747513bfb0ff1fbf61ddad3b03319d0f04597",
    "pubmed": "c156f0569a92d8f2edc33cebe1f72f7d3e1cae84",
    "arxiv": "033cf7f53f9b348deec868c1a5a48484f3ee9e52",
    "doab": "defb24ca72ef6aba6ce0228b669eec06dcfbffbc",
    "libretexts": "70388bca52b4a93515e14b1d56618fd7944988fd",
    "pressbooks": "1a1d3b50d77f834370f8eb4c0d174668dd1676bb",
    "oercommons": "506b6159dadcbc0dc67611cea024eedb04232fb2",
    "gutenberg": "3cdf6879c807f4e4e063f2ceb23bc268d8c29ab7",
    "commoncorpus": "41a168bb09f9f77ab1161c1ad2dd6c82b0172d0b",
    "gallica": "21abfb3f646a0f1846175c63709913a51abc9bcb",
}
REPO = {
    "pes2o": f"{CP}/peS2o_filtered", "pubmed": f"{CP}/pubmed_filtered", "arxiv": f"{CP}/arxiv_papers_filtered",
    "doab": f"{CP}/doab_filtered", "libretexts": f"{CP}/libretexts_filtered",
    "pressbooks": f"{CP}/pressbooks_filtered", "oercommons": f"{CP}/oercommons_filtered",
    "gutenberg": f"{CP}/project_gutenberg_filtered", "commoncorpus": "PleIAs/common_corpus",
    "gallica": "PleIAs/French-PD-Books",
}

# Per-source budgets (MiB, files) applied after the parallel scan, in shard order.
BUDGET = {
    "pes2o": (230, 30000), "pubmed": (120, 9000), "openalex": (120, 12000), "arxiv": (70, 4000),
    "doab": (170, 3000), "pressbooks": (45, 2500), "libretexts": (25, 2000), "oercommons": (8, 1500),
    "gutenberg": (90, 1500), "commoncorpus-fr": (60, 8000), "gallica-fr": (300, 30000),
}


def plan(scale: float) -> list[Scan]:
    """Shards read. SMD-1 read shard 0000 (and arXiv 0001); later shards are
    preferred here, and every SMD-1 document is excluded anyway."""
    def cp(name, files, threshold, min_core, lang="en", merge=False):
        return [Scan(name, REPO[name], REV[name], f, lang, "jsonl", threshold, min_core, merge) for f in files]

    n = max(1, round(scale))
    scans = []
    scans += cp("pes2o", [f"peS2o-{i:04d}.json.gz" for i in range(1, 1 + 12 * n)], 30, 3)
    scans += cp("pubmed", [f"licensed_pubmed-{i:04d}.json.gz" for i in range(1, 1 + n)], 32, 4)
    scans += cp("arxiv", [f"arxiv-papers-{i:04d}.json.gz" for i in range(2, 2 + 4 * n)], 30, 4)
    scans += cp("doab", [f"doab-{i:04d}.json.gz" for i in range(0, 4)], 28, 8, merge=True)
    scans += cp("pressbooks", ["pressbooks-0000.json.gz"], 26, 4, merge=True)
    scans += cp("libretexts", ["libretexts-0000.json.gz"], 26, 4, merge=True)
    scans += cp("oercommons", ["oercommons-0000.json.gz"], 26, 2)
    scans += cp("gutenberg", [f"project_gutenberg-dolma-{i:04d}.json.gz" for i in range(0, 15)], 22, 6)
    scans += [Scan("commoncorpus", REPO["commoncorpus"], REV["commoncorpus"],
                   f"common_corpus_{d}/subset_100_{i}.parquet", "fr", "parquet", 28, 3)
              for i in range(4, 4 + 2 * n) for d in range(1, 11)]
    scans += [Scan("gallica", REPO["gallica"], REV["gallica"], f"gallica_mono_{i}.parquet", "fr", "gallica", 20, 2)
              for i in range(1, 146)]  # all 145 shards
    for k, s in enumerate(scans):
        s.order = k
    return scans


# --------------------------------------------------------------------------
# Common Corpus rows: French public-domain books and open data, plus English
# OpenAlex articles under CC BY. Other collections are left out.
# --------------------------------------------------------------------------
# French-PD-Books is read from the Gallica dataset itself (below); French Open
# Data is left out (mostly legal codes, court decisions and council minutes).
CC_FR = {"French-PD-diverse", "Gutenberg"}


def describe_row(row: dict) -> dict | None:
    col = row.get("collection") or ""
    lang = row.get("language")
    if col == "OpenAlex" and lang in ("English", "French"):
        label = smd.label_common_corpus(row.get("license"))
        if label is None:
            return None
        ident = str(row.get("identifier") or "")
        creator = None if str(row.get("creator")) in ("None", "") else str(row.get("creator"))
        return dict(text=row.get("text") or "", lang="en" if lang == "English" else "fr", label=label,
                    licence=str(row.get("license")), work=ident, family="OpenAlex|work:" + ident, author=smd.first_author(creator),
                    url=ident, title=str(row.get("title") or ""), source="openalex")
    if lang != "French" or col not in CC_FR:
        return None
    label = smd.label_common_corpus(row.get("license"))
    if label is None:
        return None
    ident = str(row.get("identifier") or "")
    work = re.sub(r"_\d+$", "", ident)
    creator = None if str(row.get("creator")) in ("None", "") else str(row.get("creator"))
    family = "work:" + work
    author = smd.first_author(creator)
    return dict(text=row.get("text") or "", lang="fr", label=label, licence=str(row.get("license")),
                work=work, family=f"{col}|{family}", author=author, url=ident,
                title=str(row.get("title") or ""), source="commoncorpus-fr")


def describe_cp(scan: Scan, rec: dict) -> dict | None:
    src = smd.Source(scan.name, scan.repo, scan.rev, [scan.path], 0, 0, scan.lang, merge_work=scan.merge_work)
    d = smd.describe(src, rec)
    if d is None:
        return None
    d["source"] = scan.name
    if scan.name != "gutenberg":  # open books and articles may be written in French
        d["lang"] = language(d["text"], scan.lang)
    m = rec.get("metadata") or {}
    if scan.name == "pes2o":
        fields = str(m.get("s2fieldsofstudy") or "")
        if not any(f in fields for f in ("Psychology", "Philosophy", "Education", "Computer Science",
                                         "Medicine", "Biology", "Sociology")):
            return None
    if scan.name == "pressbooks":
        d["title"] = f"{d['title']} [{m.get('subject') or ''}]"
    return d


def download(scan: Scan, cache: Path) -> Path | None:
    """Fetch one parquet shard, waiting out rate limits (HTTP 429) for up to ~25 minutes."""
    local = cache / scan.path.replace("/", "__")
    tmp = local.with_suffix(".part")
    url = f"{smd.HF}/{scan.repo}/resolve/{scan.rev}/{scan.path}"
    for attempt in range(10):
        if subprocess.run(["curl", "-sSfL", "--retry", "3", "-o", str(tmp), url]).returncode == 0:
            tmp.rename(local)
            return local
        tmp.unlink(missing_ok=True)
        time.sleep(30 * (attempt + 1))
    print(f"  [warn] {scan.name}/{scan.path}: download failed, shard skipped", file=sys.stderr)
    return None


def gallica_rows(scan: Scan, cache: Path):
    """Gallica monographs whose title announces the domain, OCR score >= 85."""
    import pyarrow.parquet as pq

    local = download(scan, cache)
    if local is None:
        return
    try:
        meta = pq.read_table(local, columns=["file_id", "ocr", "title", "author"]).to_pylist()
        wanted = {i for i, r in enumerate(meta)
                  if _GALLICA_TITLE.search(r["title"] or "") and not _DEVOTIONAL.search(r["title"] or "")
                  and (r["ocr"] or "0").isdigit() and int(r["ocr"]) >= 85}
        pf = pq.ParquetFile(local)
        base = 0
        for batch in pf.iter_batches(batch_size=64, columns=["complete_text"]):
            texts = batch.column(0).to_pylist()
            for j, text in enumerate(texts):
                if base + j in wanted:
                    r = meta[base + j]
                    author = None if str(r["author"]) in ("None", "") else str(r["author"])
                    yield dict(text=text or "", lang="fr", label=smd.LABEL_PD, licence="Public Domain (Gallica)",
                               work=r["file_id"], family="gallica|work:" + r["file_id"],
                               author=smd.first_author(author), url="https://gallica.bnf.fr/ark:/12148/" + r["file_id"],
                               title=str(r["title"] or ""), source="gallica-fr")
            base += len(texts)
    finally:
        local.unlink(missing_ok=True)


def prescreen(scan: Scan, d: dict) -> bool:
    """Cheap test on the raw text before cleaning: far below the threshold,
    or without the core hits, a document cannot pass after cleaning. Title
    classics always go on."""
    if scan.name == "gutenberg" and classic_title(d["title"]):
        return True
    density, core, _ = topical(d["text"])
    return density >= 0.7 * scan.threshold and core >= scan.min_core


def scan_shard(args: tuple[Scan, str]) -> list[dict]:
    """Read one shard, keep topical documents, write them to STAGE. Returns
    their metadata in reading order; budgets and deduplication happen later."""
    scan, stage = args
    stage_dir = Path(stage)
    cache = stage_dir.parent / "cache"
    cache.mkdir(exist_ok=True)
    out: list[dict] = []
    rejects = Counter()
    seq = 0

    def keep(d: dict, text: str, classic: bool):
        nonlocal seq
        density, core, group = topical(text)
        if not classic and (density < scan.threshold or core < scan.min_core):
            rejects["topic"] += 1
            return
        discipline = "classiques-reflexion" if classic else group
        for idx, piece in enumerate(smd.chunks(text)):
            data = piece.encode()
            if len(data) < smd.MIN_DOC:
                continue
            sha = hashlib.sha256(data).hexdigest()
            norm = smd.normalized(piece)
            path = stage_dir / f"{sha}.txt"
            if not path.exists():
                path.write_bytes(data)
            out.append(dict(sha=sha, nsha=hashlib.sha256(norm.encode()).hexdigest(), bytes=len(data),
                            mh=smd.minhash(norm).hex(), source=d["source"], repo=scan.repo, rev=scan.rev,
                            lang=d["lang"], label=d["label"], licence=d["licence"], discipline=discipline,
                            work=d["work"], family=d["family"], author=d["author"] or "", url=d["url"],
                            title=d["title"][:300], chunk=idx, order=scan.order, seq=seq,
                            density=round(density, 2), core=core, sections=d.get("sections") or []))
            seq += 1

    if scan.kind == "gallica":
        for d in gallica_rows(scan, cache):
            if not prescreen(scan, d):
                continue
            text = smd.clean(d["text"])
            if smd.prose_ok(text, "fr"):
                keep(d, text, False)
        return out

    if scan.kind == "parquet":
        import pyarrow.parquet as pq

        local = download(scan, cache)
        if local is None:
            return out
        cols = ["identifier", "collection", "license", "language", "creator", "title", "text"]
        rows = (row for b in pq.ParquetFile(local).iter_batches(batch_size=2048, columns=cols) for row in b.to_pylist())
        for row in rows:
            d = describe_row(row)
            if d is None:
                continue
            if not (d["lang"] == "fr" and classic_title(d["title"])) and not prescreen(scan, d):
                continue
            text = smd.clean(d["text"])
            if not smd.prose_ok(text, d["lang"]):
                rejects["quality"] += 1
                continue
            keep(d, text, d["lang"] == "fr" and classic_title(d["title"]) and topical(text)[1] >= 2)
        local.unlink(missing_ok=True)
        return out

    src = smd.Source(scan.name, scan.repo, scan.rev, [scan.path], 0, 0, scan.lang, merge_work=scan.merge_work)
    buf_key, buf, buf_meta, buf_sections = None, [], None, []

    def flush():
        nonlocal buf, buf_meta, buf_sections
        if buf:
            joined = "\n\n".join(buf) + "\n"
            meta = dict(buf_meta, sections=buf_sections)
            buf, buf_meta, buf_sections = [], None, []
            meta["lang"] = language(joined, meta["lang"])
            if smd.prose_ok(joined, meta["lang"]):
                keep(meta, joined, False)

    for rec in smd.iter_jsonl(src, scan.path):
        d = describe_cp(scan, rec)
        if d is None:
            continue
        if not scan.merge_work and not prescreen(scan, d):
            continue
        text = smd.clean(d["text"])
        if scan.merge_work:
            # One document = consecutive sections of one work under ONE rights
            # label; every section's attribution is kept (as SMD-1).
            if (d["work"], d["label"]) != buf_key:
                flush()
                buf_key = (d["work"], d["label"])
            if buf_meta is None:
                buf_meta = d
            buf_sections.append({k: d[k] for k in ("url", "author", "title", "licence")})
            buf.append(text.rstrip("\n"))
            continue
        if not smd.prose_ok(text, d["lang"]):
            continue
        classic = scan.name == "gutenberg" and classic_title(d["title"]) and topical(text)[1] >= 2
        keep(d, text, classic)
    flush()
    return out


# --------------------------------------------------------------------------
# SMD-1 exclusion and evaluation contamination
# --------------------------------------------------------------------------
def load_smd1_groups(root: Path) -> dict[str, set]:
    """SMD-1 source-family and author-group ids, by SMD-1 split."""
    groups: dict[str, set] = {}
    for role in ("TRAIN", "DEV", "TEST"):
        ids = set()
        for line in (root / "cohort" / f"{role}.tsv").read_text().splitlines()[2:]:
            cols = line.split("\t")
            ids.update(cols[1:3])
        groups[role] = ids
    return groups


def group_ids(d: dict) -> tuple[str, str]:
    """The source-family and author-group ids that smd.group gives a document."""
    return (smd.key("sf", d["source"] + "|" + d["family"]),
            smd.key("au", d["source"] + "|" + (d["author"] or "work:" + d["work"])))


def load_smd1(root: Path) -> tuple[set, set, set]:
    shas, nshas, works = set(), set(), set()
    with gzip.open(root / "provenance.jsonl.gz", "rt", encoding="utf-8") as fh:
        for line in fh:
            r = json.loads(line)
            shas.add(r["sha"])
            src = "commoncorpus-fr" if r["source"] == "commoncorpus-fr" else r["source"]
            works.add((src, r["work"]))
    for tsv in sorted((root / "cohort").glob("*.tsv")):
        for line in tsv.read_text().splitlines()[2:]:
            cols = line.split("\t")
            if len(cols) >= 5:
                shas.add(cols[3])
                nshas.add(cols[4])
    return shas, nshas, works


_TOKENS = re.compile(r"\w+")


def gram_hashes(text: str, n: int = 13) -> "np.ndarray":
    """64-bit hashes (CRC-32 and Adler-32) of the word n-grams of each line,
    words lower-cased without punctuation."""
    out = []
    for line in text.split("\n"):
        w = _TOKENS.findall(line.casefold())
        for i in range(len(w) - n + 1):
            g = " ".join(w[i:i + n]).encode()
            out.append((zlib.crc32(g) << 32) | zlib.adler32(g))
    return np.unique(np.array(out, dtype=np.uint64))


def _doc_hits(args: tuple[str, str]) -> tuple[str, dict[str, int]]:
    path, sha = args
    mine = gram_hashes(Path(path).read_text())
    counts = {}
    for name, g in _EVAL.items():  # g is sorted and unique
        pos = np.searchsorted(g, mine)
        pos[pos == len(g)] = 0
        counts[name] = int((g[pos] == mine).sum()) if len(g) else 0
    return sha, counts


_EVAL: dict[str, "np.ndarray"] = {}


def _set_eval(grams: dict[str, "np.ndarray"]) -> None:
    """Worker initializer: the hashes are passed explicitly, so the check does
    not depend on fork inheritance (forkserver and spawn start empty)."""
    _EVAL.clear()
    _EVAL.update(grams)


def contamination(out: Path, docs: list[dict], evals: list[Path], workers: int) -> dict:
    """Documents sharing at least one 13-word sequence (same line) with an evaluation file."""
    if not evals:
        return {}
    grams = {p.name: gram_hashes(p.read_text(errors="replace")) for p in evals}
    hits: dict[str, list] = {name: [] for name in grams}
    jobs = [(str(out / "stage" / f"{d['sha']}.txt"), d["sha"]) for d in docs]
    with ProcessPoolExecutor(workers, initializer=_set_eval, initargs=(grams,)) as pool:
        for sha, counts in pool.map(_doc_hits, jobs, chunksize=64):
            for name, c in counts.items():
                if c:
                    hits[name].append(sha)
    return {name: {"grams": int(len(grams[name])), "documents": len(v), "sha": v[:20], "all": v}
            for name, v in hits.items()}


def write_seen(out: Path, smd1: Path, policy_sha: str) -> None:
    """Every SMD-1 document as a SEEN exposure receipt under the SMM-1 policy.
    With it, `sml-tutor-check-cohort-metadata --bind-native` proves that no
    SMM-1 TEST document shares a cohort key with SMD-1. The owner's real
    exposure history must be appended before any TEST use."""
    rows = []
    for role in ("TRAIN", "DEV", "TEST"):
        lines = (smd1 / "cohort" / f"{role}.tsv").read_text().splitlines()
        header = lines[1]
        rows += lines[2:]
    rows.sort(key=lambda r: r.split("\t", 1)[0].encode())
    body = f"SML_COHORT_METADATA_V1\tSEEN\t{policy_sha}\n{header}\n" + "".join(r + "\n" for r in rows)
    (out / "cohort" / "SEEN-smd1.tsv").write_text(body)


# --------------------------------------------------------------------------
# Main
# --------------------------------------------------------------------------
def select(candidates: list[dict], smd1: tuple[set, set, set], scale: float) -> tuple[list[dict], Counter]:
    shas, nshas, works = smd1
    seen_c, seen_n = set(), set()
    used = Counter()
    used_files = Counter()
    rejects = Counter()
    docs = []
    for c in sorted(candidates, key=lambda c: (c["order"], c["seq"])):
        src = c["source"]
        alias = "commoncorpus-fr" if src == "gallica-fr" else src
        if c["sha"] in shas or c["nsha"] in nshas or (src, c["work"]) in works or (alias, c["work"]) in works:
            rejects[f"{src}:in_smd1"] += 1
            continue
        if c["sha"] in seen_c or c["nsha"] in seen_n:
            rejects[f"{src}:duplicate"] += 1
            continue
        mib, files = BUDGET[src]
        if used[src] + c["bytes"] > mib * scale * MIB or used_files[src] >= files * scale:
            rejects[f"{src}:budget"] += 1
            continue
        seen_c.add(c["sha"])
        seen_n.add(c["nsha"])
        used[src] += c["bytes"]
        used_files[src] += 1
        c["mh"] = bytes.fromhex(c["mh"])
        docs.append(c)
    return docs, rejects


RESUMABLE = ("stage", "cache", "shards", "candidates.jsonl.gz")


def _output(name: str) -> bool:
    return name in ("data", "evaluator-only-test", "cohort", "provenance.jsonl.gz", "stats.json",
                    "subsets.json", "rejects.json", "contamination.json") or (
        name.startswith("native-manifest") and name.endswith(".tsv"))


def prepare_out(out: Path) -> None:
    """OUT_DIR is new, empty, or an unfinished build of this script. Outputs
    left by an interrupted write are removed: they are rebuilt, and the texts
    they took from stage/ are rescanned."""
    if not out.exists():
        return
    names = {p.name for p in out.iterdir()}
    if "native-manifest.tsv" in names and "stage" not in names:
        raise SystemExit("OUT_DIR holds a finished build: write a new build to a new directory")
    if names and (not names & set(RESUMABLE) or any(n not in RESUMABLE and not _output(n) for n in names)):
        raise SystemExit("OUT_DIR must be new, empty, or hold an unfinished build of this script")
    for n in sorted(names):
        if _output(n):
            p = out / n
            shutil.rmtree(p) if p.is_dir() else p.unlink()
            print(f"[resume] removed partial output {n}", file=sys.stderr)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("--smd1", type=Path, required=True, help="directory with SMD-1 provenance.jsonl.gz and cohort/")
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--scale", type=float, default=1.0)
    ap.add_argument("--dev-mib", type=float, default=24)
    ap.add_argument("--test-mib", type=float, default=24)
    ap.add_argument("--eval", type=Path, nargs="*", default=[], help="evaluation files for the contamination report")
    ap.add_argument("--only", nargs="*", help="scan only these sources; with a finished scan, rescan them and keep the rest")
    a = ap.parse_args()
    stage = a.out / "stage"
    prepare_out(a.out)
    stage.mkdir(parents=True, exist_ok=True)
    smd1 = load_smd1(a.smd1)
    t0 = time.time()
    done_dir = a.out / "shards"
    cache = a.out / "candidates.jsonl.gz"

    def saved(scan: Scan) -> Path:
        return done_dir / f"{scan.order:04d}.json.gz"

    def staged(cands: list[dict]) -> bool:
        return all((stage / f"{c['sha']}.txt").exists() for c in cands)

    candidates = None
    scans = [s for s in plan(a.scale) if not a.only or s.name in a.only]
    if cache.exists():
        # A finished scan: keep the shards it was made of; with --only, rescan
        # those sources and keep the rest.
        full = plan(a.scale)
        scans = [s for s in full if saved(s).exists() or (a.only and s.name in a.only)] or full
        if a.only:
            for scan in scans:
                if scan.name in a.only:
                    saved(scan).unlink(missing_ok=True)
        else:
            with gzip.open(cache, "rt") as fh:
                candidates = [json.loads(line) for line in fh]
            if not staged(candidates):  # texts lost (interrupted write): rescan what lacks them
                candidates = None
        if candidates is None:
            cache.unlink()
    if candidates is None:
        # The largest shards start first; results are merged in plan order anyway.
        # Each finished shard is saved with its staged texts, so an interrupted
        # scan resumes where it stopped; a shard whose texts are gone is rescanned.
        done_dir.mkdir(exist_ok=True)
        for scan in scans:
            if saved(scan).exists():
                with gzip.open(saved(scan), "rt") as fh:
                    if not staged(json.load(fh)):
                        saved(scan).unlink()
        todo = sorted((s for s in scans if not saved(s).exists()),
                      key=lambda s: (s.name not in ("pubmed", "doab"), s.order))
        with ProcessPoolExecutor(a.workers) as pool:
            futures = {pool.submit(scan_shard, (s, str(stage))): s for s in todo}
            for fut in as_completed(futures):
                scan, got = futures[fut], fut.result()
                tmp = saved(scan).with_suffix(".part")
                with gzip.open(tmp, "wt") as fh:
                    json.dump(got, fh)
                tmp.rename(saved(scan))
                print(f"[{scan.name} {scan.path}] {len(got)} pieces, {sum(g['bytes'] for g in got) / MIB:.1f} MiB, "
                      f"{time.time() - t0:.0f}s", file=sys.stderr, flush=True)
        candidates = []
        for scan in scans:
            with gzip.open(saved(scan), "rt") as fh:
                candidates += json.load(fh)
        with gzip.open(cache, "wt") as fh:
            for c in candidates:
                fh.write(json.dumps(c) + "\n")
    docs, rejects = select(candidates, smd1, a.scale)
    (a.out / "rejects.json").write_text(json.dumps(dict(sorted(rejects.items())), indent=1))
    report = contamination(a.out, docs, a.eval, a.workers)
    flagged = {s for r in report.values() for s in r.pop("all")} if report else set()
    docs = [d for d in docs if d["sha"] not in flagged]
    (a.out / "contamination.json").write_text(json.dumps(report, indent=1, sort_keys=True))
    # A family or author group that SMD-1 holds out (DEV, TEST) is dropped here,
    # so that training on SMM-1 never sees it; one that SMD-1 trains on can
    # only go to SMM-1 TRAIN, so that SMM-1 DEV and TEST stay unseen after SMD-1.
    held = load_smd1_groups(a.smd1)
    out_ids = held["DEV"] | held["TEST"]
    before = len(docs)
    docs = [d for d in docs if not set(group_ids(d)) & out_ids]
    rejects["smd1_heldout_group"] = before - len(docs)
    smd.group(docs)
    smd.assign(docs, a.dev_mib, a.test_mib)
    comps_in_smd1_train = {d["comp"] for d in docs if set(group_ids(d)) & held["TRAIN"]}
    moved = 0
    for d in docs:
        if d["comp"] in comps_in_smd1_train and d["role"] != "TRAIN":
            d["role"] = "TRAIN"
            moved += 1
    rejects["moved_to_train_smd1_group"] = moved
    (a.out / "rejects.json").write_text(json.dumps(dict(sorted(rejects.items())), indent=1))
    for d in docs:
        d["doc_id"] = "smm1-" + d["sha"][:40]
    smd.SCHEMA = SCHEMA
    stats = smd.write(a.out, docs)
    topics = {}
    for d in docs:
        t = topics.setdefault(d["discipline"], {"docs": 0, "bytes": 0, "density_sum": 0.0})
        t["docs"] += 1
        t["bytes"] += d["bytes"]
        t["density_sum"] += d["density"] * d["bytes"]
    for t in topics.values():
        t["mean_density"] = round(t.pop("density_sum") / max(1, t["bytes"]), 2)
    stats["topics"] = topics
    stats["excluded_smd1"] = sum(v for k, v in rejects.items() if k.endswith(":in_smd1"))
    stats["contamination_removed"] = len(flagged)
    (a.out / "stats.json").write_text(json.dumps(stats, indent=1, sort_keys=True))
    smd.subset_manifests(a.out)
    write_seen(a.out, a.smd1, stats["policy_sha256"])
    shutil.rmtree(stage, ignore_errors=True)
    shutil.rmtree(a.out / "cache", ignore_errors=True)
    print(json.dumps({k: stats[k] for k in ("roles", "by_lang", "native_manifest_sha256")}, indent=1))


if __name__ == "__main__":
    main()
