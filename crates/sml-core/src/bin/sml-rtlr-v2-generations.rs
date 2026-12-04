//! Issue #608 gate 4: native RTLR-V2 training at the physical 50,000,896 f32
//! expert capacity, sealed into immutable checkpoint generations and resumed
//! in independent processes, compared bit for bit with an uninterrupted run.
//!
//! Subcommands (every path must be new unless stated):
//!
//! * `select CORPUS PROVENANCE SOURCE_SHA256 DOCS_DIR` verifies the corpus
//!   SHA and every document SHA, writes the first `TRAIN_DOCS` eligible
//!   filings (1,024-byte prefixes) as TRAIN and the next `HELDOUT_DOCS` as a
//!   read-only heldout, plus `selection.sha256.tsv`. Prints its SHA.
//! * `uninterrupted DOCS_DIR SELECTION_SHA STORE WORK` trains every TRAIN
//!   document in this one process and commits a single final generation.
//! * `step DOCS_DIR SELECTION_SHA STORE WORK INDEX` trains TRAIN document
//!   `INDEX` only: index 0 starts a fresh model, any other index resumes the
//!   published generation (which must have sequence `INDEX`) in `WORK`.
//! * `compare DOCS_DIR SELECTION_SHA STORE_A STORE_B SCRATCH` checks out
//!   both current generations, compares every sealed byte (only the atlas
//!   page-load counter may differ), then resumes both and compares a frozen
//!   heldout evaluation bit for bit.
//!
//! Every subcommand prints one TSV result line with wall time and peak RSS.
//! Rights: SEC G0 NOT_ADMITTED; 2024 TEST UNOPENED. The heldout here is an
//! exploratory SEC slice, not a fresh sealed heldout.
//!
//! Optional leading `--arch rtlr-v2|rtrl3-h8` (default `rtlr-v2`, whose
//! output is unchanged). `--arch rtrl3-h8` (issues #602/#608: RTRL-3 resume by
//! generations) runs the same subcommands with the RTRL-3 recurrence
//! `ElasticRtrl3::for_mor` (hidden 8, eligibility rank 2, mixing rank 2) and
//! prints `SML_RTRL3_GEN_*` lines with `mor_steps` in place of the RTLR-V2
//! topology fields. `select` is architecture-independent.
use sml_core::{
    elastic_ngram_paged_sha::{hex, parse_hex, Sha256},
    generation_store::{Commitment, GenerationPolicy, GenerationStore},
    rtlr_elastic::{RtlrElastic, RtlrElasticConfig, RtlrV2Policy},
    rtrl3_elastic::{ElasticRtrl3, Rtrl3Config},
    sparse_gradient_atlas::SparseConfig,
    sparse_mor_anf_recurrent::MorAnfRecurrent,
};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    error::Error,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const HEADER: &str =
    "shard\trow\tsha256\tbytes\tlicense_class\tlicense_source\tidentifier\tcreator_title";
const TRAIN_DOCS: usize = 16;
const HELDOUT_DOCS: usize = 8;
const PREFIX: usize = 1024;
const SELECTION: &str = "selection.sha256.tsv";
/// 48,829 pages x 1,024 = 50,000,896 f32 expert weights (200,003,584 bytes).
const CONFIG: SparseConfig = SparseConfig {
    pages: 48_829,
    max_cached_pages: 32,
    learning_rate: 0.20,
};
const POLICY: GenerationPolicy = GenerationPolicy {
    quota_bytes: 1_200_000_000,
    keep_generations: 2,
};

fn sha_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::default();
    h.update(bytes);
    hex(&h.finish())
}

fn sha_file(path: &Path) -> Result<String> {
    let mut reader = BufReader::with_capacity(1 << 20, File::open(path)?);
    let mut state = Sha256::default();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        state.update(&buf[..n]);
    }
    Ok(hex(&state.finish()))
}

fn peak_rss_kib() -> u64 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

/// Recurrence architecture chosen by the optional leading `--arch` flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arch {
    RtlrV2,
    Rtrl3H8,
}

impl Arch {
    fn parse(name: &str) -> Result<Self> {
        match name {
            "rtlr-v2" => Ok(Self::RtlrV2),
            "rtrl3-h8" => Ok(Self::Rtrl3H8),
            _ => Err("unknown --arch (expected rtlr-v2 or rtrl3-h8)".into()),
        }
    }

    /// Prefix of every result and FAIL line of this architecture.
    fn prefix(self) -> &'static str {
        match self {
            Self::RtlrV2 => "SML_RTLR_V2_GEN",
            Self::Rtrl3H8 => "SML_RTRL3_GEN",
        }
    }

    /// Sealed files that bind the snapshot SHA, which carries the page-load
    /// count, and so may differ between the two generations.
    fn binds_snapshot(self, name: &str) -> bool {
        match self {
            Self::RtlrV2 => matches!(
                name,
                "snapshot.tsv" | "joint.sha256.tsv" | "rtlr_v2_joint.sha256.tsv"
            ),
            Self::Rtrl3H8 => matches!(
                name,
                "snapshot.tsv" | "joint.sha256.tsv" | "rtrl3_mor_joint.sha256.tsv"
            ),
        }
    }
}

/// One recurrence of either architecture, driven by the same subcommands.
enum Recurrence {
    V2(RtlrElastic),
    R3(ElasticRtrl3),
}

impl Recurrence {
    /// The one topology or progress field printed by `step` and `compare`.
    fn brief(&self) -> (&'static str, String) {
        match self {
            Self::V2(r) => ("active", r.active().to_string()),
            Self::R3(r) => ("mor_steps", r.progress().mor_steps.to_string()),
        }
    }

    /// The fields printed by `uninterrupted`.
    fn summary(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::V2(r) => vec![
                ("active", r.active().to_string()),
                ("grown", r.stats().grown.to_string()),
                ("parks", r.stats().bank_parks.to_string()),
            ],
            Self::R3(_) => vec![self.brief()],
        }
    }

    /// Equal topology and progress; mixed architectures are never equal.
    fn same_state(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::V2(a), Self::V2(b)) => a.stats() == b.stats() && a.active() == b.active(),
            (Self::R3(a), Self::R3(b)) => a.progress() == b.progress(),
            _ => false,
        }
    }
}

fn fresh(arch: Arch, work: &Path) -> Result<Recurrence> {
    match arch {
        Arch::RtlrV2 => Ok(Recurrence::V2(fresh_recurrence(work)?)),
        Arch::Rtrl3H8 => Ok(Recurrence::R3(ElasticRtrl3::for_mor(Rtrl3Config {
            hidden: 8,
            eligibility_rank: 2,
            mixing_rank: 2,
            learning_rate: 0.005,
            recurrent_clip_norm: 1e30,
            seed: 11,
        })?)),
    }
}

fn train_doc(model: &mut MorAnfRecurrent, rec: &mut Recurrence, doc: &[u8]) -> Result<(f64, u64)> {
    match rec {
        Recurrence::V2(r) => model.train_document_rtlr_v2_paged(doc, r),
        Recurrence::R3(r) => {
            let (loss, events, _clipped) = model.train_document_rtrl3_paged(doc, r)?;
            Ok((loss, events))
        }
    }
}

fn eval_doc(model: &mut MorAnfRecurrent, rec: &Recurrence, doc: &[u8]) -> Result<(f64, u64)> {
    match rec {
        Recurrence::V2(r) => model.evaluate_document_rtlr_elastic_paged(doc, r),
        Recurrence::R3(r) => model.evaluate_document_rtrl3_paged(doc, r),
    }
}

fn seal(
    model: &mut MorAnfRecurrent,
    work: &Path,
    rec: &Recurrence,
    store: &GenerationStore,
) -> Result<Commitment> {
    match rec {
        Recurrence::V2(r) => model.commit_rtlr_v2_generation(work, r, store),
        Recurrence::R3(r) => model.commit_rtrl3_generation(work, r, store),
    }
}

fn reopen(
    arch: Arch,
    store: &GenerationStore,
    work: &Path,
) -> Result<(MorAnfRecurrent, Recurrence, Commitment)> {
    match arch {
        Arch::RtlrV2 => {
            let (model, r, commit) =
                MorAnfRecurrent::resume_rtlr_v2_generation(store, None, work, CONFIG)?;
            Ok((model, Recurrence::V2(r), commit))
        }
        Arch::Rtrl3H8 => {
            let (model, r, commit) =
                MorAnfRecurrent::resume_rtrl3_generation(store, None, work, CONFIG)?;
            Ok((model, Recurrence::R3(r), commit))
        }
    }
}

fn fresh_recurrence(work: &Path) -> Result<RtlrElastic> {
    RtlrElastic::new_v2(
        RtlrElasticConfig {
            max_active: 8,
            learning_rate: 0.005,
            grow_above_bpc: 4.1,
            shrink_below_bpc: 3.8,
            patience: 2,
            warmup_documents: 2,
            seed: 17,
        },
        RtlrV2Policy {
            ewma_alpha: 0.25,
            plateau_tolerance_bpc: 0.05,
            marginal_cost_bpc_per_cell: 0.001,
        },
        &work.join("rtlr_v2_dormant"),
    )
}

fn select(corpus: &Path, provenance: &Path, expected: &str, docs: &Path) -> Result<()> {
    if parse_hex(expected).is_none() {
        return Err("invalid source SHA".into());
    }
    for path in [corpus, provenance] {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err("refuse nonregular/symlink sources".into());
        }
    }
    if sha_file(corpus)? != expected {
        return Err("source changed since admission".into());
    }
    fs::create_dir(docs)?;
    let mut reader = BufReader::new(File::open(corpus)?);
    let mut lines = BufReader::new(File::open(provenance)?).lines();
    if lines.next().transpose()?.as_deref() != Some(HEADER) {
        return Err("incorrect provenance schema".into());
    }
    let mut seen = HashSet::new();
    let mut manifest = format!("SML_RTLR_V2_GEN_SELECTION_V1\t{expected}\n");
    let mut chosen = 0usize;
    for line in lines.take(1000) {
        if chosen == TRAIN_DOCS + HELDOUT_DOCS {
            break;
        }
        let line = line?;
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 8
            || cols[6].is_empty()
            || !matches!(cols[4], "CC0" | "PD_CLAIM" | "CC_BY_ATTRIBUTION")
        {
            return Err("invalid rights/filing metadata".into());
        }
        let length: usize = cols[3].parse()?;
        if !(128..=8 * 1024 * 1024).contains(&length) {
            return Err("unexpected document length".into());
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes)?;
        let mut separator = [0u8; 1];
        reader.read_exact(&mut separator)?;
        let digest = parse_hex(cols[2]).ok_or("bad SHA ledger")?;
        if separator != [b'\n'] || sha_bytes(&bytes) != hex(&digest) || !seen.insert(digest) {
            return Err("corrupt boundary, altered or duplicate document".into());
        }
        let prefix = &bytes[..bytes.len().min(PREFIX)];
        let (role, index) = if chosen < TRAIN_DOCS {
            ("train", chosen)
        } else {
            ("heldout", chosen - TRAIN_DOCS)
        };
        let name = format!("{role}-{index:03}.bin");
        fs::write(docs.join(&name), prefix)?;
        manifest.push_str(&format!(
            "{role}\t{index}\t{name}\t{}\t{}\t{}\n",
            prefix.len(),
            sha_bytes(prefix),
            cols[2]
        ));
        chosen += 1;
    }
    if chosen != TRAIN_DOCS + HELDOUT_DOCS {
        return Err("not enough eligible documents".into());
    }
    fs::write(docs.join(SELECTION), &manifest)?;
    println!(
        "SML_RTLR_V2_GEN_SELECT\t{}\ttrain={TRAIN_DOCS}\theldout={HELDOUT_DOCS}\tprefix={PREFIX}",
        sha_bytes(manifest.as_bytes())
    );
    Ok(())
}

/// Read a verified role's documents in index order.
fn load(docs: &Path, selection_sha: &str, role: &str) -> Result<Vec<Vec<u8>>> {
    let raw = fs::read(docs.join(SELECTION))?;
    if sha_bytes(&raw) != selection_sha {
        return Err("selection manifest does not match its pinned SHA".into());
    }
    let mut out = BTreeMap::new();
    for line in std::str::from_utf8(&raw)?.lines().skip(1) {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 6 {
            return Err("bad selection record".into());
        }
        if cols[0] != role {
            continue;
        }
        let bytes = fs::read(docs.join(cols[2]))?;
        if bytes.len() != cols[3].parse::<usize>()? || sha_bytes(&bytes) != cols[4] {
            return Err("selected document changed".into());
        }
        out.insert(cols[1].parse::<usize>()?, bytes);
    }
    Ok(out.into_values().collect())
}

fn report(arch: Arch, kind: &str, fields: &[(&str, String)], start: Instant) {
    let mut line = format!("{}_{kind}", arch.prefix());
    for (k, v) in fields {
        line.push_str(&format!("\t{k}={v}"));
    }
    line.push_str(&format!(
        "\twall_ms={}\tpeak_rss_kib={}\tG0=NOT_ADMITTED\tTEST=UNOPENED",
        start.elapsed().as_millis(),
        peak_rss_kib()
    ));
    println!("{line}");
}

fn uninterrupted(
    arch: Arch,
    docs: &Path,
    selection: &str,
    store: &Path,
    work: &Path,
) -> Result<()> {
    let start = Instant::now();
    let train = load(docs, selection, "train")?;
    let store = GenerationStore::open(store, POLICY)?;
    let mut model = MorAnfRecurrent::create(work, CONFIG)?;
    let mut recurrence = fresh(arch, work)?;
    let mut losses = String::new();
    for (i, doc) in train.iter().enumerate() {
        let (loss, events) = train_doc(&mut model, &mut recurrence, doc)?;
        losses.push_str(&format!("{i}:{:016x}:{events},", loss.to_bits()));
    }
    let commit = seal(&mut model, work, &recurrence, &store)?;
    let mut fields = vec![
        ("docs", train.len().to_string()),
        ("losses", losses),
        ("sequence", commit.sequence.to_string()),
        ("manifest", commit.manifest_sha256),
        ("payload_bytes", commit.payload_bytes.to_string()),
    ];
    fields.extend(recurrence.summary());
    report(arch, "UNINTERRUPTED", &fields, start);
    Ok(())
}

fn step(
    arch: Arch,
    docs: &Path,
    selection: &str,
    store: &Path,
    work: &Path,
    index: usize,
) -> Result<()> {
    let start = Instant::now();
    let train = load(docs, selection, "train")?;
    let doc = train.get(index).ok_or("document index out of range")?;
    let store = GenerationStore::open(store, POLICY)?;
    let (mut model, mut recurrence) = if index == 0 {
        if store.current()?.is_some() {
            return Err("step 0 needs an empty store".into());
        }
        (MorAnfRecurrent::create(work, CONFIG)?, fresh(arch, work)?)
    } else {
        let (model, recurrence, resumed) = reopen(arch, &store, work)?;
        if resumed.sequence != index as u64 {
            return Err("published generation does not precede this document".into());
        }
        (model, recurrence)
    };
    let resumed_ms = start.elapsed().as_millis();
    let (loss, events) = train_doc(&mut model, &mut recurrence, doc)?;
    let commit = seal(&mut model, work, &recurrence, &store)?;
    let mut fields = vec![
        ("index", index.to_string()),
        ("loss", format!("{index}:{:016x}:{events},", loss.to_bits())),
        ("resume_ms", resumed_ms.to_string()),
        ("sequence", commit.sequence.to_string()),
        ("manifest", commit.manifest_sha256),
        ("payload_bytes", commit.payload_bytes.to_string()),
    ];
    fields.push(recurrence.brief());
    report(arch, "STEP", &fields, start);
    Ok(())
}

fn tree(root: &Path) -> Result<BTreeMap<String, String>> {
    fn visit(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                visit(base, &entry.path(), out)?;
            } else {
                let rel = entry
                    .path()
                    .strip_prefix(base)?
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, sha_file(&entry.path())?);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    visit(root, root, &mut out)?;
    Ok(out)
}

fn compare(
    arch: Arch,
    docs: &Path,
    selection: &str,
    a: &Path,
    b: &Path,
    scratch: &Path,
) -> Result<()> {
    let start = Instant::now();
    let heldout = load(docs, selection, "heldout")?;
    fs::create_dir(scratch)?;
    let (sa, sb) = (
        GenerationStore::open(a, POLICY)?,
        GenerationStore::open(b, POLICY)?,
    );
    let (ta, tb) = (scratch.join("tree-a"), scratch.join("tree-b"));
    sa.checkout(&ta)?;
    sb.checkout(&tb)?;
    let (fa, fb) = (tree(&ta)?, tree(&tb)?);
    if fa.keys().ne(fb.keys()) {
        return Err("generation trees list different files".into());
    }
    let mut identical = 0usize;
    for (name, digest) in &fa {
        // These bind snapshot.tsv's SHA, which carries the page-load count.
        if arch.binds_snapshot(name.as_str()) {
            continue;
        }
        if &fb[name] != digest {
            return Err(format!("{name} differs").into());
        }
        identical += 1;
    }
    let fields = |p: &Path| -> Result<Vec<String>> {
        Ok(fs::read_to_string(p.join("snapshot.tsv"))?
            .trim_end()
            .split('\t')
            .map(str::to_owned)
            .collect())
    };
    let (xa, xb) = (fields(&ta)?, fields(&tb)?);
    if xa.len() != xb.len() {
        return Err("snapshot field count differs".into());
    }
    for (i, (x, y)) in xa.iter().zip(&xb).enumerate() {
        if i != 7 && x != y {
            return Err(format!("snapshot field {i} differs").into());
        }
    }
    let (mut ma, ra, _) = reopen(arch, &sa, &scratch.join("eval-a"))?;
    let (mut mb, rb, _) = reopen(arch, &sb, &scratch.join("eval-b"))?;
    if ma.counters() != mb.counters() || !ra.same_state(&rb) {
        return Err("resumed counters or topology differ".into());
    }
    let (mut la, mut lb, mut events) = (0.0f64, 0.0f64, 0u64);
    for doc in &heldout {
        let (x, n) = eval_doc(&mut ma, &ra, doc)?;
        let (y, m) = eval_doc(&mut mb, &rb, doc)?;
        if x.to_bits() != y.to_bits() || n != m {
            return Err("heldout evaluation differs".into());
        }
        la += x;
        lb += y;
        events += n;
    }
    let mut report_fields = vec![
        ("identical_sealed_files", identical.to_string()),
        ("page_loads_a", xa[7].clone()),
        ("page_loads_b", xb[7].clone()),
        ("heldout_docs", heldout.len().to_string()),
        ("heldout_events", events.to_string()),
        (
            "heldout_bits_per_byte",
            format!("{:.9}", la / events as f64),
        ),
        (
            "heldout_bits_equal",
            (la.to_bits() == lb.to_bits()).to_string(),
        ),
    ];
    report_fields.push(ra.brief());
    report(arch, "COMPARE_PASS", &report_fields, start);
    Ok(())
}

/// Split a leading `--arch NAME` off the arguments; the default is rtlr-v2.
fn split_arch(args: &[String]) -> Result<(Arch, Vec<String>)> {
    if args.get(1).map(String::as_str) != Some("--arch") {
        return Ok((Arch::RtlrV2, args.to_vec()));
    }
    let name = args.get(2).ok_or("--arch needs rtlr-v2 or rtrl3-h8")?;
    let arch = Arch::parse(name)?;
    let rest = args
        .iter()
        .take(1)
        .chain(args.iter().skip(3))
        .cloned()
        .collect();
    Ok((arch, rest))
}

fn main() {
    let raw: Vec<String> = env::args().collect();
    let (arch, args) = match split_arch(&raw) {
        Ok(split) => split,
        Err(e) => {
            eprintln!("SML_RTLR_V2_GEN_FAIL\t{e}");
            std::process::exit(1);
        }
    };
    let p = |i: usize| PathBuf::from(&args[i]);
    let result = match args.get(1).map(String::as_str) {
        Some("select") if args.len() == 6 => select(&p(2), &p(3), &args[4], &p(5)),
        Some("uninterrupted") if args.len() == 6 => {
            uninterrupted(arch, &p(2), &args[3], &p(4), &p(5))
        }
        Some("step") if args.len() == 7 => match args[6].parse() {
            Ok(i) => step(arch, &p(2), &args[3], &p(4), &p(5), i),
            Err(e) => Err(e.into()),
        },
        Some("compare") if args.len() == 7 => compare(arch, &p(2), &args[3], &p(4), &p(5), &p(6)),
        _ => Err("usage: sml-rtlr-v2-generations select|uninterrupted|step|compare ...".into()),
    };
    if let Err(e) = result {
        eprintln!("{}_FAIL\t{e}", arch.prefix());
        std::process::exit(1);
    }
}
