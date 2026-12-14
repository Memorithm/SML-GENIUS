//! R7z. Two append-only pages compete in one selection and one exam.
use super::*;
use policy::mixed::LessonReport;

pub mod notebook;

const MAGIC: &[u8; 4] = b"R7Z1";
const PAGE_BYTES: usize = HEADER.len() + CAPACITY * ENTRY;

/// Explicit opt-in. Move a verified R7w memory into the first page
/// with `PagedMemory::from(memory)`. Its existing witnesses are preserved.
pub struct PagedMemory<'a> {
    first: Memory<'a>,
    second: Memory<'a>,
}

impl<'a> From<Memory<'a>> for PagedMemory<'a> {
    fn from(first: Memory<'a>) -> Self {
        Self {
            second: Memory::new(first.bank),
            first,
        }
    }
}

impl<'a> PagedMemory<'a> {
    pub fn new(bank: &'a Bank) -> Self {
        Self::from(Memory::new(bank))
    }

    pub fn rule_count(&self) -> usize {
        self.first.rule_count() + self.second.rule_count()
    }

    pub fn recall(&self, reference: &[u8]) -> Result<Report<'a>> {
        self.first.recall_with(Some(&self.second), reference)
    }

    pub fn study_mixed(&mut self, reference: &[u8]) -> Result<LessonReport<'a>> {
        self.first.study_across(&mut self.second, reference)
    }

    /// The caller pins a digest of the ordered pair. Page two can contain
    /// entries only once the first page has reached capacity.
    pub fn snapshot(&self) -> (Vec<u8>, [u8; 32]) {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(self.first.snapshot().0);
        bytes.extend(self.second.snapshot().0);
        let pin = sha256(&bytes);
        (bytes, pin)
    }

    /// Create a new generation without overwriting an older one. Publish
    /// the digest separately only after the file is written and synced.
    pub fn save_new(&self, path: impl AsRef<std::path::Path>) -> Result<[u8; 32]> {
        write_new(path, self.snapshot())
    }

    pub fn load(
        bank: &'a Bank,
        path: impl AsRef<std::path::Path>,
        expected: [u8; 32],
    ) -> Result<Self> {
        let data = read_bounded(path, MAGIC.len() + 2 * PAGE_BYTES)?;
        Self::restore(bank, &data, expected)
    }

    /// Validate both pages, including every regression witness, before
    /// making the joint memory available. No partial installation.
    pub fn restore(bank: &'a Bank, data: &[u8], expected: [u8; 32]) -> Result<Self> {
        let pages = data.strip_prefix(MAGIC).ok_or("unknown R7z snapshot")?;
        if !(2 * HEADER.len()..=2 * PAGE_BYTES).contains(&pages.len()) || sha256(data) != expected {
            return Err("invalid R7z generation".into());
        }
        let split = PAGE_BYTES.min(pages.len() - HEADER.len());
        let (a, b) = pages.split_at(split);
        let first = Memory::restore(bank, a, sha256(a))?;
        let second = Memory::restore(bank, b, sha256(b))?;
        if second
            .entries
            .iter()
            .any(|entry| first.contains(entry.predicate))
        {
            return Err("duplicate predicate across R7z pages".into());
        }
        Ok(Self { first, second })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::domain;
    use super::*;
    use policy::Action;

    fn target(mask: u8) -> Vec<u8> {
        domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                u8::from(a & mask == mask)
            }
        })
    }

    #[test]
    fn bounded_reload_rejects_bad_generations() {
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut m = PagedMemory::new(&bank);
        let (empty, pin) = m.snapshot();
        assert_eq!(
            PagedMemory::restore(&bank, &empty, pin)
                .unwrap()
                .rule_count(),
            0
        );
        assert_eq!(
            m.study_mixed(&target(7)).unwrap().decision.action,
            Action::Learned
        );
        let (bytes, new_pin) = m.snapshot();
        assert!(PagedMemory::restore(&bank, &bytes, pin).is_err());
        assert_eq!(
            PagedMemory::restore(&bank, &bytes, new_pin)
                .unwrap()
                .snapshot(),
            m.snapshot()
        );
        for malformed in [&bytes[..bytes.len() - 1], &bytes[..4], &bytes[4..]] {
            assert!(PagedMemory::restore(&bank, malformed, sha256(malformed)).is_err());
        }
        let mut oversized = vec![0; MAGIC.len() + 2 * PAGE_BYTES + 1];
        oversized[..MAGIC.len()].copy_from_slice(MAGIC);
        assert!(PagedMemory::restore(&bank, &oversized, sha256(&oversized)).is_err());
    }

    #[test]
    fn capacity_and_cross_page_integrity() {
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut m = PagedMemory::new(&bank);
        let mut masks = (0..=255u8).filter(|m| m.count_ones() >= 3);
        for i in 0..2 * CAPACITY - 1 {
            let t = target(masks.next().unwrap());
            let Outcome::Exact(skill) = bank.learn_conjunction(&t).unwrap().outcome else {
                panic!()
            };
            let page = if i < CAPACITY {
                &mut m.first
            } else {
                &mut m.second
            };
            assert!(page.remember(&skill).unwrap());
        }
        let last = target(masks.next().unwrap());
        let mut changed = last.clone();
        changed[0] = 255;
        let before = m.snapshot();
        assert_eq!(
            m.study_mixed(&changed).unwrap().decision.action,
            Action::Refuted
        );
        assert_eq!(m.snapshot(), before);
        assert_eq!(
            m.study_mixed(&last).unwrap().decision.action,
            Action::Learned
        );
        assert_eq!(m.rule_count(), 2 * CAPACITY);
        let (data, pin) = m.snapshot();
        let path = std::env::temp_dir().join(format!(
            "sml-r7z-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert_eq!(m.save_new(&path).unwrap(), pin);
        assert!(m.save_new(&path).is_err());
        let mut loaded = PagedMemory::load(&bank, &path, pin).unwrap();
        std::fs::remove_file(path).unwrap();
        for t in [target(7), last] {
            assert_eq!(
                loaded.study_mixed(&t).unwrap().decision.action,
                Action::Reused
            );
        }
        assert_eq!(
            loaded.study_mixed(&target(255)).unwrap().decision.action,
            Action::Full
        );
        assert_eq!(loaded.snapshot(), (data.clone(), pin));

        // A valid first-page witness inserted in page two is still a duplicate.
        let mut duplicate = data.clone();
        let offset = MAGIC.len() + HEADER.len();
        duplicate.copy_within(offset..offset + ENTRY, offset + PAGE_BYTES);
        assert!(PagedMemory::restore(&bank, &duplicate, sha256(&duplicate)).is_err());
        let mut corrupt = data;
        *corrupt.last_mut().unwrap() ^= 1;
        assert!(PagedMemory::restore(&bank, &corrupt, sha256(&corrupt)).is_err());
    }
}
