//! Sparse, supervised gradient core for the SML model programme.
//!
//! Unlike an n-gram count bank, these are mutable, learned scalar weights.
//! The train-time master lives on disk as f32; a bounded LRU holds only routed
//! pages in RAM. The 4-bit export is an **evaluation candidate**, not proof
//! of mixed-precision 25B inference or of quantization-aware convergence.
//! Fixed direct hash routing is a bootstrap, NOT a trained MOR router.
use crate::{
    byte_factorization::ByteFactorization,
    elastic_ngram_paged_sha::{hex, Sha256},
};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const PAGE_PARAMETERS: usize = 1024;
pub const TOUCH_BYTES: usize = PAGE_PARAMETERS / 8;
pub mod weight_audit;
const FEATURES: usize = 17;
const SCALE: f64 = 4.0;
const VERSION: &str = "SML_SPARSE_GRADIENT_V1";
const VERSION_MSB_TREE: &str = "SML_SPARSE_GRADIENT_V2_MSB_TREE";

fn manifest_version(factorization: ByteFactorization) -> &'static str {
    match factorization {
        ByteFactorization::IndependentBits => VERSION,
        ByteFactorization::MsbTree => VERSION_MSB_TREE,
    }
}

/// Disk-backed capacity and resident-memory controls. The total capacity
/// is *not* the number of weights that were actually updated by training.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SparseConfig {
    pub pages: u64,
    pub max_cached_pages: usize,
    pub learning_rate: f32,
}

impl SparseConfig {
    pub fn validate(self) -> Result<Self> {
        if self.pages == 0 || self.max_cached_pages == 0 || self.max_cached_pages > 256 {
            return Err("invalid page count/cache ceiling".into());
        }
        if self
            .pages
            .checked_mul(PAGE_PARAMETERS as u64)
            .and_then(|n| n.checked_mul(4))
            .is_none()
        {
            return Err("master file length overflow".into());
        }
        if !self.learning_rate.is_finite()
            || !(0.0..=1.0).contains(&self.learning_rate)
            || self.learning_rate == 0.0
        {
            return Err("invalid SGD learning rate".into());
        }
        Ok(self)
    }

    pub fn total_parameters(self) -> u64 {
        self.pages * PAGE_PARAMETERS as u64
    }

    pub fn train_master_bytes(self) -> u64 {
        self.total_parameters() * 4
    }

    pub fn packed_q4_bytes(self) -> u64 {
        self.total_parameters() / 2
    }

    /// Upper bound for resident page payload, excluding Vec/OS metadata.
    pub fn resident_payload_bound(self) -> usize {
        self.max_cached_pages * (PAGE_PARAMETERS * 4 + TOUCH_BYTES)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SparseCounters {
    pub supervised_bits: u64,
    pub parameter_updates: u64,
    pub distinct_updated_parameters: u64,
    pub page_loads: u64,
    pub page_evictions: u64,
}

struct Resident {
    id: u64,
    master: Box<[f32; PAGE_PARAMETERS]>,
    touched: [u8; TOUCH_BYTES],
    dirty: bool,
    used: u64,
}

/// A routed training decision. The returned tape stays in CPU grouped order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RoutedTrainingDecision {
    pub page: u64,
    pub byte_position: usize,
    pub a: u8,
    pub b: u8,
    pub head: u16,
    pub label: bool,
}

/// Packed byte representation for the CUDA ABI. Integers are always little endian.
pub fn pack_resident_gpu_tape(
    tape: &[RoutedTrainingDecision],
    atlas_pages: u64,
) -> Result<(Vec<u8>, Vec<u8>)> {
    if tape.len() > 65_536 || atlas_pages == 0 || atlas_pages > u64::from(u32::MAX) {
        return Err("unsupported resident GPU tape geometry".into());
    }
    let mut events = Vec::with_capacity(tape.len() * 6);
    let mut spans = Vec::new();
    let mut begin = 0usize;
    while begin < tape.len() {
        let page = tape[begin].page;
        if page >= atlas_pages || (begin != 0 && tape[begin - 1].page >= page) {
            return Err("GPU page tapes out of order or out of range".into());
        }
        let mut end = begin;
        while end < tape.len() && tape[end].page == page {
            let item = tape[end];
            if item.head > 255 || (end > begin && tape[end - 1].byte_position > item.byte_position)
            {
                return Err("GPU page tape decisions out of range or out of order".into());
            }
            let offset = feature_slot(item.a, item.b, usize::from(item.head), 0) as u16;
            let sign_mask = u16::from(item.a) | (u16::from(item.b) << 8);
            events.extend_from_slice(&offset.to_le_bytes());
            events.extend_from_slice(&sign_mask.to_le_bytes());
            events.extend_from_slice(&[u8::from(item.label), 0]);
            end += 1;
        }
        spans.extend_from_slice(&(page as u32).to_le_bytes());
        spans.extend_from_slice(&(begin as u32).to_le_bytes());
        spans.extend_from_slice(&(end as u32).to_le_bytes());
        begin = end;
    }
    Ok((events, spans))
}

/// Train-time disk atlas. Only selected pages participate in a forward/backward
/// pass. No full model load, no unsafe mmap, no dense attention.
pub struct SparseGradientAtlas {
    config: SparseConfig,
    factorization: ByteFactorization,
    master: File,
    touches: File,
    cache: Vec<Resident>,
    tick: u64,
    counters: SparseCounters,
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn route(a: u8, b: u8, bit: usize, pages: u64) -> u64 {
    let address = (u64::from(a) << 16) | (u64::from(b) << 8) | bit as u64;
    mix(address ^ 0x534d4c2d47524144) % pages
}

fn feature_slot(a: u8, b: u8, bit: usize, feature: usize) -> usize {
    let address = (u64::from(a) << 16) | (u64::from(b) << 8) | bit as u64;
    let offset = (mix(address ^ 0xA11FEB1234) as usize) & (PAGE_PARAMETERS - 1);
    (offset + feature * 59) & (PAGE_PARAMETERS - 1)
}

fn feature_sign(a: u8, b: u8, feature: usize) -> f64 {
    match feature {
        0 => 1.0,
        1..=8 => {
            if (a >> (feature - 1)) & 1 != 0 {
                1.0
            } else {
                -1.0
            }
        }
        9..=16 => {
            if (b >> (feature - 9)) & 1 != 0 {
                1.0
            } else {
                -1.0
            }
        }
        _ => unreachable!("17 registered features"),
    }
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x.clamp(-16.0, 16.0)).exp())
}

/// `log2(sigmoid(x))` without forming `1 - p`: `-log2(1 + e^-x)` for
/// `x >= 0`, `(x - ln(1 + e^x)) / ln 2` otherwise.
fn log2_sigmoid(x: f64) -> f64 {
    let ln = if x >= 0.0 {
        -(-x).exp().ln_1p()
    } else {
        x - x.exp().ln_1p()
    };
    ln / std::f64::consts::LN_2
}

fn binary_loss_bits(probability: f64, target: bool) -> f64 {
    if target {
        -probability.log2()
    } else {
        -(1.0 - probability).log2()
    }
}

fn file_digest(file: &mut File) -> Result<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::default();
    let mut chunk = [0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        hash.update(&chunk[..count]);
    }
    Ok(hex(&hash.finish()))
}

impl SparseGradientAtlas {
    /// Creates real train-time master and exact touched-bit files.
    /// File length is allocated logically: filesystem free-space/residency
    /// must be independently checked before large physical training.
    ///
    /// Uses the historical [`ByteFactorization::IndependentBits`] heads.
    pub fn create(root: &Path, config: SparseConfig) -> Result<Self> {
        Self::create_with_factorization(root, config, ByteFactorization::IndependentBits)
    }

    /// Like [`Self::create`], with an explicit next-byte factorization. The
    /// snapshot version records it, so a reopened atlas keeps its semantics.
    pub fn create_with_factorization(
        root: &Path,
        config: SparseConfig,
        factorization: ByteFactorization,
    ) -> Result<Self> {
        let config = config.validate()?;
        fs::create_dir(root)?;
        let master = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(root.join("master.f32"))?;
        let touches = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(root.join("touched.bit"))?;
        master.set_len(config.train_master_bytes())?;
        touches.set_len(config.pages * TOUCH_BYTES as u64)?;
        Ok(Self {
            config,
            factorization,
            master,
            touches,
            cache: Vec::new(),
            tick: 0,
            counters: SparseCounters::default(),
        })
    }

    /// Seal a successful resident-backend export in an entirely new directory.
    /// The caller must pass the complete device readback and verified counters,
    /// never a partially filled buffer. No existing checkpoint is overwritten.
    pub fn create_from_resident_export(
        root: &Path,
        config: SparseConfig,
        factorization: ByteFactorization,
        master: &[u8],
        touched: &[u8],
        counters: SparseCounters,
    ) -> Result<Self> {
        config.validate()?;
        if master.len() as u64 != config.train_master_bytes()
            || touched.len() as u64 != config.pages * TOUCH_BYTES as u64
            || counters.supervised_bits.checked_mul(FEATURES as u64)
                != Some(counters.parameter_updates)
            || counters.distinct_updated_parameters > counters.parameter_updates
            || touched
                .iter()
                .map(|b| u64::from(b.count_ones()))
                .sum::<u64>()
                != counters.distinct_updated_parameters
            || master.chunks_exact(4).any(|p| {
                let w = f32::from_le_bytes(p.try_into().expect("fixed f32 slice"));
                !(-4.0..=4.0).contains(&w)
            })
        {
            return Err("invalid resident export dimensions, numerics or counters".into());
        }
        let mut atlas = Self::create_with_factorization(root, config, factorization)?;
        atlas.master.write_all(master)?;
        atlas.touches.write_all(touched)?;
        atlas.counters = counters;
        atlas.checkpoint(root)?;
        Ok(atlas)
    }

    pub fn reopen(root: &Path, config: SparseConfig) -> Result<Self> {
        let config = config.validate()?;
        let dir = fs::symlink_metadata(root)?;
        if !dir.is_dir() || dir.file_type().is_symlink() {
            return Err("snapshot directory must not be symlink".into());
        }
        let mut master = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join("master.f32"))?;
        let mut touches = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join("touched.bit"))?;
        if master.metadata()?.len() != config.train_master_bytes()
            || touches.metadata()?.len() != config.pages * TOUCH_BYTES as u64
        {
            return Err("wrong model file dimensions".into());
        }
        let manifest = fs::read_to_string(root.join("snapshot.tsv"))?;
        let fields: Vec<_> = manifest.trim_end().split('\t').collect();
        let factorization = match fields.first() {
            Some(&VERSION) => ByteFactorization::IndependentBits,
            Some(&VERSION_MSB_TREE) => ByteFactorization::MsbTree,
            _ => return Err("unknown sparse gradient snapshot version".into()),
        };
        if fields.len() != 10
            || fields[1].parse::<u64>()? != config.pages
            || fields[2].parse::<usize>()? != config.max_cached_pages
            || fields[3].parse::<u32>()? != config.learning_rate.to_bits()
            || fields[8] != file_digest(&mut master)?
            || fields[9] != file_digest(&mut touches)?
        {
            return Err("snapshot signature/configuration mismatch".into());
        }
        let counters = SparseCounters {
            supervised_bits: fields[4].parse()?,
            parameter_updates: fields[5].parse()?,
            distinct_updated_parameters: fields[6].parse()?,
            page_loads: fields[7].parse()?,
            // only cache load and update counts are persisted; evictions restart.
            page_evictions: 0,
        };
        if counters.distinct_updated_parameters > config.total_parameters()
            || counters.parameter_updates < counters.distinct_updated_parameters
        {
            return Err("corrupt update accounting".into());
        }
        Ok(Self {
            config,
            factorization,
            master,
            touches,
            cache: Vec::new(),
            tick: 0,
            counters,
        })
    }

    fn flush_at(&mut self, index: usize) -> Result<()> {
        if !self.cache[index].dirty {
            return Ok(());
        }
        let page = &mut self.cache[index];
        self.master
            .seek(SeekFrom::Start(page.id * (PAGE_PARAMETERS as u64 * 4)))?;
        let mut buf = [0u8; PAGE_PARAMETERS * 4];
        for (slot, weight) in page.master.iter().enumerate() {
            if !weight.is_finite() {
                return Err("nonfinite master weight".into());
            }
            buf[slot * 4..slot * 4 + 4].copy_from_slice(&weight.to_le_bytes());
        }
        self.master.write_all(&buf)?;
        self.touches
            .seek(SeekFrom::Start(page.id * TOUCH_BYTES as u64))?;
        self.touches.write_all(&page.touched)?;
        page.dirty = false;
        Ok(())
    }

    fn cached(&mut self, id: u64) -> Result<usize> {
        self.tick = self.tick.checked_add(1).ok_or("LRU tick overflow")?;
        if let Some(index) = self.cache.iter().position(|page| page.id == id) {
            self.cache[index].used = self.tick;
            return Ok(index);
        }
        if self.cache.len() == self.config.max_cached_pages {
            let victim = self
                .cache
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.used)
                .map(|(i, _)| i)
                .ok_or("missing resident page")?;
            self.flush_at(victim)?;
            self.cache.swap_remove(victim);
            self.counters.page_evictions = self
                .counters
                .page_evictions
                .checked_add(1)
                .ok_or("eviction counter overflow")?;
        }
        self.master
            .seek(SeekFrom::Start(id * PAGE_PARAMETERS as u64 * 4))?;
        let mut bytes = [0u8; PAGE_PARAMETERS * 4];
        self.master.read_exact(&mut bytes)?;
        let mut values = Box::new([0f32; PAGE_PARAMETERS]);
        for (index, dest) in values.iter_mut().enumerate() {
            *dest = f32::from_le_bytes(bytes[4 * index..4 * index + 4].try_into()?);
            if !dest.is_finite() {
                return Err("nonfinite restored weight".into());
            }
        }
        let mut touched = [0u8; TOUCH_BYTES];
        self.touches
            .seek(SeekFrom::Start(id * TOUCH_BYTES as u64))?;
        self.touches.read_exact(&mut touched)?;
        self.cache.push(Resident {
            id,
            master: values,
            touched,
            dirty: false,
            used: self.tick,
        });
        self.counters.page_loads = self
            .counters
            .page_loads
            .checked_add(1)
            .ok_or("page load counter overflow")?;
        Ok(self.cache.len() - 1)
    }

    fn bit_probability(&mut self, a: u8, b: u8, bit: usize) -> Result<(usize, f64)> {
        if !self.factorization.is_head(bit) {
            return Err("output head outside the atlas factorization".into());
        }
        let page = self.cached(route(a, b, bit, self.config.pages))?;
        let mut score = 0.0f64;
        for feature in 0..FEATURES {
            let index = feature_slot(a, b, bit, feature);
            score += f64::from(self.cache[page].master[index]) * feature_sign(a, b, feature);
        }
        Ok((page, sigmoid(score / SCALE)))
    }

    /// Finite mixture-of-experts primitive: predict from an explicit sparse
    /// expert page rather than the legacy immutable hash route. The caller
    /// owns the learnt router and must use the SAME page pair on evaluation.
    pub fn probability_on_page(&mut self, page_id: u64, a: u8, b: u8, bit: usize) -> Result<f64> {
        if page_id >= self.config.pages || !self.factorization.is_head(bit) {
            return Err("invalid learned expert page / output bit".into());
        }
        let page = self.cached(page_id)?;
        let mut score = 0f64;
        for feature in 0..FEATURES {
            let slot = feature_slot(a, b, bit, feature);
            score += f64::from(self.cache[page].master[slot]) * feature_sign(a, b, feature);
        }
        Ok(sigmoid(score / SCALE))
    }

    /// Apply an externally computed exact d(loss_nats)/d(expert_raw_score).
    /// Used by a differentiable two-expert MOR gate. The separate head counts
    /// one supervised target; these atlas counters count expert updates.
    pub fn apply_expert_gradient(
        &mut self,
        page_id: u64,
        a: u8,
        b: u8,
        bit: usize,
        derivative: f64,
    ) -> Result<()> {
        if page_id >= self.config.pages
            || !self.factorization.is_head(bit)
            || !derivative.is_finite()
            || derivative.abs() > 32.0
        {
            return Err("invalid expert gradient or address".into());
        }
        let page = self.cached(page_id)?;
        let eta = f64::from(self.config.learning_rate);
        for feature in 0..FEATURES {
            let slot = feature_slot(a, b, bit, feature);
            let before = self.cache[page].master[slot];
            let after = (f64::from(before) - eta * derivative * feature_sign(a, b, feature))
                .clamp(-4.0, 4.0) as f32;
            if !after.is_finite() {
                return Err("nonfinite expert update".into());
            }
            self.cache[page].master[slot] = after;
            let index = slot / 8;
            let mask = 1u8 << (slot % 8);
            if self.cache[page].touched[index] & mask == 0 {
                self.cache[page].touched[index] |= mask;
                self.counters.distinct_updated_parameters = self
                    .counters
                    .distinct_updated_parameters
                    .checked_add(1)
                    .ok_or("first-touch overflow")?;
            }
            self.counters.parameter_updates = self
                .counters
                .parameter_updates
                .checked_add(1)
                .ok_or("expert update count overflow")?;
        }
        self.cache[page].dirty = true;
        self.counters.supervised_bits = self
            .counters
            .supervised_bits
            .checked_add(1)
            .ok_or("expert exposure overflow")?;
        Ok(())
    }

    /// Online logistic cross-entropy, *actual gradient updates* of selected
    /// master scalars, with the exact first-touch bitmap persisted on disk.
    pub fn train_bit(&mut self, a: u8, b: u8, bit: usize, label: bool) -> Result<f64> {
        let (page, p) = self.bit_probability(a, b, bit)?;
        let loss = binary_loss_bits(p, label);
        let derivative = (p - f64::from(u8::from(label))) / SCALE;
        let eta = f64::from(self.config.learning_rate);
        for feature in 0..FEATURES {
            let index = feature_slot(a, b, bit, feature);
            let step = eta * derivative * feature_sign(a, b, feature);
            let before = self.cache[page].master[index];
            let after = (f64::from(before) - step).clamp(-4.0, 4.0) as f32;
            if !after.is_finite() {
                return Err("nonfinite gradient update".into());
            }
            self.cache[page].master[index] = after;
            let byte = index / 8;
            let mask = 1u8 << (index % 8);
            if self.cache[page].touched[byte] & mask == 0 {
                self.cache[page].touched[byte] |= mask;
                self.counters.distinct_updated_parameters = self
                    .counters
                    .distinct_updated_parameters
                    .checked_add(1)
                    .ok_or("unique touch overflow")?;
            }
            self.counters.parameter_updates = self
                .counters
                .parameter_updates
                .checked_add(1)
                .ok_or("update count overflow")?;
        }
        self.cache[page].dirty = true;
        self.counters.supervised_bits = self
            .counters
            .supervised_bits
            .checked_add(1)
            .ok_or("supervised count overflow")?;
        Ok(loss)
    }

    pub fn train_document(&mut self, document: &[u8]) -> Result<(f64, u64)> {
        let mut loss = 0.0;
        let mut predicted_bytes = 0u64;
        for window in document.windows(3) {
            for (head, label) in self.factorization.decisions(window[2]) {
                loss += self.train_bit(window[0], window[1], head, label)?;
            }
            predicted_bytes = predicted_bytes
                .checked_add(1)
                .ok_or("document event overflow")?;
        }
        if !loss.is_finite() {
            return Err("nonfinite training loss".into());
        }
        Ok((loss, predicted_bytes))
    }

    /// Materialize one bounded tape for an out-of-line accelerator. This
    /// does not load or mutate any weights.
    pub fn routed_training_tape(
        &self,
        document: &[u8],
        begin: usize,
        end: usize,
    ) -> Result<Vec<RoutedTrainingDecision>> {
        if begin > end || end > document.len().saturating_sub(2) || end - begin > 8192 {
            return Err("invalid routed training tape bounds".into());
        }
        let mut scheduled = Vec::with_capacity((end - begin) * 8);
        for position in begin..end {
            let a = document[position];
            let b = document[position + 1];
            for (head, label) in self.factorization.decisions(document[position + 2]) {
                scheduled.push(RoutedTrainingDecision {
                    page: route(a, b, head, self.config.pages),
                    byte_position: position,
                    a,
                    b,
                    head: head
                        .try_into()
                        .map_err(|_| "training head does not fit u16")?,
                    label,
                });
            }
        }
        scheduled.sort_by_key(|event| event.page);
        Ok(scheduled)
    }

    /// Deterministic bounded block-shuffled SGD. Groups each consecutive
    /// block of token prediction positions by routed page to avoid one
    /// physical page fault per bit. Stable sorting preserves temporal
    /// order *within* each page; different pages are independent weights.
    ///
    /// The result is mathematically identical to sequential train_document
    /// when there are no shared weights across different pages. No data
    /// outside the current document influences the prediction context.
    pub fn train_document_grouped(
        &mut self,
        document: &[u8],
        batch_bytes: usize,
    ) -> Result<(f64, u64)> {
        if !(1..=8192).contains(&batch_bytes) {
            return Err("invalid page batch window (1..=8192 prediction bytes)".into());
        }
        let predicted = document.len().saturating_sub(2);
        let mut loss = 0f64;
        for begin in (0..predicted).step_by(batch_bytes) {
            let end = (begin + batch_bytes).min(predicted);
            for event in self.routed_training_tape(document, begin, end)? {
                loss += self.train_bit(event.a, event.b, usize::from(event.head), event.label)?;
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite grouped training loss".into());
        }
        Ok((loss, predicted as u64))
    }

    /// Teacher-forced next-byte training restricted to assistant targets.
    /// The whole preceding user/role prefix is visible as context, but no
    /// gradient is ever applied to a prompt byte. Context is STILL only two
    /// bytes: this is a bounded pilot, not a conversational model.
    pub fn train_assistant_bytes(
        &mut self,
        document: &[u8],
        answer_start: usize,
        batch_bytes: usize,
    ) -> Result<(f64, u64)> {
        if answer_start < 2 || answer_start >= document.len() || !(1..=8192).contains(&batch_bytes)
        {
            return Err("invalid assistant target window".into());
        }
        let mut loss = 0.0;
        for start in (answer_start..document.len()).step_by(batch_bytes) {
            let end = (start + batch_bytes).min(document.len());
            let mut routed = Vec::with_capacity((end - start) * 8);
            for target in start..end {
                for (head, label) in self.factorization.decisions(document[target]) {
                    routed.push((
                        route(
                            document[target - 2],
                            document[target - 1],
                            head,
                            self.config.pages,
                        ),
                        target,
                        head,
                        label,
                    ));
                }
            }
            routed.sort_by_key(|entry| entry.0);
            for (_, target, head, label) in routed {
                loss += self.train_bit(document[target - 2], document[target - 1], head, label)?;
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite assistant training loss".into());
        }
        Ok((loss, (document.len() - answer_start) as u64))
    }

    /// Separate frozen-weight DEV scoring on assistant targets only.
    /// Does not update weights, gradients or training counters.
    pub fn evaluate_assistant_bytes(
        &mut self,
        document: &[u8],
        answer_start: usize,
        batch_bytes: usize,
    ) -> Result<(f64, u64)> {
        if answer_start < 2 || answer_start >= document.len() || !(1..=8192).contains(&batch_bytes)
        {
            return Err("invalid assistant evaluation window".into());
        }
        let mut loss = 0.0;
        for start in (answer_start..document.len()).step_by(batch_bytes) {
            let end = (start + batch_bytes).min(document.len());
            let mut routed = Vec::with_capacity((end - start) * 8);
            for target in start..end {
                for (head, label) in self.factorization.decisions(document[target]) {
                    routed.push((
                        route(
                            document[target - 2],
                            document[target - 1],
                            head,
                            self.config.pages,
                        ),
                        target,
                        head,
                        label,
                    ));
                }
            }
            routed.sort_by_key(|entry| entry.0);
            for (_, target, head, label) in routed {
                let (_, p) =
                    self.bit_probability(document[target - 2], document[target - 1], head)?;
                loss += binary_loss_bits(p, label);
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite assistant DEV loss".into());
        }
        Ok((loss, (document.len() - answer_start) as u64))
    }

    pub fn evaluate_document(&mut self, document: &[u8]) -> Result<(f64, u64)> {
        let mut loss = 0.0;
        let mut predicted_bytes = 0u64;
        for window in document.windows(3) {
            for (head, label) in self.factorization.decisions(window[2]) {
                let (_, p) = self.bit_probability(window[0], window[1], head)?;
                loss += binary_loss_bits(p, label);
            }
            predicted_bytes = predicted_bytes
                .checked_add(1)
                .ok_or("document event overflow")?;
        }
        if !loss.is_finite() {
            return Err("nonfinite DEV loss".into());
        }
        Ok((loss, predicted_bytes))
    }

    /// Exact held-out prediction with page-local data access. Unlike SGD,
    /// score order is immaterial because weights are immutable in this method.
    pub fn evaluate_document_grouped(
        &mut self,
        document: &[u8],
        batch_bytes: usize,
    ) -> Result<(f64, u64)> {
        if !(1..=8192).contains(&batch_bytes) {
            return Err("invalid held-out page batch window".into());
        }
        let predicted = document.len().saturating_sub(2);
        let mut loss = 0f64;
        for begin in (0..predicted).step_by(batch_bytes) {
            let end = (begin + batch_bytes).min(predicted);
            let mut scheduled = Vec::with_capacity((end - begin) * 8);
            for position in begin..end {
                for (head, label) in self.factorization.decisions(document[position + 2]) {
                    scheduled.push((
                        route(
                            document[position],
                            document[position + 1],
                            head,
                            self.config.pages,
                        ),
                        position,
                        head,
                        label,
                    ));
                }
            }
            scheduled.sort_by_key(|entry| entry.0);
            for (_, pos, head, label) in scheduled {
                let (_, p) = self.bit_probability(document[pos], document[pos + 1], head)?;
                loss += binary_loss_bits(p, label);
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite grouped DEV loss".into());
        }
        Ok((loss, predicted as u64))
    }

    #[must_use]
    pub fn counters(&self) -> SparseCounters {
        self.counters
    }

    #[must_use]
    pub fn config(&self) -> SparseConfig {
        self.config
    }

    #[must_use]
    pub fn factorization(&self) -> ByteFactorization {
        self.factorization
    }

    pub fn flush(&mut self) -> Result<()> {
        for index in 0..self.cache.len() {
            self.flush_at(index)?;
        }
        self.master.sync_all()?;
        self.touches.sync_all()?;
        Ok(())
    }

    /// Fail-closed resumable snapshot. Interrupted writes invalidate the prior
    /// checkpoint by digest, rather than silently resuming inconsistent weights.
    pub fn checkpoint(&mut self, root: &Path) -> Result<()> {
        self.flush()?;
        let master_sha = file_digest(&mut self.master)?;
        let touches_sha = file_digest(&mut self.touches)?;
        let manifest = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{master_sha}\t{touches_sha}\n",
            manifest_version(self.factorization),
            self.config.pages,
            self.config.max_cached_pages,
            self.config.learning_rate.to_bits(),
            self.counters.supervised_bits,
            self.counters.parameter_updates,
            self.counters.distinct_updated_parameters,
            self.counters.page_loads
        );
        let tmp = root.join("snapshot.tsv.tmp");
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(manifest.as_bytes())?;
        file.sync_all()?;
        fs::rename(tmp, root.join("snapshot.tsv"))?;
        File::open(root)?.sync_all()?;
        Ok(())
    }

    /// 4-bit signed hard weights; no trained-fraction inflation, no hidden
    /// float master included in inference payload. Quantization error MUST be
    /// measured on independent DEV before claiming an inference candidate.
    pub fn export_q4(&mut self, output: &Path) -> Result<()> {
        self.flush()?;
        self.master.seek(SeekFrom::Start(0))?;
        let mut packed = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?;
        let mut buf = [0u8; PAGE_PARAMETERS * 4];
        for _ in 0..self.config.pages {
            self.master.read_exact(&mut buf)?;
            let mut encoded = [0u8; PAGE_PARAMETERS / 2];
            for (i, item) in encoded.iter_mut().enumerate() {
                let a = f32::from_le_bytes(buf[8 * i..8 * i + 4].try_into()?);
                let b = f32::from_le_bytes(buf[8 * i + 4..8 * i + 8].try_into()?);
                if !a.is_finite() || !b.is_finite() {
                    return Err("cannot quantize nonfinite master".into());
                }
                let qa = (a * 2.0).round().clamp(-8.0, 7.0) as i8;
                let qb = (b * 2.0).round().clamp(-8.0, 7.0) as i8;
                *item = (qa as u8 & 0xf) | ((qb as u8 & 0xf) << 4);
            }
            packed.write_all(&encoded)?;
        }
        packed.sync_all()?;
        Ok(())
    }
}

/// Read-only 4-bit inference atlas. No f32 masters are loaded, no weights are
/// changed, and the page cache contains only bounded 512-byte Q4 pages.
/// Q4 loss is explicitly measured rather than inferred from master loss.
pub struct QuantizedSparseAtlas {
    config: SparseConfig,
    factorization: ByteFactorization,
    packed: File,
    cache: Vec<QuantizedPage>,
    tick: u64,
    page_loads: u64,
}

struct QuantizedPage {
    id: u64,
    nibble_bytes: [u8; PAGE_PARAMETERS / 2],
    used: u64,
}

/// Deterministic maximum-probability next byte under one frozen Q4 atlas.
/// This is a two-byte-context research decoder, not a trained SML-25B model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Q4NextBytePrediction {
    pub byte: u8,
    /// Log2 probability assigned to the selected byte by the atlas.
    pub log2_probability: f64,
    /// Eight independent-bit heads or 255 MSB-tree internal heads evaluated.
    pub evaluated_heads: u16,
    /// Q4 pages loaded from disk for this prediction (cache-sensitive).
    pub page_loads: u64,
}

impl QuantizedSparseAtlas {
    /// Opens an export of an [`ByteFactorization::IndependentBits`] atlas.
    pub fn open(path: &Path, config: SparseConfig) -> Result<Self> {
        Self::open_with_factorization(path, config, ByteFactorization::IndependentBits)
    }

    /// The raw Q4 file carries no header: `factorization` must equal
    /// `SparseGradientAtlas::factorization()` of the exported atlas.
    pub fn open_with_factorization(
        path: &Path,
        config: SparseConfig,
        factorization: ByteFactorization,
    ) -> Result<Self> {
        let config = config.validate()?;
        let info = fs::symlink_metadata(path)?;
        if !info.is_file()
            || info.file_type().is_symlink()
            || info.len() != config.packed_q4_bytes()
        {
            return Err("Q4 file must have exact model dimensions".into());
        }
        let packed = File::open(path)?;
        Ok(Self {
            config,
            factorization,
            packed,
            cache: Vec::new(),
            tick: 0,
            page_loads: 0,
        })
    }

    fn load(&mut self, id: u64) -> Result<usize> {
        if id >= self.config.pages {
            return Err("Q4 page outside model atlas".into());
        }
        self.tick = self.tick.checked_add(1).ok_or("Q4 LRU overflow")?;
        if let Some(index) = self.cache.iter().position(|p| p.id == id) {
            self.cache[index].used = self.tick;
            return Ok(index);
        }
        if self.cache.len() == self.config.max_cached_pages {
            let old = self
                .cache
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.used)
                .map(|(idx, _)| idx)
                .ok_or("Q4 cache eviction without resident")?;
            self.cache.swap_remove(old);
        }
        let mut bytes = [0u8; PAGE_PARAMETERS / 2];
        self.packed
            .seek(SeekFrom::Start(id * (PAGE_PARAMETERS / 2) as u64))?;
        self.packed.read_exact(&mut bytes)?;
        self.cache.push(QuantizedPage {
            id,
            nibble_bytes: bytes,
            used: self.tick,
        });
        self.page_loads = self.page_loads.checked_add(1).ok_or("Q4 load overflow")?;
        Ok(self.cache.len() - 1)
    }

    pub fn probability(&mut self, a: u8, b: u8, bit: usize) -> Result<f64> {
        Ok(sigmoid(self.head_score(a, b, bit)?))
    }

    /// Unclamped head logit `sum / SCALE`; [`Self::probability`] applies
    /// the logistic (with its clamp) to exactly this value, so its output
    /// is bitwise unchanged by this split.
    fn head_score(&mut self, a: u8, b: u8, bit: usize) -> Result<f64> {
        if !self.factorization.is_head(bit) {
            return Err("invalid output head".into());
        }
        let page_id = route(a, b, bit, self.config.pages);
        let index = self.load(page_id)?;
        let mut sum = 0f64;
        for feature in 0..FEATURES {
            let slot = feature_slot(a, b, bit, feature);
            let encoded = self.cache[index].nibble_bytes[slot / 2];
            let nibble = if slot % 2 == 0 {
                encoded & 15
            } else {
                encoded >> 4
            };
            let signed = if nibble >= 8 {
                nibble as i8 - 16
            } else {
                nibble as i8
            };
            sum += (f64::from(signed) / 2.0) * feature_sign(a, b, feature);
        }
        Ok(sum / SCALE)
    }

    /// Decode the exact MAP byte under the *existing* fixed two-byte-context Q4
    /// predictor. Every MSB tree head is evaluated once before comparing all
    /// 256 complete byte paths: choosing each bit greedily would not generally
    /// maximize the probability of the whole byte.
    ///
    /// This reuses trained Q4 probabilities and does not learn a new router,
    /// add recurrent state, or establish language-model quality. It performs
    /// up to 255 routed page lookups per byte, which must be measured physically.
    ///
    /// Byte scores come from [`Self::next_byte_log2_distribution`], which is
    /// tie-exact: bytes with equal model probability (equal factor
    /// multisets, common because Q4 logits are multiples of 1/8) get
    /// bitwise-equal scores, so the lowest-byte rule really applies.
    pub fn predict_next_byte(&mut self, a: u8, b: u8) -> Result<Q4NextBytePrediction> {
        let page_loads_before = self.page_loads;
        let heads = (0..256)
            .filter(|&head| self.factorization.is_head(head))
            .count() as u16;
        let scores = self.next_byte_log2_distribution(a, b)?;
        let mut best_byte = 0_u8;
        let mut best_score = f64::NEG_INFINITY;
        for (byte, &score) in scores.iter().enumerate() {
            // Explicit lowest-byte tie break; no arbitrary output on equal scores.
            if score > best_score {
                best_score = score;
                best_byte = byte as u8;
            }
        }
        if !best_score.is_finite() {
            return Err("nonfinite Q4 byte prediction".into());
        }
        Ok(Q4NextBytePrediction {
            byte: best_byte,
            log2_probability: best_score,
            evaluated_heads: heads,
            page_loads: self.page_loads - page_loads_before,
        })
    }

    /// Full next-byte distribution as 256 log2 probabilities, indexed by
    /// byte, under the frozen Q4 weights (#1014), for both factorizations.
    /// The probability of a byte is the product of the eight
    /// [`ByteFactorization::decisions`] factors and `sum(2^score) = 1` up to
    /// rounding (about 1e-15). Each factor is `log2 sigmoid(+-z)` of the
    /// clamped head logit (no `1 - p` cancellation) and the eight factors
    /// are summed in ascending order, so bytes with equal model probability
    /// get bitwise-equal scores.
    ///
    /// Its argmax (lowest byte on ties) is [`Self::predict_next_byte`].
    pub fn next_byte_log2_distribution(&mut self, a: u8, b: u8) -> Result<[f64; 256]> {
        let mut logits = [0.0_f64; 256];
        for (head, value) in logits.iter_mut().enumerate() {
            if self.factorization.is_head(head) {
                *value = self.head_score(a, b, head)?.clamp(-16.0, 16.0);
            }
        }
        let mut scores = [0.0_f64; 256];
        for (byte, score) in scores.iter_mut().enumerate() {
            let mut factors = [0.0_f64; 8];
            for (factor, (head, value)) in factors
                .iter_mut()
                .zip(self.factorization.decisions(byte as u8))
            {
                let z = logits[head];
                *factor = log2_sigmoid(if value { z } else { -z });
            }
            factors.sort_by(f64::total_cmp);
            *score = factors.iter().sum();
            if !score.is_finite() {
                return Err("nonfinite Q4 byte score".into());
            }
        }
        Ok(scores)
    }

    /// Full next-byte distribution as 256 linear probabilities
    /// (`2^score` of [`Self::next_byte_log2_distribution`]).
    pub fn next_byte_distribution(&mut self, a: u8, b: u8) -> Result<[f64; 256]> {
        let mut out = self.next_byte_log2_distribution(a, b)?;
        for value in &mut out {
            *value = value.exp2();
        }
        Ok(out)
    }

    pub fn evaluate_document(&mut self, document: &[u8]) -> Result<(f64, u64)> {
        let mut loss = 0f64;
        for window in document.windows(3) {
            for (head, label) in self.factorization.decisions(window[2]) {
                let p = self.probability(window[0], window[1], head)?;
                loss += binary_loss_bits(p, label);
            }
        }
        if !loss.is_finite() {
            return Err("Q4 inference loss is nonfinite".into());
        }
        Ok((loss, document.len().saturating_sub(2) as u64))
    }

    pub fn evaluate_document_grouped(
        &mut self,
        document: &[u8],
        batch_bytes: usize,
    ) -> Result<(f64, u64)> {
        if !(1..=8192).contains(&batch_bytes) {
            return Err("invalid Q4 evaluation batch window".into());
        }
        let predicted = document.len().saturating_sub(2);
        let mut loss = 0f64;
        for begin in (0..predicted).step_by(batch_bytes) {
            let end = (begin + batch_bytes).min(predicted);
            let mut scheduled = Vec::with_capacity((end - begin) * 8);
            for position in begin..end {
                for (head, label) in self.factorization.decisions(document[position + 2]) {
                    scheduled.push((
                        route(
                            document[position],
                            document[position + 1],
                            head,
                            self.config.pages,
                        ),
                        position,
                        head,
                        label,
                    ));
                }
            }
            scheduled.sort_by_key(|entry| entry.0);
            for (_, pos, head, label) in scheduled {
                let probability = self.probability(document[pos], document[pos + 1], head)?;
                loss += binary_loss_bits(probability, label);
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite grouped Q4 loss".into());
        }
        Ok((loss, predicted as u64))
    }

    pub fn resident_bytes_upper_bound(&self) -> usize {
        self.config.max_cached_pages * (PAGE_PARAMETERS / 2)
    }

    pub fn page_loads(&self) -> u64 {
        self.page_loads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp(label: &str) -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("sml-learn-{label}-{}-{nonce}", std::process::id()))
    }

    fn cfg(pages: u64, resident: usize) -> SparseConfig {
        SparseConfig {
            pages,
            max_cached_pages: resident,
            learning_rate: 0.3,
        }
    }

    #[test]
    fn supervision_improves_a_real_logloss_and_updates_real_weights() {
        let dir = temp("fit");
        let mut m = SparseGradientAtlas::create(&dir, cfg(32, 2)).unwrap();
        let example = vec![b'A'; 256];
        let (before, n) = m.evaluate_document(&example).unwrap();
        assert!((before / n as f64 - 8.0).abs() < 1e-10);
        for _ in 0..3 {
            m.train_document(&example).unwrap();
        }
        let (after, count) = m.evaluate_document(&example).unwrap();
        assert_eq!(n, count);
        assert!(after < before * 0.7, "before {before} after {after}");
        assert!(m.counters().distinct_updated_parameters > 0);
        assert!(m.counters().distinct_updated_parameters <= m.config().total_parameters());
        assert!(m.counters().parameter_updates > m.counters().distinct_updated_parameters);
        assert_eq!(m.counters().supervised_bits, 3 * (256 - 2) * 8);
        m.checkpoint(&dir).unwrap();
        let mut reopened = SparseGradientAtlas::reopen(&dir, cfg(32, 2)).unwrap();
        let (resumed, _) = reopened.evaluate_document(&example).unwrap();
        assert!((resumed - after).abs() < 1e-9);
        assert_eq!(
            m.counters().distinct_updated_parameters,
            reopened.counters().distinct_updated_parameters
        );
        reopened.export_q4(&dir.join("weights.q4")).unwrap();
        assert_eq!(
            fs::metadata(dir.join("weights.q4")).unwrap().len(),
            32 * 512
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_routed_pages_learn_and_caches_are_bounded() {
        let dir = temp("evict");
        let mut m = SparseGradientAtlas::create(&dir, cfg(4096, 1)).unwrap();
        assert_eq!(m.config().total_parameters(), 4_194_304);
        assert_eq!(m.config().packed_q4_bytes(), 2_097_152);
        for n in 0u16..120u16 {
            m.train_bit(n as u8, (n * 3) as u8, (n as usize) % 8, n % 2 == 0)
                .unwrap();
        }
        assert!(m.counters().page_evictions > 0);
        assert!(m.cache.len() <= 1);
        assert!(m.counters().distinct_updated_parameters <= 17 * 120);
        m.checkpoint(&dir).unwrap();
        let mut other = SparseGradientAtlas::reopen(&dir, cfg(4096, 1)).unwrap();
        other.train_bit(7, 16, 2, true).unwrap();
        assert_eq!(other.counters().supervised_bits, 121);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checksum_and_config_mismatch_fail_closed() {
        let dir = temp("corrupt");
        let mut m = SparseGradientAtlas::create(&dir, cfg(4, 1)).unwrap();
        m.train_bit(2, 3, 1, true).unwrap();
        m.checkpoint(&dir).unwrap();
        assert!(SparseGradientAtlas::reopen(&dir, cfg(8, 1)).is_err());
        assert!(SparseGradientAtlas::reopen(&dir, cfg(4, 2)).is_err());
        let mut weights = OpenOptions::new()
            .write(true)
            .open(dir.join("master.f32"))
            .unwrap();
        weights.seek(SeekFrom::Start(0)).unwrap();
        weights.write_all(&[255; 4]).unwrap();
        weights.sync_all().unwrap();
        assert!(SparseGradientAtlas::reopen(&dir, cfg(4, 1)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resident_gpu_tape_wire_keeps_unique_pages_and_orders() {
        let e = RoutedTrainingDecision {
            page: 1,
            byte_position: 3,
            a: 128,
            b: 3,
            head: 2,
            label: true,
        };
        let f = RoutedTrainingDecision { page: 3, ..e };
        let (events, spans) = pack_resident_gpu_tape(&[e, e, f], 4).unwrap();
        assert_eq!(events.len(), 18);
        assert_eq!(
            &events[..2],
            &(feature_slot(128, 3, 2, 0) as u16).to_le_bytes()
        );
        assert_eq!(&events[2..6], &[128, 3, 1, 0]);
        let span_words: Vec<_> = spans
            .chunks_exact(4)
            .map(|p| u32::from_le_bytes(p.try_into().unwrap()))
            .collect();
        assert_eq!(span_words, vec![1, 0, 2, 3, 2, 3]);
        assert!(pack_resident_gpu_tape(&[e, f, e], 4).is_err());
        let earlier = RoutedTrainingDecision {
            byte_position: 2,
            ..e
        };
        assert!(pack_resident_gpu_tape(&[e, earlier], 4).is_err());
        assert!(pack_resident_gpu_tape(&[f], 3).is_err());
    }

    #[test]
    fn grouped_gradient_matches_online_weights_across_page_routing() {
        let first = temp("online");
        let second = temp("grouped");
        let config = cfg(64, 1);
        let mut serial = SparseGradientAtlas::create(&first, config).unwrap();
        let mut grouped = SparseGradientAtlas::create(&second, config).unwrap();
        let bytes: Vec<u8> = (0..3000usize)
            .map(|n| (n.wrapping_mul(13) ^ (n / 7)) as u8)
            .collect();
        let (_, events) = serial.train_document(&bytes).unwrap();
        let (_, grouped_events) = grouped.train_document_grouped(&bytes, 512).unwrap();
        assert_eq!(events, grouped_events);
        assert_eq!(
            serial.counters().supervised_bits,
            grouped.counters().supervised_bits
        );
        assert_eq!(
            serial.counters().distinct_updated_parameters,
            grouped.counters().distinct_updated_parameters
        );
        // Different selected pages have disjoint weights. The result is
        // identical for each page despite reordering across pages.
        serial.flush().unwrap();
        grouped.flush().unwrap();
        assert_eq!(full_master(&first), full_master(&second));
        assert_eq!(
            fs::read(first.join("touched.bit")).unwrap(),
            fs::read(second.join("touched.bit")).unwrap()
        );
        assert!(grouped.counters().page_loads < serial.counters().page_loads);
        let (online_dev, count_online) = serial.evaluate_document(&bytes).unwrap();
        let (grouped_dev, count_grouped) = grouped.evaluate_document_grouped(&bytes, 512).unwrap();
        assert_eq!(count_online, count_grouped);
        assert!(
            (online_dev / count_online as f64 - grouped_dev / count_grouped as f64).abs() < 1e-10
        );
        assert!(grouped.train_document_grouped(&bytes, 0).is_err());
        assert!(grouped.train_document_grouped(&bytes, 8193).is_err());
        fs::remove_dir_all(first).unwrap();
        fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn assistant_targets_mask_prompt_and_match_full_fit_at_offset_two() {
        let masked_dir = temp("assistant-mask");
        let full_dir = temp("assistant-full");
        let config = cfg(64, 2);
        let bytes: Vec<u8> = (0..512).map(|i| ((i * 7) ^ (i / 5)) as u8).collect();
        let mut masked = SparseGradientAtlas::create(&masked_dir, config).unwrap();
        let mut full = SparseGradientAtlas::create(&full_dir, config).unwrap();
        assert!(masked.train_assistant_bytes(&bytes, 0, 128).is_err());
        assert!(masked.train_assistant_bytes(&bytes, 1, 128).is_err());
        assert!(masked.train_assistant_bytes(&bytes, 512, 128).is_err());
        assert!(masked.train_assistant_bytes(&bytes, 256, 0).is_err());
        let (loss, events) = masked.train_assistant_bytes(&bytes, 256, 128).unwrap();
        assert!(loss.is_finite());
        assert_eq!(events, 256);
        assert_eq!(masked.counters().supervised_bits, 256 * 8);
        let before = masked.counters();
        let (dev_loss, dev_events) = masked.evaluate_assistant_bytes(&bytes, 256, 128).unwrap();
        assert_eq!(dev_events, 256);
        assert!(dev_loss.is_finite());
        assert_eq!(masked.counters().supervised_bits, before.supervised_bits);
        assert_eq!(
            masked.counters().parameter_updates,
            before.parameter_updates
        );
        assert_eq!(
            masked.counters().distinct_updated_parameters,
            before.distinct_updated_parameters
        );
        assert!(masked.evaluate_assistant_bytes(&bytes, 1, 128).is_err());
        assert!(masked.evaluate_assistant_bytes(&bytes, 256, 0).is_err());
        let (_, count) = full.train_document_grouped(&bytes, 128).unwrap();
        assert_eq!(count, 510);
        assert_eq!(full.counters().supervised_bits, 510 * 8);
        let parity_dir = temp("assistant-parity");
        let mut parity = SparseGradientAtlas::create(&parity_dir, config).unwrap();
        let (_, parity_count) = parity.train_assistant_bytes(&bytes, 2, 128).unwrap();
        assert_eq!(parity_count, count);
        full.flush().unwrap();
        parity.flush().unwrap();
        assert_eq!(full_master(&full_dir), full_master(&parity_dir));
        assert_eq!(
            fs::read(full_dir.join("touched.bit")).unwrap(),
            fs::read(parity_dir.join("touched.bit")).unwrap()
        );
        fs::remove_dir_all(masked_dir).unwrap();
        fs::remove_dir_all(full_dir).unwrap();
        fs::remove_dir_all(parity_dir).unwrap();
    }

    fn full_master(dir: &Path) -> Vec<u8> {
        fs::read(dir.join("master.f32")).unwrap()
    }

    #[test]
    fn q4_is_a_real_bounded_read_only_inference_artifact() {
        let root = temp("q4");
        let config = cfg(256, 2);
        let mut learn = SparseGradientAtlas::create(&root, config).unwrap();
        let bytes = vec![b'Q'; 500];
        learn.train_document_grouped(&bytes, 128).unwrap();
        learn.export_q4(&root.join("weights.q4")).unwrap();
        let before = fs::read(root.join("weights.q4")).unwrap();
        let mut inference = QuantizedSparseAtlas::open(&root.join("weights.q4"), config).unwrap();
        let (loss, n) = inference.evaluate_document(&bytes).unwrap();
        assert_eq!(n, 498);
        assert!(loss.is_finite());
        assert!(loss / (n as f64) < 8.0);
        assert_eq!(inference.resident_bytes_upper_bound(), 1024);
        let (grouped_loss, grouped_n) = inference.evaluate_document_grouped(&bytes, 64).unwrap();
        assert_eq!(grouped_n, n);
        assert!((loss / n as f64 - grouped_loss / grouped_n as f64).abs() < 1e-10);
        assert!(inference.page_loads() > 0);
        assert_eq!(fs::read(root.join("weights.q4")).unwrap(), before);
        assert!(QuantizedSparseAtlas::open(&root.join("weights.q4"), cfg(257, 2)).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn capacity_does_not_allocate_capacity_in_ram() {
        let c = cfg(25_000_000_000u64.div_ceil(PAGE_PARAMETERS as u64), 8);
        assert!(c.validate().is_ok());
        assert!(c.total_parameters() >= 25_000_000_000);
        assert!(c.resident_payload_bound() <= 34_000);
        assert!(c.train_master_bytes() >= 100_000_000_000);
        assert!(c.packed_q4_bytes() >= 12_500_000_000);
    }

    /// Bytes drawn from {0x00, 0xFF}: every bit of a target equals its
    /// first bit, so the true conditional law has 1 bit/byte of entropy.
    fn all_or_nothing(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if x >> 63 == 0 {
                    0x00
                } else {
                    0xff
                }
            })
            .collect()
    }

    fn fit_dev_bpb(factorization: ByteFactorization, label: &str) -> f64 {
        let dir = temp(label);
        let mut m = SparseGradientAtlas::create_with_factorization(&dir, cfg(64, 4), factorization)
            .unwrap();
        let train = all_or_nothing(4096, 0x51);
        let dev = all_or_nothing(2048, 0xd3);
        for _ in 0..6 {
            m.train_document_grouped(&train, 512).unwrap();
        }
        let (loss, n) = m.evaluate_document(&dev).unwrap();
        fs::remove_dir_all(dir).unwrap();
        loss / n as f64
    }

    #[test]
    fn msb_tree_models_dependence_between_bits_of_one_byte() {
        let independent = fit_dev_bpb(ByteFactorization::IndependentBits, "indep");
        let tree = fit_dev_bpb(ByteFactorization::MsbTree, "tree");
        // Independent bits cannot do better than 8 x H(1/2) = 8 bits/byte.
        assert!(independent > 7.9, "independent={independent}");
        assert!(tree < 1.5, "tree={tree}");
    }

    #[test]
    fn msb_tree_snapshot_records_its_factorization() {
        let dir = temp("tree-snapshot");
        let config = cfg(32, 2);
        let mut m = SparseGradientAtlas::create_with_factorization(
            &dir,
            config,
            ByteFactorization::MsbTree,
        )
        .unwrap();
        assert!(m.train_bit(1, 2, 0, true).is_err(), "node 0 is not a head");
        assert!(m.train_bit(1, 2, 256, true).is_err());
        let doc: Vec<u8> = (0..600).map(|i| (i * 31 % 251) as u8).collect();
        m.train_document(&doc).unwrap();
        assert_eq!(m.counters().supervised_bits, 598 * 8);
        let (sequential, n) = m.evaluate_document(&doc).unwrap();
        let (grouped, n_grouped) = m.evaluate_document_grouped(&doc, 128).unwrap();
        assert_eq!(n, n_grouped);
        assert!((sequential - grouped).abs() < 1e-9);
        m.checkpoint(&dir).unwrap();
        let manifest = fs::read_to_string(dir.join("snapshot.tsv")).unwrap();
        assert!(manifest.starts_with("SML_SPARSE_GRADIENT_V2_MSB_TREE\t"));
        let mut reopened = SparseGradientAtlas::reopen(&dir, config).unwrap();
        assert_eq!(reopened.factorization(), ByteFactorization::MsbTree);
        let (resumed, _) = reopened.evaluate_document(&doc).unwrap();
        assert!((resumed - sequential).abs() < 1e-9);

        reopened.export_q4(&dir.join("weights.q4")).unwrap();
        let mut q4 = QuantizedSparseAtlas::open_with_factorization(
            &dir.join("weights.q4"),
            config,
            ByteFactorization::MsbTree,
        )
        .unwrap();
        let (q4_loss, q4_n) = q4.evaluate_document(&doc).unwrap();
        let (q4_grouped, _) = q4.evaluate_document_grouped(&doc, 128).unwrap();
        assert_eq!(q4_n, n);
        assert!(q4_loss.is_finite() && (q4_loss - q4_grouped).abs() < 1e-9);

        fs::write(
            dir.join("snapshot.tsv"),
            manifest.replacen(
                "SML_SPARSE_GRADIENT_V2_MSB_TREE",
                "SML_SPARSE_GRADIENT_V9",
                1,
            ),
        )
        .unwrap();
        assert!(SparseGradientAtlas::reopen(&dir, config).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Grok Q4 audit F12: bytes 142 and 214 have the same multiset of signed
    /// head logits under this 1-page MSB atlas at context (0, 0), hence the
    /// same model probability; the documented rule selects the lower byte.
    /// The former path-order `log2(p)`/`log2(1 - p)` scoring returned 214.
    #[test]
    fn q4_map_breaks_mathematical_ties_by_lowest_byte() {
        let mut state = 0x7135_0000_u64 + 1469;
        let mut next = || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let bytes: Vec<u8> = (0..PAGE_PARAMETERS / 2)
            .map(|_| [0x77_u8, 0x88, 0x78, 0x87][(next() % 4) as usize])
            .collect();
        let path = temp("q4-tie");
        fs::write(&path, &bytes).unwrap();
        let config = SparseConfig {
            pages: 1,
            max_cached_pages: 1,
            learning_rate: 0.1,
        };
        let mut q4 = QuantizedSparseAtlas::open_with_factorization(
            &path,
            config,
            ByteFactorization::MsbTree,
        )
        .unwrap();
        let mut multiset = |byte: u8| {
            let mut v: Vec<f64> = ByteFactorization::MsbTree
                .decisions(byte)
                .iter()
                .map(|&(head, bit)| {
                    let z = q4.head_score(0, 0, head).unwrap().clamp(-16.0, 16.0);
                    if bit {
                        z
                    } else {
                        -z
                    }
                })
                .collect();
            v.sort_by(f64::total_cmp);
            v
        };
        assert_eq!(multiset(142), multiset(214));
        let prediction = q4.predict_next_byte(0, 0).unwrap();
        assert_eq!(prediction.byte, 142);
        fs::remove_file(path).unwrap();
    }
}
