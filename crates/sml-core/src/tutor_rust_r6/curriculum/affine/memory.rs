//! R7w. Joint selection over previously certified routing rules.
//! Snapshots are caller-managed. Restoring one never certifies a new target.
use super::*;
use crate::elastic_ngram_paged_sha::sha256;

pub mod paged;
pub mod policy;

const CAPACITY: usize = 64;
const ENTRY: usize = 57 + 3 + 32;
const HEADER: &[u8; 4] = b"R7W1";

struct Entry {
    predicate: Predicate,
    leaves: [usize; 3],
    digest: [u8; 32],
}

fn write_new(
    path: impl AsRef<std::path::Path>,
    generation: (Vec<u8>, [u8; 32]),
) -> Result<[u8; 32]> {
    use std::io::Write;
    let (bytes, pin) = generation;
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(pin)
}

fn read_bounded(path: impl AsRef<std::path::Path>, limit: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn fingerprint(skill: &Skill<'_>) -> [u8; 32] {
    let outputs: Vec<_> = (0..=u16::MAX)
        .map(|p| {
            let [a, b] = p.to_be_bytes();
            skill.predict(a, b)
        })
        .collect();
    sha256(&outputs)
}

/// Append-only collection. The first accepted binding of each rule is
/// retained as a regression witness. No target tables are stored.
pub struct Memory<'a> {
    bank: &'a Bank,
    entries: Vec<Entry>,
}

impl<'a> Memory<'a> {
    pub fn new(bank: &'a Bank) -> Self {
        Self {
            bank,
            entries: Vec::new(),
        }
    }
    pub fn rule_count(&self) -> usize {
        self.entries.len()
    }

    /// Only a skill returned after an exact exam can be admitted.
    /// Identical predicates do not replace the original witness.
    pub fn remember(&mut self, skill: &Skill<'_>) -> Result<bool> {
        if !std::ptr::eq(skill.bank, self.bank) {
            return Err("foreign operation bank".into());
        }
        if self.contains(skill.predicate) {
            return Ok(false);
        }
        if self.entries.len() >= CAPACITY {
            return Err("R7w memory full".into());
        }
        self.entries.push(Entry {
            predicate: skill.predicate,
            leaves: skill.leaves,
            digest: fingerprint(skill),
        });
        Ok(true)
    }

    fn pool(&self, overflow: Option<&Self>) -> Vec<Candidate> {
        self.entries
            .iter()
            .chain(overflow.into_iter().flat_map(|m| &m.entries))
            .flat_map(|e| candidates(Some(e.predicate)))
            .collect()
    }

    fn contains(&self, predicate: Predicate) -> bool {
        self.entries.iter().any(|e| e.predicate == predicate)
    }

    /// Compete all rule/leaf assignments under one query budget. No
    /// per-rule exams, teacher feedback, or automatic insertion on failure.
    pub fn recall(&self, reference: &[u8]) -> Result<Report<'a>> {
        self.recall_with(None, reference)
    }

    fn recall_with(&self, overflow: Option<&Self>, reference: &[u8]) -> Result<Report<'a>> {
        if reference.len() != DOMAIN {
            return Err("R7w needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let pool = self.pool(overflow);
        let selection = select(
            &self.bank.tables,
            pool,
            LIMIT,
            |p| reference[usize::from(p)],
            &mut counts,
        );
        Ok(self.bank.examine(reference, selection, None, counts))
    }

    /// Zero-based indices of stored bindings whose predictions change
    /// under a proposed operation bank. Never installs the proposed bank.
    pub fn regressions(&self, proposed: &Bank) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let trial = Skill {
                    bank: proposed,
                    predicate: e.predicate,
                    leaves: e.leaves,
                };
                (fingerprint(&trial) != e.digest).then_some(i)
            })
            .collect()
    }

    /// Keep the digest separately to pin the intended generation.
    pub fn snapshot(&self) -> (Vec<u8>, [u8; 32]) {
        let mut data = Vec::with_capacity(HEADER.len() + ENTRY * self.entries.len());
        data.extend_from_slice(HEADER);
        for entry in &self.entries {
            data.extend_from_slice(&entry.predicate.to_record());
            data.extend_from_slice(&entry.leaves.map(|i| i as u8));
            data.extend_from_slice(&entry.digest);
        }
        let digest = sha256(&data);
        (data, digest)
    }

    /// Write a new generation without replacing a previous snapshot.
    /// Publish the returned pin only after success. An interrupted write
    /// may leave an incomplete file at the new path.
    pub fn save_new(&self, path: impl AsRef<std::path::Path>) -> Result<[u8; 32]> {
        write_new(path, self.snapshot())
    }

    /// Bound reads even if the input is larger than a valid generation.
    pub fn load(
        bank: &'a Bank,
        path: impl AsRef<std::path::Path>,
        expected: [u8; 32],
    ) -> Result<Self> {
        let bytes = read_bounded(path, HEADER.len() + ENTRY * CAPACITY)?;
        Self::restore(bank, &bytes, expected)
    }

    /// Validate the complete generation before returning any entry.
    /// A caller-supplied digest is an integrity check, not a signature.
    pub fn restore(bank: &'a Bank, data: &[u8], expected: [u8; 32]) -> Result<Self> {
        let body = data.strip_prefix(HEADER).ok_or("unknown R7w snapshot")?;
        if body.len() > CAPACITY * ENTRY || body.len() % ENTRY != 0 || sha256(data) != expected {
            return Err("invalid R7w generation".into());
        }
        let mut memory = Self::new(bank);
        for (i, bytes) in body.chunks_exact(ENTRY).enumerate() {
            let predicate = Predicate::from_record(&bytes[..57])?;
            let leaves = [bytes[57], bytes[58], bytes[59]].map(usize::from);
            if leaves.iter().any(|&i| i >= TASKS)
                || leaves[0] == leaves[1]
                || memory.entries.iter().any(|e| e.predicate == predicate)
            {
                return Err("invalid or duplicate R7w entry".into());
            }
            let digest = fingerprint(&Skill {
                bank,
                predicate,
                leaves,
            });
            if digest != bytes[60..] {
                return Err(format!("R7w witness changed at index {i}").into());
            }
            memory.entries.push(Entry {
                predicate,
                leaves,
                digest,
            });
        }
        Ok(memory)
    }
}

#[cfg(test)]
mod tests;
