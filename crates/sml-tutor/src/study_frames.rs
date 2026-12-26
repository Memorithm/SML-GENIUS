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

// A batch is an unadmitted transport. It never certifies global family/DEV/TEST
// separation or starts a training operation. The independent final admission must
// review all underlying packet manifests collectively before any fit.
const A10_FIT_BYTE_BOUND: u64 = 2_100_000_000;
const PACKET_BYTE_BOUND: u64 = 32 * 1024 * 1024;
const PACKET_DOC_BOUND: usize = 256;
const BATCH_PACKET_BOUND: usize = 512;

pub struct StudyBatchRequest<'a> {
    pub root: &'a Path,
    pub roster: &'a Path,
    pub roster_pin: Digest,
    pub current_parent: Digest,
    pub output: &'a Path,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StudyBatchResult {
    Deferred,
    Prepared {
        catalog: Digest,
        packets: usize,
        documents: u64,
        bytes: u64,
        lanes: usize,
    },
}

fn batch_fields<'a>(
    lines: impl Iterator<Item = &'a str>,
) -> Result<std::collections::BTreeMap<&'a str, &'a str>> {
    let mut fields = std::collections::BTreeMap::new();
    for line in lines {
        let (key, val) = line.split_once('\t').ok_or("batch field")?;
        if key.is_empty()
            || val.is_empty()
            || val.contains('\t')
            || fields.insert(key, val).is_some()
        {
            return Err("duplicate or malformed batch field".into());
        }
    }
    Ok(fields)
}

fn batch_field<'a>(m: &std::collections::BTreeMap<&str, &'a str>, key: &str) -> Result<&'a str> {
    m.get(key)
        .copied()
        .ok_or_else(|| format!("missing batch field: {key}").into())
}

fn framing(text: &str) -> Result<()> {
    if !text.ends_with('\n') || text.contains('\r') || !text.is_ascii() {
        return Err("batch control framing".into());
    }
    Ok(())
}

fn private_directory(path: &Path) -> Result<()> {
    if !path.is_absolute() || path.canonicalize()? != path || !path.symlink_metadata()?.is_dir() {
        return Err("batch source directory alias".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.metadata()?.permissions().mode() & 0o077 != 0 {
            return Err("batch source directory must be private".into());
        }
    }
    Ok(())
}

fn relative_packet(root: &Path, name: &str) -> Result<std::path::PathBuf> {
    use std::path::Component;
    let r = Path::new(name);
    if name.is_empty()
        || name.len() > 512
        || name.chars().any(|c| !c.is_ascii() || c.is_control())
        || !r.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("batch packet path".into());
    }
    let p = root.join(r);
    private_directory(&p)?;
    Ok(p)
}

#[derive(Clone, Copy)]
struct BatchLane {
    frames: Digest,
    docs: usize,
    bytes: u64,
    candidate: Digest,
}

struct BatchPacket {
    path: std::path::PathBuf,
    catalog: Digest,
    packet: Digest,
    manifest: Digest,
    order: Vec<Digest>,
    lanes: [Option<BatchLane>; 2],
}

fn read_batch_packet(
    path: std::path::PathBuf,
    catalog_pin: Digest,
    parent: Digest,
) -> Result<BatchPacket> {
    let catalog = pinned(&path.join("catalog.tsv"), catalog_pin)?;
    framing(&catalog)?;
    let mut lines = catalog.lines();
    if lines.next() != Some("SML_IDLE_STUDY_A10_FRAME_CATALOG_V1") {
        return Err("not an unadmitted idle frame catalog".into());
    }
    let m = batch_fields(lines.by_ref().take(9))?;
    let packet = checked_digest(batch_field(&m, "packet_sha256")?)?;
    let manifest = checked_digest(batch_field(&m, "manifest_sha256")?)?;
    let need = checked_digest(batch_field(&m, "need_sha256")?)?;
    let attribution = checked_digest(batch_field(&m, "attribution_sha256")?)?;
    let order_pin = checked_digest(batch_field(&m, "order_sha256")?)?;
    if m.len() != 9
        || checked_digest(batch_field(&m, "parent_image_sha256")?)? != parent
        || batch_field(&m, "status")? != "UNADMITTED_IDLE_STUDY"
        || batch_field(&m, "training_started")? != "false"
        || batch_field(&m, "test_opened")? != "false"
        || lines.next() != Some("lang\tpath\tsha256\tdocs\tbytes\tcandidate_sha256")
    {
        return Err("batch packet scope or parent".into());
    }
    let order = pinned(&path.join("order.candidate.tsv"), order_pin)?;
    framing(&order)?;
    let mut o = order.lines();
    if o.next() != Some("SML_IDLE_STUDY_A10_ORDER_CANDIDATE_V1")
        || o.next() != Some(&manifest.to_hex())
        || o.next() != Some(&parent.to_hex())
        || o.next() != Some(&need.to_hex())
        || o.next() != Some(&packet.to_hex())
    {
        return Err("batch order scope".into());
    }
    let order: Vec<_> = o.map(checked_digest).collect::<Result<_>>()?;
    let mut seen = std::collections::BTreeSet::new();
    if order.is_empty() || order.len() > PACKET_DOC_BOUND || order.iter().any(|d| !seen.insert(*d))
    {
        return Err("batch order duplicate or size".into());
    }
    let mut lanes = [None, None];
    let mut provenance = None;
    let mut docs = 0usize;
    let mut bytes = 0u64;
    let mut last = None;
    for line in lines {
        let row: Vec<_> = line.split('\t').collect();
        let [lang, file, frame, count, size, candidate] = row.as_slice() else {
            return Err("batch catalog lane row".into());
        };
        let idx = match *lang {
            "FR" => 0,
            "EN" => 1,
            _ => return Err("batch lane language".into()),
        };
        if last.is_some_and(|x| x >= idx) || *file != format!("{lang}.frames") {
            return Err("batch lane ordering or path".into());
        }
        last = Some(idx);
        let lane = BatchLane {
            frames: checked_digest(frame)?,
            docs: count.parse()?,
            bytes: size.parse()?,
            candidate: checked_digest(candidate)?,
        };
        if !(1..=PACKET_DOC_BOUND).contains(&lane.docs)
            || !(3..=PACKET_BYTE_BOUND).contains(&lane.bytes)
        {
            return Err("batch lane envelope".into());
        }
        let receipt = pinned(&path.join(format!("{lang}.candidate.tsv")), lane.candidate)?;
        framing(&receipt)?;
        let mut rec = receipt.lines();
        if rec.next() != Some("SML_A10_IDLE_STUDY_CANDIDATE_V1")
            || rec.next() != Some(*lang)
            || rec.next() != Some("UNADMITTED_IDLE_STUDY")
        {
            return Err("batch lane candidate scope".into());
        }
        let rec = batch_fields(rec)?;
        if rec.len() != 13
            || checked_digest(batch_field(&rec, "frames_sha256")?)? != lane.frames
            || checked_digest(batch_field(&rec, "manifest_sha256")?)? != manifest
            || checked_digest(batch_field(&rec, "packet_sha256")?)? != packet
            || checked_digest(batch_field(&rec, "need_sha256")?)? != need
            || checked_digest(batch_field(&rec, "parent_image_sha256")?)? != parent
            || checked_digest(batch_field(&rec, "attribution_sha256")?)? != attribution
            || checked_digest(batch_field(&rec, "order_sha256")?)? != order_pin
            || batch_field(&rec, "documents")?.parse::<usize>()? != lane.docs
            || batch_field(&rec, "utf8_bytes")?.parse::<u64>()? != lane.bytes
            || batch_field(&rec, "training_started")? != "false"
        {
            return Err("batch lane receipt binding".into());
        }
        let bindings = [
            checked_digest(batch_field(&rec, "source_catalog_sha256")?)?,
            checked_digest(batch_field(&rec, "review_sha256")?)?,
            checked_digest(batch_field(&rec, "seen_sha256")?)?,
        ];
        if provenance.is_some_and(|prior| prior != bindings) {
            return Err("batch lanes have inconsistent packet provenance".into());
        }
        provenance = Some(bindings);
        docs = docs.checked_add(lane.docs).ok_or("batch count")?;
        bytes = bytes.checked_add(lane.bytes).ok_or("batch bytes")?;
        lanes[idx] = Some(lane);
    }
    if docs != order.len() || bytes > PACKET_BYTE_BOUND {
        return Err("batch packet total".into());
    }
    Ok(BatchPacket {
        path,
        catalog: catalog_pin,
        packet,
        manifest,
        order,
        lanes,
    })
}

fn append_batch_lane(
    p: &BatchPacket,
    idx: usize,
    lane: BatchLane,
    sink: &mut Sink,
    used: &mut std::collections::BTreeSet<Digest>,
    lease: &StudyLease,
) -> Result<bool> {
    use sml_core::elastic_ngram_paged_sha::Sha256;
    use std::io::{BufReader, Read};
    let path = p.path.join(format!("{}.frames", ["FR", "EN"][idx]));
    let m = path.symlink_metadata()?;
    let expected_len = lane
        .bytes
        .checked_add((lane.docs as u64 + 1) * 4)
        .ok_or("batch frame length")?;
    if path.canonicalize()? != path || !m.is_file() || m.len() != expected_len {
        return Err("batch frame file shape".into());
    }
    let file = File::open(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let after = file.metadata()?;
        if m.nlink() != 1
            || m.permissions().mode() & 0o077 != 0
            || m.uid() != p.path.metadata()?.uid()
            || (m.dev(), m.ino()) != (after.dev(), after.ino())
        {
            return Err("batch frame path or private identity changed".into());
        }
    }
    let mut input = BufReader::new(file);
    let mut hash = Sha256::default();
    let mut count = 0usize;
    let mut total = 0u64;
    let positions: std::collections::BTreeMap<_, _> =
        p.order.iter().enumerate().map(|(i, d)| (*d, i)).collect();
    let mut last = None;
    loop {
        if lease.yield_requested()? {
            return Ok(false);
        }
        let mut prefix = [0u8; 4];
        input.read_exact(&mut prefix)?;
        hash.update(&prefix);
        let len = u32::from_le_bytes(prefix) as usize;
        if len == 0 {
            break;
        }
        if !(3..=256 * 1024).contains(&len) || count >= lane.docs {
            return Err("batch frame bound".into());
        }
        let mut body = vec![0; len];
        input.read_exact(&mut body)?;
        hash.update(&body);
        let id = Digest::of(&body);
        let order = *positions
            .get(&id)
            .ok_or("batch frame is outside original TRAIN order")?;
        if last.is_some_and(|x| x >= order) || !used.insert(id) {
            return Err("batch frame duplicate or order drift".into());
        }
        last = Some(order);
        count += 1;
        total = total.checked_add(len as u64).ok_or("batch lane bytes")?;
        if total > lane.bytes {
            return Err("batch frame budget".into());
        }
        sink.encoder.append(&mut sink.writer, &body)?;
    }
    let mut tail = [0u8; 1];
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let after = input.get_ref().metadata()?;
        let current = path.symlink_metadata()?;
        if (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec())
            != (
                after.dev(),
                after.ino(),
                after.len(),
                after.mtime(),
                after.mtime_nsec(),
            )
            || (
                after.dev(),
                after.ino(),
                after.len(),
                after.mtime(),
                after.mtime_nsec(),
            ) != (
                current.dev(),
                current.ino(),
                current.len(),
                current.mtime(),
                current.mtime_nsec(),
            )
        {
            return Err("batch frame file changed during read".into());
        }
    }
    if input.read(&mut tail)? != 0
        || hash.finish() != lane.frames.0
        || count != lane.docs
        || total != lane.bytes
    {
        return Err("batch frame digest, terminator or totals".into());
    }
    Ok(true)
}

/// Consolidate independently pinned same-parent frame candidates into at most
/// one TRAIN frame stream per language. Preserve each document boundary and
/// packet order; reject exact duplicate document identities across all packets.
/// This does not certify near/group separation across packets or DEV exposure.
/// The new output is deliberately incompatible with every trainer admission.
pub fn prepare_batch(r: StudyBatchRequest<'_>, lease: &StudyLease) -> Result<StudyBatchResult> {
    private_directory(r.root)?;
    if r.current_parent == Digest::ZERO
        || r.output.starts_with(r.root)
        || r.root.starts_with(r.output)
    {
        return Err("batch parent or output overlap".into());
    }
    let roster = pinned(r.roster, r.roster_pin)?;
    framing(&roster)?;
    let mut lines = roster.lines();
    if lines.next() != Some("SML_IDLE_STUDY_A10_BATCH_INPUT_V1")
        || lines.next() != Some(&r.current_parent.to_hex())
    {
        return Err("batch roster parent".into());
    }
    let budget: u64 = lines.next().ok_or("batch byte budget")?.parse()?;
    if !(3..=A10_FIT_BYTE_BOUND).contains(&budget)
        || lines.next() != Some("packet_dir\tcatalog_sha256")
    {
        return Err("batch byte budget or header".into());
    }
    let mut packets = Vec::new();
    let mut paths = std::collections::BTreeSet::new();
    let mut catalogs = std::collections::BTreeSet::new();
    let mut identities = std::collections::BTreeSet::new();
    let mut manifests = std::collections::BTreeSet::new();
    let mut documents = std::collections::BTreeSet::new();
    let mut total = 0u64;
    for line in lines {
        if lease.yield_requested()? {
            return Ok(StudyBatchResult::Deferred);
        }
        if packets.len() >= BATCH_PACKET_BOUND {
            return Err("batch packet envelope".into());
        }
        let (name, pin) = line.split_once('\t').ok_or("batch roster row")?;
        let path = relative_packet(r.root, name)?;
        let pin = checked_digest(pin)?;
        if !paths.insert(path.clone()) || !catalogs.insert(pin) {
            return Err("batch repeated packet directory or catalog".into());
        }
        let p = read_batch_packet(path, pin, r.current_parent)?;
        if !identities.insert(p.packet)
            || !manifests.insert(p.manifest)
            || p.order.iter().any(|d| !documents.insert(*d))
        {
            return Err("batch duplicate packet, manifest or TRAIN document".into());
        }
        for lane in p.lanes.iter().flatten() {
            total = total.checked_add(lane.bytes).ok_or("batch byte overflow")?;
        }
        if total > budget {
            return Err("batch exceeds operator byte budget".into());
        }
        packets.push(p);
    }
    if packets.is_empty() {
        return Err("empty batch roster".into());
    }
    if lease.yield_requested()? {
        return Ok(StudyBatchResult::Deferred);
    }
    create_private(r.output)?;
    let mut sinks: [Option<Sink>; 2] = [None, None];
    let mut order = format!(
        "SML_IDLE_STUDY_A10_BATCH_ORDER_CANDIDATE_V1\n{}\n{}\n",
        r.current_parent.to_hex(),
        r.roster_pin.to_hex()
    );
    for p in &packets {
        writeln!(
            order,
            "packet\t{}\t{}\t{}",
            p.packet.to_hex(),
            p.catalog.to_hex(),
            p.manifest.to_hex()
        )?;
        for id in &p.order {
            writeln!(order, "{}", id.to_hex())?;
        }
        let mut used = std::collections::BTreeSet::new();
        for (idx, lane) in p.lanes.into_iter().enumerate() {
            let Some(lane) = lane else { continue };
            if sinks[idx].is_none() {
                sinks[idx] = Some(Sink {
                    writer: BufWriter::new(create_file(
                        &r.output.join(format!("{}.frames", ["FR", "EN"][idx])),
                    )?),
                    encoder: FrameEncoder::default(),
                });
            }
            if !append_batch_lane(
                p,
                idx,
                lane,
                sinks[idx].as_mut().ok_or("batch sink")?,
                &mut used,
                lease,
            )? {
                return Ok(StudyBatchResult::Deferred);
            }
        }
        if used.len() != p.order.len() {
            return Err("batch packet TRAIN coverage".into());
        }
    }
    let order_pin = Digest::of(order.as_bytes());
    write_synced(&r.output.join("order.candidate.tsv"), order.as_bytes())?;
    let mut body=format!("SML_IDLE_STUDY_A10_BATCH_CANDIDATE_V1\nparent_image_sha256\t{}\nsource_roster_sha256\t{}\norder_sha256\t{}\nstatus\tUNADMITTED_IDLE_STUDY_BATCH\nfamily_overlap_verified\tfalse\nseen_overlap_verified\tfalse\ntraining_started\tfalse\ntest_opened\tfalse\nlang\tpath\tsha256\tdocs\tbytes\n",r.current_parent.to_hex(),r.roster_pin.to_hex(),order_pin.to_hex());
    let mut count = 0u64;
    let mut size = 0u64;
    let mut lanes = 0usize;
    for (idx, slot) in sinks.into_iter().enumerate() {
        if let Some(mut sink) = slot {
            let stats = sink.encoder.finish(&mut sink.writer)?;
            sink.writer.flush()?;
            sink.writer.get_ref().sync_all()?;
            let lang = ["FR", "EN"][idx];
            writeln!(
                body,
                "{lang}\t{lang}.frames\t{}\t{}\t{}",
                hex(&stats.sha256),
                stats.documents,
                stats.utf8_bytes
            )?;
            count += stats.documents;
            size += stats.utf8_bytes;
            lanes += 1;
        }
    }
    if count != documents.len() as u64 || size != total {
        return Err("batch totals drift".into());
    }
    let catalog = Digest::of(body.as_bytes());
    write_synced(&r.output.join("batch.pending"), body.as_bytes())?;
    if lease.yield_requested()? {
        return Ok(StudyBatchResult::Deferred);
    }
    fs::rename(
        r.output.join("batch.pending"),
        r.output.join("batch.catalog.tsv"),
    )?;
    File::open(r.output)?.sync_all()?;
    File::open(r.output.parent().ok_or("batch output parent")?)?.sync_all()?;
    Ok(StudyBatchResult::Prepared {
        catalog,
        packets: packets.len(),
        documents: count,
        bytes: size,
        lanes,
    })
}
