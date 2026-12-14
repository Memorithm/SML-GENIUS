//! R8a. A caller names each lesson before study. Only exact, retained
//! bindings are indexed. Playback reads the key and input, never a teacher.
use super::*;
use crate::elastic_ngram_paged_sha::Sha256;
use policy::Action;
use std::collections::BTreeMap;
use std::path::Path;

pub mod automatic;
pub mod consolidation;
pub mod recognition;

const FORMAT: &[u8; 4] = b"R8A1";
const PREFIX: usize = FORMAT.len() + 32 + 2;
const MAX_PAGES: usize = MAGIC.len() + 2 * PAGE_BYTES;
/// Total successful admissions, counting all revisions of every key.
pub const MAX_REVISIONS: usize = 8192;
const MAX_BYTES: usize = PREFIX + MAX_PAGES + MAX_REVISIONS * 12;
const _: () = assert!(
    TASKS == 4
        && 2 * CAPACITY <= 1024
        && MAX_PAGES <= u16::MAX as usize
        && MAX_REVISIONS <= u16::MAX as usize
);

#[derive(Clone, Copy, Debug)]
enum StudyMode {
    Mixed,
    Discriminating,
    Balanced,
}

// Each R7w witness exercises just the first binding. Pin all four
// operation tables, including outputs only used by later bindings.
fn bank_pin(bank: &Bank) -> [u8; 32] {
    let mut digest = Sha256::default();
    for table in &bank.tables {
        digest.update(table);
    }
    digest.finish()
}

/// The low six bits identify three operations. Remaining bits address
/// a predicate slot within this generation.
#[derive(Clone, Copy)]
struct Binding(u16);

impl Binding {
    fn encode(ordinal: usize, [i, j, k]: [usize; 3]) -> Self {
        Self(((ordinal << 6) | (i << 4) | (j << 2) | k) as u16)
    }
    fn ordinal(self) -> usize {
        usize::from(self.0 >> 6)
    }
    fn operations(self) -> [usize; 3] {
        [4, 2, 0].map(|shift| usize::from((self.0 >> shift) & 3))
    }
}

/// Read-only execution of an archived binding. Playback cannot be
/// passed to Memory::remember as evidence of a newly examined skill.
pub struct Playback<'a>(Skill<'a>);

impl Playback<'_> {
    pub fn predict(&self, a: u8, b: u8) -> u8 {
        self.0.predict(a, b)
    }
}

/// Versioned bindings on top of a shared predicate pool.
/// The key is external context. A bare input cannot identify the task.
pub struct Notebook<'a> {
    pages: PagedMemory<'a>,
    history: BTreeMap<u64, Vec<Binding>>,
    revisions: usize,
}

impl<'a> From<PagedMemory<'a>> for Notebook<'a> {
    /// Existing rules remain available to study. No past keys are inferred.
    fn from(pages: PagedMemory<'a>) -> Self {
        Self {
            pages,
            history: BTreeMap::new(),
            revisions: 0,
        }
    }
}

impl<'a> Notebook<'a> {
    pub fn new(bank: &'a Bank) -> Self {
        Self::from(PagedMemory::new(bank))
    }

    pub fn rule_count(&self) -> usize {
        self.pages.rule_count()
    }

    pub fn revision_count(&self) -> usize {
        self.revisions
    }

    /// Zero means no binding has been committed for this key.
    pub fn revision(&self, key: u64) -> usize {
        self.history.get(&key).map_or(0, Vec::len)
    }

    /// Supply zero for a new key, otherwise its last committed revision.
    /// The key never participates in label selection. Failed, uncertain
    /// and full-page decisions leave the previous version active.
    pub fn study(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.study_with(key, expected_revision, reference, StudyMode::Mixed)
    }

    /// Probe surviving affine alternatives before the single final exam.
    pub fn study_discriminating(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.study_with(key, expected_revision, reference, StudyMode::Discriminating)
    }

    /// Reserve 88 of the 192 labels for adaptive selection if the conjunction
    /// prefix is still unresolved after 104 labels. Replay the same transcript
    /// and examine at most once. This explicit policy can abstain on a
    /// conjunction that the longer `study_discriminating` prefix would learn.
    pub fn study_balanced(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.study_with(key, expected_revision, reference, StudyMode::Balanced)
    }

    fn study_with(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
        mode: StudyMode,
    ) -> Result<LessonReport<'a>> {
        if self.revision(key) != expected_revision {
            return Err("stale R8a revision".into());
        }
        if self.revisions >= MAX_REVISIONS {
            return Err("R8a revision limit reached".into());
        }
        let report = match mode {
            StudyMode::Mixed => self.pages.study_mixed(reference)?,
            StudyMode::Discriminating => self
                .pages
                .first
                .study_discriminating(&mut self.pages.second, reference)?,
            StudyMode::Balanced => self
                .pages
                .first
                .study_balanced(&mut self.pages.second, reference)?,
        };
        self.record(key, &report);
        Ok(report)
    }

    fn record(&mut self, key: u64, report: &LessonReport<'a>) {
        let d = &report.decision;
        if let (Action::Learned | Action::Reused, Outcome::Exact(skill)) =
            (&d.action, &d.result.outcome)
        {
            let ordinal = self
                .pages
                .first
                .entries
                .iter()
                .chain(&self.pages.second.entries)
                .position(|entry| entry.predicate == skill.predicate)
                .expect("learned or reused predicate is present");
            self.history
                .entry(key)
                .or_default()
                .push(Binding::encode(ordinal, skill.leaves));
            self.revisions += 1;
        }
    }

    pub fn latest(&self, key: u64) -> Option<Playback<'a>> {
        self.at(key, self.revision(key))
    }

    /// Revisions are one-based. Never fall back to another revision or key.
    pub fn at(&self, key: u64, revision: usize) -> Option<Playback<'a>> {
        let binding = self.history.get(&key)?.get(revision.checked_sub(1)?)?;
        self.playback(*binding)
    }

    fn playback(&self, binding: Binding) -> Option<Playback<'a>> {
        let n = binding.ordinal();
        let entry = if n < CAPACITY {
            self.pages.first.entries.get(n)
        } else {
            self.pages.second.entries.get(n - CAPACITY)
        }?;
        Some(Playback(Skill {
            bank: self.pages.first.bank,
            predicate: entry.predicate,
            leaves: binding.operations(),
        }))
    }

    /// Pin the complete ordered generation outside the file. A digest
    /// supplied by the file itself cannot establish trusted provenance.
    pub fn snapshot(&self) -> (Vec<u8>, [u8; 32]) {
        let mut bytes = FORMAT.to_vec();
        bytes.extend(bank_pin(self.pages.first.bank));
        let (pages, _) = self.pages.snapshot();
        bytes.extend((pages.len() as u16).to_le_bytes());
        bytes.extend(pages);
        for (&key, versions) in &self.history {
            bytes.extend(key.to_le_bytes());
            bytes.extend((versions.len() as u16).to_le_bytes());
            for binding in versions {
                bytes.extend(binding.0.to_le_bytes());
            }
        }
        let pin = sha256(&bytes);
        (bytes, pin)
    }

    /// Reject inconsistent generations before returning any bindings.
    pub fn restore(bank: &'a Bank, data: &[u8], expected: [u8; 32]) -> Result<Self> {
        if !(PREFIX..=MAX_BYTES).contains(&data.len())
            || !data.starts_with(FORMAT)
            || sha256(data) != expected
            || data[4..36] != bank_pin(bank)
        {
            return Err("invalid R8a generation or operation bank".into());
        }
        let len = usize::from(u16::from_le_bytes([data[36], data[37]]));
        let (pages, mut tail) = data[PREFIX..]
            .split_at_checked(len)
            .ok_or("truncated R8a pages")?;
        let mut book = Self::from(PagedMemory::restore(bank, pages, sha256(pages))?);
        while !tail.is_empty() {
            let (header, rest) = tail.split_at_checked(10).ok_or("truncated R8a key")?;
            let key = u64::from_le_bytes(header[..8].try_into()?);
            let count = usize::from(u16::from_le_bytes([header[8], header[9]]));
            if count == 0
                || count > MAX_REVISIONS - book.revisions
                || book
                    .history
                    .last_key_value()
                    .is_some_and(|(&last, _)| last >= key)
            {
                return Err("noncanonical R8a key or revision count".into());
            }
            let (records, remaining) = rest
                .split_at_checked(2 * count)
                .ok_or("truncated R8a bindings")?;
            let mut versions = Vec::with_capacity(count);
            for raw in records.chunks_exact(2) {
                let b = Binding(u16::from_le_bytes([raw[0], raw[1]]));
                let [i, j, _] = b.operations();
                if b.ordinal() >= book.rule_count() || i == j {
                    return Err("invalid R8a binding".into());
                }
                versions.push(b);
            }
            book.history.insert(key, versions);
            book.revisions += count;
            tail = remaining;
        }
        Ok(book)
    }

    pub fn save_new(&self, path: impl AsRef<Path>) -> Result<[u8; 32]> {
        write_new(path, self.snapshot())
    }

    pub fn load(bank: &'a Bank, path: impl AsRef<Path>, expected: [u8; 32]) -> Result<Self> {
        Self::restore(bank, &read_bounded(path, MAX_BYTES)?, expected)
    }
}

#[cfg(test)]
mod tests;
