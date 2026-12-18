//! Byte-level preflight for the bounded Wikimedia FR/EN experiment.
//! Does not open weights, write outputs, or change historical corpus admission.
use super::*;

use sml_core::prospective_wikimedia::{self, canonical_hex, MAX_MANIFEST};

fn roster(root: &Path, manifest: &str, manifest_pin: &str, revision_pin: &str) -> Result<Roster> {
    // Reject invalid metadata for the whole lot before opening any document.
    let rows = prospective_wikimedia::parse(manifest, manifest_pin, revision_pin)?;
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err("Wikimedia root is not a regular directory".into());
    }
    let root = root.canonicalize()?;
    let mut r = Roster {
        entries: Vec::with_capacity(rows.len()),
        manifest_sha: manifest_pin.into(),
        train_bytes: 0,
        dev_bytes: 0,
        train_files: 0,
        dev_files: 0,
    };
    for row in rows {
        let role = match row.role {
            prospective_wikimedia::Role::Train => Role::Train,
            prospective_wikimedia::Role::Dev => Role::Dev,
        };
        let document = Document {
            role,
            path: root.join(format!("{}.utf8", hex(&row.digest))),
            length: row.length,
            digest: row.digest,
        };
        let mut bytes = Vec::with_capacity(row.length as usize);
        if checked_file(&document.path)?.len() != row.length {
            return Err("Wikimedia byte count changed".into());
        }
        File::open(&document.path)?
            .take(row.length + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 != row.length || sha256(&bytes) != row.digest {
            return Err("Wikimedia document failed its byte pin".into());
        }
        std::str::from_utf8(&bytes)?;
        if role == Role::Train {
            r.train_files += 1;
            r.train_bytes += row.length;
        } else {
            r.dev_files += 1;
            r.dev_bytes += row.length;
        }
        r.entries.push(document);
    }
    Ok(r)
}

fn prepare(
    root: &str,
    manifest: &str,
    manifest_pin: &str,
    source_rev: &str,
    parent_pin: &str,
    plan: &str,
    plan_pin: &str,
) -> Result<(Roster, Vec<usize>)> {
    if !canonical_hex(parent_pin, 64) || !canonical_hex(plan_pin, 64) {
        return Err("the planned parent and order must be independently pinned".into());
    }
    let raw = read_checkpoint_receipt(Path::new(manifest), MAX_MANIFEST)?;
    let roster = roster(Path::new(root), &raw, manifest_pin, source_rev)?;
    let order = pinned_train_order(
        TrainOrderInput {
            path: Path::new(plan),
            pin: plan_pin,
        },
        &roster,
        parent_pin,
    )?;
    if order.iter().copied().eq(0..roster.train_files) {
        return Err("the proposed Tutor arm does not alter TRAIN order".into());
    }
    Ok((roster, order))
}

pub(super) fn cli(args: &[String]) -> Result<()> {
    let [_, _, root, manifest, manifest_pin, source_rev, parent_pin, plan, plan_pin] = args else {
        return Err("usage: --verify-prospective-wikimedia-v1 ROOT MANIFEST MANIFEST_SHA SOURCE_REV PARENT_METRICS_SHA PLAN PLAN_SHA".into());
    };
    let (roster, _) = prepare(
        root,
        manifest,
        manifest_pin,
        source_rev,
        parent_pin,
        plan,
        plan_pin,
    )?;
    let train = expected_events(roster.train_bytes, roster.train_files, 1)?;
    let dev = expected_events(roster.dev_bytes, roster.dev_files, 1)?;
    println!("SML_PROSPECTIVE_WIKIMEDIA_INPUT_OK train_docs={} dev_docs={} train_targets={train} dev_targets={dev} model_opened=false training=false test=UNOPENED", roster.train_files, roster.dev_files);
    Ok(())
}

#[path = "pair.rs"]
mod pair;
pub(super) use pair::run_cli;

#[cfg(test)]
mod tests {
    use super::*;
    use prospective_wikimedia::{HEADER, LICENSE, VERSION};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    const REV: &str = "417c267bb457fa645c22eb3b5c77764963194c70";

    struct Fixture {
        root: PathBuf,
        rows: Vec<String>,
    }
    impl Fixture {
        fn new() -> Self {
            let root = env::temp_dir().join(format!(
                "sml-wiki-preflight-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let rows = (0..8)
                .map(|i| {
                    let bytes = format!("{:0>128}", i + 1);
                    let digest = hex(&sha256(bytes.as_bytes()));
                    fs::write(root.join(format!("{digest}.utf8")), bytes).unwrap();
                    let role = if i < 4 { "TRAIN" } else { "DEV" };
                    let lang = if i % 2 == 0 { "en" } else { "fr" };
                    let n = i + 1;
                    format!("{role}\t{lang}\t{n}\t{n}\tQ{n}\t128\t{digest}\t{LICENSE}")
                })
                .collect();
            Self { root, rows }
        }
        fn manifest(&self) -> String {
            format!("{VERSION}\n{REV}\n{HEADER}\n{}\n", self.rows.join("\n"))
        }
        fn checked(&self) -> Result<Roster> {
            let m = self.manifest();
            roster(&self.root, &m, &hex(&sha256(m.as_bytes())), REV)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn exact_bilingual_manifest_and_declared_order() {
        let f = Fixture::new();
        let r = f.checked().unwrap();
        assert_eq!((r.train_files, r.dev_files), (4, 4));
        let manifest = f.root.join("manifest.tsv");
        fs::write(&manifest, f.manifest()).unwrap();
        let parent_pin = "1".repeat(64);
        let plan = f.root.join("plan.tsv");
        let run = |order: &[usize]| {
            let docs: Vec<_> = order.iter().map(|&i| hex(&r.entries[i].digest)).collect();
            let data = format!(
                "{TRAIN_ORDER_SCHEMA}\n{}\n{parent_pin}\n{}\n",
                r.manifest_sha,
                docs.join("\n")
            );
            fs::write(&plan, &data).unwrap();
            cli(&[
                "trainer".into(),
                "--verify-prospective-wikimedia-v1".into(),
                f.root.to_str().unwrap().into(),
                manifest.to_str().unwrap().into(),
                r.manifest_sha.clone(),
                REV.into(),
                parent_pin.clone(),
                plan.to_str().unwrap().into(),
                hex(&sha256(data.as_bytes())),
            ])
        };
        run(&[3, 0, 1, 2]).unwrap();
        for bad in [[0, 1, 2, 3], [3, 1, 1, 0], [4, 0, 1, 2]] {
            assert!(run(&bad).is_err());
        }
    }

    #[test]
    fn refuses_role_rights_and_cross_split_wikimedia_group() {
        for (old, new) in [
            ("DEV\ten", "TEST\ten"),
            ("\tQ5\t", "\tQ1\t"),
            ("\tCC-BY-SA-4.0", "\tCC-BY-4.0"),
            ("DEV\ten", "DEV\tfr"),
            ("\t5\t5\t", "\t1\t5\t"),
        ] {
            let mut f = Fixture::new();
            f.rows[4] = f.rows[4].replace(old, new);
            assert!(f.checked().is_err(), "{old} -> {new}");
        }
    }

    #[test]
    fn refuses_changed_bytes_or_independent_pins() {
        let f = Fixture::new();
        let r = f.checked().unwrap();
        let data = f.manifest();
        assert!(roster(&f.root, &data, &"1".repeat(64), REV).is_err());
        assert!(roster(&f.root, &data, &r.manifest_sha, &"1".repeat(40)).is_err());
        fs::write(&r.entries[4].path, [b'B'; 128]).unwrap();
        assert!(f.checked().is_err());
    }
}
