//! Research-only matched continuation. Never reopen the parent atlas writable.
use super::*;

const SCHEMA: &str = "SML_WIKIMEDIA_PAIR_V1";
const SEAL: &str = "COMPLETE_WIKIMEDIA_PAIR";
const COPIES: [&str; 3] = ["master.f32", "touched.bit", "snapshot.tsv"];

struct Parent<'a> {
    root: &'a Path,
    base: &'a Path,
    metrics_pin: &'a str,
}

struct Seal {
    hashes: [String; 3],
    lengths: [u64; 3],
    learned: u64,
    updates: u64,
    bits: u64,
}

fn inspect_parent(parent: &Parent<'_>, config: SparseConfig) -> Result<Seal> {
    if !fs::symlink_metadata(parent.root)?.is_dir() {
        return Err("paired parent must be a regular directory".into());
    }
    let read = |file, max| read_checkpoint_receipt(&parent.root.join(file), max);
    let metrics = read("metrics.tsv", 4096)?;
    let (_, bits) = pinned_continuation_exposure(
        &metrics,
        &ContinuationAnchor {
            parent_metrics_sha: parent.metrics_pin,
            base_metrics: parent.base,
        },
    )?;
    let fields = strict_receipt(&metrics, CONTINUE_SCHEMA)?;
    if read("COMPLETE", 256)? != format!("{CONTINUE_SCHEMA}\t{}\n", parent.metrics_pin)
        || fields[2].parse::<u64>()? != config.total_parameters()
        || fields[17].parse::<u64>()? != config.train_master_bytes()
        || fields[18].parse::<u64>()? != config.packed_q4_bytes()
    {
        return Err("paired parent completion marker or capacity differs".into());
    }
    let snapshot = read("snapshot.tsv", 4096)?;
    if hex(&sha256(snapshot.as_bytes())) != fields[21] {
        return Err("paired parent snapshot SHA changed".into());
    }
    let snapshot_fields: Vec<_> = snapshot
        .strip_suffix('\n')
        .ok_or("invalid paired snapshot terminator")?
        .split('\t')
        .collect();
    if snapshot_fields.len() != 10
        || !canonical_hex(snapshot_fields[8], 64)
        || !canonical_hex(snapshot_fields[9], 64)
    {
        return Err("paired parent snapshot lacks complete byte seals".into());
    }
    let seal = Seal {
        hashes: [
            snapshot_fields[8].into(),
            snapshot_fields[9].into(),
            fields[21].into(),
        ],
        lengths: [
            config.train_master_bytes(),
            config.total_parameters().div_ceil(8),
            snapshot.len() as u64,
        ],
        learned: fields[3].parse()?,
        updates: fields[4].parse()?,
        bits,
    };
    for ((name, hash), size) in COPIES.iter().zip(&seal.hashes).zip(seal.lengths) {
        if checked_file(&parent.root.join(name))?.len() != size
            || file_sha(&parent.root.join(name))? != *hash
        {
            return Err("paired parent bytes disagree with the historical seal".into());
        }
    }
    Ok(seal)
}

fn copy_checked(parent: &Parent<'_>, seal: &Seal, output: &Path) -> Result<()> {
    fs::create_dir(output)?;
    for ((name, hash), size) in COPIES.iter().zip(&seal.hashes).zip(seal.lengths) {
        let path = parent.root.join(name);
        checked_file(&path)?;
        let mut source = File::open(path)?.take(size + 1);
        let path = output.join(name);
        let mut dest = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        if std::io::copy(&mut source, &mut dest)? != size {
            return Err("paired parent changed during copy".into());
        }
        dest.sync_all()?;
        if file_sha(&path)? != *hash {
            return Err("paired copy differs from its historical seal".into());
        }
    }
    Ok(())
}

struct Arm {
    train: u64,
    dev: u64,
    dev_loss: f64,
    weight_sha: String,
}

fn arm(
    dir: &Path,
    config: SparseConfig,
    seal: &Seal,
    roster: &Roster,
    documents: &[Vec<u8>],
    order: &[usize],
) -> Result<Arm> {
    // All document bytes were held and hash-checked before copying the
    // checkpoint; both arms see precisely the same data slices.
    let mut atlas = SparseGradientAtlas::reopen(dir, config)?;
    let start = atlas.counters();
    if atlas.factorization() != ByteFactorization::MsbTree
        || start.supervised_bits != seal.bits
        || start.parameter_updates != seal.updates
        || start.distinct_updated_parameters != seal.learned
    {
        return Err("paired copy counters or factorization differ".into());
    }
    let mut train = 0u64;
    let mut training_loss = 0.0;
    for &i in order {
        if roster.entries[i].role != Role::Train {
            return Err("paired training order referenced a non-TRAIN document".into());
        }
        let (loss, seen) = atlas.train_document_grouped(&documents[i], BATCH_BYTES)?;
        train += seen;
        training_loss += loss;
    }
    if !training_loss.is_finite() {
        return Err("paired train loss is not finite".into());
    }
    let trained = atlas.counters();
    check_training_receipt(
        start,
        trained,
        train,
        expected_events(roster.train_bytes, roster.train_files, 1)?,
    )?;
    atlas.checkpoint(dir)?;
    let mut dev = 0u64;
    let mut dev_loss = 0f64;
    for (entry, bytes) in roster.entries.iter().zip(documents) {
        if entry.role == Role::Dev {
            let (loss, seen) = atlas.evaluate_document_grouped(bytes, BATCH_BYTES)?;
            dev += seen;
            dev_loss += loss;
        }
    }
    if dev != expected_events(roster.dev_bytes, roster.dev_files, 1)?
        || !same_learning_counters(trained, atlas.counters())
        || !dev_loss.is_finite()
    {
        return Err("paired DEV changed learning state or has invalid accounting".into());
    }
    drop(atlas);
    let verified = SparseGradientAtlas::reopen(dir, config)?;
    if !same_learning_counters(trained, verified.counters()) {
        return Err("paired result cannot be reopened".into());
    }
    Ok(Arm {
        train,
        dev,
        dev_loss: dev_loss / dev as f64,
        weight_sha: file_sha(&dir.join("master.f32"))?,
    })
}

pub(in super::super) fn run_cli(args: &[String]) -> Result<()> {
    let [_, _, root, manifest, manifest_pin, source_rev, parent_pin, plan, plan_pin, parent, base, out] =
        args
    else {
        return Err("usage: --run-prospective-wikimedia-pair-v1 ROOT MANIFEST MANIFEST_SHA SOURCE_REV PARENT_METRICS_SHA PLAN PLAN_SHA PARENT_MODEL BASE_METRICS NEW_OUTPUT".into());
    };
    let (roster, order) = prepare(
        root,
        manifest,
        manifest_pin,
        source_rev,
        parent_pin,
        plan,
        plan_pin,
    )?;
    let documents: Vec<_> = roster
        .entries
        .iter()
        .map(load_document)
        .collect::<Result<_>>()?;
    let config = SparseConfig {
        pages: PAGES_50M,
        max_cached_pages: 32,
        learning_rate: 0.15,
    };
    let parent = Parent {
        root: Path::new(parent),
        base: Path::new(base),
        metrics_pin: parent_pin,
    };
    let out = Path::new(out);
    let output_parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    if output_parent.starts_with(Path::new(root).canonicalize()?)
        || output_parent.starts_with(parent.root.canonicalize()?)
    {
        return Err("paired output overlaps data or checkpoint".into());
    }
    let sealed = inspect_parent(&parent, config)?;
    fs::create_dir(out)?;
    let control = out.join("control");
    let tutor = out.join("tutor");
    copy_checked(&parent, &sealed, &control)?;
    copy_checked(&parent, &sealed, &tutor)?;
    let identity: Vec<_> = (0..roster.train_files).collect();
    let a = arm(&control, config, &sealed, &roster, &documents, &identity)?;
    let b = arm(&tutor, config, &sealed, &roster, &documents, &order)?;
    if inspect_parent(&parent, config)?.hashes != sealed.hashes
        || a.train != b.train
        || a.dev != b.dev
    {
        return Err("paired provenance or counters differ".into());
    }
    let report = format!("{SCHEMA}\t{manifest_pin}\t{source_rev}\t{parent_pin}\t{plan_pin}\t{}\t{}\ncontrol\t{}\t{}\t{:.9}\t{}\ntutor\t{}\t{}\t{:.9}\t{}\n",
        "UNOPENED", "NOT_PROMOTED", a.train, a.dev, a.dev_loss, a.weight_sha, b.train, b.dev, b.dev_loss, b.weight_sha);
    let mut metrics = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out.join("paired.tsv"))?;
    metrics.write_all(report.as_bytes())?;
    metrics.sync_all()?;
    let mut marker = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out.join(SEAL))?;
    writeln!(marker, "{SCHEMA}\t{}", hex(&sha256(report.as_bytes())))?;
    marker.sync_all()?;
    File::open(out)?.sync_all()?;
    println!("SML_WIKIMEDIA_PAIR_DONE train_targets={} dev_targets={} control_dev_bpb={:.9} tutor_dev_bpb={:.9} test=UNOPENED model_promoted=false",a.train,a.dev,a.dev_loss,b.dev_loss);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn both_copies_have_the_same_parent_and_only_train_order_changes() {
        let home = Temp(
            std::env::temp_dir().join(format!("sml-wiki-paired-fixture-{}", std::process::id())),
        );
        fs::create_dir(&home.0).unwrap();
        let data = home.0.join("historical-data");
        fs::create_dir(&data).unwrap();
        let mut roster = format!("{HEADER}\n");
        for (role, name, byte) in [
            ("TRAIN", "old1", b'm'),
            ("TRAIN", "old2", b'n'),
            ("DEV", "old3", b'p'),
        ] {
            let bytes = [byte; 256];
            fs::write(data.join(name), bytes).unwrap();
            roster.push_str(&format!(
                "{role}\t{name}\t256\t{}\tOWNED_REVIEWED\n",
                hex(&sha256(&bytes))
            ));
        }
        let manifest = home.0.join("historical.tsv");
        fs::write(&manifest, roster).unwrap();
        let config = SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.15,
        };
        let base = home.0.join("s1-fixture");
        let archive = home.0.join("s2-fixture");
        for (output, parent, epochs) in [
            (&base, None, 1),
            (&archive, Some(base.as_path()), CONTINUE_EPOCHS),
        ] {
            train_stream(
                &data,
                &manifest,
                output,
                config,
                ByteFactorization::MsbTree,
                Limits {
                    min_train: 256,
                    min_dev: 128,
                },
                TrainingMode {
                    epochs,
                    parent,
                    anchor: None,
                    order: None,
                },
            )
            .unwrap();
        }
        let parent_pin = file_sha(&archive.join("metrics.tsv")).unwrap();
        let base_metrics = base.join("metrics.tsv");
        let parent = Parent {
            root: &archive,
            base: &base_metrics,
            metrics_pin: &parent_pin,
        };
        let seal = inspect_parent(&parent, config).unwrap();
        let off = home.0.join("identity");
        let on = home.0.join("changed");
        copy_checked(&parent, &seal, &off).unwrap();
        copy_checked(&parent, &seal, &on).unwrap();
        for dir in [&off, &on] {
            assert_eq!(file_sha(&dir.join("master.f32")).unwrap(), seal.hashes[0]);
        }
        assert!(copy_checked(&parent, &seal, &off).is_err());
        let docs = vec![vec![b'a'; 128], b"aaab".repeat(32), b"baab".repeat(32)];
        let r = Roster {
            entries: docs
                .iter()
                .enumerate()
                .map(|(i, bytes)| Document {
                    role: if i == 2 { Role::Dev } else { Role::Train },
                    path: PathBuf::new(),
                    length: 128,
                    digest: sha256(bytes),
                })
                .collect(),
            manifest_sha: String::new(),
            train_bytes: 256,
            dev_bytes: 128,
            train_files: 2,
            dev_files: 1,
        };
        let a = arm(&off, config, &seal, &r, &docs, &[0, 1]).unwrap();
        let b = arm(&on, config, &seal, &r, &docs, &[1, 0]).unwrap();
        assert_eq!((a.train, a.dev, b.train, b.dev), (252, 126, 252, 126));
        assert_ne!(a.weight_sha, b.weight_sha);
        assert!(a.dev_loss.is_finite() && b.dev_loss.is_finite());
        assert_eq!(inspect_parent(&parent, config).unwrap().hashes, seal.hashes);
        let master = archive.join("master.f32");
        let mut damaged = fs::read(&master).unwrap();
        damaged[0] ^= 1;
        fs::write(master, damaged).unwrap();
        assert!(inspect_parent(&parent, config).is_err());
    }
}
