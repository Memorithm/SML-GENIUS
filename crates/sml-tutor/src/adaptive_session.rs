//! Host-owned experimental AL4 exam consumption journal. This is not a
//! learner-writable store or a serving model writer. No protected exam may
//! be reused under a different plan, row order, candidate or process restart.
use crate::{
    adaptive_review::{
        native_anchor::{self, NativeResult, NativeTrial},
        Lineage,
    },
    agentic_learning::{case_id, connected::ExamRow, held_out_pin},
    hash::{Canonical, Digest},
};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const HEADER: &[u8] = b"SML_AL4_EXAM_V1\n";
const MAX_ROWS: usize = 100_000;
const MAX_ROUNDS: usize = 64;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

struct Consumed {
    head: Digest,
    exams: BTreeSet<Digest>,
    cases: BTreeSet<Digest>,
    families: BTreeSet<Digest>,
}

impl Default for Consumed {
    fn default() -> Self {
        Self {
            head: Digest::ZERO,
            exams: BTreeSet::new(),
            cases: BTreeSet::new(),
            families: BTreeSet::new(),
        }
    }
}

/// The trusted supervisor owns the location, file permissions and exclusive
/// lock. The learner has no access to the file, lock or exam labels.
pub struct ExamLedger {
    file: File,
    consumed: Consumed,
    size: u64,
    poisoned: bool,
}

impl Drop for ExamLedger {
    fn drop(&mut self) {
        // Closing this handle alone can leave a lock on a duplicated file
        // description (e.g. while another thread spawns a child). Release it
        // at the owner's lifetime boundary, after all journal operations.
        let _ = self.file.unlock();
    }
}

fn checksum(previous: Digest, record: &[u8]) -> Digest {
    let mut c = Canonical::new("SML_AL4_EXAM_RECORD_V1");
    c.digest(&previous).bytes(record);
    c.finish()
}

fn decode(record: &[u8], consumed: &mut Consumed) -> Result<(), &'static str> {
    if record.len() < 36 || consumed.exams.len() >= MAX_ROUNDS {
        return Err("invalid or exhausted examination journal");
    }
    let pin = Digest(record[..32].try_into().map_err(|_| "exam pin")?);
    let count = u32::from_le_bytes(record[32..36].try_into().map_err(|_| "exam count")?) as usize;
    if !(1..=MAX_ROWS).contains(&count)
        || record.len() != 36 + 64 * count
        || pin == Digest::ZERO
        || consumed.exams.contains(&pin)
    {
        return Err("invalid or reused examination");
    }
    let mut cases = BTreeSet::new();
    let mut families = BTreeSet::new();
    for row in record[36..].chunks_exact(64) {
        let case = Digest(row[..32].try_into().map_err(|_| "case")?);
        let family = Digest(row[32..].try_into().map_err(|_| "family")?);
        if case == Digest::ZERO
            || family == Digest::ZERO
            || !cases.insert(case)
            || consumed.cases.contains(&case)
            || consumed.families.contains(&family)
        {
            return Err("overlapping or invalid examination");
        }
        families.insert(family);
    }
    consumed.exams.insert(pin);
    consumed.cases.extend(cases);
    consumed.families.extend(families);
    Ok(())
}

impl ExamLedger {
    /// Open an operator-owned file. A corrupt or torn record fails closed;
    /// do not repair by forgetting consumed data. A lock prevents concurrent
    /// readers from reserving an overlapping examination.
    pub fn open(path: &Path) -> Result<Self, &'static str> {
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)
            .map_err(|_| "open independent examination journal")?;
        file.try_lock().map_err(|_| "examination journal locked")?;
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "read exam journal")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("exam journal budget");
        }
        if bytes.is_empty() {
            file.write_all(HEADER)
                .and_then(|_| file.sync_all())
                .map_err(|_| "initialize exam journal")?;
            #[cfg(unix)]
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                File::open(parent)
                    .and_then(|f| f.sync_all())
                    .map_err(|_| "sync exam journal directory")?;
            }
            bytes.extend_from_slice(HEADER);
        }
        let mut rest = bytes.strip_prefix(HEADER).ok_or("exam journal schema")?;
        let mut consumed = Consumed::default();
        while !rest.is_empty() {
            if rest.len() < 68 {
                return Err("torn exam journal");
            }
            let count = u32::from_le_bytes(rest[32..36].try_into().map_err(|_| "count")?) as usize;
            if !(1..=MAX_ROWS).contains(&count) {
                return Err("invalid exam count");
            }
            let len = 36 + 64 * count;
            if rest.len() < len + 32 {
                return Err("torn exam record");
            }
            let record = &rest[..len];
            let digest = checksum(consumed.head, record);
            if rest[len..len + 32] != digest.0 {
                return Err("exam journal chain mismatch");
            }
            decode(record, &mut consumed)?;
            consumed.head = digest;
            rest = &rest[len + 32..];
        }
        Ok(Self {
            file,
            consumed,
            size: bytes.len() as u64,
            poisoned: false,
        })
    }

    fn reserve(&mut self, exam: &[ExamRow<'_>], pin: Digest) -> Result<(), &'static str> {
        if self.poisoned || !(1..=MAX_ROWS).contains(&exam.len()) {
            return Err("unavailable exam journal");
        }
        let cases: Vec<_> = exam.iter().map(|r| r.case).collect();
        if held_out_pin(&cases) != pin
            || exam
                .iter()
                .any(|r| case_id(r.premise, r.hypothesis) != r.case.case)
        {
            return Err("unbound exam roster");
        }
        let mut record = Vec::with_capacity(36 + 64 * exam.len());
        record.extend_from_slice(&pin.0);
        record.extend_from_slice(&(exam.len() as u32).to_le_bytes());
        for case in cases {
            record.extend_from_slice(&case.case.0);
            record.extend_from_slice(&case.family.0);
        }
        let digest = checksum(self.consumed.head, &record);
        let size = self.size + record.len() as u64 + 32;
        if size > MAX_BYTES {
            return Err("exam journal budget");
        }
        decode(&record, &mut self.consumed)?;
        // Once this call attempts the write, do not allow another operation
        // in this process unless the entire consumption record is durable.
        self.poisoned = true;
        self.file
            .write_all(&record)
            .and_then(|_| self.file.write_all(&digest.0))
            .and_then(|_| self.file.sync_all())
            .map_err(|_| "persist exam reservation")?;
        self.consumed.head = digest;
        self.size = size;
        self.poisoned = false;
        Ok(())
    }

    /// The native fit and comparison can select a sandbox candidate; the
    /// exam is durably consumed even if fit/review fails or is interrupted.
    /// No serving state or production weights are modified.
    pub fn review(
        &mut self,
        lineage: &mut Lineage,
        trial: NativeTrial<'_>,
        cancelled: impl Fn() -> bool,
    ) -> Result<NativeResult, &'static str> {
        if cancelled() {
            return Err("cancelled");
        }
        let NativeTrial {
            plan,
            reference,
            bank,
            train,
            control,
            exam,
            admission,
        } = trial;
        // A consumed exam cannot subsequently be used as TRAIN by this loop.
        if train.iter().chain(control).any(|r| {
            self.consumed
                .cases
                .contains(&case_id(r.premise, r.hypothesis))
                || self.consumed.families.contains(&r.family)
        }) {
            return Err("training overlaps a consumed examination");
        }
        let mut exposed_cases = admission.exposed_cases.clone();
        let mut exposed_families = admission.exposed_families.clone();
        exposed_cases.extend(&self.consumed.cases);
        exposed_families.extend(&self.consumed.families);
        self.reserve(exam, admission.examination)?;
        native_anchor::fit_and_qualify(
            lineage,
            NativeTrial {
                plan,
                reference,
                bank,
                train,
                control,
                exam,
                admission: native_anchor::NativeAdmission {
                    exposed_cases: &exposed_cases,
                    exposed_families: &exposed_families,
                    ..admission
                },
            },
            cancelled,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agentic_learning::{HeldOutCase, Verdict},
        domain::Domain,
    };
    fn row<'a>(p: &'a str, family: &'a str) -> ExamRow<'a> {
        ExamRow {
            premise: p,
            hypothesis: "Verified.",
            case: HeldOutCase {
                case: case_id(p, "Verified."),
                family: Digest::of(family.as_bytes()),
                language: Domain::English,
                label: Verdict::Indeterminate,
            },
        }
    }
    fn pin(rows: &[ExamRow<'_>]) -> Digest {
        held_out_pin(&rows.iter().map(|r| r.case).collect::<Vec<_>>())
    }
    fn journal_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "sml-al4-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn ledger_unlocks_on_drop_even_if_a_duplicate_handle_survives() {
        let path = journal_path("duplicate");
        let mut owner = ExamLedger::open(&path).unwrap();
        let rows = [row("sensor one", "family one")];
        owner.reserve(&rows, pin(&rows)).unwrap();
        let duplicate = owner.file.try_clone().unwrap();
        assert!(ExamLedger::open(&path).is_err());
        drop(owner);
        let mut next = ExamLedger::open(&path).unwrap();
        assert!(next.reserve(&rows, pin(&rows)).is_err());
        drop(duplicate);
        assert!(ExamLedger::open(&path).is_err());
        drop(next);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn replay_refused_even_after_restart_and_roster_reorder() {
        let path = journal_path("exam");
        let mut journal = ExamLedger::open(&path).unwrap();
        let original = [
            row("sensor one", "family one"),
            row("sensor two", "family two"),
        ];
        journal.reserve(&original, pin(&original)).unwrap();
        assert!(ExamLedger::open(&path).is_err());
        drop(journal);
        let mut journal = ExamLedger::open(&path).unwrap();
        for overlap in [
            [original[1], original[0]],
            [
                row("sensor one", "new family"),
                row("sensor three", "third family"),
            ],
            [
                row("sensor three", "family two"),
                row("sensor four", "family four"),
            ],
        ] {
            assert!(journal.reserve(&overlap, pin(&overlap)).is_err());
        }
        let fresh = [row("sensor three", "family three")];
        journal.reserve(&fresh, pin(&fresh)).unwrap();
        drop(journal);
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"torn")
            .unwrap();
        assert!(ExamLedger::open(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
