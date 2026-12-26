//! Deterministic TRAIN-only transport into the existing resident French GPU input.
//! This is an independently pinned preparation contract, not training admission.
use super::*;
use sml_core::rust_train_manifest::{FrenchTrainPlan, FRENCH_MANIFEST, FRENCH_ORDER};

const ATTRIBUTION_SCHEMA: &str = "SML_CORPUS_RESIDENT_ATTRIBUTION_V1";
const MAX_ATTRIBUTION: u64 = 96 * 1024 * 1024;
const MAX_GPU_DOCUMENT: u64 = 262_144;
const MAX_GPU_PACK: u64 = 4_000_000_000;

fn canonical_pin(pin: &str) -> Result<[u8; 32]> {
    let digest = parse_hex(pin).ok_or("invalid independent pin")?;
    if digest == [0; 32] || hex(&digest) != pin {
        return Err("noncanonical independent pin".into());
    }
    Ok(digest)
}

fn attribution(roster: &Roster, raw: &str, pin: &str) -> Result<()> {
    canonical_pin(pin)?;
    if hex(&sha256(raw.as_bytes())) != pin || !raw.ends_with('\n') || raw.contains('\r') {
        return Err("attribution pin or canonical framing mismatch".into());
    }
    let mut lines = raw.lines();
    if lines.next() != Some(ATTRIBUTION_SCHEMA)
        || lines.next() != Some(&roster.manifest_sha)
        || lines.next() != Some("sha256\treview_evidence_sha256")
    {
        return Err("attribution catalog binding mismatch".into());
    }
    for document in roster.entries.iter().filter(|d| d.role == Role::Train) {
        let (sha, evidence) = lines
            .next()
            .and_then(|l| l.split_once('\t'))
            .ok_or("missing TRAIN attribution")?;
        if sha != hex(&document.digest) {
            return Err("TRAIN attribution identity or order mismatch".into());
        }
        canonical_pin(evidence)?;
    }
    if lines.next().is_some() {
        return Err("extra TRAIN attribution row".into());
    }
    Ok(())
}

struct Inputs<'a> {
    root: &'a Path,
    catalog: &'a Path,
    catalog_pin: &'a str,
    attribution: &'a Path,
    attribution_pin: &'a str,
    order: &'a Path,
    order_pin: &'a str,
    parent_pin: &'a str,
    output: &'a Path,
}

fn create_new(path: &Path) -> Result<File> {
    Ok(OpenOptions::new().create_new(true).write(true).open(path)?)
}
fn write_synced(path: &Path, body: &[u8]) -> Result<()> {
    let mut f = create_new(path)?;
    f.write_all(body)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(unix)]
fn create_private_output(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}
#[cfg(not(unix))]
fn create_private_output(_path: &Path) -> Result<()> {
    Err("resident pack requires Unix private directory admission".into())
}

fn bounded_train_document(entry: &Document, limit: u64) -> Result<Vec<u8>> {
    if entry.length > limit || checked_file(&entry.path)?.len() != entry.length {
        return Err("TRAIN source length outside resident bound".into());
    }
    let mut body = Vec::with_capacity(usize::try_from(entry.length)?);
    File::open(&entry.path)?
        .take(entry.length + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 != entry.length || sha256(&body) != entry.digest {
        return Err("TRAIN source digest or length changed".into());
    }
    std::str::from_utf8(&body)?;
    Ok(body)
}

fn prepare(i: Inputs<'_>, minimum: u64, dev_min: u64) -> Result<()> {
    use std::io::BufWriter;
    canonical_pin(i.catalog_pin)?;
    canonical_pin(i.order_pin)?;
    canonical_pin(i.parent_pin)?;
    let roster = catalog::load_catalog(i.root, i.catalog, Some(i.catalog_pin), minimum, dev_min)?;
    if roster.train_bytes > MAX_GPU_PACK
        || roster
            .entries
            .iter()
            .any(|d| d.role == Role::Train && d.length > MAX_GPU_DOCUMENT)
    {
        return Err(
            "catalog exceeds resident TRAIN pack limits; prepare separately reviewed shard".into(),
        );
    }
    let attr = read_checkpoint_receipt(i.attribution, MAX_ATTRIBUTION)?;
    attribution(&roster, &attr, i.attribution_pin)?;
    let permutation = pinned_train_order(
        TrainOrderInput {
            path: i.order,
            pin: i.order_pin,
        },
        &roster,
        i.parent_pin,
    )?;
    let mut manifest = format!(
        "{FRENCH_MANIFEST}\nTRAIN\n{}\n{}\n{}\n",
        i.attribution_pin, roster.train_bytes, roster.train_files
    );
    for entry in roster.entries.iter().filter(|d| d.role == Role::Train) {
        use std::fmt::Write as _;
        writeln!(manifest, "{}\t{}", entry.length, hex(&entry.digest))?;
    }
    let manifest_pin = sha256(manifest.as_bytes());
    let mut order = format!("{FRENCH_ORDER}\n{}\nTRAIN\n", hex(&manifest_pin));
    for index in permutation {
        use std::fmt::Write as _;
        writeln!(order, "{index}")?;
    }
    let order_pin = sha256(order.as_bytes());
    let parsed = FrenchTrainPlan::from_reviewed(
        manifest.as_bytes(),
        manifest_pin,
        canonical_pin(i.attribution_pin)?,
        order.as_bytes(),
        order_pin,
    )?;
    if parsed.byte_count() as u64 != roster.train_bytes
        || parsed.document_count() != roster.train_files
    {
        return Err("resident native plan disagrees".into());
    }
    let parent = i.output.parent().ok_or("resident pack parent")?;
    if !i.output.is_absolute()
        || fs::canonicalize(parent)? != parent
        || !fs::symlink_metadata(parent)?.is_dir()
        || i.output
            .file_name()
            .and_then(|s| s.to_str())
            .is_none_or(|s| s.starts_with('.'))
        || i.output.exists()
        || fs::symlink_metadata(i.output).is_ok()
    {
        return Err("new canonical resident output required".into());
    }
    // Exclusive create prevents clobber. An interrupted or failed stage is visibly
    // incomplete; it cannot be reused as a prepared pack.
    create_private_output(i.output)?;
    let result = (|| -> Result<()> {
        let mut f = BufWriter::new(create_new(&i.output.join("train.bin"))?);
        let mut sha = Sha256::default();
        let mut written = 0u64;
        for entry in roster.entries.iter().filter(|d| d.role == Role::Train) {
            let data = bounded_train_document(entry, MAX_GPU_DOCUMENT)?;
            f.write_all(&data)?;
            sha.update(&data);
            written = written
                .checked_add(data.len() as u64)
                .ok_or("TRAIN size overflow")?;
        }
        f.flush()?;
        f.get_ref().sync_all()?;
        if written != roster.train_bytes {
            return Err("TRAIN assembly counter mismatch".into());
        }
        write_synced(&i.output.join("trainer-manifest.txt"), manifest.as_bytes())?;
        write_synced(&i.output.join("trainer-order.txt"), order.as_bytes())?;
        write_synced(&i.output.join("attribution.tsv"), attr.as_bytes())?;
        let receipt=format!("schema\tSML_RESIDENT_PACK_PREPARED_V1\ncatalog_sha256\t{}\nsource_plan_sha256\t{}\nparent_reference_sha256\t{}\nattribution_sha256\t{}\ntrain_sha256\t{}\nmanifest_sha256\t{}\norder_sha256\t{}\ntrain_bytes\t{}\ntrain_files\t{}\ndev_body_opened\tfalse\nmodel_opened\tfalse\ntest_opened\tfalse\ntraining_started\tfalse\nadmitted\tfalse\n",i.catalog_pin,i.order_pin,i.parent_pin,i.attribution_pin,hex(&sha.finish()),hex(&manifest_pin),hex(&order_pin),written,roster.train_files);
        write_synced(&i.output.join("receipt.pending"), receipt.as_bytes())?;
        fs::rename(
            i.output.join("receipt.pending"),
            i.output.join("receipt.tsv"),
        )?;
        File::open(i.output)?.sync_all()?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    result?;
    println!("SML_RESIDENT_FRENCH_PACK_PREPARED documents={} bytes={} model_opened=false test=UNOPENED admitted=false training_started=false",roster.train_files,roster.train_bytes);
    Ok(())
}

pub(super) fn cli(args: &[String]) -> Result<()> {
    let [_, _, root, catalog, catalog_pin, attr, attr_pin, order, order_pin, parent_pin, output] =
        args
    else {
        return Err("usage: --prepare-french-resident-pack-v1 DATA_ROOT CATALOG CATALOG_SHA ATTRIBUTION ATTRIBUTION_SHA TUTOR_PLAN PLAN_SHA PARENT_REFERENCE_SHA NEW_OUTPUT".into());
    };
    prepare(
        Inputs {
            root: Path::new(root),
            catalog: Path::new(catalog),
            catalog_pin,
            attribution: Path::new(attr),
            attribution_pin: attr_pin,
            order: Path::new(order),
            order_pin,
            parent_pin,
            output: Path::new(output),
        },
        sml_core::rust_train_resident_corpus::MIN_SERIOUS_TRAIN_BYTES as u64,
        MIN_DEV_BYTES,
    )
}

// A26 A10 does not consume an atlas pack. Preserve document boundaries and
// language labels in separate, bounded legacy-compatible framed streams.
const A10_FRAME_CAP: u64 = 128 * 1024 * 1024;
const A10_ATTRIBUTION_SCHEMA: &str = "SML_A10_LANGUAGE_ATTRIBUTION_V1";
fn language_attribution(roster: &Roster, raw: &str, expected: &str) -> Result<Vec<usize>> {
    canonical_pin(expected)?;
    if hex(&sha256(raw.as_bytes())) != expected || !raw.ends_with('\n') || raw.contains('\r') {
        return Err("A10 attribution pin or framing".into());
    }
    let mut lines = raw.lines();
    if lines.next() != Some(A10_ATTRIBUTION_SCHEMA)
        || lines.next() != Some(&roster.manifest_sha)
        || lines.next() != Some("sha256\tlanguage\treview_evidence_sha256")
    {
        return Err("A10 attribution schema/catalog".into());
    }
    let mut language = Vec::new();
    for doc in roster.entries.iter().filter(|d| d.role == Role::Train) {
        let fields: Vec<_> = lines
            .next()
            .ok_or("missing A10 attribution")?
            .split('\t')
            .collect();
        let [sha, lang, evidence] = fields.as_slice() else {
            return Err("A10 attribution row".into());
        };
        if *sha != hex(&doc.digest) {
            return Err("A10 attribution identity".into());
        }
        canonical_pin(evidence)?;
        language.push(match *lang {
            "FR" => 0,
            "EN" => 1,
            _ => return Err("unreviewed A10 language".into()),
        });
    }
    if lines.next().is_some() || !language.contains(&0) || !language.contains(&1) {
        return Err("A10 requires both reviewed languages and exact roster".into());
    }
    Ok(language)
}
struct Frame {
    file: std::io::BufWriter<File>,
    path: String,
    encoder: sml_core::a10_frames::FrameEncoder,
}
impl Frame {
    fn open(root: &Path, lang: &str, number: usize) -> Result<Self> {
        let path = format!("{lang}-{number:04}.frames");
        Ok(Self {
            file: std::io::BufWriter::new(create_new(&root.join(&path))?),
            path,
            encoder: sml_core::a10_frames::FrameEncoder::default(),
        })
    }
    fn append(&mut self, doc: &[u8]) -> Result<()> {
        self.encoder.append(&mut self.file, doc)?;
        Ok(())
    }
    fn finish(
        mut self,
        root: &Path,
        lang: &str,
        catalog: &str,
        plan: &str,
        evidence: &str,
        parent: &str,
    ) -> Result<String> {
        let stats = self.encoder.finish(&mut self.file)?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        let sha = hex(&stats.sha256);
        let receipt=format!("SML_A10_FRAMED_CANDIDATE_V1\n{lang}\nUNADMITTED\nframes_sha256\t{sha}\nsource_catalog_sha256\t{catalog}\ntutor_order_sha256\t{plan}\nrights_history_evidence_sha256\t{evidence}\nparent_image_sha256\t{parent}\ndocuments\t{}\nutf8_bytes\t{}\n",stats.documents,stats.utf8_bytes);
        let name = format!("{}.candidate.tsv", self.path);
        write_synced(&root.join(&name), receipt.as_bytes())?;
        Ok(format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            lang,
            self.path,
            sha,
            stats.documents,
            stats.utf8_bytes,
            hex(&sha256(receipt.as_bytes()))
        ))
    }
}
fn prepare_a10(
    i: Inputs<'_>,
    history_evidence: &str,
    minimum: u64,
    dev_min: u64,
    frame_cap: u64,
) -> Result<()> {
    canonical_pin(i.catalog_pin)?;
    canonical_pin(i.order_pin)?;
    canonical_pin(i.parent_pin)?;
    canonical_pin(history_evidence)?;
    if !(128..=A10_FRAME_CAP).contains(&frame_cap) {
        return Err("A10 frame cap".into());
    }
    let roster = catalog::load_catalog(i.root, i.catalog, Some(i.catalog_pin), minimum, dev_min)?;
    if roster
        .entries
        .iter()
        .any(|d| d.role == Role::Train && d.length > frame_cap)
    {
        return Err("A10 document exceeds frame cap".into());
    }
    let attr = read_checkpoint_receipt(i.attribution, MAX_ATTRIBUTION)?;
    let langs = language_attribution(&roster, &attr, i.attribution_pin)?;
    let permutation = pinned_train_order(
        TrainOrderInput {
            path: i.order,
            pin: i.order_pin,
        },
        &roster,
        i.parent_pin,
    )?;
    let parent = i.output.parent().ok_or("A10 output parent")?;
    if !i.output.is_absolute()
        || fs::canonicalize(parent)? != parent
        || fs::symlink_metadata(i.output).is_ok()
    {
        return Err("new canonical A10 output required".into());
    }
    create_private_output(i.output)?;
    let mut slots: [Option<Frame>; 2] = [None, None];
    let mut numbers = [0usize; 2];
    let mut rows = String::new();
    let mut total = 0u64;
    let mut documents = 0usize;
    for index in permutation {
        let entry = &roster.entries[index];
        let lang = langs[index];
        let label = ["FR", "EN"][lang];
        if slots[lang]
            .as_ref()
            .is_some_and(|s| s.encoder.bytes() + entry.length > frame_cap)
        {
            rows.push_str(&slots[lang].take().ok_or("missing A10 shard")?.finish(
                i.output,
                label,
                i.catalog_pin,
                i.order_pin,
                history_evidence,
                i.parent_pin,
            )?);
            numbers[lang] += 1;
        }
        if numbers[lang] >= 512 {
            return Err("A10 shard count exceeds delta catalog bound".into());
        }
        if slots[lang].is_none() {
            slots[lang] = Some(Frame::open(i.output, label, numbers[lang])?);
        }
        // Bounded per-document native reader; A10 allows at most 4MiB/record,
        // current catalog cap is 2MiB. DEV and TEST bodies are not opened.
        let body = bounded_train_document(entry, MAX_DOCUMENT_BYTES)?;
        slots[lang].as_mut().ok_or("missing frame")?.append(&body)?;
        total += body.len() as u64;
        documents += 1;
    }
    for (lang, slot) in slots.into_iter().enumerate() {
        if let Some(shard) = slot {
            rows.push_str(&shard.finish(
                i.output,
                ["FR", "EN"][lang],
                i.catalog_pin,
                i.order_pin,
                history_evidence,
                i.parent_pin,
            )?);
        }
    }
    if total != roster.train_bytes || documents != roster.train_files {
        return Err("A10 frame coverage mismatch".into());
    }
    let body=format!("SML_A10_FRAME_CANDIDATES_V1\ncatalog_sha256\t{}\nsource_plan_sha256\t{}\nparent_reference_sha256\t{}\nattribution_sha256\t{}\nrights_history_evidence_sha256\t{}\nstatus\tUNADMITTED\nlang\tpath\tsha256\tdocs\tbytes\tcandidate_receipt_sha256\n{}",i.catalog_pin,i.order_pin,i.parent_pin,i.attribution_pin,history_evidence,rows);
    write_synced(&i.output.join("catalog.pending"), body.as_bytes())?;
    fs::rename(
        i.output.join("catalog.pending"),
        i.output.join("catalog.tsv"),
    )?;
    File::open(i.output)?.sync_all()?;
    File::open(parent)?.sync_all()?;
    println!("SML_A10_FRAMED_CANDIDATES_OK documents={documents} bytes={total} admitted=false model_opened=false test=UNOPENED training_started=false");
    Ok(())
}

pub(super) fn a10_cli(args: &[String]) -> Result<()> {
    let [_, _, root, catalog, catalog_pin, attr, attr_pin, order, order_pin, parent_pin, history_evidence, output] =
        args
    else {
        return Err("usage: --prepare-a10-language-frames-v1 DATA_ROOT CATALOG CATALOG_SHA ATTRIBUTION ATTRIBUTION_SHA TUTOR_PLAN PLAN_SHA PARENT_REFERENCE_SHA HISTORY_EVIDENCE_SHA NEW_OUTPUT".into());
    };
    prepare_a10(
        Inputs {
            root: Path::new(root),
            catalog: Path::new(catalog),
            catalog_pin,
            attribution: Path::new(attr),
            attribution_pin: attr_pin,
            order: Path::new(order),
            order_pin,
            parent_pin,
            output: Path::new(output),
        },
        history_evidence,
        MIN_TRAIN_BYTES,
        MIN_DEV_BYTES,
        A10_FRAME_CAP,
    )
}

// A candidate cannot self-admit. This pure transport checks separately pinned
// owner/admission evidence bound to exactly one candidate, catalog and parent.
// Independent rights/history/retention authority remains upstream.
fn sealed_a10_receipt(
    candidate: &str,
    candidate_pin: &str,
    card: &str,
    card_pin: &str,
) -> Result<String> {
    canonical_pin(candidate_pin)?;
    canonical_pin(card_pin)?;
    if hex(&sha256(candidate.as_bytes())) != candidate_pin
        || hex(&sha256(card.as_bytes())) != card_pin
        || !candidate.is_ascii()
        || !card.is_ascii()
        || candidate.contains('\r')
        || card.contains('\r')
        || !candidate.ends_with('\n')
        || !card.ends_with('\n')
    {
        return Err("A10 candidate or independent admission card pin/framing".into());
    }
    let rows: Vec<_> = candidate.lines().collect();
    if rows.len() != 10
        || rows[0] != "SML_A10_FRAMED_CANDIDATE_V1"
        || !matches!(rows[1], "FR" | "EN")
        || rows[2] != "UNADMITTED"
    {
        return Err("A10 candidate scope".into());
    }
    let val = |row: &str, key: &str| -> Result<String> {
        let (k, v) = row.split_once('\t').ok_or("A10 receipt field")?;
        if k != key {
            return Err("A10 receipt field order".into());
        }
        Ok(v.to_owned())
    };
    let frame = val(rows[3], "frames_sha256")?;
    let catalog = val(rows[4], "source_catalog_sha256")?;
    let plan = val(rows[5], "tutor_order_sha256")?;
    let history = val(rows[6], "rights_history_evidence_sha256")?;
    let parent = val(rows[7], "parent_image_sha256")?;
    for p in [&frame, &catalog, &plan, &history, &parent] {
        canonical_pin(p)?;
    }
    let docs = val(rows[8], "documents")?.parse::<u64>()?;
    let bytes = val(rows[9], "utf8_bytes")?.parse::<u64>()?;
    if docs == 0
        || docs > 1_000_000
        || docs.checked_mul(3).is_none_or(|n| n > bytes)
        || bytes > A10_FRAME_CAP
    {
        return Err("A10 frame receipt bounds".into());
    }
    let c: Vec<_> = card.lines().collect();
    if c.len() != 8
        || c[0] != "SML_A10_FRAME_ADMISSION_CARD_V1"
        || c[7] != "decision\tAPPROVED_TRAIN"
    {
        return Err("A10 independent admission scope".into());
    }
    for (row, key, expected) in [
        (c[1], "candidate_sha256", candidate_pin),
        (c[2], "frames_sha256", frame.as_str()),
        (c[3], "catalog_sha256", catalog.as_str()),
        (c[4], "tutor_order_sha256", plan.as_str()),
        (c[5], "rights_history_evidence_sha256", history.as_str()),
        (c[6], "parent_image_sha256", parent.as_str()),
    ] {
        if val(row, key)? != expected {
            return Err("A10 admission card does not bind candidate".into());
        }
    }
    canonical_pin(&val(c[6], "parent_image_sha256")?)?;
    Ok(format!(
        "SML_A10_FRAMED_TRAIN_V1\n{}\nTRAIN\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        rows[1], rows[3], rows[4], rows[5], rows[6], rows[7], rows[8], rows[9]
    ))
}

pub(super) fn a10_seal_cli(args: &[String]) -> Result<()> {
    let [_, _, candidate, candidate_pin, card, card_pin, out] = args else {
        return Err("usage: --seal-a10-frame-v1 CANDIDATE_RECEIPT CANDIDATE_SHA INDEPENDENT_ADMISSION_CARD CARD_SHA NEW_RECEIPT".into());
    };
    let candidate = read_checkpoint_receipt(Path::new(candidate), 4096)?;
    let card = read_checkpoint_receipt(Path::new(card), 4096)?;
    let receipt = sealed_a10_receipt(&candidate, candidate_pin, &card, card_pin)?;
    write_synced(Path::new(out), receipt.as_bytes())?;
    println!(
        "SML_A10_FRAME_RECEIPT_BOUND {} model_opened=false training_started=false",
        hex(&sha256(receipt.as_bytes()))
    );
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    struct Fixture {
        home: PathBuf,
        root: PathBuf,
        catalog: PathBuf,
        catalog_pin: String,
        attr: PathBuf,
        attr_pin: String,
        plan: PathBuf,
        plan_pin: String,
        parent_pin: String,
        data: Vec<u8>,
    }
    impl Fixture {
        fn new() -> Self {
            let home = env::temp_dir().join(format!(
                "sml-resident-bridge-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let root = home.join("data");
            fs::create_dir_all(&root).unwrap();
            let a = vec![b'a'; 256];
            let b = vec![b'b'; 128];
            let dev = vec![b'c'; 128];
            for (name, bytes) in [("a", &a), ("b", &b), ("dev", &dev)] {
                fs::write(root.join(name), bytes).unwrap();
            }
            let a_pin = hex(&sha256(&a));
            let b_pin = hex(&sha256(&b));
            let dev_pin = hex(&sha256(&dev));
            let shard1=format!("{HEADER}\nTRAIN\ta\t256\t{a_pin}\tOWNED_REVIEWED\nDEV\tdev\t128\t{dev_pin}\tOWNED_REVIEWED\n");
            let shard2 = format!("{HEADER}\nTRAIN\tb\t128\t{b_pin}\tOWNED_REVIEWED\n");
            fs::write(home.join("a.tsv"), &shard1).unwrap();
            fs::write(home.join("b.tsv"), &shard2).unwrap();
            let catalog = home.join("catalog.tsv");
            let rows = format!(
                "SML_NATIVE_MANIFEST_CATALOG_V1\nshard\tsha256\na.tsv\t{}\nb.tsv\t{}\n",
                hex(&sha256(shard1.as_bytes())),
                hex(&sha256(shard2.as_bytes()))
            );
            fs::write(&catalog, &rows).unwrap();
            let catalog_pin = hex(&sha256(rows.as_bytes()));
            let attr = home.join("attr.tsv");
            let evidence = "1".repeat(64);
            let rows=format!("{ATTRIBUTION_SCHEMA}\n{catalog_pin}\nsha256\treview_evidence_sha256\n{a_pin}\t{evidence}\n{b_pin}\t{evidence}\n");
            fs::write(&attr, &rows).unwrap();
            let attr_pin = hex(&sha256(rows.as_bytes()));
            let plan = home.join("plan.tsv");
            let parent_pin = "2".repeat(64);
            let order =
                format!("{TRAIN_ORDER_SCHEMA}\n{catalog_pin}\n{parent_pin}\n{b_pin}\n{a_pin}\n");
            fs::write(&plan, &order).unwrap();
            let plan_pin = hex(&sha256(order.as_bytes()));
            Self {
                home,
                root,
                catalog,
                catalog_pin,
                attr,
                attr_pin,
                plan,
                plan_pin,
                parent_pin,
                data: [a, b].concat(),
            }
        }
        fn run(&self, out: &Path) -> Result<()> {
            prepare(
                Inputs {
                    root: &self.root,
                    catalog: &self.catalog,
                    catalog_pin: &self.catalog_pin,
                    attribution: &self.attr,
                    attribution_pin: &self.attr_pin,
                    order: &self.plan,
                    order_pin: &self.plan_pin,
                    parent_pin: &self.parent_pin,
                    output: out,
                },
                128,
                128,
            )
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.home);
        }
    }
    #[test]
    fn deterministic_native_train_pack_excludes_dev_and_matches_order() {
        let f = Fixture::new();
        let out = f.home.join("out");
        // Metadata can be checked without reading a DEV body. Separate native
        // catalog qualification must check its independently pinned bytes.
        fs::write(f.root.join("dev"), vec![b'x'; 128]).unwrap();
        f.run(&out).unwrap();
        assert_eq!(fs::read(out.join("train.bin")).unwrap(), f.data);
        let manifest = fs::read(out.join("trainer-manifest.txt")).unwrap();
        let order = fs::read(out.join("trainer-order.txt")).unwrap();
        let plan = FrenchTrainPlan::from_reviewed(
            &manifest,
            sha256(&manifest),
            canonical_pin(&f.attr_pin).unwrap(),
            &order,
            sha256(&order),
        )
        .unwrap();
        assert_eq!(plan.order(), [1, 0]);
        assert_eq!(plan.byte_count(), 384);
        assert_eq!(plan.document_count(), 2);
        assert!(plan.load_serious(f.data.as_slice(), 384).is_err());
        let receipt = fs::read_to_string(out.join("receipt.tsv")).unwrap();
        assert!(
            receipt.contains("admitted\tfalse\n") && receipt.contains("dev_body_opened\tfalse\n")
        );
        let out2 = f.home.join("out2");
        f.run(&out2).unwrap();
        for name in [
            "train.bin",
            "trainer-manifest.txt",
            "trainer-order.txt",
            "receipt.tsv",
            "attribution.tsv",
        ] {
            assert_eq!(
                fs::read(out.join(name)).unwrap(),
                fs::read(out2.join(name)).unwrap()
            );
        }
        assert!(f.run(&out).is_err());
    }
    #[test]
    fn reject_re_pinned_attribution_and_tutor_scope_failures() {
        let mut f = Fixture::new();
        let out = f.home.join("out");
        let old = fs::read_to_string(&f.attr).unwrap();
        let mut lines: Vec<_> = old.lines().collect();
        lines.swap(3, 4);
        let changed = lines.join("\n") + "\n";
        fs::write(&f.attr, &changed).unwrap();
        f.attr_pin = hex(&sha256(changed.as_bytes()));
        assert!(f.run(&out).is_err());
        assert!(!out.exists());
        fs::write(&f.attr, &old).unwrap();
        f.attr_pin = hex(&sha256(old.as_bytes()));
        let order = fs::read_to_string(&f.plan).unwrap();
        let changed = order.replace(&f.parent_pin, &"3".repeat(64));
        fs::write(&f.plan, &changed).unwrap();
        f.plan_pin = hex(&sha256(changed.as_bytes()));
        assert!(f.run(&out).is_err());
        assert!(!out.exists());
    }
    #[test]
    fn rejects_catalog_document_exceeding_resident_size_before_pack() {
        let mut f = Fixture::new();
        let out = f.home.join("out");
        let a = vec![b'a'; (MAX_GPU_DOCUMENT + 1) as usize];
        fs::write(f.root.join("a"), &a).unwrap();
        let shard = f.home.join("a.tsv");
        let old = fs::read_to_string(&shard).unwrap();
        let line = format!(
            "TRAIN\ta\t{}\t{}\tOWNED_REVIEWED",
            a.len(),
            hex(&sha256(&a))
        );
        let updated = old
            .lines()
            .map(|l| {
                if l.starts_with("TRAIN\ta\t") {
                    line.as_str()
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(&shard, &updated).unwrap();
        let old = fs::read_to_string(&f.catalog).unwrap();
        let line = format!("a.tsv\t{}", hex(&sha256(updated.as_bytes())));
        let changed = old
            .lines()
            .map(|l| {
                if l.starts_with("a.tsv\t") {
                    line.as_str()
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(&f.catalog, &changed).unwrap();
        f.catalog_pin = hex(&sha256(changed.as_bytes()));
        assert!(f
            .run(&out)
            .unwrap_err()
            .to_string()
            .contains("resident TRAIN pack limits"));
        assert!(!out.exists());
    }

    #[test]
    fn a26_framed_candidates_keep_languages_and_train_order_without_admission() {
        let mut f = Fixture::new();
        let out = f.home.join("a10");
        let old = fs::read_to_string(&f.attr).unwrap();
        let mut lines = old.lines();
        let _ = lines.next();
        let _ = lines.next();
        let _ = lines.next();
        let mut body = format!(
            "{A10_ATTRIBUTION_SCHEMA}\n{}\nsha256\tlanguage\treview_evidence_sha256\n",
            f.catalog_pin
        );
        for (l, lang) in lines.zip(["FR", "EN"]) {
            let (id, proof) = l.split_once('\t').unwrap();
            body.push_str(&format!("{id}\t{lang}\t{proof}\n"));
        }
        fs::write(&f.attr, &body).unwrap();
        f.attr_pin = hex(&sha256(body.as_bytes()));
        let evidence = "3".repeat(64);
        prepare_a10(
            Inputs {
                root: &f.root,
                catalog: &f.catalog,
                catalog_pin: &f.catalog_pin,
                attribution: &f.attr,
                attribution_pin: &f.attr_pin,
                order: &f.plan,
                order_pin: &f.plan_pin,
                parent_pin: &f.parent_pin,
                output: &out,
            },
            &evidence,
            128,
            128,
            256,
        )
        .unwrap();
        let mut fr = 256u32.to_le_bytes().to_vec();
        fr.extend(vec![b'a'; 256]);
        fr.extend([0; 4]);
        let mut en = 128u32.to_le_bytes().to_vec();
        en.extend(vec![b'b'; 128]);
        en.extend([0; 4]);
        assert_eq!(fs::read(out.join("FR-0000.frames")).unwrap(), fr);
        assert_eq!(fs::read(out.join("EN-0000.frames")).unwrap(), en);
        assert!(fs::read_to_string(out.join("FR-0000.frames.candidate.tsv"))
            .unwrap()
            .starts_with("SML_A10_FRAMED_CANDIDATE_V1\nFR\nUNADMITTED\n"));
        assert!(fs::read_to_string(out.join("catalog.tsv"))
            .unwrap()
            .contains("status\tUNADMITTED\n"));
    }

    #[test]
    fn frame_seal_requires_independent_card_and_rejects_re_pinned_mutations() {
        let frame = "1".repeat(64);
        let catalog = "2".repeat(64);
        let plan = "3".repeat(64);
        let evidence = "4".repeat(64);
        let parent = "5".repeat(64);
        let candidate=format!("SML_A10_FRAMED_CANDIDATE_V1\nFR\nUNADMITTED\nframes_sha256\t{frame}\nsource_catalog_sha256\t{catalog}\ntutor_order_sha256\t{plan}\nrights_history_evidence_sha256\t{evidence}\nparent_image_sha256\t{parent}\ndocuments\t2\nutf8_bytes\t384\n");
        let cp = hex(&sha256(candidate.as_bytes()));
        let card=format!("SML_A10_FRAME_ADMISSION_CARD_V1\ncandidate_sha256\t{cp}\nframes_sha256\t{frame}\ncatalog_sha256\t{catalog}\ntutor_order_sha256\t{plan}\nrights_history_evidence_sha256\t{evidence}\nparent_image_sha256\t{parent}\ndecision\tAPPROVED_TRAIN\n");
        let pin = hex(&sha256(card.as_bytes()));
        assert!(sealed_a10_receipt(&candidate, &cp, &card, &pin)
            .unwrap()
            .starts_with("SML_A10_FRAMED_TRAIN_V1\nFR\nTRAIN\n"));
        for bad in [
            card.replace("APPROVED_TRAIN", "DENIED"),
            card.replace(&cp, &"9".repeat(64)),
            card.replace(&evidence, &"9".repeat(64)),
            card.replace(&parent, &"9".repeat(64)),
        ] {
            assert!(
                sealed_a10_receipt(&candidate, &cp, &bad, &hex(&sha256(bad.as_bytes()))).is_err()
            );
        }
        assert!(sealed_a10_receipt(&candidate, &cp, &card, &"0".repeat(64)).is_err());
        let idle = candidate.replace(
            "SML_A10_FRAMED_CANDIDATE_V1",
            "SML_A10_IDLE_STUDY_CANDIDATE_V1",
        );
        let ip = hex(&sha256(idle.as_bytes()));
        let idle_card = card.replace(&cp, &ip);
        assert!(
            sealed_a10_receipt(&idle, &ip, &idle_card, &hex(&sha256(idle_card.as_bytes())))
                .is_err()
        );
    }

    #[test]
    fn corrupt_train_fails_without_receipt_and_never_overwrites() {
        let f = Fixture::new();
        let out = f.home.join("out");
        fs::write(f.root.join("b"), vec![b'z'; 128]).unwrap();
        assert!(f.run(&out).is_err());
        assert!(!out.join("receipt.tsv").exists());
        assert!(f.run(&out).is_err());
    }
}
