//! Read-only G25 population admission and vector execution of native MOR selections.
//! Catalog membership is not a mastery certificate or evidence of host capacity.
use crate::{
    g25::{self, DenseModel, Vector, DENSE_BYTES, UNITS},
    hash::{Canonical, Digest},
    store::{EntryRecord, PinnedKnowledge, StoreError},
};
use sml_core::mor::{
    ExpertRuntimeHint, MixtureOfRouters, MorDecision, MorError, PreviousRoute, RouterInput,
};
use std::collections::BTreeSet;

pub mod coupled;
pub mod inventory;
pub mod linked;
pub mod review;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Slot {
    /// Canonical G25 unit; the SML page identity maps to the same integer.
    pub unit: u32,
    pub entry: EntryRecord,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub active: usize,
    pub vector_xors: usize,
    /// Logical quota for one serialized checkpoint and one decoded checkpoint.
    /// This does not account for allocator, index, IO buffers, or host memory.
    pub logical_payload_bytes: usize,
}

#[derive(Debug)]
pub enum Error {
    Manifest,
    Catalog,
    Slot(u32),
    DuplicateKey,
    Selection,
    Router(MorError),
    Budget,
    Store(StoreError),
    Model(g25::Error),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpertOutput {
    pub unit: u32,
    pub checkpoint: Digest,
    pub value: Vector,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VectorStep {
    pub catalog: Digest,
    pub outputs: Vec<ExpertOutput>,
    pub vector_xors: usize,
}

pub struct Population<'a> {
    pinned: &'a PinnedKnowledge,
    slots: Vec<Slot>,
    catalog: Digest,
    limits: Limits,
}

pub fn catalog_identity(version: u64, manifest: Digest, slots: &[Slot]) -> Digest {
    let mut c = Canonical::new("SML_G25_DENSE_POPULATION_V1");
    c.u64(version).digest(&manifest).u64(slots.len() as u64);
    for slot in slots {
        c.u64(u64::from(slot.unit))
            .digest(&slot.entry.key)
            .digest(&slot.entry.lesson)
            .digest(&slot.entry.certificate)
            .digest(&slot.entry.object);
    }
    c.finish()
}

impl<'a> Population<'a> {
    /// Admit the complete ordered population. No model payload is read here.
    /// Both the store and expected catalog pins must come from the operator.
    pub fn open(
        pinned: &'a PinnedKnowledge,
        slots: Vec<Slot>,
        expected_catalog: Digest,
        limits: Limits,
    ) -> Result<Self, Error> {
        if slots.len() != UNITS as usize || expected_catalog == Digest::ZERO {
            return Err(Error::Catalog);
        }
        if limits.active == 0
            || limits.active > slots.len()
            || limits.vector_xors == 0
            || limits.logical_payload_bytes < 2 * DENSE_BYTES
        {
            return Err(Error::Budget);
        }
        let snapshot = pinned.snapshot();
        let manifest = snapshot.manifest.ok_or(Error::Manifest)?;
        let mut keys = BTreeSet::new();
        for (i, slot) in slots.iter().enumerate() {
            let e = &slot.entry;
            if slot.unit as usize != i
                || [e.key, e.lesson, e.certificate, e.object].contains(&Digest::ZERO)
                || snapshot.entries.get(&e.key) != Some(e)
            {
                return Err(Error::Slot(slot.unit));
            }
            if !keys.insert(e.key) {
                return Err(Error::DuplicateKey);
            }
        }
        let catalog = catalog_identity(snapshot.version, manifest, &slots);
        if catalog != expected_catalog {
            return Err(Error::Catalog);
        }
        Ok(Self {
            pinned,
            slots,
            catalog,
            limits,
        })
    }

    /// Execute a native routing step and dispatch just the admitted vector experts.
    /// The caller retains the routing decision and decides how to consume labelled vectors.
    pub fn route_and_evaluate(
        &self,
        engine: &MixtureOfRouters,
        routers: &[RouterInput],
        hints: &[ExpertRuntimeHint],
        previous: &PreviousRoute,
        input: Vector,
    ) -> Result<(MorDecision, VectorStep), Error> {
        let decision = engine
            .route(routers, hints, previous)
            .map_err(Error::Router)?;
        let step = self.evaluate(&decision, input)?;
        Ok((decision, step))
    }

    /// Use the selected page IDs of an already computed native MOR decision.
    /// Outputs are labelled; this layer does not resolve competing outputs or mutate model state.
    pub fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<VectorStep, Error> {
        let pages = &decision.selected_experts;
        if pages.is_empty() || pages.len() > self.limits.active {
            return Err(Error::Selection);
        }
        let mut seen = BTreeSet::new();
        for page in pages {
            if page.0 >= UNITS || !seen.insert(page.0) {
                return Err(Error::Selection);
            }
        }
        let weight = input.iter().map(|b| b.count_ones() as usize).sum::<usize>();
        let terms = 1 + weight + weight * weight.saturating_sub(1) / 2;
        let vector_xors = terms.checked_mul(pages.len()).ok_or(Error::Budget)?;
        if vector_xors > self.limits.vector_xors {
            return Err(Error::Budget);
        }

        let mut outputs = Vec::new();
        outputs
            .try_reserve_exact(pages.len())
            .map_err(|_| Error::Budget)?;
        // Serialized and decoded payloads are confined to the current iteration.
        for page in pages {
            let e = self.slots[page.0 as usize].entry;
            let bytes = self
                .pinned
                .get(&e.key, DENSE_BYTES as u32)
                .map_err(Error::Store)?
                .ok_or(Error::Slot(page.0))?;
            let model = DenseModel::restore(&bytes, DENSE_BYTES).map_err(Error::Model)?;
            let value = model.evaluate(input, terms).map_err(Error::Model)?;
            outputs.push(ExpertOutput {
                unit: page.0,
                checkpoint: e.object,
                value,
            });
        }
        Ok(VectorStep {
            catalog: self.catalog,
            outputs,
            vector_xors,
        })
    }
}
