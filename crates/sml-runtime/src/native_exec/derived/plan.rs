//! Plans over derived states: recipes of a plan, rebuilds through its
//! backend, and a caching [`Backend`] for the scheduler.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use sml_core::tutor::hash::Digest;

use super::super::drive::Backend;
use super::super::plan::{Effect, OpId, Plan};
use super::super::scheduler::{Fault, Output, WorkOrder};
use super::cache::{CacheError, DerivedCache, DerivedId, Rebuild, Recipe, Scope, Ticket};

/// A backend that also reports the work it has done.
pub trait Metered: Backend {
    /// The output of `execute`, and a deterministic count of work. One cache
    /// must be fed with a single unit.
    fn execute_metered(&self, order: &WorkOrder) -> Result<(Vec<u8>, u64), Fault>;
}

/// One recipe per operation, in plan order. The task, the backend class and
/// the working memory do not change the bytes, so two tasks of one tenant
/// share the results of equal operations.
pub fn recipes(plan: &Plan, tenant: Digest) -> Result<Vec<Recipe>, CacheError> {
    let scope = Scope {
        tenant,
        binding: plan.binding(),
    };
    let mut ids: Vec<DerivedId> = Vec::with_capacity(plan.len());
    let mut all = Vec::with_capacity(plan.len());
    for op in &plan.ops {
        if op.request.effect != Effect::Pure {
            return Err(CacheError::NotPure(op.id));
        }
        let recipe = Recipe {
            scope,
            operator: op.request.operator,
            input: op.request.input,
            deps: op.deps.iter().map(|&d| ids[d]).collect(),
            output: op.request.output,
            scratch_bytes: op.request.scratch_bytes,
        };
        ids.push(recipe.id());
        all.push(recipe);
    }
    Ok(all)
}

/// Rebuilds the states of declared plans with their backend, for
/// [`DerivedCache::fetch`]. It keeps the plans, hence every rebuild path.
pub struct PlanSource<'a, B> {
    backend: &'a B,
    ops: BTreeMap<DerivedId, (&'a Plan, usize)>,
}

impl<'a, B: Metered> PlanSource<'a, B> {
    #[must_use]
    pub const fn new(backend: &'a B) -> Self {
        Self {
            backend,
            ops: BTreeMap::new(),
        }
    }

    /// Identities of the operations, in plan order.
    pub fn add(&mut self, plan: &'a Plan, tenant: Digest) -> Result<Vec<DerivedId>, CacheError> {
        let ids: Vec<_> = recipes(plan, tenant)?.iter().map(Recipe::id).collect();
        for (index, id) in ids.iter().enumerate() {
            self.ops.entry(*id).or_insert((plan, index));
        }
        Ok(ids)
    }
}

impl<B: Metered> Rebuild for PlanSource<'_, B> {
    fn rebuild(&self, id: DerivedId, inputs: &[Output]) -> Result<(Vec<u8>, u64), Fault> {
        let unknown = || Fault::Operator("no plan holds this state".into());
        let (plan, index) = self.ops.get(&id).ok_or_else(unknown)?;
        let op = &plan.ops[*index];
        self.backend.execute_metered(&WorkOrder {
            ticket: 0,
            op: op.id,
            binding: plan.binding(),
            operator: op.request.operator,
            input: op.request.input,
            inputs: inputs.to_vec(),
            output: op.request.output,
        })
    }
}

/// Serves the operations of declared plans from a cache, and runs the others
/// with the wrapped backend. Without room, an operation runs uncached.
///
/// The scheduler still visits every operation of a plan and owns its outputs,
/// so a served state is copied. Use [`DerivedCache::fetch`] to skip the
/// dependencies of an available state.
pub struct CachedBackend<'a, B> {
    backend: &'a B,
    tenant: Digest,
    ids: BTreeMap<OpId, DerivedId>,
    cache: Mutex<DerivedCache>,
    running: Mutex<BTreeSet<DerivedId>>,
    ready: Condvar,
}

impl<'a, B: Metered> CachedBackend<'a, B> {
    #[must_use]
    pub const fn new(backend: &'a B, cache: DerivedCache, tenant: Digest) -> Self {
        Self {
            backend,
            tenant,
            ids: BTreeMap::new(),
            cache: Mutex::new(cache),
            running: Mutex::new(BTreeSet::new()),
            ready: Condvar::new(),
        }
    }

    /// Declares a plan of the active generation. A plan with an ordered
    /// operation is refused as a whole.
    pub fn declare(&mut self, plan: &Plan) -> Result<(), CacheError> {
        let ids = self.cache().declare(&recipes(plan, self.tenant)?)?;
        // Entry pressure may have displaced an earlier plan. Its operations
        // still run directly, without retaining unbounded stale mappings.
        let cache = self.cache.get_mut().unwrap_or_else(PoisonError::into_inner);
        self.ids.retain(|_, id| cache.entries.contains_key(id));
        let ops = plan.ops.iter().map(|op| op.id);
        let limit = cache.limits.max_entries;
        for (op, id) in ops.zip(ids) {
            if self.ids.len() >= limit && !self.ids.contains_key(&op) {
                // An arbitrary number of task IDs can name a single recipe.
                // A dropped dispatch hint simply takes the direct path.
                self.ids.pop_first();
            }
            self.ids.insert(op, id);
        }
        Ok(())
    }

    /// The cache. Do not hold it while operations run.
    pub fn cache(&self) -> MutexGuard<'_, DerivedCache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<B: Metered> Backend for CachedBackend<'_, B> {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        let Some(&id) = self.ids.get(&order.op()) else {
            return self.backend.execute(order);
        };
        let scope = Scope {
            tenant: self.tenant,
            binding: order.binding(),
        };
        // One producer per derived identity. A waiting reader rechecks
        // scope and publication after success, failure or unwind. Distinct
        // producers may run together, without holding the cache lock.
        let _flight = Flight::acquire(&self.running, &self.ready, id);
        let ticket = {
            let mut cache = self.cache();
            if let Ok(Some(found)) = cache.lookup(&scope, id) {
                drop(cache);
                return Ok(found.to_vec());
            }
            cache.reserve(&scope, id)
        };
        // Stale, forgotten or without room: compute without the cache.
        let Ok(ticket) = ticket else {
            return self.backend.execute(order);
        };
        // A panic must not keep the reservation.
        let mut held = Held {
            owner: self,
            ticket: Some(ticket),
        };
        let (bytes, work) = self.backend.execute_metered(order)?;
        let digest = Digest::of(&bytes);
        let ticket = held.ticket.take().expect("still held");
        let copy = bytes.clone();
        let published = self.cache().publish(ticket, copy, digest, work);
        match published {
            // The scheduler decides about a generation that has just ended.
            Ok(_) | Err(CacheError::StaleScope | CacheError::Unknown(_)) => Ok(bytes),
            Err(CacheError::OutputSize { len }) => Err(Fault::OutputSize { len }),
            Err(e) => Err(Fault::Operator(e.to_string())),
        }
    }
}

struct Flight<'a> {
    running: &'a Mutex<BTreeSet<DerivedId>>,
    ready: &'a Condvar,
    id: DerivedId,
}

impl<'a> Flight<'a> {
    fn acquire(running: &'a Mutex<BTreeSet<DerivedId>>, ready: &'a Condvar, id: DerivedId) -> Self {
        let mut active = running.lock().unwrap_or_else(PoisonError::into_inner);
        while !active.insert(id) {
            active = ready.wait(active).unwrap_or_else(PoisonError::into_inner);
        }
        Self { running, ready, id }
    }
}

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
        self.ready.notify_all();
    }
}

struct Held<'a, 'b, B: Metered> {
    owner: &'a CachedBackend<'b, B>,
    ticket: Option<Ticket>,
}

impl<B: Metered> Drop for Held<'_, '_, B> {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            self.owner.cache().abandon(ticket);
        }
    }
}
