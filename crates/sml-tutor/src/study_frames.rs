//! Native idle-study TRAIN framing for the A26 A10 language organ.
//! This is an unadmitted candidate transport, not the bulk A10 training route.
//! A separate independent admission and trainer qualification must follow.
use crate::{
    hash::Digest,
    study_packet::{inspect_packet, pinned, StudyNeed},
    study_priority::StudyLease,
};
use sml_core::{
    a10_frames::FrameEncoder,
    elastic_ngram_paged_sha::hex,
    next_byte_eval::{load_verified_document, ManifestEntry, ManifestRole},
};
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct StudyFrameRequest<'a> {
    pub need: &'a Path,
    pub need_pin: Digest,
    pub factory: &'a Path,
    pub factory_pin: Digest,
    pub manifest_pin: Digest,
    pub packet_pin: Digest,
    pub current_parent: Digest,
    pub attribution: &'a Path,
    pub attribution_pin: Digest,
    pub output: &'a Path,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StudyFrameResult {
    Deferred,
    Prepared {
        packet: Digest,
        order: Digest,
        catalog: Digest,
        documents: u64,
        bytes: u64,
    },
}

fn checked_digest(s: &str) -> Result<Digest> {
    let d = Digest::from_hex(s).ok_or("invalid attribution digest")?;
    if d == Digest::ZERO || d.to_hex() != s {
        return Err("noncanonical attribution digest".into());
    }
    Ok(d)
}

fn language_attribution(
    text: &str,
    manifest_pin: Digest,
    train: &[&ManifestEntry],
) -> Result<Vec<usize>> {
    if !text.ends_with('\n') || text.contains('\r') {
        return Err("attribution framing".into());
    }
    let mut lines = text.lines();
    if lines.next() != Some("SML_A10_LANGUAGE_ATTRIBUTION_V1")
        || lines.next() != Some(&manifest_pin.to_hex())
        || lines.next() != Some("sha256\tlanguage\treview_evidence_sha256")
    {
        return Err("attribution scope".into());
    }
    let mut labels = Vec::with_capacity(train.len());
    for doc in train {
        let row: Vec<_> = lines
            .next()
            .ok_or("missing TRAIN attribution")?
            .split('\t')
            .collect();
        let [hash, language, evidence] = row.as_slice() else {
            return Err("attribution row".into());
        };
        if *hash != hex(&doc.digest) {
            return Err("attribution document/order mismatch".into());
        }
        checked_digest(evidence)?;
        labels.push(match *language {
            "FR" => 0,
            "EN" => 1,
            _ => return Err("unreviewed A10 language".into()),
        });
    }
    if lines.next().is_some() {
        return Err("extra attribution row".into());
    }
    Ok(labels)
}

#[cfg(unix)]
fn create_private(root: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = root.parent().ok_or("output parent")?;
    if !root.is_absolute() || parent.canonicalize()? != parent {
        return Err("new canonical private output required".into());
    }
    fs::DirBuilder::new().mode(0o700).create(root)?;
    Ok(())
}

#[cfg(not(unix))]
fn create_private(_root: &Path) -> Result<()> {
    Err("idle frame output requires Unix private directory admission".into())
}

fn create_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn write_synced(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = create_file(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

struct Sink {
    writer: BufWriter<File>,
    encoder: FrameEncoder,
}

/// Recheck the actual committed packet and independent current parent under
/// the same cooperative lease. Only verified TRAIN bodies are framed, in the
/// native manifest order. The controller's packet verification also verifies
/// DEV digests; no DEV body is emitted and TEST is never opened.
///
/// The final catalog is written last. A failed/deferred partial directory is
/// intentionally retained without that commit marker and never overwritten.
/// A fresh, private output path is required for every subsequent attempt.
pub fn prepare_frames(r: StudyFrameRequest<'_>, lease: &StudyLease) -> Result<StudyFrameResult> {
    // Refuse stale parent or overlap before opening corpus bodies. The
    // canonical packet verifier independently rechecks the demand below.
    let declared = StudyNeed::parse(&pinned(r.need, r.need_pin)?)?;
    if declared.parent != r.current_parent || r.current_parent == Digest::ZERO {
        return Err("current model parent mismatch".into());
    }
    if r.output.starts_with(r.factory) || r.factory.starts_with(r.output) {
        return Err("frame output overlaps committed factory data".into());
    }
    let Some(packet) = inspect_packet(
        r.need,
        r.need_pin,
        r.factory,
        r.factory_pin,
        r.manifest_pin,
        lease,
    )?
    else {
        return Ok(StudyFrameResult::Deferred);
    };
    if packet.identity != r.packet_pin
        || packet.need.parent != r.current_parent
        || r.current_parent == Digest::ZERO
    {
        return Err("packet or current model parent mismatch".into());
    }
    let target = match packet.need.topic.as_str() {
        "fr-language" => 0,
        "en-technical" => 1,
        _ => return Err("A10 frames support the two language topics only".into()),
    };
    let train: Vec<_> = packet
        .manifest
        .entries
        .iter()
        .filter(|e| e.role == ManifestRole::Train)
        .collect();
    let expected_train_bytes = train
        .iter()
        .try_fold(0u64, |sum, doc| sum.checked_add(doc.length))
        .ok_or("TRAIN roster length overflow")?;
    let attr = pinned(r.attribution, r.attribution_pin)?;
    let labels = language_attribution(&attr, r.manifest_pin, &train)?;
    if !labels.contains(&target) {
        return Err("requested language needs an independently reviewed TRAIN document".into());
    }
    let mut order = format!(
        "SML_IDLE_STUDY_A10_ORDER_CANDIDATE_V1\n{}\n{}\n{}\n{}\n",
        r.manifest_pin.to_hex(),
        r.current_parent.to_hex(),
        r.need_pin.to_hex(),
        r.packet_pin.to_hex()
    );
    for doc in &train {
        writeln!(order, "{}", hex(&doc.digest))?;
    }
    let order_pin = Digest::of(order.as_bytes());
    if lease.yield_requested()? {
        return Ok(StudyFrameResult::Deferred);
    }
    create_private(r.output)?;
    let mut sinks: [Option<Sink>; 2] = [None, None];
    let mut total = 0u64;
    let mut documents = 0u64;
    for (doc, lane) in train.into_iter().zip(labels) {
        if lease.yield_requested()? {
            return Ok(StudyFrameResult::Deferred);
        }
        let body = load_verified_document(doc)?;
        let name = ["FR.frames", "EN.frames"][lane];
        if sinks[lane].is_none() {
            sinks[lane] = Some(Sink {
                writer: BufWriter::new(create_file(&r.output.join(name))?),
                encoder: FrameEncoder::default(),
            });
        }
        let sink = sinks[lane].as_mut().ok_or("missing frame sink")?;
        sink.encoder.append(&mut sink.writer, &body)?;
        total += body.len() as u64;
        documents += 1;
    }
    if documents != packet.train_docs as u64
        || total != expected_train_bytes
        || total > packet.bytes
    {
        return Err("frame coverage or packet budget drift".into());
    }
    let mut rows = String::new();
    for (lane, slot) in sinks.into_iter().enumerate() {
        if let Some(mut sink) = slot {
            let stats = sink.encoder.finish(&mut sink.writer)?;
            sink.writer.flush()?;
            sink.writer.get_ref().sync_all()?;
            let lang = ["FR", "EN"][lane];
            let frame = hex(&stats.sha256);
            // Deliberately incompatible with the existing bulk admission seal.
            // A future independently reviewed idle-study seal must bind this
            // candidate and enforce its own admission policy.
            let candidate = format!(
                "SML_A10_IDLE_STUDY_CANDIDATE_V1\n{lang}\nUNADMITTED_IDLE_STUDY\nframes_sha256\t{frame}\nmanifest_sha256\t{}\npacket_sha256\t{}\nneed_sha256\t{}\nparent_image_sha256\t{}\nsource_catalog_sha256\t{}\nreview_sha256\t{}\nseen_sha256\t{}\nattribution_sha256\t{}\norder_sha256\t{}\ndocuments\t{}\nutf8_bytes\t{}\ntraining_started\tfalse\n",
                r.manifest_pin.to_hex(),r.packet_pin.to_hex(),r.need_pin.to_hex(),r.current_parent.to_hex(),packet.need.catalog.to_hex(),packet.review.to_hex(),packet.seen.to_hex(),r.attribution_pin.to_hex(),order_pin.to_hex(),stats.documents,stats.utf8_bytes
            );
            write_synced(
                &r.output.join(format!("{lang}.candidate.tsv")),
                candidate.as_bytes(),
            )?;
            writeln!(
                rows,
                "{lang}\t{lang}.frames\t{frame}\t{}\t{}\t{}",
                stats.documents,
                stats.utf8_bytes,
                Digest::of(candidate.as_bytes()).to_hex()
            )?;
        }
    }
    write_synced(&r.output.join("order.candidate.tsv"), order.as_bytes())?;
    if lease.yield_requested()? {
        return Ok(StudyFrameResult::Deferred);
    }
    let body = format!(
        "SML_IDLE_STUDY_A10_FRAME_CATALOG_V1\npacket_sha256\t{}\nneed_sha256\t{}\nmanifest_sha256\t{}\nparent_image_sha256\t{}\nattribution_sha256\t{}\norder_sha256\t{}\nstatus\tUNADMITTED_IDLE_STUDY\ntraining_started\tfalse\ntest_opened\tfalse\nlang\tpath\tsha256\tdocs\tbytes\tcandidate_sha256\n{rows}",
        r.packet_pin.to_hex(),r.need_pin.to_hex(),r.manifest_pin.to_hex(),r.current_parent.to_hex(),r.attribution_pin.to_hex(),order_pin.to_hex()
    );
    let catalog_pin = Digest::of(body.as_bytes());
    write_synced(&r.output.join("catalog.pending"), body.as_bytes())?;
    if lease.yield_requested()? {
        return Ok(StudyFrameResult::Deferred);
    }
    fs::rename(
        r.output.join("catalog.pending"),
        r.output.join("catalog.tsv"),
    )?;
    File::open(r.output)?.sync_all()?;
    File::open(r.output.parent().ok_or("output parent")?)?.sync_all()?;
    Ok(StudyFrameResult::Prepared {
        packet: r.packet_pin,
        order: order_pin,
        catalog: catalog_pin,
        documents,
        bytes: total,
    })
}
