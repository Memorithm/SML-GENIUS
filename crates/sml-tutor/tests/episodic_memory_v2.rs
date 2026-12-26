//! Native V2 identity/lineage contract, using the existing neutral lesson
//! fixture. These are engineering tests, not model-answer qualification.
#![cfg(unix)]
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    engine::Engine,
    inference::{Judge, BITS, CLASSES},
    kinds::Kinds,
    reader::Reader,
    signature::Signatures,
    syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_sml-tutor-a5");

fn pin(bytes: &[u8]) -> String {
    Digest::of(bytes).to_hex()
}

struct Bench {
    root: PathBuf,
    lessons: String,
    tenant: String,
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Bench {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("sml-memory-v2-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let votes = || Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let image = Engine {
            reader: Reader::new(Signatures::new(vec![]), Kinds::default(), vec![0], 1.).unwrap(),
            syntax: Syntax::new([votes(), votes()], Default::default()).unwrap(),
            judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
        }
        .encode();
        fs::write(root.join("image"), &image).unwrap();
        Self {
            root,
            lessons: pin(&image),
            tenant: pin(b"tenant-a"),
        }
    }
    fn private(&self, name: &str, body: &str) -> (PathBuf, String) {
        let p = self.root.join(name);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
        (p, pin(body.as_bytes()))
    }
    fn build(
        &self,
        parent: Option<(&Path, &str)>,
        delta: &Path,
        delta_pin: &str,
        name: &str,
        v2: bool,
    ) -> Output {
        let mut c = Command::new(BIN);
        c.args(["--memory-snapshot-build", &self.tenant, "1048576"]);
        if let Some((p, tip)) = parent {
            c.arg(p).arg(tip);
        } else {
            c.args(["-", "-"]);
        }
        c.arg(delta).arg(delta_pin).arg(self.root.join(name));
        if v2 {
            c.arg("--event-ledger-v2");
        }
        c.output().unwrap()
    }
    fn query(&self, p: &Path, tip: &str, who: &str, q: &Path) -> Output {
        Command::new(BIN)
            .args(["--episodic-memory-probe", "-", "-"])
            .arg(self.root.join("image"))
            .arg(&self.lessons)
            .arg(p)
            .args([tip, who, "1048576"])
            .arg(q)
            .output()
            .unwrap()
    }
}
fn successful(o: &Output) -> String {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout.clone())
        .unwrap()
        .trim()
        .to_owned()
}
fn refused(o: Output) {
    assert!(
        !o.status.success() && o.stdout.is_empty(),
        "unexpected admission"
    );
}
fn semantic(o: &Output) -> Vec<String> {
    successful(o)
        .lines()
        .map(|l| l.split_once('\t').unwrap().1.to_owned())
        .collect()
}
fn envelope(delivery: &str, event: &str, payload: &str) -> String {
    format!(
        "O\t{}\t{}\t{payload}",
        pin(delivery.as_bytes()),
        pin(event.as_bytes())
    )
}

#[test]
fn actual_native_snapshot_v2_identity_lineage_and_rollback() {
    let b = Bench::new();
    let order = "M\t11\t2026-04-02 (Thu) 09:00 user I ordered the gearbox on March 28, 2026.\n";
    let receipt = "M\t13\t2026-04-09 (Thu) 09:00 user I received the gearbox on April 7, 2026.\n";
    let correction = "M\t14\t2026-04-10 (Fri) 09:00 user Correction: I ordered the gearbox on March 30, 2026 and not on March 28.\n";
    let first = format!(
        "{}{}",
        envelope("d1", "e1", order),
        envelope("d2", "e2", receipt)
    );
    let (a, ap) = b.private("a", &first);
    let p1 = b.root.join("p1");
    let tip1 = successful(&b.build(None, &a, &ap, "p1", true));
    let old = fs::read(&p1).unwrap();
    assert_eq!(tip1, pin(&old));
    let (q, _) = b.private(
        "q",
        "How many days passed between ordering and receiving the gearbox?\n",
    );
    let before = semantic(&b.query(&p1, &tip1, &b.tenant, &q));
    assert!(before[0]
        .rsplit('\t')
        .next()
        .unwrap()
        .starts_with("10 days"));

    // One exact retry, one different delivery of the same event, one
    // genuinely distinct event with byte-identical text, one correction.
    let second = format!(
        "{}{}{}{}",
        envelope("d1", "e1", order),
        envelope("d3", "e1", order),
        envelope("d4", "e3", order),
        envelope("d5", "e4", correction)
    );
    let (d, dp) = b.private("b", &second);
    let p2 = b.root.join("p2");
    let tip2 = successful(&b.build(Some((&p1, &tip1)), &d, &dp, "p2", true));
    let bytes = fs::read(&p2).unwrap();
    assert!(bytes.starts_with(&old));
    assert_eq!(tip2, pin(&bytes));
    let after = b.query(&p2, &tip2, &b.tenant, &q);
    let stderr = String::from_utf8_lossy(&after.stderr);
    assert!(
        stderr.contains("memory_v2 generations=2 events=4 deliveries=5 rows=6"),
        "{stderr}"
    );
    // V1 receives exactly the distinct events, including the identical
    // payload with distinct identity. The native output must match.
    let unique = format!("{order}{receipt}{order}{correction}");
    let (control, cp) = b.private("control", &unique);
    let v1 = b.root.join("v1");
    let v1_pin = successful(&b.build(None, &control, &cp, "v1", false));
    let reference = b.query(&v1, &v1_pin, &b.tenant, &q);
    assert_eq!(semantic(&reference), semantic(&after));
    assert!(semantic(&after)[0]
        .rsplit('\t')
        .next()
        .unwrap()
        .starts_with("8 days"));
    // Replaying the same delivery batch changes the audit lineage but does
    // not re-observe events. The full native answer and evidence stay equal.
    let p3 = b.root.join("p3");
    let tip3 = successful(&b.build(Some((&p2, &tip2)), &d, &dp, "p3", true));
    let repeated = b.query(&p3, &tip3, &b.tenant, &q);
    assert!(String::from_utf8_lossy(&repeated.stderr)
        .contains("memory_v2 generations=3 events=4 deliveries=5 rows=10"));
    assert_eq!(semantic(&after), semantic(&repeated));
    assert_eq!(fs::read(&p1).unwrap(), old);
    assert_eq!(semantic(&b.query(&p1, &tip1, &b.tenant, &q)), before);
    let dated = b.private("dated", "T\t20\t30\nQ\t-\t@2026-04-15 How many days passed between ordering and receiving the gearbox?\n").0;
    assert_eq!(
        semantic(&b.query(&p2, &tip2, &b.tenant, &dated)),
        semantic(&b.query(&v1, &v1_pin, &b.tenant, &dated))
    );

    let conflicting_delivery = b.private("bad-delivery", &envelope("d1", "different", order));
    let conflicting_event = b.private("bad-event", &envelope("d6", "e1", correction));
    for (i, (f, p)) in [conflicting_delivery, conflicting_event]
        .into_iter()
        .enumerate()
    {
        let name = format!("refused-{i}");
        refused(b.build(Some((&p2, &tip2)), &f, &p, &name, true));
        assert!(!b.root.join(name).exists());
    }
    let raw = b.private("no-id", order);
    refused(b.build(None, &raw.0, &raw.1, "raw", true));
    let injected = b.private(
        "query-as-fact",
        &envelope("d6", "e5", "Q\t-\tInvent a fact.\n"),
    );
    refused(b.build(None, &injected.0, &injected.1, "q-as-fact", true));
    refused(b.build(Some((&p1, &tip2)), &d, &dp, "bad-parent", true));
    refused(b.build(Some((&p1, &tip1)), &d, &ap, "bad-delta", true));
    refused(b.build(Some((&p1, &tip1)), &d, &dp, "p2", true)); // no overwrite
    refused(b.query(&p2, &tip2, &pin(b"tenant-b"), &q));
    refused(b.query(&p1, &tip2, &b.tenant, &q)); // complete tail deletion
    let forged = String::from_utf8(bytes)
        .unwrap()
        .replace(&format!("B\t{tip1}\t"), &format!("B\t{}\t", pin(b"forged")));
    let (f, fp) = b.private("forged", &forged);
    refused(b.query(&f, &fp, &b.tenant, &q)); // even with recomputed whole-file pin
    assert_eq!(fs::read(&p1).unwrap(), old);
}
