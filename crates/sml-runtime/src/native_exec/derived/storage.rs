//! Local copies of derived payloads, and the manifest that makes them valid.
//!
//! A payload file is written, read back and checked first. It becomes a copy
//! only when a manifest that names it has been published. Both use a complete
//! temporary file and an atomic rename, so an interruption leaves the previous
//! manifest. Everything here can be rebuilt: a damaged manifest is discarded.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sml_core::tutor::hash::{Canonical, Digest};

use super::cache::DerivedId;

const MANIFEST: &str = "MANIFEST";
const VERSION: &str = "SML-NIR-DERIVED-V1";
const MAX_ROWS: usize = 1 << 20;
/// Longest manifest row, with margin.
const ROW_BYTES: u64 = 320;

/// Named byte strings. `write` must be atomic: after an error or an
/// interruption, `name` holds its previous content or the new one.
pub trait LocalStore: Send {
    /// Fails if the content is longer than `max` bytes.
    fn read(&self, name: &str, max: u64) -> io::Result<Vec<u8>>;
    fn write(&mut self, name: &str, bytes: &[u8]) -> io::Result<()>;
    fn remove(&mut self, name: &str) -> io::Result<()>;
    /// Files of this store, unfinished writes excluded.
    fn names(&self) -> io::Result<Vec<String>>;
}

/// A private directory with one owner at a time.
pub struct DirStore {
    root: PathBuf,
    /// Held until the store is dropped.
    _lock: File,
}

const LOCK: &str = "LOCK";
const TEMPORARY: &str = "write.tmp";

impl DirStore {
    /// Creates the directory if needed. Refuses a link and a second owner.
    pub fn open(root: &Path) -> io::Result<Self> {
        match fs::create_dir(root) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        if !fs::symlink_metadata(root)?.is_dir() {
            return Err(io::Error::other("not a plain directory"));
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(LOCK))?;
        lock.try_lock().map_err(io::Error::other)?;
        match fs::remove_file(root.join(TEMPORARY)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        Ok(Self {
            root: root.to_path_buf(),
            _lock: lock,
        })
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        let payload = name.len() == 64 && Digest::from_hex(name).is_some();
        if name == MANIFEST || payload {
            Ok(self.root.join(name))
        } else {
            Err(io::Error::other("not a name of this store"))
        }
    }

    fn sync(&self) -> io::Result<()> {
        File::open(&self.root)?.sync_all()
    }
}

impl LocalStore for DirStore {
    fn read(&self, name: &str, max: u64) -> io::Result<Vec<u8>> {
        let path = self.path(name)?;
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        let mut bytes = Vec::new();
        let limit = max.saturating_add(1);
        File::open(path)?.take(limit).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > max {
            return Err(io::Error::other("longer than declared"));
        }
        Ok(bytes)
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(name)?;
        let temporary = self.root.join(TEMPORARY);
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(temporary, path)?;
        self.sync()
    }

    fn remove(&mut self, name: &str) -> io::Result<()> {
        fs::remove_file(self.path(name)?)
    }

    fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for item in fs::read_dir(&self.root)? {
            // Files that this store cannot have written are left alone.
            if let Ok(name) = item?.file_name().into_string() {
                if self.path(&name).is_ok() {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }
}

/// Payload of one tenant. Equal bytes of two tenants stay separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PayloadKey {
    pub tenant: Digest,
    pub digest: Digest,
}

impl PayloadKey {
    fn name(&self) -> String {
        let mut c = Canonical::new("SML_NIR_PAYLOAD_NAME_V1");
        c.digest(&self.tenant).digest(&self.digest);
        c.finish().to_hex()
    }
}

/// One verified entry of the manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub scope: Digest,
    pub payload: PayloadKey,
    pub len: u64,
    pub work: u64,
}

/// What was found when the storage was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// No manifest: a new store.
    Empty,
    Loaded {
        entries: usize,
    },
    /// The manifest was unreadable or damaged. The cache starts empty.
    Discarded(String),
}

pub(super) struct Shelf {
    store: Box<dyn LocalStore>,
    max_bytes: u64,
    rows: BTreeMap<DerivedId, Row>,
}

impl Shelf {
    pub fn open(mut store: Box<dyn LocalStore>, max_bytes: u64) -> io::Result<(Self, Recovery)> {
        let names = store.names()?;
        let (rows, recovery) = if names.iter().any(|n| n == MANIFEST) {
            let max = (MAX_ROWS as u64 + 2) * ROW_BYTES;
            let text = store.read(MANIFEST, max).map_err(|e| e.to_string());
            match text.and_then(|t| decode(&t).map_err(str::to_owned)) {
                Ok(rows) => {
                    let entries = rows.len();
                    (rows, Recovery::Loaded { entries })
                }
                Err(reason) => (BTreeMap::new(), Recovery::Discarded(reason)),
            }
        } else {
            (BTreeMap::new(), Recovery::Empty)
        };
        // Payloads that no manifest names were never published.
        let known: BTreeSet<String> = rows.values().map(|r| r.payload.name()).collect();
        for name in names {
            if name != MANIFEST && !known.contains(&name) {
                store.remove(&name)?;
            }
        }
        let shelf = Self {
            store,
            max_bytes,
            rows,
        };
        Ok((shelf, recovery))
    }

    pub fn row(&self, id: DerivedId) -> Option<&Row> {
        self.rows.get(&id)
    }

    pub fn len_of(&self, payload: &PayloadKey) -> Option<u64> {
        let mut rows = self.rows.values();
        rows.find(|r| r.payload == *payload).map(|r| r.len)
    }

    /// Logical payload bytes, each payload counted once.
    pub fn bytes(&self) -> u64 {
        let payloads: BTreeMap<_, _> = self.rows.values().map(|r| (r.payload, r.len)).collect();
        payloads
            .values()
            .fold(0, |sum, len| sum.saturating_add(*len))
    }

    /// Writes, reads back, checks, then publishes. On an error nothing is
    /// added, whatever reached the disk.
    pub fn put(&mut self, entries: &[(DerivedId, Row)], bytes: &[u8]) -> io::Result<()> {
        let Some((_, first)) = entries.first() else {
            return Ok(());
        };
        if self.rows.len() + entries.len() > MAX_ROWS {
            return Err(io::Error::other("too many entries"));
        }
        if self.len_of(&first.payload).is_none() {
            let total = self.bytes().checked_add(first.len);
            if total.is_none_or(|t| t > self.max_bytes) {
                return Err(io::Error::other("local storage budget"));
            }
            let name = first.payload.name();
            self.store.write(&name, bytes)?;
            let back = self.store.read(&name, first.len)?;
            if Digest::of(&back) != first.payload.digest {
                return Err(io::Error::other("copy differs after writing"));
            }
        }
        let mut next = self.rows.clone();
        next.extend(entries.iter().copied());
        self.publish(next)
    }

    /// The bytes of a published copy, checked again.
    pub fn get(&self, payload: &PayloadKey) -> Result<Vec<u8>, String> {
        let len = self.len_of(payload).ok_or("no copy")?;
        let bytes = self.store.read(&payload.name(), len);
        let bytes = bytes.map_err(|e| e.to_string())?;
        if bytes.len() as u64 != len || Digest::of(&bytes) != payload.digest {
            return Err("damaged copy".into());
        }
        Ok(bytes)
    }

    /// Forgets rows at once, then tries to do the same on disk. A failure
    /// there is harmless: identities and digests are checked at each use.
    pub fn forget(&mut self, drop: impl Fn(&Row) -> bool) {
        let mut kept = self.rows.clone();
        kept.retain(|_, r| !drop(r));
        if kept.len() == self.rows.len() {
            return;
        }
        let before: BTreeSet<_> = self.rows.values().map(|r| r.payload).collect();
        self.rows.clone_from(&kept);
        if self.publish(kept).is_ok() {
            for payload in before {
                if self.len_of(&payload).is_none() {
                    let _ = self.store.remove(&payload.name());
                }
            }
        }
    }

    fn publish(&mut self, rows: BTreeMap<DerivedId, Row>) -> io::Result<()> {
        self.store.write(MANIFEST, encode(&rows).as_bytes())?;
        self.rows = rows;
        Ok(())
    }
}

fn encode(rows: &BTreeMap<DerivedId, Row>) -> String {
    let mut text = format!("{VERSION}\n");
    for (id, r) in rows {
        let hex = [id.0, r.scope, r.payload.tenant, r.payload.digest].map(|d| d.to_hex());
        text.push_str(&format!("{}\t{}\t{}\n", hex.join("\t"), r.len, r.work));
    }
    let digest = Digest::of(text.as_bytes()).to_hex();
    text.push_str(&format!("END\t{}\t{digest}\n", rows.len()));
    text
}

fn decode(bytes: &[u8]) -> Result<BTreeMap<DerivedId, Row>, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "encoding")?;
    let end = text.rfind("END\t").ok_or("no end")?;
    let (body, end) = text.split_at(end);
    let lines = body.strip_prefix(VERSION).ok_or("version")?;
    let mut rows = BTreeMap::new();
    for line in lines.strip_prefix('\n').ok_or("version")?.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        let [id, scope, tenant, digest, len, work] = cols[..] else {
            return Err("columns");
        };
        let hex = |s| Digest::from_hex(s).ok_or("digest");
        let row = Row {
            scope: hex(scope)?,
            payload: PayloadKey {
                tenant: hex(tenant)?,
                digest: hex(digest)?,
            },
            len: len.parse().map_err(|_| "length")?,
            work: work.parse().map_err(|_| "work")?,
        };
        if rows.insert(DerivedId(hex(id)?), row).is_some() {
            return Err("repeated entry");
        }
    }
    let expected = format!(
        "END\t{}\t{}\n",
        rows.len(),
        Digest::of(body.as_bytes()).to_hex()
    );
    if end != expected {
        return Err("checksum");
    }
    Ok(rows)
}
