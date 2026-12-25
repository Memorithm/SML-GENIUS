//! Entries, payloads, reservations and exact recovery.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use sml_core::tutor::hash::{Canonical, Digest};

use super::super::plan::{Binding, OpId, OperatorId, OutputSize};
use super::super::scheduler::{Fault, Output};
use super::retention::Policy;
use super::storage::{LocalStore, PayloadKey, Recovery, Row, Shelf};

/// Owner and generation of an entry. Nothing is shared across scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub tenant: Digest,
    pub binding: Binding,
}

impl Scope {
    pub(super) fn digest(&self) -> Digest {
        let mut c = Canonical::new("SML_NIR_SCOPE_V1");
        c.digest(&self.tenant)
            .digest(&self.binding.model)
            .digest(&self.binding.memory);
        c.finish()
    }
}

/// Identity of a derived state: the digest of its [`Recipe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DerivedId(pub Digest);

/// Everything the bytes depend on, and what a rebuild needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub scope: Scope,
    /// Its name fixes the layout, its revision the parameters or the organ.
    pub operator: OperatorId,
    /// Identity of the direct input, which its owner keeps.
    pub input: Digest,
    pub deps: Vec<DerivedId>,
    pub output: OutputSize,
    /// Working memory of a rebuild. Not part of the identity.
    pub scratch_bytes: u64,
}

impl Recipe {
    #[must_use]
    pub fn id(&self) -> DerivedId {
        let mut c = Canonical::new("SML_NIR_DERIVED_V1");
        c.digest(&self.scope.digest())
            .str(self.operator.name)
            .digest(&self.operator.revision)
            .digest(&self.input)
            .u64(self.deps.len() as u64);
        for d in &self.deps {
            c.digest(&d.0);
        }
        match self.output {
            OutputSize::Exact(n) => c.str("exact").u64(n),
            OutputSize::AtMost(n) => c.str("at-most").u64(n),
        };
        DerivedId(c.finish())
    }
}

/// Recomputes a state from its dependencies, in recipe order.
pub trait Rebuild {
    /// Output bytes and the work they took, in the unit of the caller.
    fn rebuild(&self, id: DerivedId, inputs: &[Output]) -> Result<(Vec<u8>, u64), Fault>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Payloads in memory plus reservations, readers included.
    pub host_bytes: u64,
    pub storage_bytes: u64,
    /// Declared entries, with or without a copy.
    pub max_entries: usize,
    /// Cost of reading one stored KiB, in the same unit as rebuild work.
    pub read_work_per_kib: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheError {
    /// An ordered operation has an effect: its output is not a derived state.
    NotPure(OpId),
    /// The scope is not the current generation of its tenant.
    StaleScope,
    /// Never declared, collected since, or owned by another scope.
    Unknown(DerivedId),
    /// The metadata bound is reached and every entry is needed.
    TooManyEntries,
    /// Even after every allowed release. Nothing was released.
    NoRoom {
        needed: u64,
        reclaimable: u64,
    },
    /// The output does not fit its declaration.
    OutputSize {
        len: usize,
    },
    /// The bytes are not those of their receipt.
    Corrupt,
    /// The bytes differ from an earlier verified result of the same recipe.
    Differs {
        id: DerivedId,
        expected: Digest,
        found: Digest,
    },
    Rebuild(Fault),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "derived state not available: {self:?}")
    }
}

impl std::error::Error for CacheError {}

/// Memory reserved for one result. Give it back with `publish` or `abandon`.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a reservation holds memory until it is published or abandoned"]
pub struct Ticket {
    id: DerivedId,
    epoch: u64,
    bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Served from memory.
    pub hits: u64,
    /// Read back from local storage and verified.
    pub restored: u64,
    /// Computed by [`Rebuild`], first time included.
    pub rebuilt: u64,
    /// Work reported for `rebuilt`.
    pub rebuilt_work: u64,
    /// Live, independently rebuildable leaves displaced by the entry cap.
    pub displaced: u64,
    pub released: u64,
    pub released_bytes: u64,
    pub stored: u64,
    /// Copies that could not be written, verified or published.
    pub store_failures: u64,
    /// Stored copies refused when read.
    pub damaged: u64,
    pub peak_bytes: u64,
}

pub(super) struct Entry {
    pub recipe: Recipe,
    pub(super) tickets: usize,
    /// Order of declaration. Dependencies always come first.
    pub order: u64,
    /// Digest and work of the first verified result.
    pub digest: Option<Digest>,
    pub work: u64,
    pub uses: u64,
    pub children: BTreeSet<DerivedId>,
}

pub(super) struct Payload {
    pub bytes: Output,
    /// Empty when every owner is gone while a reader still holds the bytes.
    pub owners: BTreeSet<DerivedId>,
    pub last_use: u64,
    /// Ageing floor when last used, see `retention`.
    pub floor: u128,
}

impl Payload {
    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    /// No one outside the cache holds the bytes. A count of one cannot grow
    /// concurrently, because the only reference is ours.
    pub fn is_free_of_readers(&self) -> bool {
        Arc::strong_count(&self.bytes) == 1
    }
}

/// Bounded cache of derived states. One owner; see [`super::CachedBackend`]
/// for concurrent use.
pub struct DerivedCache {
    pub(super) limits: Limits,
    pub(super) policy: Policy,
    /// Current generation of each tenant and its number.
    scopes: BTreeMap<Digest, (Scope, u64)>,
    pub(super) entries: BTreeMap<DerivedId, Entry>,
    pub(super) payloads: BTreeMap<PayloadKey, Payload>,
    pub(super) shelf: Option<Shelf>,
    reserved: u64,
    clock: u64,
    declared: u64,
    pub(super) floor: u128,
    pub(super) counters: Counters,
}

impl DerivedCache {
    #[must_use]
    pub fn new(limits: Limits, policy: Policy) -> Self {
        Self {
            limits,
            policy,
            scopes: BTreeMap::new(),
            entries: BTreeMap::new(),
            payloads: BTreeMap::new(),
            shelf: None,
            reserved: 0,
            clock: 0,
            declared: 0,
            floor: 0,
            counters: Counters::default(),
        }
    }

    /// Adds local storage. Its copies are used once their recipes have been
    /// declared again, and only after their bytes have been checked.
    pub fn with_storage(
        limits: Limits,
        policy: Policy,
        store: Box<dyn LocalStore>,
    ) -> io::Result<(Self, Recovery)> {
        let (shelf, recovery) = Shelf::open(store, limits.storage_bytes)?;
        let mut cache = Self::new(limits, policy);
        cache.shelf = Some(shelf);
        Ok((cache, recovery))
    }

    #[must_use]
    pub const fn counters(&self) -> Counters {
        self.counters
    }

    /// Payloads and reservations, including payloads kept only by readers.
    #[must_use]
    pub fn held_bytes(&self) -> u64 {
        self.payloads.values().map(Payload::len).sum::<u64>() + self.reserved
    }

    #[must_use]
    pub fn storage_bytes(&self) -> u64 {
        self.shelf.as_ref().map_or(0, Shelf::bytes)
    }

    /// Declared entries, with or without a copy.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Makes `scope` the only valid generation of its tenant. Every entry of
    /// another generation is dropped, also if that generation returns later.
    pub fn activate(&mut self, scope: Scope) {
        let previous = self.scopes.get(&scope.tenant).copied();
        if previous.is_some_and(|(s, _)| s == scope) {
            return;
        }
        let epoch = previous.map_or(0, |(_, e)| e + 1);
        self.scopes.insert(scope.tenant, (scope, epoch));
        let stale: Vec<DerivedId> = self
            .entries
            .iter()
            .filter(|(_, e)| e.recipe.scope.tenant == scope.tenant)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            self.remove_entry(id);
        }
        self.sweep();
        if let Some(shelf) = &mut self.shelf {
            let current = scope.digest();
            shelf.forget(|r| r.payload.tenant == scope.tenant && r.scope != current);
        }
    }

    fn epoch(&self, scope: &Scope) -> Result<u64, CacheError> {
        match self.scopes.get(&scope.tenant) {
            Some((current, epoch)) if current == scope => Ok(*epoch),
            _ => Err(CacheError::StaleScope),
        }
    }

    /// Declares recipes, dependencies first. All of them or none.
    pub fn declare(&mut self, recipes: &[Recipe]) -> Result<Vec<DerivedId>, CacheError> {
        let ids: Vec<DerivedId> = recipes.iter().map(Recipe::id).collect();
        let mut new = BTreeMap::new();
        for (recipe, id) in recipes.iter().zip(&ids) {
            self.epoch(&recipe.scope)?;
            for d in &recipe.deps {
                let known = self.entries.get(d).map(|e| e.recipe.scope);
                if new.get(d).copied().or(known) != Some(recipe.scope) {
                    return Err(CacheError::Unknown(*d));
                }
            }
            if !self.entries.contains_key(id) {
                new.insert(*id, recipe.scope);
            }
        }
        if self.entries.len() + new.len() > self.limits.max_entries {
            let named = ids.iter().chain(recipes.iter().flat_map(|r| &r.deps));
            let named: BTreeSet<DerivedId> = named.copied().collect();
            let unneeded = self.unneeded(&named);
            let extra = (self.entries.len() - unneeded.len() + new.len())
                .saturating_sub(self.limits.max_entries);
            if extra != 0 {
                // Plan the entire change before touching any receipt. Never
                // disconnect a DAG, a ticket, a reader or a stored copy.
                let mut leaves = self.replaceable(&named);
                if leaves.len() < extra {
                    return Err(CacheError::TooManyEntries);
                }
                leaves.sort_unstable();
                for ((floor, _, _), id) in leaves.into_iter().take(extra) {
                    self.floor = self.floor.max(floor);
                    self.remove_entry(id);
                    self.counters.displaced += 1;
                }
                self.sweep();
            }
            for id in unneeded {
                self.remove_entry(id);
            }
        }
        for (recipe, id) in recipes.iter().zip(&ids) {
            if self.entries.contains_key(id) {
                continue;
            }
            for d in &recipe.deps {
                let dep = self.entries.get_mut(d).expect("checked above");
                dep.children.insert(*id);
            }
            let row = self.shelf.as_ref().and_then(|s| s.row(*id));
            let entry = Entry {
                recipe: recipe.clone(),
                tickets: 0,
                order: self.declared,
                digest: row.map(|r| r.payload.digest),
                work: row.map_or(0, |r| r.work),
                uses: 0,
                children: BTreeSet::new(),
            };
            self.declared += 1;
            // The same bytes may already be in memory for another recipe.
            if let Some(p) = entry.digest.and_then(|digest| {
                let tenant = recipe.scope.tenant;
                self.payloads.get_mut(&PayloadKey { tenant, digest })
            }) {
                p.owners.insert(*id);
            }
            self.entries.insert(*id, entry);
        }
        Ok(ids)
    }

    /// Inline metadata, including keys and vector capacities. B-tree
    /// nodes, allocator rounding and payload bytes are separate.
    #[must_use]
    pub fn metadata_bytes(&self) -> usize {
        size_of::<Self>()
            + self.scopes.len() * size_of::<(Digest, (Scope, u64))>()
            + self
                .entries
                .values()
                .map(|e| {
                    size_of::<(DerivedId, Entry)>()
                        + (e.recipe.deps.capacity() + e.children.len()) * size_of::<DerivedId>()
                })
                .sum::<usize>()
            + self
                .payloads
                .values()
                .map(|p| {
                    size_of::<(PayloadKey, Payload)>()
                        + p.owners.len() * size_of::<DerivedId>()
                        + size_of::<Vec<u8>>()
                        + 2 * size_of::<usize>()
                })
                .sum::<usize>()
    }

    /// Drops the entries that no copy needs for its reconstruction.
    pub fn collect(&mut self) -> usize {
        let unneeded = self.unneeded(&BTreeSet::new());
        for id in &unneeded {
            self.remove_entry(*id);
        }
        unneeded.len()
    }

    fn unneeded(&self, keep: &BTreeSet<DerivedId>) -> Vec<DerivedId> {
        let mut needed = BTreeSet::new();
        let has_copy = |id: &DerivedId| self.in_memory(*id) || self.stored_len(*id).is_some();
        let mut stack: Vec<DerivedId> = self
            .entries
            .keys()
            .filter(|id| keep.contains(id) || has_copy(id) || self.entries[id].tickets != 0)
            .copied()
            .collect();
        while let Some(id) = stack.pop() {
            if needed.insert(id) {
                stack.extend(&self.entries[&id].recipe.deps);
            }
        }
        let all = self.entries.keys().copied();
        all.filter(|id| !needed.contains(id)).collect()
    }

    fn remove_entry(&mut self, id: DerivedId) {
        let Some(entry) = self.entries.remove(&id) else {
            return;
        };
        for d in &entry.recipe.deps {
            if let Some(dep) = self.entries.get_mut(d) {
                dep.children.remove(&id);
            }
        }
        if let Some(digest) = entry.digest {
            let tenant = entry.recipe.scope.tenant;
            if let Some(p) = self.payloads.get_mut(&PayloadKey { tenant, digest }) {
                p.owners.remove(&id);
            }
        }
    }

    /// Frees ownerless payloads that their last reader has dropped.
    fn sweep(&mut self) {
        self.payloads
            .retain(|_, p| !p.owners.is_empty() || !p.is_free_of_readers());
    }

    pub(super) fn payload_key(&self, id: DerivedId) -> Option<PayloadKey> {
        let e = self.entries.get(&id)?;
        Some(PayloadKey {
            tenant: e.recipe.scope.tenant,
            digest: e.digest?,
        })
    }

    pub(super) fn in_memory(&self, id: DerivedId) -> bool {
        let key = self.payload_key(id);
        key.is_some_and(|k| self.payloads.contains_key(&k))
    }

    pub(super) fn stored_len(&self, id: DerivedId) -> Option<u64> {
        self.shelf.as_ref()?.len_of(&self.payload_key(id)?)
    }

    /// Makes room for `bytes`, or changes nothing.
    fn make_room(&mut self, bytes: u64) -> Result<(), CacheError> {
        self.sweep();
        let held = self.held_bytes();
        let total = held.saturating_add(bytes);
        if total > self.limits.host_bytes {
            let missing = total - self.limits.host_bytes;
            let plan = self
                .release_plan(missing)
                .map_err(|reclaimable| CacheError::NoRoom {
                    needed: missing,
                    reclaimable,
                })?;
            for (key, floor) in plan {
                self.release(key);
                self.floor = self.floor.max(floor);
            }
        }
        Ok(())
    }

    fn release(&mut self, key: PayloadKey) {
        self.store(key);
        if let Some(p) = self.payloads.remove(&key) {
            self.counters.released += 1;
            self.counters.released_bytes += p.len();
        }
    }

    /// Keeps a local copy when reading it costs less than a rebuild.
    fn store(&mut self, key: PayloadKey) {
        let read = self.read_work(self.payloads[&key].len());
        let worth = self.payloads[&key].owners.iter().any(|id| {
            let absent = BTreeSet::from([key]);
            self.rebuild_work(*id, &absent, false) > u128::from(read)
        });
        let Some(shelf) = self.shelf.as_mut().filter(|_| worth) else {
            return;
        };
        let p = &self.payloads[&key];
        let rows: Vec<(DerivedId, Row)> = p
            .owners
            .iter()
            .filter(|id| shelf.row(**id).is_none())
            .map(|id| {
                let e = &self.entries[id];
                let row = Row {
                    scope: e.recipe.scope.digest(),
                    payload: key,
                    len: p.len(),
                    work: e.work,
                };
                (*id, row)
            })
            .collect();
        if rows.is_empty() {
            return;
        }
        match shelf.put(&rows, &p.bytes) {
            Ok(()) => self.counters.stored += 1,
            Err(_) => self.counters.store_failures += 1,
        }
    }

    pub(super) const fn read_work(&self, len: u64) -> u64 {
        len.div_ceil(1024)
            .saturating_mul(self.limits.read_work_per_kib)
    }

    /// Reserves memory for the result of `id` and its working memory.
    pub fn reserve(&mut self, scope: &Scope, id: DerivedId) -> Result<Ticket, CacheError> {
        let epoch = self.epoch(scope)?;
        let e = self.entries.get(&id).filter(|e| e.recipe.scope == *scope);
        let recipe = &e.ok_or(CacheError::Unknown(id))?.recipe;
        let bytes = recipe
            .output
            .reserved()
            .saturating_add(recipe.scratch_bytes);
        self.make_room(bytes)?;
        Ok(self.take(id, epoch, bytes))
    }

    /// The caller has made room for `bytes`.
    fn take(&mut self, id: DerivedId, epoch: u64, bytes: u64) -> Ticket {
        self.entries.get_mut(&id).expect("declared").tickets += 1;
        self.reserved += bytes;
        self.counters.peak_bytes = self.counters.peak_bytes.max(self.held_bytes());
        Ticket { id, epoch, bytes }
    }

    pub fn abandon(&mut self, ticket: Ticket) {
        self.reserved -= ticket.bytes;
        if let Some(e) = self.entries.get_mut(&ticket.id) {
            if self.scopes[&e.recipe.scope.tenant].1 == ticket.epoch {
                e.tickets -= 1;
            }
        }
    }

    /// Admits bytes that match their receipt, their declaration and any
    /// earlier result of the same recipe. The reservation ends in all cases.
    pub fn publish(
        &mut self,
        ticket: Ticket,
        bytes: Vec<u8>,
        digest: Digest,
        work: u64,
    ) -> Result<Output, CacheError> {
        let Ticket { id, epoch, .. } = ticket;
        self.abandon(ticket);
        let e = self.entries.get(&id).ok_or(CacheError::Unknown(id))?;
        // An entry can be declared again after its generation came back.
        if self.epoch(&e.recipe.scope)? != epoch {
            return Err(CacheError::StaleScope);
        }
        if !e.recipe.output.admits(bytes.len()) {
            return Err(CacheError::OutputSize { len: bytes.len() });
        }
        if Digest::of(&bytes) != digest {
            return Err(CacheError::Corrupt);
        }
        if let Some(expected) = e.digest.filter(|d| *d != digest) {
            return Err(CacheError::Differs {
                id,
                expected,
                found: digest,
            });
        }
        let e = self.entries.get_mut(&id).expect("found above");
        e.digest = Some(digest);
        e.work = work;
        Ok(self.install(id, bytes))
    }

    /// Verified bytes, within the reservation that has just ended.
    fn install(&mut self, id: DerivedId, bytes: Vec<u8>) -> Output {
        let key = self.payload_key(id).expect("a verified entry");
        let payload = self.payloads.entry(key).or_insert_with(|| Payload {
            bytes: Arc::new(bytes),
            owners: BTreeSet::new(),
            last_use: 0,
            floor: 0,
        });
        payload.owners.insert(id);
        self.counters.peak_bytes = self.counters.peak_bytes.max(self.held_bytes());
        self.touch(id)
    }

    fn touch(&mut self, id: DerivedId) -> Output {
        self.clock += 1;
        let key = self.payload_key(id).expect("a verified entry");
        let e = self.entries.get_mut(&id).expect("a verified entry");
        e.uses += 1;
        let p = self.payloads.get_mut(&key).expect("a payload in memory");
        p.last_use = self.clock;
        p.floor = self.floor;
        Arc::clone(&p.bytes)
    }

    /// A copy from memory or local storage. `None` means that it has to be
    /// computed. A damaged stored copy is dropped, never served.
    pub fn lookup(&mut self, scope: &Scope, id: DerivedId) -> Result<Option<Output>, CacheError> {
        self.epoch(scope)?;
        if !self
            .entries
            .get(&id)
            .is_some_and(|e| e.recipe.scope == *scope)
        {
            return Err(CacheError::Unknown(id));
        }
        if self.in_memory(id) {
            self.counters.hits += 1;
            return Ok(Some(self.touch(id)));
        }
        let Some(len) = self.stored_len(id) else {
            return Ok(None);
        };
        self.make_room(len)?;
        let key = self.payload_key(id).expect("a stored entry");
        let shelf = self.shelf.as_mut().expect("a stored entry");
        match shelf.get(&key) {
            Ok(bytes) => {
                self.counters.restored += 1;
                Ok(Some(self.install(id, bytes)))
            }
            Err(_) => {
                shelf.forget(|r| r.payload == key);
                self.counters.damaged += 1;
                Ok(None)
            }
        }
    }

    /// The exact state, from a copy or from the fewest rebuilds that the
    /// available copies allow. Fails explicitly otherwise.
    pub fn fetch(
        &mut self,
        scope: &Scope,
        id: DerivedId,
        source: &impl Rebuild,
    ) -> Result<Output, CacheError> {
        'copies: loop {
            if let Some(found) = self.lookup(scope, id)? {
                return Ok(found);
            }
            // Missing entries, by declaration order: dependencies first.
            let mut missing = BTreeMap::new();
            let mut stack = vec![id];
            while let Some(next) = stack.pop() {
                let e = &self.entries[&next];
                if missing.insert(e.order, next).is_none() {
                    let deps = e.recipe.deps.iter().copied();
                    stack.extend(deps.filter(|d| !self.available(*d)));
                }
            }
            let mut readers: BTreeMap<DerivedId, usize> = BTreeMap::new();
            for m in missing.values() {
                for d in &self.entries[m].recipe.deps {
                    *readers.entry(*d).or_default() += 1;
                }
            }
            // Inputs stay referenced, hence in memory, until their last use.
            let mut held: BTreeMap<DerivedId, Output> = BTreeMap::new();
            for d in readers.keys() {
                if self.in_memory(*d) {
                    held.insert(*d, self.touch(*d));
                }
            }
            for next in missing.into_values() {
                let deps = self.entries[&next].recipe.deps.clone();
                let output = if self.in_memory(next) {
                    // Rebuilt in the meantime for a recipe with equal bytes.
                    self.touch(next)
                } else {
                    for d in &deps {
                        if !held.contains_key(d) {
                            let Some(found) = self.lookup(scope, *d)? else {
                                // Its stored copy was damaged: plan again.
                                continue 'copies;
                            };
                            held.insert(*d, found);
                        }
                    }
                    let inputs: Vec<Output> = deps.iter().map(|d| Arc::clone(&held[d])).collect();
                    self.rebuild(scope, next, &inputs, source)?
                };
                for d in &deps {
                    let left = readers.get_mut(d).expect("counted above");
                    *left -= 1;
                    if *left == 0 {
                        held.remove(d);
                    }
                }
                if next == id {
                    return Ok(output);
                }
                held.insert(next, output);
            }
        }
    }

    fn rebuild(
        &mut self,
        scope: &Scope,
        id: DerivedId,
        inputs: &[Output],
        source: &impl Rebuild,
    ) -> Result<Output, CacheError> {
        let ticket = self.reserve(scope, id)?;
        // A panic must not keep the reservation.
        let built = catch_unwind(AssertUnwindSafe(|| source.rebuild(id, inputs)));
        let (bytes, work) = match built.unwrap_or(Err(Fault::Panicked)) {
            Ok(built) => built,
            Err(fault) => {
                self.abandon(ticket);
                return Err(CacheError::Rebuild(fault));
            }
        };
        let digest = Digest::of(&bytes);
        let output = self.publish(ticket, bytes, digest, work)?;
        self.counters.rebuilt += 1;
        self.counters.rebuilt_work = self.counters.rebuilt_work.saturating_add(work);
        Ok(output)
    }

    pub(super) fn available(&self, id: DerivedId) -> bool {
        self.in_memory(id) || self.stored_len(id).is_some()
    }
}
