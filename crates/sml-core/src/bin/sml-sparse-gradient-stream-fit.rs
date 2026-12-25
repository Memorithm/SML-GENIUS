//! SML-50M S0: rights-reviewed, SHA-pinned, per-document streaming fit.
//!
//! A research-only train/DEV experiment. 50M *addressable* slots are not 50M
//! learned weights and an implementation PASS is not a language-model PASS.
//! Existing SEC-prefix pilots remain unchanged.
use sml_core::{
    byte_factorization::ByteFactorization,
    elastic_ngram_paged_sha::{hex, parse_hex, sha256, Sha256},
    sparse_gradient_atlas::{
        QuantizedSparseAtlas, SparseConfig, SparseCounters, SparseGradientAtlas,
    },
};
use std::{
    collections::{HashMap, HashSet},
    env,
    error::Error,
    fs::{self, File, OpenOptions},
    io::{BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    time::Instant,
};

#[path = "sml-sparse-gradient-stream-fit/catalog.rs"]
mod catalog;
#[path = "sml-sparse-gradient-stream-fit/prospective.rs"]
mod prospective;
#[path = "sml-sparse-gradient-stream-fit/resident_pack.rs"]
mod resident_pack;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const HEADER: &str = "role\tpath\tbytes\tsha256\trights_review";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 100_000;
const MIN_DOCUMENT_BYTES: u64 = 128;
const MAX_DOCUMENT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TRAIN_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_DEV_BYTES: u64 = 256 * 1024 * 1024;
const MIN_TRAIN_BYTES: u64 = 64 * 1024 * 1024;
const MIN_DEV_BYTES: u64 = 4 * 1024 * 1024;
const PAGES_50M: u64 = 48_829;
const BATCH_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Train,
    Dev,
}

#[derive(Clone, Debug)]
struct Document {
    role: Role,
    path: PathBuf,
    length: u64,
    digest: [u8; 32],
}

struct Roster {
    entries: Vec<Document>,
    manifest_sha: String,
    train_bytes: u64,
    dev_bytes: u64,
    train_files: usize,
    dev_files: usize,
}

struct ParentProof {
    metrics_sha: String,
    q4_sha: String,
    original_unique: u64,
    original_updates: u64,
    cumulative_exposure_bytes: u64,
}

const CONTINUE_EPOCHS: u32 = 8;
const CONTINUE_SCHEMA: &str = "SML50M_STREAM_CONTINUE_V1";

fn checked_file(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("expected a regular non-symlink file".into());
    }
    Ok(meta)
}

fn checked_path(root: &Path, relative: &str) -> Result<PathBuf> {
    if relative.is_empty() || relative.len() > 1024 || relative.chars().any(char::is_control) {
        return Err("unsafe source-relative path".into());
    }
    let p = Path::new(relative);
    if !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err("absolute or non-normal source path".into());
    }
    let joined = root.join(p);
    checked_file(&joined)?;
    let canonical = fs::canonicalize(&joined)?;
    if !canonical.starts_with(root) {
        return Err("manifest source escaped the data directory".into());
    }
    Ok(canonical)
}

fn load_roster_single(
    root: &Path,
    manifest: &Path,
    minimum_train: u64,
    minimum_dev: u64,
) -> Result<Roster> {
    let canonical_root = fs::canonicalize(root)?;
    if !fs::symlink_metadata(root)?.is_dir() || fs::symlink_metadata(root)?.file_type().is_symlink()
    {
        return Err("data root must be a directory, not a symlink".into());
    }
    let info = checked_file(manifest)?;
    if info.len() == 0 || info.len() > MAX_MANIFEST_BYTES {
        return Err("manifest outside bounded size".into());
    }
    let contents = fs::read(manifest)?;
    let text = std::str::from_utf8(&contents)?;
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err("invalid document manifest header".into());
    }
    let mut entries = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_hashes = HashSet::new();
    let mut train_bytes = 0u64;
    let mut dev_bytes = 0u64;
    let mut train_files = 0usize;
    let mut dev_files = 0usize;
    let mut dev_started = false;
    for line in lines {
        if entries.len() == MAX_FILES {
            return Err("too many documents in manifest".into());
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 5 {
            return Err("invalid document manifest record".into());
        }
        let role = match fields[0] {
            "TRAIN" if !dev_started => Role::Train,
            "DEV" => {
                dev_started = true;
                Role::Dev
            }
            _ => return Err("invalid document role/order".into()),
        };
        if !matches!(
            fields[4],
            "OWNED_REVIEWED"
                | "PUBLIC_DOMAIN_REVIEWED"
                | "CC0_REVIEWED"
                | "CC_BY_ATTRIBUTION_REVIEWED"
                | "FR_OPEN_LICENSE_V2_ATTRIBUTION_REVIEWED"
                | "APACHE_2_0_ATTRIBUTION_REVIEWED"
                | "MIT_ATTRIBUTION_REVIEWED"
        ) {
            return Err("document rights have not been declared reviewed".into());
        }
        let length: u64 = fields[2].parse()?;
        if !(MIN_DOCUMENT_BYTES..=MAX_DOCUMENT_BYTES).contains(&length) {
            return Err("document byte length outside budget".into());
        }
        let digest = parse_hex(fields[3]).ok_or("invalid lowercase SHA256 field")?;
        if fields[3] != hex(&digest) {
            return Err("noncanonical SHA256 field".into());
        }
        let source = checked_path(&canonical_root, fields[1])?;
        if !seen_paths.insert(source.clone()) || !seen_hashes.insert(digest) {
            return Err("duplicate document path or source digest".into());
        }
        if checked_file(&source)?.len() != length {
            return Err("declared source size does not match on-disk file".into());
        }
        match role {
            Role::Train => {
                train_files += 1;
                train_bytes = train_bytes
                    .checked_add(length)
                    .ok_or("TRAIN size overflow")?;
                if train_bytes > MAX_TRAIN_BYTES {
                    return Err("TRAIN byte budget exceeded".into());
                }
            }
            Role::Dev => {
                dev_files += 1;
                dev_bytes = dev_bytes.checked_add(length).ok_or("DEV size overflow")?;
                if dev_bytes > MAX_DEV_BYTES {
                    return Err("DEV byte budget exceeded".into());
                }
            }
        }
        entries.push(Document {
            role,
            path: source,
            length,
            digest,
        });
    }
    if train_bytes < minimum_train || dev_bytes < minimum_dev {
        return Err("TRAIN or DEV lacks preregistered minimum data".into());
    }
    Ok(Roster {
        entries,
        manifest_sha: hex(&sha256(&contents)),
        train_bytes,
        dev_bytes,
        train_files,
        dev_files,
    })
}

fn load_roster(
    root: &Path,
    manifest: &Path,
    minimum_train: u64,
    minimum_dev: u64,
) -> Result<Roster> {
    // Training accepts exactly the pre-existing single-manifest format until
    // the global cohort/continuation gate for catalogs is qualified.
    load_roster_single(root, manifest, minimum_train, minimum_dev)
}

fn load_document(entry: &Document) -> Result<Vec<u8>> {
    let info = checked_file(&entry.path)?;
    if info.len() != entry.length {
        return Err("source file resized after roster admission".into());
    }
    let mut input = BufReader::new(File::open(&entry.path)?);
    let mut data = Vec::with_capacity(usize::try_from(entry.length)?);
    input.read_to_end(&mut data)?;
    if data.len() as u64 != entry.length || sha256(&data) != entry.digest {
        return Err("source document SHA256 changed or is invalid".into());
    }
    std::str::from_utf8(&data)?;
    Ok(data)
}

fn file_sha(path: &Path) -> Result<String> {
    checked_file(path)?;
    let mut file = BufReader::new(File::open(path)?);
    let mut state = Sha256::default();
    let mut block = [0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut block)?;
        if n == 0 {
            break;
        }
        state.update(&block[..n]);
    }
    Ok(hex(&state.finish()))
}

fn read_checkpoint_receipt(path: &Path, max_bytes: u64) -> Result<String> {
    checked_file(path)?;
    let mut buffer = Vec::new();
    File::open(path)?
        .take(max_bytes + 1)
        .read_to_end(&mut buffer)?;
    if buffer.len() as u64 > max_bytes {
        return Err("checkpoint receipt exceeds size limit".into());
    }
    Ok(String::from_utf8(buffer)?)
}

fn checked_exposure(
    train_bytes: u64,
    epochs: u32,
    verified_parent_bytes: u64,
) -> Result<(u64, u64)> {
    let additional = train_bytes
        .checked_mul(u64::from(epochs))
        .ok_or("continued exposure byte overflow")?;
    let cumulative = verified_parent_bytes
        .checked_add(additional)
        .ok_or("cumulative exposure byte overflow")?;
    Ok((additional, cumulative))
}

const BASE_RECEIPT_SCHEMA: &str = "SML50M_STREAM_V1";
const BASE_RECEIPT_COLUMNS: &str = "schema\tmanifest_sha256\tcapacity_slots\tlearned_unique\tparameter_updates\ttrain_files\ttrain_bytes\ttrain_events\ttrain_bpc\tdev_files\tdev_bytes\tdev_events\tdev_f32_bpc\tdev_q4_bpc\tq4_minus_f32_bpc\ttrain_elapsed_s\ttrain_events_per_s\tmaster_bytes\tq4_bytes\tfactorization\tq4_sha256\tsnapshot_sha256\ttest\tpublication";
const CONTINUE_RECEIPT_COLUMNS: &str = "\tparent_metrics_sha256\tparent_q4_sha256\tadditional_epochs\tadditional_train_bytes\tcumulative_exposure_bytes\tadditional_parameter_updates\tnew_distinct_touched";

struct ContinuationAnchor<'a> {
    parent_metrics_sha: &'a str,
    base_metrics: &'a Path,
}

fn strict_receipt<'a>(raw: &'a str, expected_schema: &str) -> Result<Vec<&'a str>> {
    let (header, row) = raw
        .strip_suffix('\n')
        .ok_or("receipt not line terminated")?
        .split_once('\n')
        .ok_or("receipt header missing")?;
    let (expected_header, width) = if expected_schema == BASE_RECEIPT_SCHEMA {
        (BASE_RECEIPT_COLUMNS.to_owned(), 24)
    } else {
        (
            format!("{BASE_RECEIPT_COLUMNS}{CONTINUE_RECEIPT_COLUMNS}"),
            31,
        )
    };
    let fields = row.split('\t').collect::<Vec<_>>();
    if raw.contains('\r')
        || row.contains('\n')
        || header != expected_header
        || fields.len() != width
        || fields[0] != expected_schema
    {
        return Err("unsupported pinned training receipt".into());
    }
    for i in [1, 20, 21] {
        let bytes = parse_hex(fields[i]).ok_or("invalid receipt digest")?;
        if hex(&bytes) != fields[i] {
            return Err("noncanonical receipt digest".into());
        }
    }
    if fields[19] != "msb_tree" || fields[22] != "UNOPENED" || fields[23] != "NOT_PROMOTED" {
        return Err("receipt model or evaluation scope differs".into());
    }
    Ok(fields)
}

fn pinned_continuation_exposure(
    parent: &str,
    anchor: &ContinuationAnchor<'_>,
) -> Result<(u64, u64)> {
    // The operator must supply an independent pin from an admitted evidence
    // source; an adjacent checksum computed from these files proves nothing.
    if hex(&sha256(parent.as_bytes())) != anchor.parent_metrics_sha {
        return Err("continuation parent receipt does not match the independent pin".into());
    }
    let newer = strict_receipt(parent, CONTINUE_SCHEMA)?;
    let older_raw = read_checkpoint_receipt(anchor.base_metrics, 4096)?;
    if hex(&sha256(older_raw.as_bytes())) != newer[24] {
        return Err("base receipt does not match the pinned parent lineage".into());
    }
    let older = strict_receipt(&older_raw, BASE_RECEIPT_SCHEMA)?;
    if [1, 2, 5, 6, 9, 10, 17, 18, 19]
        .into_iter()
        .any(|i| newer[i] != older[i])
        || newer[25] != older[20]
        || newer[26] != "8"
    {
        return Err("pinned lineage differs in corpus, dimensions or epoch count".into());
    }
    let bytes = older[6].parse::<u64>()?;
    let (delta_bytes, cumulative) = checked_exposure(bytes, CONTINUE_EPOCHS, bytes)?;
    let train_targets = expected_events(bytes, older[5].parse()?, CONTINUE_EPOCHS)?;
    let old_targets = expected_events(bytes, older[5].parse()?, 1)?;
    let dev_targets = expected_events(older[10].parse()?, older[9].parse()?, 1)?;
    let total_bits = train_targets
        .checked_add(old_targets)
        .and_then(|v| v.checked_mul(8))
        .ok_or("lineage bit counter overflow")?;
    let newer_unique = newer[3].parse::<u64>()?;
    let older_unique = older[3].parse::<u64>()?;
    let newer_updates = newer[4].parse::<u64>()?;
    let older_updates = older[4].parse::<u64>()?;
    let expected_delta = train_targets
        .checked_mul(136)
        .ok_or("lineage update count overflow")?;
    if bytes == 0
        || train_targets == 0
        || dev_targets == 0
        || newer[27].parse::<u64>()? != delta_bytes
        || newer[28].parse::<u64>()? != cumulative
        || older[7].parse::<u64>()? != old_targets
        || newer[7].parse::<u64>()? != train_targets
        || older[11].parse::<u64>()? != dev_targets
        || newer[11].parse::<u64>()? != dev_targets
        || newer_updates.checked_sub(older_updates) != Some(newer[29].parse()?)
        || newer[29].parse::<u64>()? != expected_delta
        || older_updates
            != old_targets
                .checked_mul(136)
                .ok_or("base update count overflow")?
        || newer_unique.checked_sub(older_unique) != Some(newer[30].parse()?)
        || newer_unique > newer[2].parse::<u64>()?
        || older_unique > older_updates
        || newer_unique > newer_updates
    {
        return Err("pinned lineage accounting differs from the roster".into());
    }
    Ok((cumulative, total_bits))
}

fn open_verified_parent(
    parent: &Path,
    output: &Path,
    roster: &Roster,
    config: SparseConfig,
    factorization: ByteFactorization,
    anchor: Option<&ContinuationAnchor<'_>>,
) -> Result<(SparseGradientAtlas, ParentProof)> {
    let info = fs::symlink_metadata(parent)?;
    if !info.is_dir() || info.file_type().is_symlink() {
        return Err("parent checkpoint directory is not a regular directory".into());
    }
    if fs::canonicalize(
        output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .starts_with(fs::canonicalize(parent)?)
    {
        return Err("new output must not be inside the parent checkpoint".into());
    }
    let contents = read_checkpoint_receipt(&parent.join("metrics.tsv"), 4096)?;
    let metrics_sha = hex(&sha256(contents.as_bytes()));
    let complete = read_checkpoint_receipt(&parent.join("COMPLETE"), 256)?;
    let parent_schema = if anchor.is_some() {
        CONTINUE_SCHEMA
    } else {
        BASE_RECEIPT_SCHEMA
    };
    if complete != format!("{parent_schema}\t{metrics_sha}\n") {
        return Err("parent is incomplete or its metrics digest changed".into());
    }
    let lines = contents.lines().collect::<Vec<_>>();
    if lines.len() != 2 || !lines[0].starts_with("schema\tmanifest_sha256\t") {
        return Err("parent metrics format invalid".into());
    }
    let fields = lines[1].split('\t').collect::<Vec<_>>();
    if fields.len() != if anchor.is_some() { 31 } else { 24 }
        || fields[0] != parent_schema
        || fields[1] != roster.manifest_sha
        || fields[2].parse::<u64>()? != config.total_parameters()
        || fields[5].parse::<usize>()? != roster.train_files
        || fields[6].parse::<u64>()? != roster.train_bytes
        || fields[9].parse::<usize>()? != roster.dev_files
        || fields[10].parse::<u64>()? != roster.dev_bytes
        || fields[17].parse::<u64>()? != config.train_master_bytes()
        || fields[18].parse::<u64>()? != config.packed_q4_bytes()
        || fields[19] != "msb_tree"
        || factorization != ByteFactorization::MsbTree
        || fields[22] != "UNOPENED"
        || fields[23] != "NOT_PROMOTED"
    {
        return Err("parent schema, corpus, dimensions or rights mismatch".into());
    }
    let (exposure, expected_parent_bits) = match anchor {
        Some(a) => {
            let (bytes, bits) = pinned_continuation_exposure(&contents, a)?;
            (bytes, Some(bits))
        }
        None => (fields[6].parse::<u64>()?, None),
    };
    let q4_sha = file_sha(&parent.join("weights.q4"))?;
    if fields[20] != q4_sha || fields[21] != file_sha(&parent.join("snapshot.tsv"))? {
        return Err("parent Q4 or snapshot no longer matches released metrics".into());
    }
    let original = SparseGradientAtlas::reopen(parent, config)?;
    let original_counters = original.counters();
    if original.factorization() != factorization
        || expected_parent_bits.is_some_and(|bits| bits != original_counters.supervised_bits)
        || original.counters().distinct_updated_parameters != fields[3].parse::<u64>()?
        || original.counters().parameter_updates != fields[4].parse::<u64>()?
    {
        return Err("parent atlas accounting or MSB-tree factorization differs".into());
    }
    let proof = ParentProof {
        metrics_sha,
        q4_sha,
        original_unique: original.counters().distinct_updated_parameters,
        original_updates: original.counters().parameter_updates,
        cumulative_exposure_bytes: exposure,
    };
    drop(original);
    fs::create_dir(output)?;
    // Create all three required files exclusively in the fresh output root;
    // no weights are ever updated inside the parent checkpoint directory.
    for name in ["master.f32", "touched.bit", "snapshot.tsv"] {
        let source = parent.join(name);
        checked_file(&source)?;
        let dest = output.join(name);
        let mut dest_file = OpenOptions::new().write(true).create_new(true).open(dest)?;
        let mut source_file = BufReader::new(File::open(source)?);
        std::io::copy(&mut source_file, &mut dest_file)?;
        dest_file.sync_all()?;
    }
    if file_sha(&output.join("snapshot.tsv"))? != fields[21] {
        return Err("copied parent snapshot differs from the verified receipt".into());
    }
    let reopened = SparseGradientAtlas::reopen(output, config)?;
    if reopened.factorization() != factorization
        || !same_learning_counters(reopened.counters(), original_counters)
    {
        return Err("copied parent checkpoint failed independent revalidation".into());
    }
    Ok((reopened, proof))
}

#[derive(Clone, Copy)]
struct Limits {
    min_train: u64,
    min_dev: u64,
}

#[derive(Clone, Copy)]
struct TrainingMode<'a> {
    epochs: u32,
    parent: Option<&'a Path>,
    anchor: Option<&'a ContinuationAnchor<'a>>,
    order: Option<TrainOrderInput<'a>>,
}

const TRAIN_ORDER_SCHEMA: &str = "SML_TUTOR_NATIVE_TRAIN_ORDER_V1";

#[derive(Clone, Copy)]
struct TrainOrderInput<'a> {
    path: &'a Path,
    pin: &'a str,
}

fn pinned_train_order(
    input: TrainOrderInput<'_>,
    roster: &Roster,
    parent_pin: &str,
) -> Result<Vec<usize>> {
    let source = read_checkpoint_receipt(input.path, 8 * 1024 * 1024)?;
    if hex(&sha256(source.as_bytes())) != input.pin {
        return Err("training plan does not match independent digest".into());
    }
    let mut lines = source
        .strip_suffix('\n')
        .ok_or("training plan missing final newline")?
        .split('\n');
    if lines.next() != Some(TRAIN_ORDER_SCHEMA)
        || lines.next() != Some(&roster.manifest_sha)
        || lines.next() != Some(parent_pin)
    {
        return Err("training plan corpus or checkpoint scope mismatch".into());
    }
    let mut train: HashMap<_, _> = roster
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.role == Role::Train)
        .map(|(i, entry)| (hex(&entry.digest), i))
        .collect();
    let mut permutation = Vec::with_capacity(train.len());
    for line in lines {
        permutation.push(
            train
                .remove(line)
                .ok_or("invalid or repeated TRAIN document")?,
        );
    }
    if permutation.is_empty() || !train.is_empty() {
        return Err("training plan must cover every TRAIN document exactly once".into());
    }
    Ok(permutation)
}

fn expected_events(bytes: u64, files: usize, epochs: u32) -> Result<u64> {
    let context = u64::try_from(files)?
        .checked_mul(2)
        .ok_or("context size overflow")?;
    let targets = bytes
        .checked_sub(context)
        .ok_or("context exceeds roster bytes")?;
    Ok(targets
        .checked_mul(u64::from(epochs))
        .ok_or("event count overflow")?)
}

fn check_training_receipt(
    before: SparseCounters,
    after: SparseCounters,
    seen: u64,
    expected: u64,
) -> Result<()> {
    // The full-document atlas predicts eight bits per target byte, and
    // train_bit performs 17 feature updates regardless of address aliasing.
    const BITS: u64 = 8;
    const FEATURES_PER_BIT: u64 = 17;
    let bits = expected.checked_mul(BITS).ok_or("bit count overflow")?;
    let updates = bits
        .checked_mul(FEATURES_PER_BIT)
        .ok_or("update count overflow")?;
    if expected == 0
        || seen != expected
        || after.supervised_bits.checked_sub(before.supervised_bits) != Some(bits)
        || after
            .parameter_updates
            .checked_sub(before.parameter_updates)
            != Some(updates)
        || after.distinct_updated_parameters < before.distinct_updated_parameters
    {
        return Err("TRAIN receipt does not match the document roster".into());
    }
    Ok(())
}

fn same_learning_counters(a: SparseCounters, b: SparseCounters) -> bool {
    a.supervised_bits == b.supervised_bits
        && a.parameter_updates == b.parameter_updates
        && a.distinct_updated_parameters == b.distinct_updated_parameters
}

fn dev_event_counts_match(expected: u64, f32_observed: u64, q4_observed: u64) -> bool {
    expected > 0 && f32_observed == expected && q4_observed == expected
}

fn train_stream(
    data_root: &Path,
    manifest: &Path,
    output: &Path,
    config: SparseConfig,
    factorization: ByteFactorization,
    limits: Limits,
    mode: TrainingMode<'_>,
) -> Result<()> {
    let epochs = mode.epochs;
    let parent = mode.parent;
    if !(1..=CONTINUE_EPOCHS).contains(&epochs)
        || parent.is_some() != (epochs == CONTINUE_EPOCHS)
        || (mode.anchor.is_some() && parent.is_none())
    {
        return Err(
            "only one fresh epoch or the frozen eight-epoch continuation is allowed".into(),
        );
    }
    if output.exists() || output == data_root || output == manifest {
        return Err("model output already exists or overlaps input".into());
    }
    // Prevent writing inside the source tree, even when a different pathname
    // is used for the same physical root.
    let root_canonical = fs::canonicalize(data_root)?;
    let output_parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let output_parent_canonical = fs::canonicalize(output_parent)?;
    if output_parent_canonical.starts_with(&root_canonical) {
        return Err("output must not contaminate the source document tree".into());
    }
    let roster = load_roster(data_root, manifest, limits.min_train, limits.min_dev)?;
    let train_indices = match mode.order {
        Some(plan) => pinned_train_order(
            plan,
            &roster,
            mode.anchor
                .ok_or("plan requires pinned checkpoint")?
                .parent_metrics_sha,
        )?,
        None => roster
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.role == Role::Train)
            .map(|(i, _)| i)
            .collect(),
    };
    let expected_train = expected_events(roster.train_bytes, roster.train_files, epochs)?;
    let expected_dev = expected_events(roster.dev_bytes, roster.dev_files, 1)?;
    let parent_canonical = match parent {
        Some(model) => {
            let canon = fs::canonicalize(model)?;
            if canon.starts_with(&root_canonical) || canon.starts_with(output) {
                return Err("parent checkpoint overlaps input or new output".into());
            }
            Some(canon)
        }
        None => None,
    };
    let start = Instant::now();
    let (mut atlas, parent_proof) = match parent_canonical.as_deref() {
        Some(model) => {
            let (atlas, proof) =
                open_verified_parent(model, output, &roster, config, factorization, mode.anchor)?;
            (atlas, Some(proof))
        }
        None => (
            SparseGradientAtlas::create_with_factorization(output, config, factorization)?,
            None,
        ),
    };
    // Compute once before training. Both the receipt and CLI marker use this value.
    let continuation_exposure = parent_proof
        .as_ref()
        .map(|proof| checked_exposure(roster.train_bytes, epochs, proof.cumulative_exposure_bytes))
        .transpose()?;
    let before_training = atlas.counters();
    let mut train_loss = 0f64;
    let mut train_events = 0u64;
    for _epoch in 0..epochs {
        for &index in &train_indices {
            let entry = &roster.entries[index];
            let bytes = load_document(entry)?;
            let (loss, events) = atlas.train_document_grouped(&bytes, BATCH_BYTES)?;
            train_loss += loss;
            train_events = train_events
                .checked_add(events)
                .ok_or("TRAIN events overflow")?;
        }
    }
    let elapsed_train = start.elapsed().as_secs_f64();
    check_training_receipt(
        before_training,
        atlas.counters(),
        train_events,
        expected_train,
    )?;
    if !train_loss.is_finite() || atlas.counters().distinct_updated_parameters == 0 {
        return Err("no supervised training achieved".into());
    }
    // Commit only a complete TRAIN epoch. An interrupted write leaves no
    // COMPLETE marker and is not an admitted recoverable checkpoint.
    atlas.checkpoint(output)?;
    let trained = atlas.counters();
    let mut dev_f32_loss = 0f64;
    let mut dev_events = 0u64;
    for entry in roster.entries.iter().filter(|d| d.role == Role::Dev) {
        let bytes = load_document(entry)?;
        let (loss, events) = atlas.evaluate_document_grouped(&bytes, BATCH_BYTES)?;
        dev_f32_loss += loss;
        dev_events = dev_events
            .checked_add(events)
            .ok_or("DEV events overflow")?;
    }
    let assessed = atlas.counters();
    if dev_events != expected_dev || !same_learning_counters(assessed, trained) {
        return Err("DEV changed learning state or contains no predictions".into());
    }
    let q4_path = output.join("weights.q4");
    atlas.export_q4(&q4_path)?;
    let mut quantized =
        QuantizedSparseAtlas::open_with_factorization(&q4_path, config, factorization)?;
    let mut dev_q4_loss = 0f64;
    let mut dev_q4_events = 0u64;
    for entry in roster.entries.iter().filter(|d| d.role == Role::Dev) {
        let bytes = load_document(entry)?;
        let (loss, events) = quantized.evaluate_document_grouped(&bytes, BATCH_BYTES)?;
        dev_q4_loss += loss;
        dev_q4_events = dev_q4_events
            .checked_add(events)
            .ok_or("Q4 events overflow")?;
    }
    if !dev_event_counts_match(expected_dev, dev_events, dev_q4_events)
        || !dev_f32_loss.is_finite()
        || !dev_q4_loss.is_finite()
    {
        return Err("F32/Q4 DEV comparison incomplete".into());
    }
    // A separate reopening checks final checkpoint hashes and configuration.
    let reopened = SparseGradientAtlas::reopen(output, config)?;
    if reopened.factorization() != factorization
        || !same_learning_counters(reopened.counters(), trained)
    {
        return Err("checkpoint roundtrip failed".into());
    }
    let train_bpc = train_loss / train_events as f64;
    let dev_f32_bpc = dev_f32_loss / dev_events as f64;
    let dev_q4_bpc = dev_q4_loss / dev_q4_events as f64;
    let throughput = train_events as f64 / elapsed_train.max(1e-9);
    let q4_sha = file_sha(&q4_path)?;
    let snapshot_sha = file_sha(&output.join("snapshot.tsv"))?;
    let mut metric = format!(
        "schema\tmanifest_sha256\tcapacity_slots\tlearned_unique\tparameter_updates\ttrain_files\ttrain_bytes\ttrain_events\ttrain_bpc\tdev_files\tdev_bytes\tdev_events\tdev_f32_bpc\tdev_q4_bpc\tq4_minus_f32_bpc\ttrain_elapsed_s\ttrain_events_per_s\tmaster_bytes\tq4_bytes\tfactorization\tq4_sha256\tsnapshot_sha256\ttest\tpublication\nSML50M_STREAM_V1\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{train_bpc:.9}\t{}\t{}\t{}\t{dev_f32_bpc:.9}\t{dev_q4_bpc:.9}\t{:.9}\t{elapsed_train:.3}\t{throughput:.3}\t{}\t{}\t{}\t{}\t{}\tUNOPENED\tNOT_PROMOTED\n",
        roster.manifest_sha,
        config.total_parameters(),
        trained.distinct_updated_parameters,
        trained.parameter_updates,
        roster.train_files,
        roster.train_bytes,
        train_events,
        roster.dev_files,
        roster.dev_bytes,
        dev_events,
        dev_q4_bpc - dev_f32_bpc,
        config.train_master_bytes(),
        config.packed_q4_bytes(),
        match factorization {
            ByteFactorization::IndependentBits => "independent_bits",
            ByteFactorization::MsbTree => "msb_tree",
        },
        q4_sha,
        snapshot_sha,
    );
    let schema = if let Some(proof) = &parent_proof {
        let (additional_bytes, total_bytes) =
            continuation_exposure.ok_or("missing verified continuation exposure")?;
        let additional_parameter_updates = trained
            .parameter_updates
            .checked_sub(proof.original_updates)
            .ok_or("model update counters decreased")?;
        let additional_unique_touches = trained
            .distinct_updated_parameters
            .checked_sub(proof.original_unique)
            .ok_or("model unique touched counters decreased")?;
        let items = metric.lines().collect::<Vec<_>>();
        if items.len() != 2 {
            return Err("internal metric serialization unexpected".into());
        }
        let schema = if mode.order.is_some() {
            "SML50M_TUTOR_PLAN_EXPERIMENT_V1"
        } else {
            CONTINUE_SCHEMA
        };
        metric = format!(
            "{}\tparent_metrics_sha256\tparent_q4_sha256\tadditional_epochs\tadditional_train_bytes\tcumulative_exposure_bytes\tadditional_parameter_updates\tnew_distinct_touched\n{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            items[0],
            items[1].replacen("SML50M_STREAM_V1", schema, 1),
            proof.metrics_sha,
            proof.q4_sha,
            epochs,
            additional_bytes,
            total_bytes,
            additional_parameter_updates,
            additional_unique_touches,
        );
        schema
    } else {
        "SML50M_STREAM_V1"
    };
    let mut report = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("metrics.tsv"))?;
    report.write_all(metric.as_bytes())?;
    report.sync_all()?;
    let metrics_sha = file_sha(&output.join("metrics.tsv"))?;
    let (marker, seal) = if let Some(plan) = mode.order {
        let mut order_receipt = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output.join("train-order.tsv"))?;
        writeln!(
            order_receipt,
            "SML_TUTOR_NATIVE_TRAIN_RECEIPT_V1\t{}\t{}\t{}\t{}",
            plan.pin,
            roster.manifest_sha,
            mode.anchor
                .ok_or("plan requires pinned checkpoint")?
                .parent_metrics_sha,
            metrics_sha,
        )?;
        order_receipt.sync_all()?;
        let order_sha = file_sha(&output.join("train-order.tsv"))?;
        // Never allow this pilot to masquerade as an ordinary admitted parent.
        (
            "COMPLETE_TUTOR_EXPERIMENT",
            format!("{schema}\t{metrics_sha}\t{order_sha}\n"),
        )
    } else {
        ("COMPLETE", format!("{schema}\t{metrics_sha}\n"))
    };
    // MUST be written last; publication/SCIENCE remain deliberately false.
    let mut complete = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join(marker))?;
    complete.write_all(seal.as_bytes())?;
    complete.sync_all()?;
    File::open(output)?.sync_all()?;
    print!("{metric}");
    if let Some((_, total_bytes)) = continuation_exposure {
        println!(
            "SML50M_CONTINUE_DONE additional_epochs={epochs} unique_train_bytes={} total_exposure_bytes={} updated={} model_promoted=false test=UNOPENED",
            roster.train_bytes,
            total_bytes,
            trained.distinct_updated_parameters,
        );
    } else {
        println!("SML50M_STREAM_DONE source_docs={} train_bytes={} dev_bytes={} updated={} model_promoted=false test=UNOPENED", roster.entries.len(), roster.train_bytes, roster.dev_bytes, trained.distinct_updated_parameters);
    }
    Ok(())
}

fn cli(args: &[String]) -> Result<()> {
    if args
        .get(1)
        .is_some_and(|flag| flag == "--verify-prospective-wikimedia-v1")
    {
        return prospective::cli(args);
    }
    if args
        .get(1)
        .is_some_and(|flag| flag == "--run-prospective-wikimedia-pair-v1")
    {
        return prospective::run_cli(args);
    }
    if args
        .get(1)
        .is_some_and(|flag| flag == "--prepare-french-resident-pack-v1")
    {
        return resident_pack::cli(args);
    }
    if args
        .get(1)
        .is_some_and(|flag| flag == "--prepare-a10-language-frames-v1")
    {
        return resident_pack::a10_cli(args);
    }
    if args
        .get(1)
        .is_some_and(|flag| flag == "--seal-a10-frame-v1")
    {
        return resident_pack::a10_seal_cli(args);
    }
    let usage = "usage: sml-sparse-gradient-stream-fit (--stream-50m-msb|--stream-50m-bits) DATA_ROOT MANIFEST.tsv NEW_OUTPUT_DIR | --continue-50m-msb-8 PARENT_MODEL DATA_ROOT MANIFEST.tsv NEW_OUTPUT_DIR | --continue-50m-msb-8-pinned-v1 PARENT_MODEL INDEPENDENT_PARENT_METRICS_SHA BASE_RECEIPT DATA_ROOT MANIFEST.tsv NEW_OUTPUT_DIR | --continue-50m-msb-8-tutor-plan-v1 PARENT_MODEL INDEPENDENT_PARENT_METRICS_SHA BASE_RECEIPT DATA_ROOT MANIFEST.tsv PLAN.tsv INDEPENDENT_PLAN_SHA NEW_OUTPUT_DIR | --verify-pinned-continuation-v1 PARENT_RECEIPT INDEPENDENT_PARENT_METRICS_SHA BASE_RECEIPT | --verify-corpus-catalog-v1 DATA_ROOT CATALOG.tsv EXPECTED_CATALOG_SHA";
    if let [_, flag, receipt, pin, base] = args {
        if flag == "--verify-pinned-continuation-v1" {
            let raw = read_checkpoint_receipt(Path::new(receipt), 4096)?;
            let (bytes, bits) = pinned_continuation_exposure(
                &raw,
                &ContinuationAnchor {
                    parent_metrics_sha: pin,
                    base_metrics: Path::new(base),
                },
            )?;
            println!("SML_PINNED_CONTINUATION_RECEIPTS_OK exposure_bytes={bytes} supervised_bits={bits} model_opened=false test=UNOPENED");
            return Ok(());
        }
    }
    if let [_, flag, root, catalog, pin] = args {
        if flag == "--verify-corpus-catalog-v1" {
            if !catalog::looks_like_catalog(Path::new(catalog))? {
                return Err("not an explicit catalog".into());
            }
            let roster = catalog::load_catalog(
                Path::new(root),
                Path::new(catalog),
                Some(pin),
                MIN_TRAIN_BYTES,
                MIN_DEV_BYTES,
            )?;
            for e in &roster.entries {
                load_document(e)?;
            }
            println!("SML_NATIVE_CATALOG_VERIFIED manifest_sha256={} train_files={} train_bytes={} dev_files={} dev_bytes={} test=UNOPENED model_opened=false training_started=false",roster.manifest_sha,roster.train_files,roster.train_bytes,roster.dev_files,roster.dev_bytes);
            return Ok(());
        }
    }
    let anchor;
    let mut order = None;
    let (factorization, parent, root, manifest, output, epochs, anchor_ref) = match args {
        [_, flag, root, manifest, output] => {
            let factorization = match flag.as_str() {
                "--stream-50m-msb" => ByteFactorization::MsbTree,
                "--stream-50m-bits" => ByteFactorization::IndependentBits,
                _ => return Err(usage.into()),
            };
            (
                factorization,
                None,
                root.as_str(),
                manifest.as_str(),
                output.as_str(),
                1,
                None,
            )
        }
        [_, flag, parent, root, manifest, output] if flag == "--continue-50m-msb-8" => (
            ByteFactorization::MsbTree,
            Some(Path::new(parent)),
            root.as_str(),
            manifest.as_str(),
            output.as_str(),
            CONTINUE_EPOCHS,
            None,
        ),
        [_, flag, parent, pin, base, root, manifest, output]
            if flag == "--continue-50m-msb-8-pinned-v1" =>
        {
            anchor = ContinuationAnchor {
                parent_metrics_sha: pin,
                base_metrics: Path::new(base),
            };
            (
                ByteFactorization::MsbTree,
                Some(Path::new(parent)),
                root.as_str(),
                manifest.as_str(),
                output.as_str(),
                CONTINUE_EPOCHS,
                Some(&anchor),
            )
        }
        [_, flag, parent, pin, base, root, manifest, plan, plan_pin, output]
            if flag == "--continue-50m-msb-8-tutor-plan-v1" =>
        {
            anchor = ContinuationAnchor {
                parent_metrics_sha: pin,
                base_metrics: Path::new(base),
            };
            order = Some(TrainOrderInput {
                path: Path::new(plan),
                pin: plan_pin,
            });
            (
                ByteFactorization::MsbTree,
                Some(Path::new(parent)),
                root.as_str(),
                manifest.as_str(),
                output.as_str(),
                CONTINUE_EPOCHS,
                Some(&anchor),
            )
        }
        _ => return Err(usage.into()),
    };
    train_stream(
        Path::new(root),
        Path::new(manifest),
        Path::new(output),
        SparseConfig {
            pages: PAGES_50M,
            max_cached_pages: 32,
            learning_rate: 0.15,
        },
        factorization,
        Limits {
            min_train: MIN_TRAIN_BYTES,
            min_dev: MIN_DEV_BYTES,
        },
        TrainingMode {
            epochs,
            parent,
            anchor: anchor_ref,
            order,
        },
    )
}

fn main() {
    let args = env::args().collect::<Vec<_>>();
    if let Err(error) = cli(&args) {
        eprintln!("SML50M_STREAM_FAIL {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };
    static SERIAL: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        home: PathBuf,
        data: PathBuf,
        manifest: PathBuf,
        output: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let seed = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let home = env::temp_dir().join(format!(
                "sml50m-stream-{}-{seed}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed),
            ));
            let data = home.join("data");
            fs::create_dir_all(&data).unwrap();
            Self {
                manifest: home.join("manifest.tsv"),
                output: home.join("model"),
                home,
                data,
            }
        }
        fn make_doc(&self, name: &str, content: &[u8]) -> String {
            let path = self.data.join(name);
            fs::write(path, content).unwrap();
            format!(
                "{}\t{}\t{}\t{}\tOWNED_REVIEWED\n",
                if name.starts_with("train") {
                    "TRAIN"
                } else {
                    "DEV"
                },
                name,
                content.len(),
                hex(&sha256(content)),
            )
        }
        fn write_manifest(&self, body: &str) {
            fs::write(&self.manifest, format!("{HEADER}\n{body}")).unwrap();
        }
        fn run(&self) -> Result<()> {
            train_stream(
                &self.data,
                &self.manifest,
                &self.output,
                SparseConfig {
                    pages: 8,
                    max_cached_pages: 2,
                    learning_rate: 0.15,
                },
                ByteFactorization::MsbTree,
                Limits {
                    min_train: 256,
                    min_dev: 128,
                },
                TrainingMode {
                    epochs: 1,
                    parent: None,
                    anchor: None,
                    order: None,
                },
            )
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.home).ok();
        }
    }

    #[test]
    fn bounded_document_stream_produces_reopenable_f32_and_q4() {
        let fx = Fixture::new();
        let mut rows = fx.make_doc("train1.bin", &vec![b'a'; 512]);
        rows.push_str(&fx.make_doc("train2.bin", &vec![b'b'; 512]));
        rows.push_str(&fx.make_doc("dev1.bin", &vec![b'a'; 256]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        let report = fs::read_to_string(fx.output.join("metrics.tsv")).unwrap();
        assert!(report.contains("SML50M_STREAM_V1"));
        assert!(report.contains("UNOPENED\tNOT_PROMOTED"));
        assert_eq!(report.lines().nth(1).unwrap().split('\t').count(), 24);
        assert_eq!(
            fs::metadata(fx.output.join("master.f32")).unwrap().len(),
            8 * 4096
        );
        assert_eq!(
            fs::metadata(fx.output.join("weights.q4")).unwrap().len(),
            8 * 512
        );
        assert!(fx.output.join("COMPLETE").is_file());
        let original = fs::read(fx.output.join("master.f32")).unwrap();
        assert!(fx.run().is_err());
        assert_eq!(original, fs::read(fx.output.join("master.f32")).unwrap());
    }

    #[test]
    fn frozen_continuation_updates_new_checkpoint_and_preserves_parent() {
        let fx = Fixture::new();
        let mut rows = fx.make_doc("train1.bin", &vec![b'a'; 512]);
        rows.push_str(&fx.make_doc("train2.bin", &vec![b'b'; 512]));
        rows.push_str(&fx.make_doc("dev1.bin", &vec![b'c'; 256]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        let parent_master_sha = file_sha(&fx.output.join("master.f32")).unwrap();
        let parent_complete = fs::read_to_string(fx.output.join("COMPLETE")).unwrap();
        let continued = fx.home.join("continued");
        let config = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        train_stream(
            &fx.data,
            &fx.manifest,
            &continued,
            config,
            ByteFactorization::MsbTree,
            Limits {
                min_train: 256,
                min_dev: 128,
            },
            TrainingMode {
                epochs: CONTINUE_EPOCHS,
                parent: Some(&fx.output),
                anchor: None,
                order: None,
            },
        )
        .unwrap();
        let metrics = fs::read_to_string(continued.join("metrics.tsv")).unwrap();
        assert!(metrics.contains(CONTINUE_SCHEMA));
        assert_eq!(metrics.lines().nth(1).unwrap().split('\t').count(), 31);
        assert!(metrics.contains("UNOPENED\tNOT_PROMOTED"));
        assert!(continued.join("COMPLETE").exists());
        assert_eq!(
            file_sha(&fx.output.join("master.f32")).unwrap(),
            parent_master_sha
        );
        assert_eq!(
            fs::read_to_string(fx.output.join("COMPLETE")).unwrap(),
            parent_complete
        );
        assert!(train_stream(
            &fx.data,
            &fx.manifest,
            &continued,
            config,
            ByteFactorization::MsbTree,
            Limits {
                min_train: 256,
                min_dev: 128
            },
            TrainingMode {
                epochs: CONTINUE_EPOCHS,
                parent: Some(&fx.output),
                anchor: None,
                order: None,
            },
        )
        .is_err());
    }

    #[test]
    fn continued_training_rejects_modified_parent_receipt_or_manifest() {
        let fx = Fixture::new();
        let mut rows = fx.make_doc("train1.bin", &vec![b'a'; 512]);
        rows.push_str(&fx.make_doc("dev1.bin", &vec![b'c'; 256]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        fs::write(fx.output.join("COMPLETE"), "fake complete\n").unwrap();
        let dest = fx.home.join("untrusted");
        assert!(train_stream(
            &fx.data,
            &fx.manifest,
            &dest,
            SparseConfig {
                pages: 8,
                max_cached_pages: 2,
                learning_rate: 0.15
            },
            ByteFactorization::MsbTree,
            Limits {
                min_train: 256,
                min_dev: 128
            },
            TrainingMode {
                epochs: CONTINUE_EPOCHS,
                parent: Some(&fx.output),
                anchor: None,
                order: None,
            },
        )
        .is_err());
        assert!(!dest.join("COMPLETE").exists());
    }

    #[test]
    fn manifest_validation_rejects_leakage_and_unreviewed_corpora() {
        let fx = Fixture::new();
        let a = vec![b'a'; 512];
        let b = vec![b'b'; 256];
        let train = fx.make_doc("train.bin", &a);
        let dev = fx.make_doc("dev.bin", &b);
        fx.write_manifest(&(train.clone() + &dev));
        assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_ok());
        fx.write_manifest(&(dev.clone() + &train));
        assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_err());
        fx.write_manifest(&(train.clone() + &train));
        assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_err());
        fx.write_manifest(&(train.clone() + &dev.replace("OWNED_REVIEWED", "UNREVIEWED")));
        assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_err());
        fx.write_manifest(&(train.clone() + &dev));
        assert!(load_roster(&fx.data, &fx.manifest, 10000, 128).is_err());
        assert!(!fx.output.exists());
    }

    #[test]
    fn scoped_open_license_labels_are_opt_in_and_unqualified_labels_fail() {
        let fx = Fixture::new();
        let train = fx.make_doc("train.bin", &vec![b'a'; 512]);
        let dev = fx.make_doc("dev.bin", &vec![b'b'; 256]);
        for label in [
            "CC0_REVIEWED",
            "CC_BY_ATTRIBUTION_REVIEWED",
            "FR_OPEN_LICENSE_V2_ATTRIBUTION_REVIEWED",
            "APACHE_2_0_ATTRIBUTION_REVIEWED",
            "MIT_ATTRIBUTION_REVIEWED",
        ] {
            let approved = train.replace("OWNED_REVIEWED", label);
            fx.write_manifest(&(approved + &dev));
            assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_ok());
        }
        for label in [
            "PD_CLAIM",
            "CC_BY_ATTRIBUTION",
            "CC_BY_SA",
            "CC_BY_NC",
            "CC0",
            "ETALAB",
            "LICENCE_OUVERTE",
            "OPEN_LICENSE",
            "FR_OPEN_LICENSE_V2",
            "APACHE_CLAIM",
            "MIT_CLAIM",
            "apache-2.0",
            "mit",
            "WTFPL",
            "UNKNOWN_CLAIM",
            "UNREVIEWED",
        ] {
            let unqualified = train.replace("OWNED_REVIEWED", label);
            fx.write_manifest(&(unqualified + &dev));
            assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_err());
        }
        assert!(!fx.output.exists());
    }

    #[test]
    fn corrupt_source_and_path_escape_never_complete() {
        let fx = Fixture::new();
        let a = vec![b'0'; 512];
        let b = vec![b'1'; 256];
        let train = fx.make_doc("train.bin", &a);
        let dev = fx.make_doc("dev.bin", &b);
        let bad = train.replace(&hex(&sha256(&a)), &"0".repeat(64));
        fx.write_manifest(&(bad + &dev));
        assert!(fx.run().is_err());
        assert!(!fx.output.join("COMPLETE").exists());
        fx.write_manifest(&(train.clone() + &dev));
        fs::write(fx.data.join("train.bin"), vec![b'z'; 512]).unwrap();
        let admitted = load_roster(&fx.data, &fx.manifest, 256, 128).unwrap();
        assert!(load_document(&admitted.entries[0]).is_err());
        assert!(!fx.output.join("COMPLETE").exists());
        let traversal = train.replace("train.bin", "../outside.bin");
        fx.write_manifest(&(traversal + &dev));
        assert!(load_roster(&fx.data, &fx.manifest, 256, 128).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_outside_data_root_is_denied() {
        use std::os::unix::fs::symlink;
        let fx = Fixture::new();
        fs::write(fx.home.join("outside.bin"), vec![b'x'; 512]).unwrap();
        symlink(fx.home.join("outside.bin"), fx.data.join("trainlink.bin")).unwrap();
        assert!(checked_path(&fs::canonicalize(&fx.data).unwrap(), "trainlink.bin").is_err());
    }

    #[test]
    fn native_receipt_matches_fixture_targets_and_cold_counters() {
        let fx = Fixture::new();
        let train_lengths = [257usize, 263];
        let dev_length = 151usize;
        let mut rows = fx.make_doc("train1.bin", &vec![b'a'; train_lengths[0]]);
        rows.push_str(&fx.make_doc("train2.bin", &vec![b'b'; train_lengths[1]]));
        rows.push_str(&fx.make_doc("dev1.bin", &vec![b'c'; dev_length]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        let config = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        let parent = SparseGradientAtlas::reopen(&fx.output, config)
            .unwrap()
            .counters();
        let new_path = fx.home.join("counter-continuation");
        train_stream(
            &fx.data,
            &fx.manifest,
            &new_path,
            config,
            ByteFactorization::MsbTree,
            Limits {
                min_train: 256,
                min_dev: 128,
            },
            TrainingMode {
                epochs: CONTINUE_EPOCHS,
                parent: Some(&fx.output),
                anchor: None,
                order: None,
            },
        )
        .unwrap();
        let current = SparseGradientAtlas::reopen(&new_path, config)
            .unwrap()
            .counters();
        let raw = fs::read_to_string(new_path.join("metrics.tsv")).unwrap();
        let mut iter = raw.lines();
        let kv: std::collections::BTreeMap<_, _> = iter
            .next()
            .unwrap()
            .split('\t')
            .zip(iter.next().unwrap().split('\t'))
            .collect();
        let parsed = |k| kv[k].parse::<u64>().unwrap();
        let target =
            u64::try_from(train_lengths.into_iter().map(|n| n - 2).sum::<usize>()).unwrap();
        let train_events = target * u64::from(CONTINUE_EPOCHS);
        assert_eq!(parsed("train_events"), train_events);
        assert_eq!(parsed("dev_events"), (dev_length - 2) as u64);
        assert_eq!(
            current.supervised_bits - parent.supervised_bits,
            8 * train_events
        );
        assert_eq!(
            current.parameter_updates - parent.parameter_updates,
            136 * train_events
        );
        assert_eq!(parsed("additional_parameter_updates"), 136 * train_events);
        assert_eq!(parsed("cumulative_exposure_bytes"), 520 * 9);
        let receipt = fs::read_to_string(new_path.join("COMPLETE")).unwrap();
        assert_eq!(
            receipt,
            format!("{}\t{}\n", CONTINUE_SCHEMA, hex(&sha256(raw.as_bytes())))
        );
        assert_eq!(kv["test"], "UNOPENED");
        assert_eq!(kv["publication"], "NOT_PROMOTED");
    }

    #[test]
    fn manifest_receipt_rejects_under_count_and_cold_counter_mismatch() {
        let before = SparseCounters {
            distinct_updated_parameters: 33,
            parameter_updates: 12_000,
            supervised_bits: 300,
            ..Default::default()
        };
        let expected = expected_events(520, 2, 8).unwrap();
        let correct = SparseCounters {
            distinct_updated_parameters: 42,
            parameter_updates: 12_000 + 136 * expected,
            supervised_bits: 300 + 8 * expected,
            ..Default::default()
        };
        assert_eq!(expected, 4_128);
        assert!(check_training_receipt(before, correct, expected, expected).is_ok());
        assert!(check_training_receipt(before, correct, expected - 1, expected).is_err());
        assert!(expected_events(2, 2, 1).is_err());
        assert!(expected_events(u64::MAX, 1, 8).is_err());
        assert!(check_training_receipt(before, correct, u64::MAX, u64::MAX).is_err());
        let update_off = SparseCounters {
            parameter_updates: correct.parameter_updates + 1,
            ..correct
        };
        let bit_off = SparseCounters {
            supervised_bits: correct.supervised_bits - 1,
            ..correct
        };
        let touch_off = SparseCounters {
            distinct_updated_parameters: correct.distinct_updated_parameters + 1,
            ..correct
        };
        assert!(check_training_receipt(before, update_off, expected, expected).is_err());
        assert!(check_training_receipt(before, bit_off, expected, expected).is_err());
        assert!(!same_learning_counters(update_off, correct));
        assert!(!same_learning_counters(bit_off, correct));
        assert!(!same_learning_counters(touch_off, correct));
        assert!(same_learning_counters(
            SparseCounters {
                page_loads: 15,
                page_evictions: 7,
                ..correct
            },
            correct
        ));
        assert!(!dev_event_counts_match(149, 148, 148));
        assert!(!dev_event_counts_match(149, 149, 148));
        assert!(!dev_event_counts_match(0, 0, 0));
        assert!(dev_event_counts_match(149, 149, 149));
    }

    #[test]
    fn pinned_parent_rejects_bad_lineage_and_runs_second_native_continuation() {
        let fx = Fixture::new();
        let mut rows = fx.make_doc("train1.bin", &[b'a'; 257]);
        rows.push_str(&fx.make_doc("train2.bin", &[b'b'; 263]));
        rows.push_str(&fx.make_doc("dev1.bin", &[b'c'; 151]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        let config = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        let resume = |from: &Path, out: &Path, anchor: Option<&ContinuationAnchor<'_>>| {
            train_stream(
                &fx.data,
                &fx.manifest,
                out,
                config,
                ByteFactorization::MsbTree,
                Limits {
                    min_train: 256,
                    min_dev: 128,
                },
                TrainingMode {
                    epochs: CONTINUE_EPOCHS,
                    parent: Some(from),
                    anchor,
                    order: None,
                },
            )
        };
        let first = fx.home.join("first-continuation");
        resume(&fx.output, &first, None).unwrap();
        let raw_parent = fs::read_to_string(first.join("metrics.tsv")).unwrap();
        let base_metrics = fx.output.join("metrics.tsv");
        let parent_pin = hex(&sha256(raw_parent.as_bytes()));
        let genuine = ContinuationAnchor {
            parent_metrics_sha: &parent_pin,
            base_metrics: &base_metrics,
        };
        let wrong_pin = "0".repeat(64);
        let wrong = ContinuationAnchor {
            parent_metrics_sha: &wrong_pin,
            base_metrics: &base_metrics,
        };
        let before = SparseGradientAtlas::reopen(&first, config)
            .unwrap()
            .counters();
        let before_master = file_sha(&first.join("master.f32")).unwrap();
        let before_bitmap = file_sha(&first.join("touched.bit")).unwrap();
        let next = fx.home.join("second-continuation");
        assert!(resume(&first, &next, None).is_err());
        assert!(!next.exists());
        assert!(resume(&first, &next, Some(&wrong)).is_err());
        assert!(!next.exists());
        let mate = fx.home.join("wrong-base.tsv");
        fs::write(&mate, &raw_parent).unwrap();
        let wrong_base = ContinuationAnchor {
            parent_metrics_sha: &parent_pin,
            base_metrics: &mate,
        };
        assert!(resume(&first, &next, Some(&wrong_base)).is_err());
        assert!(!next.exists());

        // Authenticate a deliberately bad receipt in the test to exercise
        // checks below the top-level digest, rather than retest the same pin.
        let (header, row) = raw_parent.trim_end().split_once('\n').unwrap();
        for (index, replacement) in [
            (25, wrong_pin.as_str()),
            (26, "7"),
            (27, "8"),
            (28, "8840"),
            (29, "4"),
            (30, "99"),
        ] {
            let mut fields = row.split('\t').collect::<Vec<_>>();
            fields[index] = replacement;
            let bad = format!("{header}\n{}\n", fields.join("\t"));
            let bad_pin = hex(&sha256(bad.as_bytes()));
            let bad_anchor = ContinuationAnchor {
                parent_metrics_sha: &bad_pin,
                base_metrics: &base_metrics,
            };
            assert!(
                pinned_continuation_exposure(&bad, &bad_anchor).is_err(),
                "accepted invalid field {index}"
            );
        }

        resume(&first, &next, Some(&genuine)).unwrap();
        let final_model = SparseGradientAtlas::reopen(&next, config)
            .unwrap()
            .counters();
        let raw_final = fs::read_to_string(next.join("metrics.tsv")).unwrap();
        let fields = raw_final
            .lines()
            .nth(1)
            .unwrap()
            .split('\t')
            .collect::<Vec<_>>();
        assert_eq!(fields[24], parent_pin);
        assert_eq!(fields[28], "8840");
        assert_eq!(fields[22], "UNOPENED");
        assert_eq!(fields[23], "NOT_PROMOTED");
        assert_eq!(final_model.supervised_bits - before.supervised_bits, 33_024);
        assert_eq!(
            final_model.parameter_updates - before.parameter_updates,
            561_408
        );
        assert_eq!(file_sha(&first.join("master.f32")).unwrap(), before_master);
        assert_eq!(file_sha(&first.join("touched.bit")).unwrap(), before_bitmap);
        assert_eq!(
            fs::read_to_string(first.join("metrics.tsv")).unwrap(),
            raw_parent
        );
    }
    #[test]
    fn tutor_plan_changes_native_weights_without_changing_corpus() {
        let fx = Fixture::new();
        let docs = [
            std::array::from_fn::<_, 257, _>(|i| b"aaaab"[i % 5]),
            std::array::from_fn(|i| b"aaaac"[i % 5]),
            [b'd'; 257],
        ];
        let mut rows = fx.make_doc("train1.bin", &docs[0]);
        rows.push_str(&fx.make_doc("train2.bin", &docs[1]));
        rows.push_str(&fx.make_doc("dev1.bin", &docs[2]));
        fx.write_manifest(&rows);
        fx.run().unwrap();
        let config = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        let base = fx.output.join("metrics.tsv");
        let p0 = fx.home.join("p0");
        let run = |parent: &Path,
                   out: &Path,
                   anchor: Option<&ContinuationAnchor<'_>>,
                   order: Option<TrainOrderInput<'_>>| {
            train_stream(
                &fx.data,
                &fx.manifest,
                out,
                config,
                ByteFactorization::MsbTree,
                Limits {
                    min_train: 256,
                    min_dev: 128,
                },
                TrainingMode {
                    epochs: CONTINUE_EPOCHS,
                    parent: Some(parent),
                    anchor,
                    order,
                },
            )
        };
        run(&fx.output, &p0, None, None).unwrap();
        let parent_pin = file_sha(&p0.join("metrics.tsv")).unwrap();
        let master = file_sha(&p0.join("master.f32")).unwrap();
        let corpus = file_sha(&fx.manifest).unwrap();
        let anchor = ContinuationAnchor {
            parent_metrics_sha: &parent_pin,
            base_metrics: &base,
        };
        let [a, b, c] = docs.map(|v| hex(&sha256(&v)));
        let encode = |corpus: &str, parent: &str, orders: &str| {
            format!("{TRAIN_ORDER_SCHEMA}\n{corpus}\n{parent}\n{orders}")
        };
        let plan = fx.home.join("plan.tsv");
        let off = fx.home.join("off");
        run(&p0, &off, Some(&anchor), None).unwrap();
        for bad in [
            encode(&parent_pin, &parent_pin, &format!("{b}\n{a}\n")),
            encode(&corpus, &corpus, &format!("{b}\n{a}\n")),
            encode(&corpus, &parent_pin, &format!("{b}\n{b}\n")),
            encode(&corpus, &parent_pin, &format!("{b}\n{c}\n")),
            encode(&corpus, &parent_pin, &format!("{b}\n")),
        ] {
            fs::write(&plan, &bad).unwrap();
            let pin = hex(&sha256(bad.as_bytes()));
            let denied = fx.home.join("denied");
            assert!(run(
                &p0,
                &denied,
                Some(&anchor),
                Some(TrainOrderInput {
                    path: &plan,
                    pin: &pin
                })
            )
            .is_err());
            assert!(!denied.exists());
        }
        let good = encode(&corpus, &parent_pin, &format!("{b}\n{a}\n"));
        fs::write(&plan, &good).unwrap();
        let pin = hex(&sha256(good.as_bytes()));
        let denied = fx.home.join("bad-pin");
        assert!(run(
            &p0,
            &denied,
            Some(&anchor),
            Some(TrainOrderInput {
                path: &plan,
                pin: &parent_pin,
            })
        )
        .is_err());
        assert!(!denied.exists());
        let mut masters = Vec::new();
        for name in ["on1", "on2"] {
            let path = fx.home.join(name);
            run(
                &p0,
                &path,
                Some(&anchor),
                Some(TrainOrderInput {
                    path: &plan,
                    pin: &pin,
                }),
            )
            .unwrap();
            masters.push(file_sha(&path.join("master.f32")).unwrap());
            assert_eq!(
                SparseGradientAtlas::reopen(&path, config)
                    .unwrap()
                    .counters()
                    .supervised_bits,
                SparseGradientAtlas::reopen(&off, config)
                    .unwrap()
                    .counters()
                    .supervised_bits
            );
            let metrics = file_sha(&path.join("metrics.tsv")).unwrap();
            let order_sha = file_sha(&path.join("train-order.tsv")).unwrap();
            assert!(!path.join("COMPLETE").exists());
            assert_eq!(
                fs::read_to_string(path.join("COMPLETE_TUTOR_EXPERIMENT")).unwrap(),
                format!("SML50M_TUTOR_PLAN_EXPERIMENT_V1\t{metrics}\t{order_sha}\n")
            );
            let not_admitted = fx.home.join("not-admitted");
            let pilot_anchor = ContinuationAnchor {
                parent_metrics_sha: &metrics,
                base_metrics: &base,
            };
            assert!(run(&path, &not_admitted, Some(&pilot_anchor), None).is_err());
            assert!(!not_admitted.exists());
            assert_eq!(
                fs::read_to_string(path.join("train-order.tsv")).unwrap(),
                format!(
                    "SML_TUTOR_NATIVE_TRAIN_RECEIPT_V1\t{pin}\t{corpus}\t{parent_pin}\t{metrics}\n"
                )
            );
        }
        assert_eq!(masters[0], masters[1]);
        assert_ne!(masters[0], file_sha(&off.join("master.f32")).unwrap());
        assert_eq!(file_sha(&p0.join("master.f32")).unwrap(), master);
        assert_eq!(file_sha(&fx.manifest).unwrap(), corpus);
    }
}
