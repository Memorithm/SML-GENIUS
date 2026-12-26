//! Receipt-bound first intake of a small Corpus Factory packet into Tutor.
//! The demand and receipt pins are supplied independently by the host. A
//! successful preflight is not a training admission, an examination result or
//! a production publication. TEST contents are never opened.
use crate::{
    hash::{Canonical, Digest},
    study_priority::StudyLease,
};
use sml_core::next_byte_eval::{load_verified_document, FrozenManifest, ManifestRole};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_CONTROL: u64 = 128 * 1024;
const MAX_DOCS: usize = 256;
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ONE: u64 = 256 * 1024;

fn pin(s: &str) -> Result<Digest> {
    let d = Digest::from_hex(s).ok_or("invalid packet digest")?;
    if d == Digest::ZERO || d.to_hex() != s {
        return Err("noncanonical packet digest".into());
    }
    Ok(d)
}
pub(crate) fn pinned(path: &Path, expected: Digest) -> Result<String> {
    let info = path.symlink_metadata()?;
    if !path.is_absolute()
        || path.canonicalize()? != path
        || !info.is_file()
        || info.len() == 0
        || info.len() > MAX_CONTROL
    {
        return Err("invalid bounded study control file".into());
    }
    let mut b = Vec::new();
    File::open(path)?
        .take(MAX_CONTROL + 1)
        .read_to_end(&mut b)?;
    if b.len() as u64 != info.len() || Digest::of(&b) != expected {
        return Err("study control pin mismatch".into());
    }
    Ok(String::from_utf8(b)?)
}
fn fields(text: &str) -> Result<BTreeMap<&str, &str>> {
    if !text.ends_with('\n') || text.contains('\r') {
        return Err("noncanonical study control framing".into());
    }
    let mut m = BTreeMap::new();
    for row in text.lines() {
        let (k, v) = row.split_once('\t').ok_or("study control row")?;
        if k.is_empty() || v.is_empty() || v.contains('\t') || m.insert(k, v).is_some() {
            return Err("duplicate/malformed study field".into());
        }
    }
    Ok(m)
}
fn field<'a>(m: &BTreeMap<&str, &'a str>, k: &str) -> Result<&'a str> {
    m.get(k)
        .copied()
        .ok_or_else(|| format!("missing study field: {k}").into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudyNeed {
    pub parent: Digest,
    pub evidence: Digest,
    pub catalog: Digest,
    pub topic: String,
    pub max_docs: usize,
    pub max_bytes: u64,
}
impl StudyNeed {
    pub fn parse(text: &str) -> Result<Self> {
        let m = fields(text)?;
        if m.len() != 7 || field(&m, "schema")? != "SML_IDLE_STUDY_NEED_V1" {
            return Err("study need schema".into());
        }
        let topic = field(&m, "topic")?;
        if !matches!(
            topic,
            "fr-language" | "en-technical" | "math" | "logic" | "rust" | "metacognition" | "memory"
        ) {
            return Err("topic not in approved pedagogical vocabulary".into());
        }
        let max_docs: usize = field(&m, "max_documents")?.parse()?;
        let max_bytes: u64 = field(&m, "max_bytes")?.parse()?;
        if !(2..=MAX_DOCS).contains(&max_docs) || !(1..=MAX_BYTES).contains(&max_bytes) {
            return Err("study packet budget exceeded".into());
        }
        Ok(Self {
            parent: pin(field(&m, "parent_sha256")?)?,
            evidence: pin(field(&m, "gap_evidence_sha256")?)?,
            catalog: pin(field(&m, "source_catalog_sha256")?)?,
            topic: topic.into(),
            max_docs,
            max_bytes,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PacketResult {
    Deferred,
    Verified {
        identity: Digest,
        train_docs: usize,
        dev_docs: usize,
        bytes: u64,
    },
}

/// Internal verified metadata used by packet transport. No model or TEST data.
pub(crate) struct VerifiedPacket {
    pub need: StudyNeed,
    pub manifest: FrozenManifest,
    pub identity: Digest,
    pub review: Digest,
    pub seen: Digest,
    pub train_docs: usize,
    pub dev_docs: usize,
    pub bytes: u64,
}

pub fn verify_packet(
    need_path: &Path,
    need_pin: Digest,
    factory: &Path,
    factory_pin: Digest,
    manifest_pin: Digest,
    lease: &StudyLease,
) -> Result<PacketResult> {
    Ok(
        match inspect_packet(
            need_path,
            need_pin,
            factory,
            factory_pin,
            manifest_pin,
            lease,
        )? {
            None => PacketResult::Deferred,
            Some(p) => PacketResult::Verified {
                identity: p.identity,
                train_docs: p.train_docs,
                dev_docs: p.dev_docs,
                bytes: p.bytes,
            },
        },
    )
}

/// The cumulative byte and document budgets include DEV. The exact R0 receipt
/// binds the manifest, same reviewed source and history evidence. This verifies
/// source provenance plumbing only; the host retains responsibility for the
/// completeness of its independent SEEN ledger and legal/privacy review.
pub(crate) fn inspect_packet(
    need_path: &Path,
    need_pin: Digest,
    factory: &Path,
    factory_pin: Digest,
    manifest_pin: Digest,
    lease: &StudyLease,
) -> Result<Option<VerifiedPacket>> {
    let need = StudyNeed::parse(&pinned(need_path, need_pin)?)?;
    if !factory.is_absolute()
        || factory.canonicalize()? != factory
        || !factory.symlink_metadata()?.is_dir()
    {
        return Err("invalid factory packet root".into());
    }
    let control = pinned(&factory.join("receipt.tsv"), factory_pin)?;
    let r = fields(&control)?;
    if field(&r, "schema")? != "SML_CORPUS_FACTORY_R0"
        || field(&r, "qualification")? != "BOUNDED_OFFLINE_ONLY"
        || field(&r, "training_started")? != "false"
        || pin(field(&r, "native-manifest.tsv_sha256")?)? != manifest_pin
    {
        return Err("factory receipt scope or manifest mismatch".into());
    }
    let review = pin(field(&r, "review_sha256")?)?;
    let seen = pin(field(&r, "seen_sha256")?)?;
    let _policy = pin(field(&r, "policy_sha256")?)?;
    let data = factory.join("data");
    if data.canonicalize()? != data {
        return Err("factory data alias".into());
    }
    let manifest = FrozenManifest::load(
        &data,
        &factory.join("native-manifest.tsv"),
        Some(&manifest_pin.to_hex()),
    )?;
    if manifest.entries.len() > need.max_docs {
        return Err("packet document cap".into());
    }
    let mut total = 0u64;
    let mut train = 0;
    let mut dev = 0;
    // Reject oversized/invalid split paths before opening any body. Only
    // existing native TRAIN/DEV roles, each within its own directory.
    for e in &manifest.entries {
        let lane = match e.role {
            ManifestRole::Train => {
                train += 1;
                "train"
            }
            ManifestRole::Dev => {
                dev += 1;
                "dev"
            }
        };
        let rel = e.path.strip_prefix(&data)?;
        if !rel.starts_with(lane) || e.length == 0 || e.length > MAX_ONE {
            return Err("packet document path or size".into());
        }
        total = total
            .checked_add(e.length)
            .ok_or("packet length overflow")?;
        if total > need.max_bytes {
            return Err("packet byte cap".into());
        }
    }
    if train == 0 || dev == 0 {
        return Err("TRAIN and DEV required".into());
    }
    if field(&r, "native_verified_docs")?.parse::<usize>()? != manifest.entries.len() {
        return Err("factory manifest roster mismatch".into());
    }
    for e in &manifest.entries {
        if lease.yield_requested()? {
            return Ok(None);
        }
        let _bytes = load_verified_document(e)?;
    }
    if lease.yield_requested()? {
        return Ok(None);
    }
    let mut c = Canonical::new("SML_IDLE_STUDY_PACKET_V1");
    c.digest(&need_pin)
        .digest(&need.parent)
        .digest(&need.evidence)
        .digest(&need.catalog)
        .digest(&factory_pin)
        .digest(&manifest_pin)
        .digest(&review)
        .digest(&seen);
    Ok(Some(VerifiedPacket {
        need,
        manifest,
        identity: c.finish(),
        review,
        seen,
        train_docs: train,
        dev_docs: dev,
        bytes: total,
    }))
}
