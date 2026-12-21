//! Read-only inventory of an independently pinned G25 catalog.
//! Identical object digests count once. Metadata is never proof of mastery.
use super::{DenseModel, Digest, Error, Population, Slot, StoreError, DENSE_BYTES, UNITS};
use crate::store::PinnedKnowledge;
use std::collections::BTreeSet;

#[derive(Default, Debug, Eq, PartialEq)]
pub struct Inventory {
    pub slots: usize,
    pub lesson_ids: usize,
    pub certificate_ids: usize,
    pub referenced_objects: usize,
    pub dense_objects: usize,
    pub missing_objects: usize,
    pub malformed_objects: usize,
    pub corrupt_objects: usize,
}

/// One raw 32-byte knowledge key per unit, in ascending unit order.
/// The caller must still verify the independent catalog pin via Population::open.
pub fn ordered_slots(store: &PinnedKnowledge, keys: &[u8]) -> Result<Vec<Slot>, Error> {
    if keys.len() != UNITS as usize * 32 {
        return Err(Error::Catalog);
    }
    keys.chunks_exact(32)
        .enumerate()
        .map(|(i, bytes)| {
            let key = Digest(bytes.try_into().map_err(|_| Error::Catalog)?);
            let unit = i as u32;
            let entry = *store
                .snapshot()
                .entries
                .get(&key)
                .ok_or(Error::Slot(unit))?;
            Ok(Slot { unit, entry })
        })
        .collect()
}

impl Population<'_> {
    /// Explicit full scan only. At most UNITS reads of DENSE_BYTES + 1 each.
    /// Any IO failure other than absence cancels the report.
    pub fn inventory(&self) -> Result<Inventory, Error> {
        let mut lessons = BTreeSet::new();
        let mut certificates = BTreeSet::new();
        let mut objects = BTreeSet::new();
        let mut counts = Inventory::default();
        for slot in &self.slots {
            let e = &slot.entry;
            lessons.insert(e.lesson);
            certificates.insert(e.certificate);
            if !objects.insert(e.object) {
                continue;
            }
            match self.pinned.get(&e.key, DENSE_BYTES as u32) {
                Ok(Some(bytes)) => match DenseModel::restore(&bytes, DENSE_BYTES) {
                    Ok(_) => counts.dense_objects += 1,
                    Err(crate::g25::Error::Format) => counts.malformed_objects += 1,
                    Err(error) => return Err(Error::Model(error)),
                },
                Ok(None) => return Err(Error::Slot(slot.unit)),
                Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                    counts.missing_objects += 1
                }
                Err(StoreError::ObjectTooLarge { .. }) => counts.malformed_objects += 1,
                Err(StoreError::Corrupt(_)) => counts.corrupt_objects += 1,
                Err(error) => return Err(Error::Store(error)),
            }
        }
        counts.slots = self.slots.len();
        counts.lesson_ids = lessons.len();
        counts.certificate_ids = certificates.len();
        counts.referenced_objects = objects.len();
        Ok(counts)
    }
}
