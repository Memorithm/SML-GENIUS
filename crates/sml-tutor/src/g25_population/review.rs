//! A streaming re-examination. One caller-supplied evidence package and
//! one store object at a time. No store transaction, publication or activation.
use super::{Digest, Error, Population, DENSE_BYTES, UNITS};
use crate::g25::{
    review::{Evidence, Replay},
    LessonBinding,
};
use std::collections::BTreeSet;

pub struct Reexamination<'p, 's> {
    population: &'p Population<'s>,
    expected: &'p [Digest],
    cursor: usize,
}

impl<'s> Population<'s> {
    /// Admission requires independent examination pins in unit order and
    /// distinct checkpoint bodies across the entire pinned generation.
    pub fn reexamine<'p>(&'p self, expected: &'p [Digest]) -> Result<Reexamination<'p, 's>, Error> {
        let mut objects = BTreeSet::new();
        let mut pins = BTreeSet::new();
        if expected.len() != UNITS as usize
            || self
                .slots
                .iter()
                .any(|slot| !objects.insert(slot.entry.object))
            || expected
                .iter()
                .any(|&pin| pin == Digest::ZERO || !pins.insert(pin))
        {
            return Err(Error::Catalog);
        }
        Ok(Reexamination {
            population: self,
            expected,
            cursor: 0,
        })
    }
}

impl Reexamination<'_, '_> {
    /// A failed unit never advances the cursor. The independent evidence pin
    /// binds the complete catalog, the unit, its lesson and the expected bytes.
    pub fn examine_next(&mut self, evidence: &Evidence<'_>) -> Result<Replay, Error> {
        let p = self.population;
        let slot = p.slots.get(self.cursor).ok_or(Error::Selection)?;
        let e = slot.entry;
        let binding = LessonBinding::new(e.lesson, slot.unit, p.catalog).map_err(Error::Model)?;
        let bytes = p
            .pinned
            .get(&e.key, DENSE_BYTES as u32)
            .map_err(Error::Store)?
            .ok_or(Error::Slot(slot.unit))?;
        let result = evidence
            .examine(
                binding,
                &bytes,
                self.expected[self.cursor],
                p.limits.vector_xors,
            )
            .map_err(Error::Model)?;
        if result.object != e.object {
            return Err(Error::Slot(slot.unit));
        }
        self.cursor += 1;
        Ok(result)
    }

    /// Returns only the number of replayed units. No authentication of the
    /// upstream source, existing certificates or global semantic abilities.
    pub fn finish(self) -> Result<usize, Error> {
        if self.cursor != UNITS as usize {
            return Err(Error::Selection);
        }
        Ok(self.cursor)
    }
}
