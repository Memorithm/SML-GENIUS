//! Crash-atomic, immutable checkpoint generations (issue #608, gates 1-2).
//!
//! A [`GenerationStore`] keeps every committed checkpoint as one complete,
//! immutable directory and exposes exactly one of them through a single
//! trusted pointer file. Layout under the store root:
//!
//! ```text
//! CURRENT                          pointer: sequence + manifest SHA-256
//! generations/gen-00000007/        one sealed generation (never modified)
//!     generation.sha256.tsv        manifest: every directory and file, size, SHA
//!     ...                          copied snapshot tree (master, bits, head, bank)
//! staging/                         private scratch area for unfinished commits
//! ```
//!
//! # Commit protocol
//!
//! 1. Refuse the commit before copying anything if the bytes of every
//!    generation on disk plus the new tree would exceed the caller's byte
//!    quota (old generations are only pruned after publication).
//! 2. Copy the source tree into a fresh `staging/` directory created
//!    exclusively. Files are copied byte for byte into *new* inodes (never
//!    hard-linked, symlinks and special files are refused) while their
//!    SHA-256 is computed from the copied bytes. Every file and directory is
//!    fsynced.
//! 3. Write and fsync the manifest, then atomically rename the staging
//!    directory to `generations/gen-<seq>` and fsync `generations/`.
//! 4. Write `CURRENT.tmp`, fsync it, atomically rename it over `CURRENT`
//!    and fsync the store root. Only this rename makes the generation visible.
//!
//! A crash at any step leaves `CURRENT` naming the previous complete
//! generation. Readers never see a mixed or partial generation: staging
//! directories and complete-but-unpublished generations are ignored by
//! readers and removed by the next commit.
//!
//! Writers hold an exclusive advisory lock on `LOCK` for the whole commit,
//! readers a shared one for the whole checkout, so concurrent writers never
//! recover or prune each other's work and retention never removes a
//! generation that is being read.
//!
//! # Reading
//!
//! [`GenerationStore::checkout`] copies the current generation into a new,
//! private working directory, hashing the bytes it copies and comparing them
//! with the manifest, and rejects symlinks, hard-linked files (link count
//! other than one), unlisted entries and missing entries. Training then
//! mutates only the working copy, never a sealed generation.
//!
//! # Trust boundary
//!
//! The manifest SHA and the pointer live in the same mutable root as the
//! data. They detect accidental corruption, interrupted commits and partial
//! tampering, but an attacker who can rewrite the root can also rewrite and
//! re-hash everything. To defend against that, store the [`Commitment`]
//! returned by [`GenerationStore::commit`] outside the root (an append-only
//! ledger, a signed release record, or another trust domain) and reopen with
//! [`GenerationStore::checkout_pinned`]. This module does not sign anything
//! itself; a signer is an external trust root.
//!
//! # Disk space
//!
//! `sml-core` has no dependencies and no `unsafe`, so it cannot query
//! filesystem free space (`statvfs`). The store instead enforces an explicit
//! byte quota over everything it retains, which the operator sets below the
//! free space measured on the target volume before a large run.
use crate::elastic_ngram_paged_sha::{hex, Sha256};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const POINTER: &str = "CURRENT";
const POINTER_TMP: &str = "CURRENT.tmp";
const LOCK: &str = "LOCK";
const GENERATIONS: &str = "generations";
const STAGING: &str = "staging";
const MANIFEST: &str = "generation.sha256.tsv";
const POINTER_VERSION: &str = "SML_GENERATION_POINTER_V1";
const MANIFEST_VERSION: &str = "SML_GENERATION_V1";
const MAX_ENTRIES: usize = 1 << 20;
const MAX_DEPTH: usize = 16;
const MAX_MANIFEST_BYTES: u64 = 256 << 20;

/// What a successful commit sealed. Keep it outside the store root to pin
/// the generation against a malicious rewrite-and-rehash of the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commitment {
    pub sequence: u64,
    /// SHA-256 of the generation manifest, which lists every file's SHA-256.
    pub manifest_sha256: String,
    /// Bytes of payload files in the generation.
    pub payload_bytes: u64,
}

/// Retention and space limits, fixed by the operator before a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationPolicy {
    /// Upper bound on peak payload bytes: every generation on disk plus the
    /// one being committed. Checked before any copy starts.
    pub quota_bytes: u64,
    /// Number of published generations kept after a commit (at least 1).
    pub keep_generations: usize,
}

impl GenerationPolicy {
    pub fn validate(self) -> Result<Self> {
        if self.quota_bytes == 0 || self.keep_generations == 0 {
            return Err("generation policy needs a positive quota and retention".into());
        }
        Ok(self)
    }
}

pub struct GenerationStore {
    root: PathBuf,
    policy: GenerationPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Dir(String),
    File {
        path: String,
        size: u64,
        sha256: String,
    },
}

fn plain_dir(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(format!("{} is not a plain directory", path.display()).into());
    }
    Ok(())
}

fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

fn generation_name(sequence: u64) -> String {
    format!("gen-{sequence:08}")
}

fn parse_generation_name(name: &str) -> Option<u64> {
    let digits = name.strip_prefix("gen-")?;
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Walk a tree of plain directories and regular files in sorted order.
/// Symlinks, devices, sockets, FIFOs and unsafe names are refused. With
/// `single_link`, a regular file whose link count is not one is refused too.
fn walk(root: &Path, single_link: bool) -> Result<Vec<(String, u64)>> {
    fn visit(
        base: &Path,
        rel: &str,
        depth: usize,
        single_link: bool,
        out: &mut Vec<(String, u64)>,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err("generation tree too deep".into());
        }
        let dir = if rel.is_empty() {
            base.to_path_buf()
        } else {
            base.join(rel)
        };
        let mut names = Vec::new();
        for item in fs::read_dir(&dir)? {
            let name = item?
                .file_name()
                .into_string()
                .map_err(|_| "non-UTF-8 name in generation tree")?;
            if !valid_component(&name) {
                return Err(format!("unsafe name in generation tree: {name:?}").into());
            }
            names.push(name);
        }
        names.sort();
        for name in names {
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            let meta = fs::symlink_metadata(base.join(&child))?;
            let kind = meta.file_type();
            if kind.is_symlink() {
                return Err(format!("symlink refused in generation tree: {child}").into());
            }
            if out.len() >= MAX_ENTRIES {
                return Err("generation tree has too many entries".into());
            }
            if kind.is_dir() {
                out.push((child.clone(), u64::MAX));
                visit(base, &child, depth + 1, single_link, out)?;
            } else if kind.is_file() {
                if single_link && meta.nlink() != 1 {
                    return Err(format!("hard-linked file refused: {child}").into());
                }
                out.push((child, meta.len()));
            } else {
                return Err(format!("special file refused in generation tree: {child}").into());
            }
        }
        Ok(())
    }
    plain_dir(root)?;
    let mut out = Vec::new();
    visit(root, "", 0, single_link, &mut out)?;
    Ok(out)
}

/// Copy `from` into a new file `to`, returning the SHA-256 of the bytes
/// actually written. The destination is created exclusively and fsynced.
fn copy_hashed(from: &Path, to: &Path, expected_len: u64) -> Result<String> {
    let mut source = File::open(from)?;
    if !source.metadata()?.is_file() {
        return Err("copy source is not a regular file".into());
    }
    let mut dest = OpenOptions::new().write(true).create_new(true).open(to)?;
    let mut digest = Sha256::default();
    let mut buffer = vec![0u8; 1 << 16];
    let mut copied = 0u64;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
        dest.write_all(&buffer[..n])?;
        copied += n as u64;
        if copied > expected_len {
            return Err("file grew while being copied".into());
        }
    }
    if copied != expected_len {
        return Err("file changed size while being copied".into());
    }
    dest.sync_all()?;
    Ok(hex(&digest.finish()))
}

fn encode_manifest(sequence: u64, parent: Option<u64>, entries: &[Entry]) -> String {
    let parent = parent.map_or_else(|| "-".to_owned(), |p| p.to_string());
    let mut out = format!("{MANIFEST_VERSION}\t{sequence}\t{parent}\n");
    for entry in entries {
        match entry {
            Entry::Dir(path) => out.push_str(&format!("D\t{path}\n")),
            Entry::File { path, size, sha256 } => {
                out.push_str(&format!("F\t{path}\t{size}\t{sha256}\n"))
            }
        }
    }
    out.push_str(&format!("END\t{}\n", entries.len()));
    out
}

fn decode_manifest(text: &str, sequence: u64) -> Result<Vec<Entry>> {
    let mut lines = text.split_inclusive('\n');
    let header = lines.next().ok_or("empty generation manifest")?;
    let cols: Vec<_> = header.trim_end_matches('\n').split('\t').collect();
    if cols.len() != 3
        || cols[0] != MANIFEST_VERSION
        || cols[1].parse::<u64>()? != sequence
        || (cols[2] != "-" && cols[2].parse::<u64>()? >= sequence)
    {
        return Err("generation manifest header mismatch".into());
    }
    let mut entries = Vec::new();
    let mut ended = false;
    for line in lines {
        if ended || !line.ends_with('\n') {
            return Err("generation manifest has trailing or truncated data".into());
        }
        let cols: Vec<_> = line.trim_end_matches('\n').split('\t').collect();
        match cols.as_slice() {
            ["D", path] => entries.push(Entry::Dir((*path).to_owned())),
            ["F", path, size, sha] if is_sha(sha) => entries.push(Entry::File {
                path: (*path).to_owned(),
                size: size.parse()?,
                sha256: (*sha).to_owned(),
            }),
            ["END", count] if count.parse::<usize>()? == entries.len() => ended = true,
            _ => return Err("invalid generation manifest record".into()),
        }
    }
    if !ended {
        return Err("generation manifest is not terminated".into());
    }
    Ok(entries)
}

fn sha_text(text: &[u8]) -> String {
    let mut digest = Sha256::default();
    digest.update(text);
    hex(&digest.finish())
}

impl GenerationStore {
    /// Open (or create) a store root. The root must be a plain directory.
    pub fn open(root: &Path, policy: GenerationPolicy) -> Result<Self> {
        let policy = policy.validate()?;
        match fs::symlink_metadata(root) {
            Ok(_) => plain_dir(root)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(root)?;
            }
            Err(e) => return Err(e.into()),
        }
        for sub in [GENERATIONS, STAGING] {
            let path = root.join(sub);
            match fs::symlink_metadata(&path) {
                Ok(_) => plain_dir(&path)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&path)?,
                Err(e) => return Err(e.into()),
            }
        }
        sync_dir(root)?;
        Ok(Self {
            root: root.to_path_buf(),
            policy,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Block until this process holds the store lock: exclusive for a
    /// writer, shared for a reader. Released when the returned file drops.
    fn lock(&self, exclusive: bool) -> Result<File> {
        let path = self.root.join(LOCK);
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err("unsafe generation store lock file".into());
            }
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        if exclusive {
            file.lock()?;
        } else {
            file.lock_shared()?;
        }
        Ok(file)
    }

    /// The published generation, if any, as named by the pointer.
    pub fn current(&self) -> Result<Option<Commitment>> {
        let path = self.root.join(POINTER);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 256 {
            return Err("unsafe generation pointer".into());
        }
        let text = fs::read_to_string(&path)?;
        let line = text
            .strip_suffix('\n')
            .ok_or("generation pointer is truncated")?;
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 4 || cols[0] != POINTER_VERSION || !is_sha(cols[2]) {
            return Err("invalid generation pointer".into());
        }
        Ok(Some(Commitment {
            sequence: cols[1].parse()?,
            manifest_sha256: cols[2].to_owned(),
            payload_bytes: cols[3].parse()?,
        }))
    }

    fn generation_dir(&self, sequence: u64) -> PathBuf {
        self.root.join(GENERATIONS).join(generation_name(sequence))
    }

    fn published_sequences(&self) -> Result<Vec<u64>> {
        let mut out = Vec::new();
        for item in fs::read_dir(self.root.join(GENERATIONS))? {
            let name = item?.file_name();
            let name = name.to_str().ok_or("non-UTF-8 generation name")?;
            out.push(parse_generation_name(name).ok_or("unknown entry in generations/")?);
        }
        out.sort_unstable();
        Ok(out)
    }

    fn read_manifest(&self, commitment: &Commitment) -> Result<Vec<Entry>> {
        let dir = self.generation_dir(commitment.sequence);
        plain_dir(&dir)?;
        let path = dir.join(MANIFEST);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_MANIFEST_BYTES {
            return Err("unsafe generation manifest".into());
        }
        let raw = fs::read(&path)?;
        if sha_text(&raw) != commitment.manifest_sha256 {
            return Err("generation manifest does not match its pointer".into());
        }
        let entries = decode_manifest(std::str::from_utf8(&raw)?, commitment.sequence)?;
        let payload: u64 = entries
            .iter()
            .map(|e| match e {
                Entry::File { size, .. } => *size,
                Entry::Dir(_) => 0,
            })
            .sum();
        if payload != commitment.payload_bytes {
            return Err("generation payload size does not match its pointer".into());
        }
        Ok(entries)
    }

    fn payload_of(&self, sequence: u64) -> Result<u64> {
        let raw = fs::read(self.generation_dir(sequence).join(MANIFEST))?;
        let entries = decode_manifest(std::str::from_utf8(&raw)?, sequence)?;
        Ok(entries
            .iter()
            .map(|e| match e {
                Entry::File { size, .. } => *size,
                Entry::Dir(_) => 0,
            })
            .sum())
    }

    /// Remove interrupted staging trees and complete-but-unpublished
    /// generations newer than the pointer. Readers never use either.
    fn recover(&self, current: Option<u64>) -> Result<()> {
        for item in fs::read_dir(self.root.join(STAGING))? {
            let path = item?.path();
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        for sequence in self.published_sequences()? {
            if current.is_none_or(|c| sequence > c) {
                fs::remove_dir_all(self.generation_dir(sequence))?;
            }
        }
        match fs::remove_file(self.root.join(POINTER_TMP)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        sync_dir(&self.root.join(STAGING))?;
        sync_dir(&self.root.join(GENERATIONS))?;
        sync_dir(&self.root)?;
        Ok(())
    }

    /// Seal `source` (a quiescent, already self-consistent snapshot tree) as
    /// the next generation and atomically publish it. See the module docs.
    pub fn commit(&self, source: &Path) -> Result<Commitment> {
        // One writer at a time, from pointer read through retention; readers
        // hold the shared lock, so retention never deletes what they copy.
        let _guard = self.lock(true)?;
        let current = self.current()?;
        let parent = current.as_ref().map(|c| c.sequence);
        self.recover(parent)?;
        let listing = walk(source, false)?;
        let payload: u64 = listing
            .iter()
            .filter(|(_, size)| *size != u64::MAX)
            .map(|(_, size)| *size)
            .sum();
        // Space gate before any byte is copied. Retention only runs after the
        // new pointer is durable, so at the peak every generation already on
        // disk coexists with the new copy: all of them count.
        let mut budget = payload;
        for sequence in self.published_sequences()? {
            budget = budget
                .checked_add(self.payload_of(sequence)?)
                .ok_or("generation size overflow")?;
        }
        if budget > self.policy.quota_bytes {
            return Err(format!(
                "generation quota exceeded: {budget} bytes needed, quota {}",
                self.policy.quota_bytes
            )
            .into());
        }
        let sequence = parent.map_or(Ok(1), |p| p.checked_add(1).ok_or("sequence overflow"))?;
        let staging = self.root.join(STAGING).join(generation_name(sequence));
        fs::create_dir(&staging)?;
        let mut entries = Vec::with_capacity(listing.len());
        for (path, size) in &listing {
            if *size == u64::MAX {
                fs::create_dir(staging.join(path))?;
                entries.push(Entry::Dir(path.clone()));
            } else {
                let sha256 = copy_hashed(&source.join(path), &staging.join(path), *size)?;
                entries.push(Entry::File {
                    path: path.clone(),
                    size: *size,
                    sha256,
                });
            }
        }
        // The source must not have changed shape while it was copied.
        if walk(source, false)? != listing {
            return Err("checkpoint source changed during commit".into());
        }
        for entry in entries.iter().rev() {
            if let Entry::Dir(path) = entry {
                sync_dir(&staging.join(path))?;
            }
        }
        let manifest = encode_manifest(sequence, parent, &entries);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staging.join(MANIFEST))?;
        file.write_all(manifest.as_bytes())?;
        file.sync_all()?;
        sync_dir(&staging)?;
        fs::rename(&staging, self.generation_dir(sequence))?;
        sync_dir(&self.root.join(STAGING))?;
        sync_dir(&self.root.join(GENERATIONS))?;
        let commitment = Commitment {
            sequence,
            manifest_sha256: sha_text(manifest.as_bytes()),
            payload_bytes: payload,
        };
        let tmp = self.root.join(POINTER_TMP);
        let mut pointer = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        writeln!(
            pointer,
            "{POINTER_VERSION}\t{}\t{}\t{}",
            commitment.sequence, commitment.manifest_sha256, commitment.payload_bytes
        )?;
        pointer.sync_all()?;
        fs::rename(&tmp, self.root.join(POINTER))?;
        sync_dir(&self.root)?;
        // Retention runs only after the new pointer is durable.
        let published = self.published_sequences()?;
        let cut = published.len().saturating_sub(self.policy.keep_generations);
        for &old in &published[..cut] {
            fs::remove_dir_all(self.generation_dir(old))?;
        }
        sync_dir(&self.root.join(GENERATIONS))?;
        Ok(commitment)
    }

    /// Copy the current generation into the new directory `work`, verifying
    /// every copied byte against the manifest. Fails if nothing is published.
    pub fn checkout(&self, work: &Path) -> Result<Commitment> {
        let _guard = self.lock(false)?;
        let commitment = self.current()?.ok_or("no published generation")?;
        self.checkout_commitment(&commitment, work)?;
        Ok(commitment)
    }

    /// Like [`Self::checkout`], but also requires the pointer to match a
    /// commitment held outside the store root (see the trust boundary).
    pub fn checkout_pinned(&self, pinned: &Commitment, work: &Path) -> Result<()> {
        let _guard = self.lock(false)?;
        let current = self.current()?.ok_or("no published generation")?;
        if &current != pinned {
            return Err("published generation does not match the pinned commitment".into());
        }
        self.checkout_commitment(pinned, work)
    }

    fn checkout_commitment(&self, commitment: &Commitment, work: &Path) -> Result<()> {
        let entries = self.read_manifest(commitment)?;
        let dir = self.generation_dir(commitment.sequence);
        let mut listing = walk(&dir, true)?;
        listing.retain(|(path, _)| path != MANIFEST);
        let expected: Vec<(String, u64)> = entries
            .iter()
            .map(|e| match e {
                Entry::Dir(path) => (path.clone(), u64::MAX),
                Entry::File { path, size, .. } => (path.clone(), *size),
            })
            .collect();
        if listing != expected {
            return Err("generation tree does not match its manifest".into());
        }
        fs::create_dir(work)?;
        for entry in &entries {
            match entry {
                Entry::Dir(path) => fs::create_dir(work.join(path))?,
                Entry::File { path, size, sha256 } => {
                    if &copy_hashed(&dir.join(path), &work.join(path), *size)? != sha256 {
                        return Err(format!("generation file SHA mismatch: {path}").into());
                    }
                }
            }
        }
        for entry in entries.iter().rev() {
            if let Entry::Dir(path) = entry {
                sync_dir(&work.join(path))?;
            }
        }
        sync_dir(work)?;
        Ok(())
    }

    /// SHA-256 of one file of a generation, as sealed in its manifest.
    pub fn file_sha256(&self, commitment: &Commitment, path: &str) -> Result<String> {
        self.read_manifest(commitment)?
            .into_iter()
            .find_map(|e| match e {
                Entry::File {
                    path: p, sha256, ..
                } if p == path => Some(sha256),
                _ => None,
            })
            .ok_or_else(|| format!("{path} is not in the generation").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn path(tag: &str) -> PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("sml-gen-{tag}-{}-{now}", std::process::id()))
    }

    fn policy() -> GenerationPolicy {
        GenerationPolicy {
            quota_bytes: 1 << 20,
            keep_generations: 2,
        }
    }

    fn tree(root: &Path, payload: &[u8]) {
        fs::create_dir(root).unwrap();
        fs::write(root.join("master.f32"), payload).unwrap();
        fs::create_dir(root.join("bank")).unwrap();
        fs::write(root.join("bank/cell-001.tsv"), b"cell\n").unwrap();
    }

    #[test]
    fn commit_publishes_atomically_and_checkout_is_exact() {
        let base = path("roundtrip");
        fs::create_dir(&base).unwrap();
        let store = GenerationStore::open(&base.join("store"), policy()).unwrap();
        assert!(store.current().unwrap().is_none());
        assert!(store.checkout(&base.join("none")).is_err());
        tree(&base.join("a"), b"first");
        let first = store.commit(&base.join("a")).unwrap();
        assert_eq!(first.sequence, 1);
        assert_eq!(first.payload_bytes, 10);
        tree(&base.join("b"), b"second!");
        let second = store.commit(&base.join("b")).unwrap();
        assert_eq!(second.sequence, 2);
        assert_eq!(store.current().unwrap(), Some(second.clone()));
        store.checkout(&base.join("w")).unwrap();
        assert_eq!(fs::read(base.join("w/master.f32")).unwrap(), b"second!");
        assert_eq!(
            fs::read(base.join("w/bank/cell-001.tsv")).unwrap(),
            b"cell\n"
        );
        // A checkout is a private copy: editing it leaves the generation intact.
        fs::write(base.join("w/master.f32"), b"mutated").unwrap();
        store.checkout(&base.join("w2")).unwrap();
        assert_eq!(fs::read(base.join("w2/master.f32")).unwrap(), b"second!");
        // Pinning: the right commitment passes, an old one is refused.
        store.checkout_pinned(&second, &base.join("w3")).unwrap();
        assert!(store.checkout_pinned(&first, &base.join("w4")).is_err());
        // Retention keeps two generations; a third commit drops the first.
        tree(&base.join("c"), b"third");
        store.commit(&base.join("c")).unwrap();
        assert_eq!(store.published_sequences().unwrap(), vec![2, 3]);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn interrupted_commits_never_expose_a_mixed_generation() {
        let base = path("interrupt");
        fs::create_dir(&base).unwrap();
        let store = GenerationStore::open(&base.join("store"), policy()).unwrap();
        tree(&base.join("a"), b"good");
        let good = store.commit(&base.join("a")).unwrap();
        // Crash during staging: a half-copied tree in staging/.
        let staging = base.join("store/staging/gen-00000002");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("master.f32"), b"ha").unwrap();
        // Crash after the rename but before the pointer switch.
        let orphan = base.join("store/generations/gen-00000002");
        fs::create_dir(&orphan).unwrap();
        fs::write(orphan.join("master.f32"), b"unpublished").unwrap();
        fs::write(base.join("store/CURRENT.tmp"), b"garbage").unwrap();
        assert_eq!(store.current().unwrap(), Some(good.clone()));
        store.checkout(&base.join("w")).unwrap();
        assert_eq!(fs::read(base.join("w/master.f32")).unwrap(), b"good");
        // The next commit cleans up and takes sequence 2 itself.
        tree(&base.join("b"), b"next");
        let next = store.commit(&base.join("b")).unwrap();
        assert_eq!(next.sequence, 2);
        assert!(!staging.exists());
        assert!(!base.join("store/CURRENT.tmp").exists());
        store.checkout(&base.join("w2")).unwrap();
        assert_eq!(fs::read(base.join("w2/master.f32")).unwrap(), b"next");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn tampering_links_and_quota_are_refused() {
        let base = path("tamper");
        fs::create_dir(&base).unwrap();
        let store = GenerationStore::open(&base.join("store"), policy()).unwrap();
        tree(&base.join("a"), b"payload");
        let c = store.commit(&base.join("a")).unwrap();
        let gen = base.join("store/generations/gen-00000001");
        // Content tampering with the same size.
        fs::write(gen.join("master.f32"), b"PAYLOAD").unwrap();
        assert!(store.checkout(&base.join("w1")).is_err());
        fs::write(gen.join("master.f32"), b"payload").unwrap();
        // Unlisted extra file.
        fs::write(gen.join("extra"), b"x").unwrap();
        assert!(store.checkout(&base.join("w2")).is_err());
        fs::remove_file(gen.join("extra")).unwrap();
        // Hard-link substitution: a second name for a sealed file.
        fs::hard_link(gen.join("master.f32"), base.join("outside-link")).unwrap();
        assert!(store.checkout(&base.join("w3")).is_err());
        fs::remove_file(base.join("outside-link")).unwrap();
        // Symlink substitution of a sealed file.
        fs::remove_file(gen.join("bank/cell-001.tsv")).unwrap();
        std::os::unix::fs::symlink(
            base.join("a/bank/cell-001.tsv"),
            gen.join("bank/cell-001.tsv"),
        )
        .unwrap();
        assert!(store.checkout(&base.join("w4")).is_err());
        fs::remove_file(gen.join("bank/cell-001.tsv")).unwrap();
        fs::write(gen.join("bank/cell-001.tsv"), b"cell\n").unwrap();
        // Rewritten manifest no longer matches the pointer.
        let manifest = gen.join(MANIFEST);
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(&manifest, format!("{text}\n")).unwrap();
        assert!(store.checkout(&base.join("w6")).is_err());
        fs::write(&manifest, &text).unwrap();
        // Symlinks in the source are refused at commit time.
        std::os::unix::fs::symlink("/etc/passwd", base.join("a/link")).unwrap();
        assert!(store.commit(&base.join("a")).is_err());
        assert_eq!(store.current().unwrap(), Some(c.clone()));
        fs::remove_file(base.join("a/link")).unwrap();
        // Quota: refused before any copy, pointer unchanged.
        let tight = GenerationStore::open(
            &base.join("store"),
            GenerationPolicy {
                quota_bytes: 20,
                keep_generations: 2,
            },
        )
        .unwrap();
        tree(&base.join("big"), &[7u8; 64]);
        assert!(tight.commit(&base.join("big")).is_err());
        assert_eq!(tight.current().unwrap(), Some(c));
        assert_eq!(fs::read_dir(base.join("store/staging")).unwrap().count(), 0);
        assert!(GenerationPolicy {
            quota_bytes: 0,
            keep_generations: 1
        }
        .validate()
        .is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn quota_counts_every_generation_that_coexists_with_the_new_copy() {
        let base = path("peak");
        fs::create_dir(&base).unwrap();
        let single = |quota| GenerationPolicy {
            quota_bytes: quota,
            keep_generations: 1,
        };
        // tree() writes payload + 5 bytes ("cell\n").
        tree(&base.join("a"), &[1u8; 95]);
        tree(&base.join("b"), &[2u8; 95]);
        let first = GenerationStore::open(&base.join("store"), single(199))
            .unwrap()
            .commit(&base.join("a"))
            .unwrap();
        // Retention keeps one, but the old 100 bytes stay on disk until the
        // new 100 are published: a 199-byte quota must refuse the commit.
        let tight = GenerationStore::open(&base.join("store"), single(199)).unwrap();
        assert!(tight.commit(&base.join("b")).is_err());
        assert_eq!(tight.current().unwrap(), Some(first));
        let exact = GenerationStore::open(&base.join("store"), single(200)).unwrap();
        assert_eq!(exact.commit(&base.join("b")).unwrap().sequence, 2);
        assert_eq!(exact.published_sequences().unwrap(), vec![2]);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_writers_and_readers_are_serialized() {
        let base = path("concurrent");
        fs::create_dir(&base).unwrap();
        let root = base.join("store");
        GenerationStore::open(&root, policy()).unwrap();
        for i in 0..8u8 {
            tree(&base.join(format!("src-{i}")), &[i; 40]);
        }
        let handles: Vec<_> = (0..8u8)
            .map(|i| {
                let (root, base) = (root.clone(), base.clone());
                std::thread::spawn(move || {
                    let store = GenerationStore::open(&root, policy()).unwrap();
                    let committed = store.commit(&base.join(format!("src-{i}"))).unwrap();
                    store.checkout(&base.join(format!("read-{i}"))).unwrap();
                    committed.sequence
                })
            })
            .collect();
        let mut sequences: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        sequences.sort_unstable();
        // Every writer got its own sequence; none was lost or reused.
        assert_eq!(sequences, (1..=8).collect::<Vec<_>>());
        let store = GenerationStore::open(&root, policy()).unwrap();
        assert_eq!(store.current().unwrap().unwrap().sequence, 8);
        assert_eq!(store.published_sequences().unwrap(), vec![7, 8]);
        store.checkout(&base.join("final")).unwrap();
        fs::remove_dir_all(base).unwrap();
    }
}
