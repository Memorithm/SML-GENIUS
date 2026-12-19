#![forbid(unsafe_code)]
use sml_tutor::{hash::Digest, lesson::LessonSpec, store::PinnedKnowledge};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const SCHEMA: &str = "SML_TUTOR_NATIVE_TRAIN_ORDER_V1";
const MAX_PLAN_BYTES: u32 = 8 * 1024 * 1024;
const MAX_TRAIN_ROWS: usize = 100_000;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq, Eq)]
struct BoundTrainPlan {
    pub version: u64,
    pub manifest: Digest,
    pub object: Digest,
    pub certificate: Digest,
    pub corpus_manifest: Digest,
    pub checkpoint_receipt: Digest,
    pub train_indices: Vec<usize>,
}

fn read_digest(raw: &str) -> Result<Digest> {
    let d = Digest::from_hex(raw).ok_or("invalid digest")?;
    if d.to_hex() != raw || d == Digest::ZERO {
        return Err("noncanonical or zero digest".into());
    }
    Ok(d)
}

fn read_certified_plan(
    knowledge: &PinnedKnowledge,
    key: Digest,
    expected_certificate: Digest,
    corpus_manifest: Digest,
    checkpoint_receipt: Digest,
    approved_train_rows: &[Digest],
) -> Result<BoundTrainPlan> {
    let snap = knowledge.snapshot();
    let manifest = snap.manifest.ok_or("empty knowledge snapshot")?;
    let entry = snap
        .entries
        .get(&key)
        .ok_or("training plan not published")?;
    if entry.certificate != expected_certificate {
        return Err("wrong training plan certificate".into());
    }
    if entry.lesson != LessonSpec::native_train_order_v1(corpus_manifest, entry.object).id() {
        return Err("training plan certificate lesson does not bind this object".into());
    }
    let bytes = knowledge
        .get(&key, MAX_PLAN_BYTES)?
        .ok_or("training plan missing")?;
    let text = std::str::from_utf8(&bytes)?;
    let mut lines = text
        .strip_suffix('\n')
        .ok_or("plan newline missing")?
        .split('\n');
    if lines.next() != Some(SCHEMA)
        || read_digest(lines.next().ok_or("missing corpus digest")?)? != corpus_manifest
        || read_digest(lines.next().ok_or("missing checkpoint digest")?)? != checkpoint_receipt
    {
        return Err("plan scope mismatch".into());
    }
    if approved_train_rows.is_empty() || approved_train_rows.len() > MAX_TRAIN_ROWS {
        return Err("unadmitted TRAIN roster size".into());
    }
    let mut indices = BTreeMap::new();
    for (i, d) in approved_train_rows.iter().copied().enumerate() {
        if d == Digest::ZERO || indices.insert(d, i).is_some() {
            return Err("invalid or duplicate approved document".into());
        }
    }
    let mut train_indices = Vec::with_capacity(indices.len());
    for line in lines {
        let d = read_digest(line)?;
        train_indices.push(
            indices
                .remove(&d)
                .ok_or("unknown, held-out or repeated document")?,
        );
    }
    if !indices.is_empty() {
        return Err("plan omits approved TRAIN documents".into());
    }
    Ok(BoundTrainPlan {
        version: snap.version,
        manifest,
        object: entry.object,
        certificate: entry.certificate,
        corpus_manifest,
        checkpoint_receipt,
        train_indices,
    })
}

/// Export the authenticated plan bytes in the trainer's canonical format.
/// The independently retained certificate and digest are still required.
fn export_certified_plan(
    knowledge: &PinnedKnowledge,
    key: Digest,
    certificate: Digest,
    corpus: Digest,
    parent: Digest,
    train: &[Digest],
) -> Result<(BoundTrainPlan, Vec<u8>)> {
    use std::fmt::Write as _;
    let bound = read_certified_plan(knowledge, key, certificate, corpus, parent, train)?;
    let mut out = format!("{SCHEMA}\n{}\n{}\n", corpus.to_hex(), parent.to_hex());
    for i in &bound.train_indices {
        writeln!(out, "{}", train[*i].to_hex())?;
    }
    let bytes = out.into_bytes();
    if Digest::of(&bytes) != bound.object {
        return Err("exported plan is not the certified store object".into());
    }
    Ok((bound, bytes))
}

const MANIFEST_HEADER: &str = "role\tpath\tbytes\tsha256\trights_review";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

fn train_manifest_rows(path: &Path, expected: Digest) -> Result<Vec<Digest>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err("corpus manifest must be a regular non-symlink file".into());
    }
    let mut raw = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_MANIFEST_BYTES || Digest::of(&raw) != expected {
        return Err("corpus manifest size or independent digest mismatch".into());
    }
    let mut lines = std::str::from_utf8(&raw)?.lines();
    if lines.next() != Some(MANIFEST_HEADER) {
        return Err("unexpected corpus manifest header".into());
    }
    let mut seen = BTreeSet::new();
    let mut train = Vec::new();
    let mut dev_started = false;
    for line in lines {
        let fields = line.split('\t').collect::<Vec<_>>();
        let [role, _, _, hash, _] = fields.as_slice() else {
            return Err("invalid corpus manifest row".into());
        };
        let d = read_digest(hash)?;
        if seen.len() == MAX_TRAIN_ROWS || !seen.insert(d) {
            return Err("too many corpus rows or duplicate cross-split content".into());
        }
        match *role {
            "TRAIN" if !dev_started => train.push(d),
            "DEV" => dev_started = true,
            _ => return Err("unknown corpus role or TRAIN after DEV".into()),
        }
    }
    if train.is_empty() || !dev_started {
        return Err("corpus must contain both TRAIN and DEV".into());
    }
    Ok(train)
}

fn prospective_train_rows(path: &Path, expected: Digest, revision: &str) -> Result<Vec<Digest>> {
    use sml_core::prospective_wikimedia::{parse, Role, MAX_MANIFEST};

    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err("Wikimedia manifest must be a regular non-symlink file".into());
    }
    let mut raw = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut raw)?;
    Ok(
        parse(std::str::from_utf8(&raw)?, &expected.to_hex(), revision)?
            .into_iter()
            .filter(|row| row.role == Role::Train)
            .map(|row| Digest(row.digest))
            .collect(),
    )
}

fn cli(args: &[String]) -> Result<()> {
    // Opt in explicitly. The historic manifest reader never accepts Wikimedia.
    let (args, revision) = if let [base @ .., flag, revision] = args {
        if flag == "--prospective-wikimedia-v1" {
            (base, Some(revision.as_str()))
        } else {
            (args, None)
        }
    } else {
        (args, None)
    };
    let [_, store, version, manifest, key, certificate, corpus_file, corpus_pin, parent_pin, out] =
        args
    else {
        return Err("usage: sml-tutor-export-native-plan STORE VERSION STORE_MANIFEST_SHA ENTRY_KEY CERTIFICATE_SHA CORPUS.tsv CORPUS_SHA PARENT_METRICS_SHA NEW_PLAN.tsv [--prospective-wikimedia-v1 SOURCE_REV]".into());
    };
    let store = Path::new(store);
    let output = Path::new(out);
    let output_home = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if fs::canonicalize(output_home)?.starts_with(fs::canonicalize(store)?) {
        return Err("export must not write inside the knowledge store".into());
    }
    let corpus = read_digest(corpus_pin)?;
    let train = match revision {
        Some(revision) => prospective_train_rows(Path::new(corpus_file), corpus, revision)?,
        None => train_manifest_rows(Path::new(corpus_file), corpus)?,
    };
    let view = PinnedKnowledge::open(store, version.parse()?, Some(read_digest(manifest)?))?;
    let (_, bytes) = export_certified_plan(
        &view,
        read_digest(key)?,
        read_digest(certificate)?,
        corpus,
        read_digest(parent_pin)?,
        &train,
    )?;
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    // Keep store and corpus provenance in the sealed plan and independently
    // retained pins, not in terminal or CI logs.
    println!("SML_TUTOR_NATIVE_PLAN_EXPORTED training_started=false");
    Ok(())
}

fn main() {
    if cli(&std::env::args().collect::<Vec<_>>()).is_err() {
        eprintln!("SML_TUTOR_NATIVE_PLAN_REFUSED");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::{
        byte_factorization::ByteFactorization,
        sparse_gradient_atlas::{SparseConfig, SparseGradientAtlas},
    };
    use sml_tutor::{
        mastery::{certify, check_partitions, Cohort, CohortResult, ExamReport},
        store::{KnowledgeStore, StagedEntry, Transaction},
    };
    use std::{fs, path::Path};

    fn encode(corpus: Digest, checkpoint: Digest, rows: &[Digest]) -> Vec<u8> {
        let mut p = format!("{SCHEMA}\n{}\n{}\n", corpus.to_hex(), checkpoint.to_hex());
        for d in rows {
            p.push_str(&d.to_hex());
            p.push('\n');
        }
        p.into_bytes()
    }

    fn train(path: &Path, docs: &[&[u8]], order: &[usize]) -> Vec<u8> {
        let c = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        let mut a =
            SparseGradientAtlas::create_with_factorization(path, c, ByteFactorization::MsbTree)
                .unwrap();
        for index in order {
            a.train_document_grouped(docs[*index], 32).unwrap();
        }
        a.checkpoint(path).unwrap();
        assert_eq!(
            SparseGradientAtlas::reopen(path, c)
                .unwrap()
                .counters()
                .supervised_bits,
            8 * 252
        );
        fs::read(path.join("master.f32")).unwrap()
    }

    #[test]
    fn prospective_exporter_reads_only_pinned_train_rows() {
        use sml_core::prospective_wikimedia::{HEADER, LICENSE, VERSION};

        let dir = env_dir();
        fs::create_dir(&dir).unwrap();
        let path = dir.join("wiki.tsv");
        let revision = "a".repeat(40);
        let mut text = format!("{VERSION}\n{revision}\n{HEADER}\n");
        let all: Vec<_> = (1..=8)
            .map(|n| {
                let d = Digest::of(&[n]);
                let role = if n <= 4 { "TRAIN" } else { "DEV" };
                let lang = if n % 2 == 0 { "en" } else { "fr" };
                text.push_str(&format!(
                    "{role}\t{lang}\t{n}\t{n}\tQ{n}\t128\t{}\t{LICENSE}\n",
                    d.to_hex()
                ));
                d
            })
            .collect();
        fs::write(&path, &text).unwrap();
        let pin = Digest::of(text.as_bytes());
        assert_eq!(
            prospective_train_rows(&path, pin, &revision).unwrap(),
            all[..4]
        );
        assert!(train_manifest_rows(&path, pin).is_err());
        assert!(prospective_train_rows(&path, pin, &"1".repeat(40)).is_err());
        let bad = text.replacen("DEV", "TEST", 1);
        fs::write(&path, &bad).unwrap();
        assert!(prospective_train_rows(&path, Digest::of(bad.as_bytes()), &revision).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    fn env_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sml-certified-wiki-{}", std::process::id()))
    }

    #[test]
    fn published_permutation_changes_native_training_without_adding_held_out_data() {
        let dir = std::env::temp_dir().join(format!("sml-certified-plan-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let docs: [&[u8]; 2] = [&[b'a'; 128], &[b'a', b'a', b'a', b'b'].repeat(32)];
        let a = Digest::of(docs[0]);
        let b = Digest::of(docs[1]);
        let hold = Digest::of(b"not available to the learner");
        let corpus_file = dir.join("corpus.tsv");
        let roster = format!("{MANIFEST_HEADER}\nTRAIN\ta.bin\t128\t{}\tOWNED_REVIEWED\nTRAIN\tb.bin\t128\t{}\tOWNED_REVIEWED\nDEV\tdev.bin\t128\t{}\tOWNED_REVIEWED\n", a.to_hex(), b.to_hex(), hold.to_hex());
        fs::write(&corpus_file, &roster).unwrap();
        let corpus = Digest::of(roster.as_bytes());
        let ckpt = Digest::of(b"synthetic checkpoint receipt");
        let part = check_partitions(
            &[Digest::of(b"lesson train")],
            &[Digest::of(b"lesson dev")],
            &[Digest::of(b"lesson test")],
            &[Digest::of(b"lesson testtest")],
        )
        .unwrap();
        let make_certificate = |payload: &[u8]| {
            let lesson = LessonSpec::native_train_order_v1(corpus, Digest::of(payload)).id();
            let report = ExamReport {
                lesson,
                corpus: part,
                cohorts: [Cohort::TrainRecall, Cohort::Test, Cohort::Reload]
                    .into_iter()
                    .map(|cohort| CohortResult {
                        cohort,
                        correct: 1,
                        total: 1,
                        abstained: 0,
                    })
                    .collect(),
            };
            certify(lesson, &report, &[]).unwrap()
        };
        let approved = encode(corpus, ckpt, &[b, a]);
        let cert = make_certificate(&approved);
        let key = Digest::of(b"synthetic certified order");
        let bad_key = Digest::of(b"synthetic out-of-scope order");
        let duplicate_key = Digest::of(b"synthetic duplicate order");
        let omitted_key = Digest::of(b"synthetic missing document");
        let wrong_checkpoint_key = Digest::of(b"synthetic wrong checkpoint");
        let replacement_key = Digest::of(b"synthetic different but in-scope order");
        let bad_inputs = [
            (bad_key, encode(corpus, ckpt, &[a, hold])),
            (duplicate_key, encode(corpus, ckpt, &[a, a])),
            (omitted_key, encode(corpus, ckpt, &[a])),
            (wrong_checkpoint_key, encode(corpus, hold, &[a, b])),
        ];
        let store = KnowledgeStore::open(dir.join("store")).unwrap();
        store
            .commit(&Transaction {
                base_version: 0,
                entries: [
                    StagedEntry::new(&cert, key, approved),
                    StagedEntry::new(&cert, replacement_key, encode(corpus, ckpt, &[a, b])),
                ]
                .into_iter()
                .chain(bad_inputs.iter().map(|(key, payload)| {
                    StagedEntry::new(&make_certificate(payload), *key, payload.clone())
                }))
                .collect(),
            })
            .unwrap();
        let frozen = store.snapshot().unwrap();
        let view =
            PinnedKnowledge::open(dir.join("store"), frozen.version, frozen.manifest).unwrap();
        let plan = read_certified_plan(&view, key, cert.digest(), corpus, ckpt, &[a, b]).unwrap();
        assert_eq!(plan.train_indices, [1, 0]);
        let (export, bytes) =
            export_certified_plan(&view, key, cert.digest(), corpus, ckpt, &[a, b]).unwrap();
        assert_eq!(export, plan);
        assert_eq!(bytes, encode(corpus, ckpt, &[b, a]));
        assert_eq!(Digest::of(&bytes), export.object);
        let target = dir.join("export.tsv");
        let mut args = vec![
            "export".into(),
            dir.join("store").display().to_string(),
            frozen.version.to_string(),
            frozen.manifest.unwrap().to_hex(),
            key.to_hex(),
            cert.digest().to_hex(),
            corpus_file.display().to_string(),
            corpus.to_hex(),
            ckpt.to_hex(),
            target.display().to_string(),
        ];
        cli(&args).unwrap();
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert!(cli(&args).is_err());
        assert_eq!(fs::read(&target).unwrap(), bytes);
        args[9] = dir.join("store/should-not-write.tsv").display().to_string();
        assert!(cli(&args).is_err());
        assert!(!Path::new(&args[9]).exists());
        args[9] = dir.join("wrong-pin.tsv").display().to_string();
        args[7] = hold.to_hex();
        assert!(cli(&args).is_err());
        assert!(!Path::new(&args[9]).exists());
        for ((key, payload), expected) in bad_inputs.iter().zip([
            "unknown, held-out or repeated document",
            "unknown, held-out or repeated document",
            "plan omits approved TRAIN documents",
            "plan scope mismatch",
        ]) {
            let pin = make_certificate(payload).digest();
            assert_eq!(
                read_certified_plan(&view, *key, pin, corpus, ckpt, &[a, b])
                    .unwrap_err()
                    .to_string(),
                expected
            );
        }
        assert_eq!(
            read_certified_plan(&view, replacement_key, cert.digest(), corpus, ckpt, &[a, b])
                .unwrap_err()
                .to_string(),
            "training plan certificate lesson does not bind this object"
        );
        args[5] = replacement_key.to_hex();
        args[7] = corpus.to_hex();
        args[9] = dir.join("replacement.tsv").display().to_string();
        assert!(cli(&args).is_err());
        assert!(!Path::new(&args[9]).exists());
        assert!(read_certified_plan(
            &view,
            Digest::of(b"missing key"),
            cert.digest(),
            corpus,
            ckpt,
            &[a, b]
        )
        .is_err());
        assert!(read_certified_plan(&view, key, hold, corpus, ckpt, &[a, b]).is_err());
        assert!(read_certified_plan(&view, key, cert.digest(), hold, ckpt, &[a, b]).is_err());
        assert!(read_certified_plan(&view, key, cert.digest(), corpus, ckpt, &[a, a]).is_err());

        let off = train(&dir.join("off"), &docs, &[0, 1]);
        let on = train(&dir.join("on"), &docs, &plan.train_indices);
        let replay = train(&dir.join("replay"), &docs, &plan.train_indices);
        assert_ne!(off, on);
        assert_eq!(on, replay);
        assert_eq!(store.snapshot().unwrap(), frozen);
        fs::remove_dir_all(dir).unwrap();
    }
}
