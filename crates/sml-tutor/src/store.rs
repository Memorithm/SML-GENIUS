//! Transactional cumulative knowledge store.
//!
//! Acquisitions may be computed in parallel, but publication into the shared
//! memory goes through [`KnowledgeStore::commit`], which provides:
//!
//! * **certificate gating** — a [`StagedEntry`] can only be built from a
//!   [`Certificate`] minted by the examiner;
//! * **optimistic concurrency** — a transaction names the version it was built
//!   on; a stale base is rejected with [`StoreError::Conflict`] and the caller
//!   rebases (no lost update);
//! * **mutual exclusion** across threads and processes via an exclusive
//!   `LOCK` file (owner record hard-linked into place); a lock left by a
//!   dead process on the same host is recovered, any other lock fails closed;
//! * **safe initialisation** — the first `HEAD` is written under the lock;
//! * **idempotence** — re-publishing an identical entry is a no-op;
//! * **contradiction detection** — the same knowledge key with different
//!   content aborts the whole transaction;
//! * **atomicity and rollback** — immutable content-addressed objects and
//!   manifests are written first, and the transaction becomes visible only
//!   through the final atomic rename of `HEAD`. Any failure before that rename
//!   leaves the previous version intact;
//! * **immutable, restorable history** — every manifest records its parent;
//!   [`KnowledgeStore::restore`] republishes an earlier version as a new one.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::hash::Digest;
use crate::lesson::LessonId;
use crate::mastery::Certificate;

const MANIFEST_MAGIC: &str = "SML_TUTOR_MANIFEST_V1";
const HEAD_MAGIC: &str = "SML_TUTOR_HEAD_V1";

type ParsedManifest = (u64, Option<Digest>, BTreeMap<Digest, EntryRecord>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryRecord {
    pub key: Digest,
    pub lesson: LessonId,
    pub certificate: Digest,
    pub object: Digest,
}

/// An entry ready for publication. Only constructible from a certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedEntry {
    record: EntryRecord,
    payload: Vec<u8>,
}

impl StagedEntry {
    pub fn new(certificate: &Certificate, key: Digest, payload: Vec<u8>) -> Self {
        Self {
            record: EntryRecord {
                key,
                lesson: certificate.lesson(),
                certificate: certificate.digest(),
                object: Digest::of(&payload),
            },
            payload,
        }
    }

    pub fn record(&self) -> &EntryRecord {
        &self.record
    }
}

#[derive(Clone, Debug, Default)]
pub struct Transaction {
    pub base_version: u64,
    pub entries: Vec<StagedEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitOutcome {
    pub version: u64,
    pub added: usize,
    pub idempotent: usize,
}

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    Busy,
    Conflict {
        base: u64,
        current: u64,
    },
    Contradiction {
        key: Digest,
        existing: Digest,
        proposed: Digest,
    },
    Corrupt(String),
    UnknownVersion(u64),
    PinMismatch {
        expected_version: u64,
        observed_version: u64,
    },
    ObjectTooLarge {
        object: Digest,
        max_bytes: u32,
    },
    InjectedFailure(FailPoint),
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "io: {e}"),
            StoreError::Busy => f.write_str("store locked by another writer"),
            StoreError::Conflict { base, current } => {
                write!(f, "stale base version {base}, current is {current}")
            }
            StoreError::Contradiction {
                key,
                existing,
                proposed,
            } => write!(
                f,
                "contradiction on key {}: existing {} vs proposed {}",
                key.short(),
                existing.short(),
                proposed.short()
            ),
            StoreError::Corrupt(m) => write!(f, "corrupt store: {m}"),
            StoreError::UnknownVersion(v) => write!(f, "unknown version {v}"),
            StoreError::PinMismatch {
                expected_version,
                observed_version,
            } => write!(
                f,
                "publication pin mismatch (expected version {expected_version}, observed {observed_version})"
            ),
            StoreError::ObjectTooLarge { object, max_bytes } => {
                write!(f, "object {} exceeds {max_bytes} bytes", object.short())
            }
            StoreError::InjectedFailure(p) => write!(f, "injected failure at {p:?}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// Test-only crash simulation points inside a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailPoint {
    AfterObjects,
    AfterManifest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub version: u64,
    pub manifest: Option<Digest>,
    pub entries: BTreeMap<Digest, EntryRecord>,
}

/// Read-only, manifest-pinned view for a model run or its replay.
///
/// Pass an already admitted private workspace, not a path from a model or
/// teacher. Hashes bind content to the expected manifest; this reader does not
/// authenticate the operator or sandbox arbitrary filesystems.
pub struct PinnedKnowledge {
    root: PathBuf,
    snapshot: Snapshot,
}

impl PinnedKnowledge {
    /// Opens one exact published version. Does not initialize the store, take
    /// a writer lock, repair it, or fall back to another generation.
    pub fn open(
        root: impl Into<PathBuf>,
        expected_version: u64,
        expected_manifest: Option<Digest>,
    ) -> Result<Self, StoreError> {
        let root = root.into();
        let store = KnowledgeStore {
            root: root.clone(),
            fail_point: None,
        };
        let snapshot = store.snapshot()?;
        if snapshot.version != expected_version || snapshot.manifest != expected_manifest {
            return Err(StoreError::PinMismatch {
                expected_version,
                observed_version: snapshot.version,
            });
        }
        Ok(Self { root, snapshot })
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Read and authenticate one object from the frozen view. A later HEAD
    /// never changes this lookup. Oversize or damaged objects are errors, not
    /// misses; callers must not silently retry through a mutable store.
    pub fn get(&self, key: &Digest, max_bytes: u32) -> Result<Option<Vec<u8>>, StoreError> {
        use std::io::Read;
        let Some(record) = self.snapshot.entries.get(key) else {
            return Ok(None);
        };
        let file = File::open(self.root.join("objects").join(record.object.to_hex()))?;
        let mut bytes = Vec::new();
        file.take(u64::from(max_bytes) + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > u64::from(max_bytes) {
            return Err(StoreError::ObjectTooLarge {
                object: record.object,
                max_bytes,
            });
        }
        if Digest::of(&bytes) != record.object {
            return Err(StoreError::Corrupt(format!(
                "object {} hash mismatch",
                record.object.short()
            )));
        }
        Ok(Some(bytes))
    }
}

/// Work performed by one complete integrity audit of a pinned HEAD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuditStats {
    pub entries: usize,
    pub manifests: u64,
    pub object_references: u64,
    pub unique_objects: usize,
}

pub struct KnowledgeStore {
    root: PathBuf,
    fail_point: Option<FailPoint>,
}

struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!(".{name}.tmp.{}", std::process::id()));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, dir.join(name))?;
    // The rename is only durable once the directory entry is synced; report a
    // failure instead of silently claiming a durable HEAD.
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn host_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .or_else(|_| fs::read_to_string("/etc/hostname"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn lock_owner_record() -> String {
    format!("SML_TUTOR_LOCK_V1 {} {}\n", std::process::id(), host_id())
}

/// True only when the lock owner is on this host (same boot) and its pid is no
/// longer alive. Uses `/proc`, so off Linux this always answers false.
fn owner_is_dead(record: &str) -> bool {
    let mut parts = record.split_whitespace();
    if parts.next() != Some("SML_TUTOR_LOCK_V1") {
        return false;
    }
    let Some(pid) = parts.next().and_then(|p| p.parse::<u32>().ok()) else {
        return false;
    };
    let host = parts.next().unwrap_or("");
    let here = host_id();
    if here.is_empty() || host != here || !Path::new("/proc/self").exists() {
        return false;
    }
    !Path::new(&format!("/proc/{pid}")).exists()
}

impl KnowledgeStore {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let root = root.into();
        fs::create_dir_all(root.join("objects"))?;
        fs::create_dir_all(root.join("manifests"))?;
        let store = Self {
            root,
            fail_point: None,
        };
        if !store.root.join("HEAD").exists() {
            // Initialise under the writer lock and re-check, so a concurrent
            // opener can never overwrite a HEAD another writer already advanced.
            let _guard = store.lock_waiting(10_000)?;
            if !store.root.join("HEAD").exists() {
                write_atomic(
                    &store.root,
                    "HEAD",
                    format!("{HEAD_MAGIC}\n0 none\n").as_bytes(),
                )?;
            }
        }
        store.read_head()?;
        Ok(store)
    }

    #[doc(hidden)]
    pub fn inject_failure(&mut self, point: Option<FailPoint>) {
        self.fail_point = point;
    }

    fn read_head(&self) -> Result<(u64, Option<Digest>), StoreError> {
        let text = fs::read_to_string(self.root.join("HEAD"))?;
        let mut lines = text.lines();
        if lines.next() != Some(HEAD_MAGIC) {
            return Err(StoreError::Corrupt("bad HEAD magic".into()));
        }
        let line = lines
            .next()
            .ok_or_else(|| StoreError::Corrupt("truncated HEAD".into()))?;
        let (v, m) = line
            .split_once(' ')
            .ok_or_else(|| StoreError::Corrupt("bad HEAD line".into()))?;
        let version: u64 = v
            .parse()
            .map_err(|_| StoreError::Corrupt("bad HEAD version".into()))?;
        let manifest = if m == "none" {
            None
        } else {
            Some(Digest::from_hex(m).ok_or_else(|| StoreError::Corrupt("bad HEAD digest".into()))?)
        };
        if (version == 0) != manifest.is_none() {
            return Err(StoreError::Corrupt("HEAD version/manifest mismatch".into()));
        }
        Ok((version, manifest))
    }

    pub fn version(&self) -> Result<u64, StoreError> {
        Ok(self.read_head()?.0)
    }

    fn read_manifest(&self, d: &Digest) -> Result<ParsedManifest, StoreError> {
        let bytes = fs::read(self.root.join("manifests").join(d.to_hex()))?;
        if Digest::of(&bytes) != *d {
            return Err(StoreError::Corrupt(format!(
                "manifest {} hash mismatch",
                d.short()
            )));
        }
        let text =
            String::from_utf8(bytes).map_err(|_| StoreError::Corrupt("manifest utf8".into()))?;
        let mut lines = text.lines();
        let bad = || StoreError::Corrupt(format!("manifest {} malformed", d.short()));
        if lines.next() != Some(MANIFEST_MAGIC) {
            return Err(bad());
        }
        let version: u64 = lines
            .next()
            .and_then(|l| l.strip_prefix("version "))
            .and_then(|v| v.parse().ok())
            .ok_or_else(bad)?;
        let parent = match lines.next().and_then(|l| l.strip_prefix("parent ")) {
            Some("none") => None,
            Some(h) => Some(Digest::from_hex(h).ok_or_else(bad)?),
            None => return Err(bad()),
        };
        let mut entries = BTreeMap::new();
        for line in lines {
            let parts: Vec<&str> = line.split(' ').collect();
            if parts.len() != 5 || parts[0] != "entry" {
                return Err(bad());
            }
            let p = |s: &str| Digest::from_hex(s).ok_or_else(bad);
            let rec = EntryRecord {
                key: p(parts[1])?,
                lesson: p(parts[2])?,
                certificate: p(parts[3])?,
                object: p(parts[4])?,
            };
            if entries.insert(rec.key, rec).is_some() {
                return Err(bad());
            }
        }
        Ok((version, parent, entries))
    }

    pub fn snapshot(&self) -> Result<Snapshot, StoreError> {
        let (version, manifest) = self.read_head()?;
        let entries = match manifest {
            None => BTreeMap::new(),
            Some(m) => {
                let (v, _, e) = self.read_manifest(&m)?;
                if v != version {
                    return Err(StoreError::Corrupt("HEAD/manifest version mismatch".into()));
                }
                e
            }
        };
        Ok(Snapshot {
            version,
            manifest,
            entries,
        })
    }

    pub fn get(&self, key: &Digest) -> Result<Option<Vec<u8>>, StoreError> {
        let snap = self.snapshot()?;
        match snap.entries.get(key) {
            None => Ok(None),
            Some(rec) => Ok(Some(self.read_object(&rec.object)?)),
        }
    }

    fn read_object(&self, d: &Digest) -> Result<Vec<u8>, StoreError> {
        let bytes = fs::read(self.root.join("objects").join(d.to_hex()))?;
        if Digest::of(&bytes) != *d {
            return Err(StoreError::Corrupt(format!(
                "object {} hash mismatch",
                d.short()
            )));
        }
        Ok(bytes)
    }

    fn lock(&self) -> Result<LockGuard, StoreError> {
        match self.try_lock() {
            Err(StoreError::Busy) if self.recover_stale_lock()? => self.try_lock(),
            other => other,
        }
    }

    fn lock_waiting(&self, attempts: u32) -> Result<LockGuard, StoreError> {
        for i in 0..attempts.max(1) {
            match self.lock() {
                Err(StoreError::Busy) => {
                    if i % 8 == 7 {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    } else {
                        std::thread::yield_now();
                    }
                }
                other => return other,
            }
        }
        Err(StoreError::Busy)
    }

    /// Creates `LOCK` exclusively with its owner record already inside (the
    /// record is written to a private file first and hard-linked into place),
    /// so a crash can never leave an anonymous lock behind.
    fn try_lock(&self) -> Result<LockGuard, StoreError> {
        let path = self.root.join("LOCK");
        let owner = lock_owner_record();
        let tmp = self.root.join(format!(
            ".LOCK.{}.{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        {
            let mut f = File::create(&tmp)?;
            f.write_all(owner.as_bytes())?;
            f.sync_all()?;
        }
        let linked = fs::hard_link(&tmp, &path);
        let _ = fs::remove_file(&tmp);
        match linked {
            Ok(()) => Ok(LockGuard(path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(StoreError::Busy),
            Err(e) => Err(StoreError::Io(e)),
        }
    }

    /// Removes a `LOCK` whose owner process is provably dead (same host, pid no
    /// longer running). Returns whether a stale lock was removed. A lock whose
    /// owner cannot be judged (other host, unknown platform) is left alone and
    /// stays `Busy`: fail closed rather than risk two writers.
    pub fn recover_stale_lock(&self) -> Result<bool, StoreError> {
        let path = self.root.join("LOCK");
        let Ok(record) = fs::read_to_string(&path) else {
            return Ok(false);
        };
        if !owner_is_dead(&record) {
            return Ok(false);
        }
        // Move the stale lock aside atomically, then confirm it is the record
        // we judged; if another writer replaced it meanwhile, put it back.
        let aside = self.root.join(format!(
            "LOCK.stale.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        if fs::rename(&path, &aside).is_err() {
            return Ok(false);
        }
        let moved = fs::read_to_string(&aside).unwrap_or_default();
        if moved != record {
            let _ = fs::hard_link(&aside, &path);
            let _ = fs::remove_file(&aside);
            return Ok(false);
        }
        let _ = fs::remove_file(&aside);
        Ok(true)
    }

    /// Group commit of several objects. Same durability as one
    /// atomic write per object: every object file is fsynced before
    /// its rename, and the directory is fsynced once after all renames, before
    /// the caller writes the manifest. File syncs run on a few threads, so a
    /// slow disk pays roughly `n / threads` sync latencies instead of `2n`.
    fn write_objects(&self, objects: &[(&[u8], Digest)]) -> Result<(), StoreError> {
        let dir = self.root.join("objects");
        let mut todo: Vec<(&[u8], Digest)> = Vec::new();
        for &(payload, d) in objects {
            if dir.join(d.to_hex()).exists() {
                // Content-addressed: an existing object must already be identical.
                self.read_object(&d)?;
            } else if !todo.iter().any(|(_, t)| *t == d) {
                todo.push((payload, d));
            }
        }
        if todo.is_empty() {
            return Ok(());
        }
        let tmp_of = |d: &Digest| dir.join(format!(".{}.tmp.{}", d.to_hex(), std::process::id()));
        let threads = todo.len().clamp(1, 8);
        let chunk = todo.len().div_ceil(threads);
        let written: io::Result<()> = std::thread::scope(|sc| {
            let handles: Vec<_> = todo
                .chunks(chunk)
                .map(|part| {
                    sc.spawn(move || -> io::Result<()> {
                        for (payload, d) in part {
                            let mut f = File::create(tmp_of(d))?;
                            f.write_all(payload)?;
                            f.sync_all()?;
                        }
                        Ok(())
                    })
                })
                .collect();
            for h in handles {
                h.join()
                    .map_err(|_| io::Error::other("object writer panicked"))??;
            }
            Ok(())
        });
        if let Err(e) = written {
            for (_, d) in &todo {
                let _ = fs::remove_file(tmp_of(d));
            }
            return Err(e.into());
        }
        for (_, d) in &todo {
            fs::rename(tmp_of(d), dir.join(d.to_hex()))?;
        }
        File::open(&dir)?.sync_all()?;
        Ok(())
    }

    fn write_manifest(
        &self,
        version: u64,
        parent: Option<Digest>,
        entries: &BTreeMap<Digest, EntryRecord>,
    ) -> Result<Digest, StoreError> {
        let mut text = format!(
            "{MANIFEST_MAGIC}\nversion {version}\nparent {}\n",
            parent.map_or("none".to_string(), |p| p.to_hex())
        );
        for r in entries.values() {
            text.push_str(&format!(
                "entry {} {} {} {}\n",
                r.key.to_hex(),
                r.lesson.to_hex(),
                r.certificate.to_hex(),
                r.object.to_hex()
            ));
        }
        let d = Digest::of(text.as_bytes());
        let dir = self.root.join("manifests");
        if !dir.join(d.to_hex()).exists() {
            write_atomic(&dir, &d.to_hex(), text.as_bytes())?;
        }
        Ok(d)
    }

    fn publish_head(&self, version: u64, manifest: Digest) -> Result<(), StoreError> {
        write_atomic(
            &self.root,
            "HEAD",
            format!("{HEAD_MAGIC}\n{version} {}\n", manifest.to_hex()).as_bytes(),
        )?;
        Ok(())
    }

    /// Atomically publishes a transaction (all entries or none).
    pub fn commit(&self, txn: &Transaction) -> Result<CommitOutcome, StoreError> {
        self.commit_impl(txn, false, false)
    }

    /// The caller has reconstructed every certificate from a completed
    /// engine cycle. Publication is all-new or an exact replay of that
    /// whole cycle; partial overlap and changed provenance fail closed.
    pub(crate) fn commit_exact_cycle(
        &self,
        entries: Vec<StagedEntry>,
    ) -> Result<CommitOutcome, StoreError> {
        if entries.is_empty() {
            return Err(StoreError::Corrupt("empty certified cycle".into()));
        }
        let unique: std::collections::BTreeSet<_> = entries.iter().map(|e| e.record.key).collect();
        if unique.len() != entries.len() {
            return Err(StoreError::Corrupt("duplicate cycle key".into()));
        }
        let txn = Transaction {
            base_version: self.version()?,
            entries,
        };
        self.commit_impl(&txn, true, false)
    }

    /// Incremental admission: exact existing records may be retained while
    /// new records are appended in the same transaction. The caller must
    /// independently reconstruct all certificates and pin the target version.
    pub(crate) fn commit_certified_extension(
        &self,
        base_version: u64,
        entries: Vec<StagedEntry>,
    ) -> Result<CommitOutcome, StoreError> {
        let unique: std::collections::BTreeSet<_> = entries.iter().map(|e| e.record.key).collect();
        if entries.is_empty() || unique.len() != entries.len() {
            return Err(StoreError::Corrupt(
                "empty or duplicate extension keys".into(),
            ));
        }
        let txn = Transaction {
            base_version,
            entries,
        };
        self.commit_impl(&txn, true, true)
    }

    fn commit_impl(
        &self,
        txn: &Transaction,
        exact_cycle: bool,
        allow_overlap: bool,
    ) -> Result<CommitOutcome, StoreError> {
        let _guard = self.lock()?;
        let snap = self.snapshot()?;
        if snap.version != txn.base_version {
            return Err(StoreError::Conflict {
                base: txn.base_version,
                current: snap.version,
            });
        }
        let mut entries = snap.entries.clone();
        let mut fresh: Vec<&StagedEntry> = Vec::new();
        let mut idempotent = 0;
        for staged in &txn.entries {
            let rec = staged.record;
            let existing = entries.get(&rec.key).copied().or_else(|| {
                fresh
                    .iter()
                    .find(|s| s.record.key == rec.key)
                    .map(|s| s.record)
            });
            match existing {
                Some(e) if exact_cycle && e == rec => {
                    self.read_object(&e.object)?;
                    idempotent += 1;
                }
                Some(e) if exact_cycle && e.object == rec.object => {
                    return Err(StoreError::Corrupt(
                        "cycle certificate or lesson changed".into(),
                    ));
                }
                Some(e) if e.object == rec.object => idempotent += 1,
                Some(e) => {
                    return Err(StoreError::Contradiction {
                        key: rec.key,
                        existing: e.object,
                        proposed: rec.object,
                    })
                }
                None => fresh.push(staged),
            }
        }
        if exact_cycle && !allow_overlap && idempotent != 0 && !fresh.is_empty() {
            return Err(StoreError::Corrupt(
                "partial certified cycle overlap".into(),
            ));
        }
        if fresh.is_empty() {
            return Ok(CommitOutcome {
                version: snap.version,
                added: 0,
                idempotent,
            });
        }
        let objects: Vec<(&[u8], Digest)> = fresh
            .iter()
            .map(|s| (s.payload.as_slice(), s.record.object))
            .collect();
        self.write_objects(&objects)?;
        for s in &fresh {
            entries.insert(s.record.key, s.record);
        }
        if self.fail_point == Some(FailPoint::AfterObjects) {
            return Err(StoreError::InjectedFailure(FailPoint::AfterObjects));
        }
        let version = snap.version + 1;
        let manifest = self.write_manifest(version, snap.manifest, &entries)?;
        if self.fail_point == Some(FailPoint::AfterManifest) {
            return Err(StoreError::InjectedFailure(FailPoint::AfterManifest));
        }
        self.publish_head(version, manifest)?;
        Ok(CommitOutcome {
            version,
            added: fresh.len(),
            idempotent,
        })
    }

    /// Commits, rebasing on conflict and waiting while another writer holds the
    /// lock. Contradictions and I/O errors are returned immediately.
    pub fn commit_rebasing(
        &self,
        entries: Vec<StagedEntry>,
        max_attempts: u32,
    ) -> Result<CommitOutcome, StoreError> {
        let mut last = StoreError::Busy;
        for attempt in 0..max_attempts.max(1) {
            let txn = Transaction {
                base_version: self.version()?,
                entries: entries.clone(),
            };
            match self.commit(&txn) {
                Ok(o) => return Ok(o),
                Err(e @ (StoreError::Busy | StoreError::Conflict { .. })) => {
                    last = e;
                    if attempt % 8 == 7 {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    } else {
                        std::thread::yield_now();
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    /// Versions reachable from HEAD, newest first.
    pub fn history(&self) -> Result<Vec<(u64, Digest)>, StoreError> {
        let mut out = Vec::new();
        let mut cur = self.read_head()?.1;
        while let Some(m) = cur {
            let (v, parent, _) = self.read_manifest(&m)?;
            out.push((v, m));
            cur = parent;
        }
        Ok(out)
    }

    /// Read a historical snapshot reachable from HEAD, without publication.
    /// Callers must audit and pin the current HEAD before acting on it.
    pub(crate) fn snapshot_at(&self, version: u64) -> Result<Snapshot, StoreError> {
        let head = self.snapshot()?;
        if version == head.version {
            return Ok(head);
        }
        let manifest = self
            .history()?
            .into_iter()
            .find(|(v, _)| *v == version)
            .map(|(_, manifest)| manifest)
            .ok_or(StoreError::UnknownVersion(version))?;
        let (actual, _, entries) = self.read_manifest(&manifest)?;
        if actual != version || self.snapshot()? != head {
            return Err(StoreError::Corrupt("historical snapshot changed".into()));
        }
        Ok(Snapshot {
            version,
            manifest: Some(manifest),
            entries,
        })
    }

    /// Re-publishes the content of an earlier version as a new version.
    pub fn restore(&self, version: u64) -> Result<CommitOutcome, StoreError> {
        let _guard = self.lock()?;
        let (current, head) = self.read_head()?;
        let target = self
            .history()?
            .into_iter()
            .find(|(v, _)| *v == version)
            .ok_or(StoreError::UnknownVersion(version))?;
        let (_, _, entries) = self.read_manifest(&target.1)?;
        let new_version = current + 1;
        let manifest = self.write_manifest(new_version, head, &entries)?;
        self.publish_head(new_version, manifest)?;
        Ok(CommitOutcome {
            version: new_version,
            added: entries.len(),
            idempotent: 0,
        })
    }

    /// Exhaustive integrity audit of all historical manifests and distinct
    /// referenced objects. Returns the current number of certified entries.
    pub fn audit(&self) -> Result<usize, StoreError> {
        Ok(self.audit_stats()?.entries)
    }

    /// Hash every manifest once and every distinct content-addressed object
    /// once per audit, including objects reachable only through old versions.
    /// No verification cache survives the call. A concurrent HEAD advance
    /// invalidates the result instead of returning a count from another view.
    pub fn audit_stats(&self) -> Result<AuditStats, StoreError> {
        let head = self.read_head()?;
        let (mut expected, mut current) = head;
        let mut stats = AuditStats::default();
        let mut verified = std::collections::BTreeSet::new();
        while let Some(manifest) = current {
            let (version, parent, entries) = self.read_manifest(&manifest)?;
            if expected == 0 || version != expected {
                return Err(StoreError::Corrupt(format!(
                    "non-contiguous version {version}, expected {expected}"
                )));
            }
            if version == head.0 {
                stats.entries = entries.len();
            }
            stats.manifests += 1;
            for record in entries.values() {
                stats.object_references += 1;
                if verified.insert(record.object) {
                    self.read_object(&record.object)?;
                }
            }
            expected -= 1;
            current = parent;
        }
        if expected != 0 {
            return Err(StoreError::Corrupt("truncated manifest history".into()));
        }
        if self.read_head()? != head {
            return Err(StoreError::Corrupt("HEAD changed during audit".into()));
        }
        stats.unique_objects = verified.len();
        Ok(stats)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

#[cfg(test)]
pub(crate) fn test_certificate(seed: u64) -> Certificate {
    use crate::mastery::{certify, check_partitions, Cohort, CohortResult, ExamReport};
    let lesson = Digest::of(&seed.to_le_bytes());
    let c = |i: u64| Digest::of(&(seed * 16 + i).to_le_bytes());
    let corpus =
        check_partitions(&[c(1)], &[c(2)], &[c(3)], &[c(4)]).unwrap_or_else(|e| panic!("{e}"));
    let ok = |cohort| CohortResult {
        cohort,
        correct: 1,
        abstained: 0,
        total: 1,
    };
    let report = ExamReport {
        lesson,
        corpus,
        cohorts: vec![
            ok(Cohort::TrainRecall),
            ok(Cohort::Test),
            ok(Cohort::Reload),
        ],
    };
    certify(lesson, &report, &[]).unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "sml-tutor-store-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn entry(i: u64, payload: &[u8]) -> StagedEntry {
        StagedEntry::new(
            &test_certificate(i),
            Digest::of(&i.to_be_bytes()),
            payload.to_vec(),
        )
    }

    #[test]
    fn pinned_reader_is_read_only_and_refuses_a_false_manifest_at_the_same_version() {
        let dir = tmp("pin-empty");
        assert!(PinnedKnowledge::open(&dir, 0, None).is_err());
        assert!(!dir.exists());
        let store = KnowledgeStore::open(&dir).unwrap();
        store
            .commit(&Transaction {
                base_version: 0,
                entries: vec![entry(1, b"one")],
            })
            .unwrap();
        let pin = store.snapshot().unwrap();
        assert!(matches!(
            PinnedKnowledge::open(&dir, pin.version, Some(Digest::of(b"wrong"))),
            Err(StoreError::PinMismatch {
                expected_version: 1,
                observed_version: 1
            })
        ));
        assert_eq!(store.snapshot().unwrap(), pin);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_reader_never_uses_an_entry_added_to_a_later_generation() {
        let dir = tmp("pin-head");
        let store = KnowledgeStore::open(&dir).unwrap();
        store
            .commit(&Transaction {
                base_version: 0,
                entries: vec![entry(1, b"one")],
            })
            .unwrap();
        let pin = store.snapshot().unwrap();
        let reader = PinnedKnowledge::open(&dir, pin.version, pin.manifest).unwrap();
        store
            .commit(&Transaction {
                base_version: 1,
                entries: vec![entry(2, b"two")],
            })
            .unwrap();
        assert_eq!(reader.snapshot(), &pin);
        assert_eq!(
            reader.get(&Digest::of(&2u64.to_be_bytes()), 16).unwrap(),
            None
        );
        assert_eq!(
            reader
                .get(&Digest::of(&1u64.to_be_bytes()), 3)
                .unwrap()
                .unwrap(),
            b"one"
        );
        assert!(matches!(
            PinnedKnowledge::open(&dir, pin.version, pin.manifest),
            Err(StoreError::PinMismatch {
                expected_version: 1,
                observed_version: 2
            })
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_reader_reloads_native_skill_and_fails_closed_on_size_or_corruption() {
        use crate::anf_lesson::{
            decode_checkpoint, encode_checkpoint, evaluate, learn, monomials, LearnOutcome,
        };
        let dir = tmp("pin-native");
        let store = KnowledgeStore::open(&dir).unwrap();
        let label = |x: u32| ((x >> 1) ^ x) & 1 == 1;
        let train = [(0, label(0)), (1, label(1)), (2, label(2)), (4, label(4))];
        let LearnOutcome::Learned { coeffs } = learn(3, 1, &train) else {
            panic!("native lesson did not produce a candidate");
        };
        let bytes = encode_checkpoint(3, 1, &coeffs);
        let staged = entry(3, &bytes);
        let record = *staged.record();
        store
            .commit(&Transaction {
                base_version: 0,
                entries: vec![staged],
            })
            .unwrap();
        let snap = store.snapshot().unwrap();
        drop(store);
        let reader = PinnedKnowledge::open(&dir, snap.version, snap.manifest).unwrap();
        assert!(matches!(
            reader.get(&record.key, 2),
            Err(StoreError::ObjectTooLarge { .. })
        ));
        let reloaded = reader.get(&record.key, 1024).unwrap().unwrap();
        let (inputs, degree, learned) = decode_checkpoint(&reloaded).unwrap();
        let basis = monomials(inputs, degree);
        for x in [3, 5, 6, 7] {
            assert_eq!(evaluate(&basis, &learned, x), label(x));
        }
        let mut bad = bytes;
        bad[0] ^= 1;
        fs::write(dir.join("objects").join(record.object.to_hex()), bad).unwrap();
        assert!(matches!(
            reader.get(&record.key, 1024),
            Err(StoreError::Corrupt(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn archived_pin_replays_native_lesson_in_a_fresh_process() {
        use crate::anf_lesson::{
            decode_checkpoint, encode_checkpoint, evaluate, learn, monomials, LearnOutcome,
        };
        use crate::archive;
        const CHILD: &str = "SML_TUTOR_ARCHIVE_PIN_TEST_FIXTURE";
        const CASE: &str = "store::tests::archived_pin_replays_native_lesson_in_a_fresh_process";
        let label = |x: u32| ((x >> 1) ^ x) & 1 == 1;
        if let Some(root) = std::env::var_os(CHILD) {
            let root = PathBuf::from(root);
            let hex = fs::read_to_string(root.join("expected-manifest")).unwrap();
            let expected = Digest::from_hex(&hex).unwrap();
            assert!(!root.join("live").exists());
            let reader = PinnedKnowledge::open(root.join("restored"), 1, Some(expected)).unwrap();
            assert_eq!(
                reader.get(&Digest::of(&4u64.to_be_bytes()), 64).unwrap(),
                None
            );
            let bytes = reader
                .get(&Digest::of(&3u64.to_be_bytes()), 1024)
                .unwrap()
                .unwrap();
            let (inputs, degree, learned) = decode_checkpoint(&bytes).unwrap();
            let basis = monomials(inputs, degree);
            for x in [3, 5, 6, 7] {
                assert_eq!(evaluate(&basis, &learned, x), label(x));
            }
            println!("ARCHIVED_NATIVE_REPLAY_VERIFIED");
            return;
        }

        let root = tmp("archived-pin-native");
        let live = root.join("live");
        let store = KnowledgeStore::open(&live).unwrap();
        let train = [(0, label(0)), (1, label(1)), (2, label(2)), (4, label(4))];
        let LearnOutcome::Learned { coeffs } = learn(3, 1, &train) else {
            panic!("native lesson did not produce a candidate");
        };
        store
            .commit(&Transaction {
                base_version: 0,
                entries: vec![entry(3, &encode_checkpoint(3, 1, &coeffs))],
            })
            .unwrap();
        let pin = store.snapshot().unwrap();
        let a = root.join("a.smlpack");
        let a_digest = archive::pack(&live, &a).unwrap();
        let file_count = archive::verify_against(&a, a_digest, &live).unwrap();

        store
            .commit(&Transaction {
                base_version: 1,
                entries: vec![entry(4, b"generation two")],
            })
            .unwrap();
        assert!(matches!(
            PinnedKnowledge::open(&live, pin.version, pin.manifest),
            Err(StoreError::PinMismatch {
                expected_version: 1,
                observed_version: 2
            })
        ));
        let b = root.join("b.smlpack");
        let b_digest = archive::pack(&live, &b).unwrap();
        assert_ne!(a_digest, b_digest);
        drop(store);
        fs::remove_dir_all(&live).unwrap();

        let restored = root.join("restored");
        let bytes = u32::try_from(fs::metadata(&a).unwrap().len()).unwrap();
        assert!(matches!(
            archive::unpack_pinned(&a, a_digest, bytes - 1, &restored),
            Err(archive::ArchiveError::Refused(_))
        ));
        assert!(matches!(
            archive::unpack_pinned(&b, a_digest, 1 << 20, &restored),
            Err(archive::ArchiveError::Corrupt(_))
        ));
        let damaged = root.join("damaged.smlpack");
        let mut contents = fs::read(&a).unwrap();
        contents[0] ^= 1;
        fs::write(&damaged, contents).unwrap();
        assert!(matches!(
            archive::unpack_pinned(&damaged, a_digest, bytes, &restored),
            Err(archive::ArchiveError::Corrupt(_))
        ));
        assert!(!restored.exists());
        assert_eq!(
            archive::unpack_pinned(&a, a_digest, bytes, &restored).unwrap(),
            file_count
        );
        fs::write(
            root.join("expected-manifest"),
            pin.manifest.unwrap().to_hex(),
        )
        .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CASE, "--nocapture"])
            .env(CHILD, &root)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("ARCHIVED_NATIVE_REPLAY_VERIFIED"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn commit_idempotence_and_contradiction() {
        let dir = tmp("basic");
        let s = KnowledgeStore::open(&dir).unwrap();
        let o = s
            .commit(&Transaction {
                base_version: 0,
                entries: vec![entry(1, b"one"), entry(2, b"two")],
            })
            .unwrap();
        assert_eq!((o.version, o.added), (1, 2));
        let o = s
            .commit(&Transaction {
                base_version: 1,
                entries: vec![entry(1, b"one")],
            })
            .unwrap();
        assert_eq!((o.version, o.added, o.idempotent), (1, 0, 1));
        let err = s
            .commit(&Transaction {
                base_version: 1,
                entries: vec![entry(3, b"three"), entry(1, b"ONE")],
            })
            .unwrap_err();
        assert!(matches!(err, StoreError::Contradiction { .. }));
        // The contradiction aborted the whole transaction: key 3 is absent.
        assert_eq!(s.get(&Digest::of(&3u64.to_be_bytes())).unwrap(), None);
        assert_eq!(
            s.get(&Digest::of(&1u64.to_be_bytes())).unwrap().unwrap(),
            b"one"
        );
        assert!(matches!(
            s.commit(&Transaction {
                base_version: 0,
                entries: vec![entry(4, b"x")],
            }),
            Err(StoreError::Conflict {
                base: 0,
                current: 1
            })
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exact_cycle_replay_requires_complete_matching_certificates() {
        let dir = tmp("exact-cycle");
        let s = KnowledgeStore::open(&dir).unwrap();
        let a = entry(1, b"one");
        let b = entry(2, b"two");
        assert_eq!(
            s.commit_exact_cycle(vec![a.clone(), b.clone()])
                .unwrap()
                .added,
            2
        );
        let before = s.snapshot().unwrap();
        assert_eq!(
            s.commit_exact_cycle(vec![a.clone(), b.clone()])
                .unwrap()
                .idempotent,
            2
        );
        assert!(s
            .commit_exact_cycle(vec![a.clone(), entry(3, b"three")])
            .is_err());
        let changed = StagedEntry::new(&test_certificate(9), a.record.key, b"one".to_vec());
        assert!(s.commit_exact_cycle(vec![changed]).is_err());
        assert!(s.commit_exact_cycle(vec![a.clone(), a]).is_err());
        assert!(s.commit_exact_cycle(Vec::new()).is_err());
        assert_eq!(s.snapshot().unwrap(), before);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn certified_extension_preserves_exact_records_and_rejects_stale_or_changed_inputs() {
        let dir = tmp("certified-extension");
        let mut s = KnowledgeStore::open(&dir).unwrap();
        let a = entry(1, b"one");
        let b = entry(2, b"two");
        s.commit_exact_cycle(vec![a.clone()]).unwrap();
        let before = s.snapshot().unwrap();
        let changed = StagedEntry::new(&test_certificate(9), a.record.key, b"one".to_vec());
        assert!(s
            .commit_certified_extension(before.version, vec![changed, b.clone()])
            .is_err());
        assert!(s
            .commit_certified_extension(0, vec![a.clone(), b.clone()])
            .is_err());
        s.inject_failure(Some(FailPoint::AfterManifest));
        assert!(s
            .commit_certified_extension(before.version, vec![a.clone(), b.clone()])
            .is_err());
        assert_eq!(s.snapshot().unwrap(), before);
        s.inject_failure(None);
        let receipt = s
            .commit_certified_extension(before.version, vec![a.clone(), b.clone()])
            .unwrap();
        assert_eq!(
            (receipt.version, receipt.added, receipt.idempotent),
            (2, 1, 1)
        );
        let after = s.snapshot().unwrap();
        assert_eq!(after.entries.get(&a.record.key), Some(&a.record));
        let replay = s
            .commit_certified_extension(after.version, vec![a, b])
            .unwrap();
        assert_eq!((replay.added, replay.idempotent), (0, 2));
        assert_eq!(s.snapshot().unwrap(), after);
        assert_eq!(s.audit().unwrap(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exact_cycle_failure_keeps_previous_head() {
        let dir = tmp("exact-failure");
        let mut s = KnowledgeStore::open(&dir).unwrap();
        s.commit_exact_cycle(vec![entry(1, b"one")]).unwrap();
        let before = s.snapshot().unwrap();
        s.inject_failure(Some(FailPoint::AfterManifest));
        assert!(s.commit_exact_cycle(vec![entry(2, b"two")]).is_err());
        assert_eq!(s.snapshot().unwrap(), before);
        s.inject_failure(None);
        assert_eq!(
            s.commit_exact_cycle(vec![entry(2, b"two")]).unwrap().added,
            1
        );
        assert_eq!(s.audit().unwrap(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn group_commit_publishes_every_object_once_and_leaves_no_temp_files() {
        let dir = tmp("group");
        let s = KnowledgeStore::open(&dir).unwrap();
        let mut entries: Vec<StagedEntry> =
            (0..100u64).map(|i| entry(i, &i.to_le_bytes())).collect();
        // Two keys sharing one content-addressed object.
        entries.push(entry(500, &7u64.to_le_bytes()));
        let o = s
            .commit(&Transaction {
                base_version: 0,
                entries,
            })
            .unwrap();
        assert_eq!((o.version, o.added), (1, 101));
        assert_eq!(s.audit().unwrap(), 101);
        let objects: Vec<String> = fs::read_dir(dir.join("objects"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(objects.len(), 100);
        assert!(objects.iter().all(|n| !n.starts_with('.')));
        for i in 0..100u64 {
            assert_eq!(
                s.get(&entry(i, b"").record.key).unwrap().unwrap(),
                i.to_le_bytes()
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_before_head_rename_rolls_back() {
        for point in [FailPoint::AfterObjects, FailPoint::AfterManifest] {
            let dir = tmp(&format!("crash-{point:?}"));
            let mut s = KnowledgeStore::open(&dir).unwrap();
            s.commit(&Transaction {
                base_version: 0,
                entries: vec![entry(1, b"one")],
            })
            .unwrap();
            let before = s.snapshot().unwrap();
            s.inject_failure(Some(point));
            assert!(s
                .commit(&Transaction {
                    base_version: 1,
                    entries: vec![entry(2, b"two")],
                })
                .is_err());
            let reopened = KnowledgeStore::open(&dir).unwrap();
            assert_eq!(reopened.snapshot().unwrap(), before);
            assert_eq!(reopened.audit().unwrap(), 1);
            assert!(!dir.join("LOCK").exists(), "lock released after failure");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn concurrent_writers_lose_nothing() {
        let dir = tmp("concurrent");
        let s = Arc::new(KnowledgeStore::open(&dir).unwrap());
        std::thread::scope(|scope| {
            for t in 0..8u64 {
                let s = Arc::clone(&s);
                scope.spawn(move || {
                    for i in 0..10u64 {
                        let k = t * 100 + i;
                        s.commit_rebasing(vec![entry(k, &k.to_le_bytes())], 100_000)
                            .unwrap();
                    }
                });
            }
        });
        let snap = s.snapshot().unwrap();
        assert_eq!(snap.entries.len(), 80);
        assert_eq!(snap.version, 80);
        assert_eq!(s.audit().unwrap(), 80);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_lock_from_dead_process_is_recovered_live_lock_is_kept() {
        let dir = tmp("stale-lock");
        let s = KnowledgeStore::open(&dir).unwrap();
        // A lock left by a process that no longer exists on this host.
        fs::write(
            dir.join("LOCK"),
            format!("SML_TUTOR_LOCK_V1 4294967294 {}\n", host_id()),
        )
        .unwrap();
        if Path::new("/proc/self").exists() && !host_id().is_empty() {
            s.commit_rebasing(vec![entry(1, b"one")], 4).unwrap();
            assert!(!dir.join("LOCK").exists());
        }
        // A lock owned by a live process (this one) is never stolen.
        fs::write(dir.join("LOCK"), lock_owner_record()).unwrap();
        assert!(matches!(
            s.commit(&Transaction {
                base_version: s.version().unwrap(),
                entries: vec![entry(2, b"two")],
            }),
            Err(StoreError::Busy)
        ));
        assert!(!s.recover_stale_lock().unwrap());
        // A lock from another host cannot be judged: fail closed.
        fs::write(
            dir.join("LOCK"),
            "SML_TUTOR_LOCK_V1 4294967294 other-host\n",
        )
        .unwrap();
        assert!(!s.recover_stale_lock().unwrap());
        fs::remove_file(dir.join("LOCK")).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_first_open_never_overwrites_a_committed_head() {
        for round in 0..20 {
            let dir = tmp(&format!("first-open-{round}"));
            std::thread::scope(|scope| {
                for t in 0..4u64 {
                    let dir = dir.clone();
                    scope.spawn(move || {
                        let s = KnowledgeStore::open(&dir).unwrap();
                        s.commit_rebasing(vec![entry(t, &t.to_le_bytes())], 100_000)
                            .unwrap();
                    });
                }
            });
            let s = KnowledgeStore::open(&dir).unwrap();
            assert_eq!(s.snapshot().unwrap().entries.len(), 4, "round {round}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn cumulative_audit_hashes_each_distinct_object_once_per_pass() {
        let dir = tmp("audit-dedup");
        let s = KnowledgeStore::open(&dir).unwrap();
        assert_eq!(s.audit_stats().unwrap(), AuditStats::default());
        for cycle in 0..32u64 {
            let entries = (0..4)
                .map(|i| {
                    let id = cycle * 4 + i + 1;
                    entry(id, &id.to_le_bytes())
                })
                .collect();
            s.commit_exact_cycle(entries).unwrap();
        }
        let stats = s.audit_stats().unwrap();
        assert_eq!(
            stats,
            AuditStats {
                entries: 128,
                manifests: 32,
                object_references: 2_112,
                unique_objects: 128,
            }
        );
        // A restored HEAD omits newer keys, but their objects must still
        // be verified through historical manifests.
        s.restore(1).unwrap();
        let restored = s.audit_stats().unwrap();
        assert_eq!(restored.entries, 4);
        assert_eq!(restored.manifests, 33);
        assert_eq!(restored.object_references, 2_116);
        assert_eq!(restored.unique_objects, 128);
        let historical = Digest::of(&128u64.to_le_bytes());
        fs::write(dir.join("objects").join(historical.to_hex()), b"bad").unwrap();
        assert!(matches!(s.audit_stats(), Err(StoreError::Corrupt(_))));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_rejects_truncated_or_misnumbered_history() {
        let dir = tmp("audit-chain");
        let s = KnowledgeStore::open(&dir).unwrap();
        let manifest = s.write_manifest(2, None, &BTreeMap::new()).unwrap();
        s.publish_head(2, manifest).unwrap();
        assert!(matches!(s.audit_stats(), Err(StoreError::Corrupt(_))));
        s.publish_head(1, manifest).unwrap();
        assert!(matches!(s.audit_stats(), Err(StoreError::Corrupt(_))));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_restore_and_corruption_detection() {
        let dir = tmp("restore");
        let s = KnowledgeStore::open(&dir).unwrap();
        s.commit_rebasing(vec![entry(1, b"a")], 4).unwrap();
        s.commit_rebasing(vec![entry(2, b"b")], 4).unwrap();
        assert_eq!(s.history().unwrap().len(), 2);
        let o = s.restore(1).unwrap();
        assert_eq!(o.version, 3);
        assert_eq!(s.snapshot().unwrap().entries.len(), 1);
        assert!(matches!(s.restore(9), Err(StoreError::UnknownVersion(9))));
        // Tamper with an object: the exhaustive audit must fail.
        let obj = s
            .snapshot()
            .unwrap()
            .entries
            .values()
            .next()
            .unwrap()
            .object;
        fs::write(dir.join("objects").join(obj.to_hex()), b"tampered").unwrap();
        assert!(matches!(s.audit(), Err(StoreError::Corrupt(_))));
        let _ = fs::remove_dir_all(&dir);
    }
}
