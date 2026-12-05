//! BCD-27: lossless compact intervention reports, not causal inference.
use crate::boolean_causal_intervention::{
    InterventionReport, SourceEffect, StepEffect, MAX_GATE_EVALUATIONS, MAX_HORIZON, MAX_STATE_BITS,
};

const MAGIC: &[u8; 4] = b"BCD1";
const ADAPTIVE_MAGIC: &[u8; 4] = b"BCD2";
const HEADER: usize = 10;
const MAX_BYTES: usize = HEADER + MAX_STATE_BITS * (1 + MAX_HORIZON * 35);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactError {
    Shape,
    Budget,
    Source,
    Step,
    Encoding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactReport {
    bytes: Vec<u8>,
}

fn logical_cost(width: usize, horizon: usize, sources: usize) -> Result<u64, CompactError> {
    if width == 0
        || width > MAX_STATE_BITS
        || horizon == 0
        || horizon > MAX_HORIZON
        || sources == 0
        || sources > width
    {
        return Err(CompactError::Shape);
    }
    let cost = (sources as u64 + 1) * horizon as u64 * (width as u64 + 1);
    if cost > MAX_GATE_EVALUATIONS {
        return Err(CompactError::Budget);
    }
    Ok(cost)
}

fn put_u16(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u16).to_le_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CompactError> {
        let end = self.at.checked_add(n).ok_or(CompactError::Encoding)?;
        let value = self.bytes.get(self.at..end).ok_or(CompactError::Encoding)?;
        self.at = end;
        Ok(value)
    }

    fn byte(&mut self) -> Result<u8, CompactError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<usize, CompactError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]) as usize)
    }
}

fn valid_coordinates(changed: &[usize], width: usize) -> bool {
    changed.iter().all(|&i| i < width) && changed.windows(2).all(|p| p[0] < p[1])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoordinateSummary {
    pub coordinate: usize,
    pub changed_steps: usize,
    pub first_depth: usize,
    pub last_depth: usize,
}

/// Exact effects in an inclusive depth window. An empty step is not
/// proof of permanent extinction or of cancellation between paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSummary {
    pub source: usize,
    pub first_depth: usize,
    pub last_depth: usize,
    pub state_changed_steps: usize,
    pub readout_changed_steps: usize,
    pub first_effect_depth: Option<usize>,
    pub last_effect_depth: Option<usize>,
    pub max_changed_coordinates: usize,
    pub coordinates: Vec<CoordinateSummary>,
}

#[derive(Clone, Copy)]
struct ReportHeader {
    width: usize,
    horizon: usize,
    count: usize,
    gate_evaluations: u64,
    adaptive: bool,
}

enum RunPayload<'a> {
    Sparse(&'a [u8]),
    Bitmap(&'a [u8]),
}

struct RunView<'a> {
    offset: usize,
    source: usize,
    depth: usize,
    len: usize,
    readout_changed: bool,
    payload: RunPayload<'a>,
}

impl RunView<'_> {
    fn coordinates(&self, mut visit: impl FnMut(usize)) {
        match self.payload {
            RunPayload::Sparse(indices) => {
                for &i in indices {
                    visit(usize::from(i));
                }
            }
            RunPayload::Bitmap(bitmap) => {
                for (j, &word) in bitmap.iter().enumerate() {
                    let mut bits = word;
                    while bits != 0 {
                        visit(j * 8 + bits.trailing_zeros() as usize);
                        bits &= bits - 1;
                    }
                }
            }
        }
    }
}

fn read_header(bytes: &[u8]) -> Result<(Reader<'_>, ReportHeader), CompactError> {
    if bytes.len() > MAX_BYTES {
        return Err(CompactError::Encoding);
    }
    let mut r = Reader { bytes, at: 0 };
    let magic = r.take(4)?;
    let adaptive = magic == ADAPTIVE_MAGIC;
    if !adaptive && magic != MAGIC {
        return Err(CompactError::Encoding);
    }
    let width = r.u16()?;
    let horizon = r.u16()?;
    let count = r.u16()?;
    let gate_evaluations = logical_cost(width, horizon, count)?;
    Ok((
        r,
        ReportHeader {
            width,
            horizon,
            count,
            gate_evaluations,
            adaptive,
        },
    ))
}

// Shared parser: validate one source's complete run sequence.
fn walk_source<'a>(
    r: &mut Reader<'a>,
    header: ReportHeader,
    source: usize,
    visit: impl FnMut(RunView<'a>),
) -> Result<(), CompactError> {
    walk_window(r, header, source, 1, header.horizon, visit)
}

// Start only at a validated run boundary. The original horizon still
// bounds each run, even when the requested interval ends inside it.
fn walk_window<'a>(
    r: &mut Reader<'a>,
    header: ReportHeader,
    source: usize,
    start_depth: usize,
    last_depth: usize,
    mut visit: impl FnMut(RunView<'a>),
) -> Result<(), CompactError> {
    let bitmap_len = header.width.div_ceil(8);
    let mut steps = start_depth - 1;
    while steps < last_depth {
        let offset = r.at;
        let (len, tag) = if header.adaptive {
            let tag = r.byte()?;
            if tag > 7 {
                return Err(CompactError::Encoding);
            }
            if tag & 4 != 0 {
                let len = r.u16()?;
                if len < 2 {
                    return Err(CompactError::Encoding);
                }
                (len, tag & 3)
            } else {
                (1, tag)
            }
        } else {
            (r.u16()?, r.byte()?)
        };
        if len == 0 || len > header.horizon - steps {
            return Err(CompactError::Encoding);
        }
        let payload = match tag {
            0 | 1 => {
                let n = usize::from(r.byte()?);
                let indices = r.take(n)?;
                if indices.iter().any(|&i| usize::from(i) >= header.width)
                    || indices.windows(2).any(|p| p[0] >= p[1])
                {
                    return Err(CompactError::Step);
                }
                RunPayload::Sparse(indices)
            }
            2 | 3 => {
                let bitmap = r.take(bitmap_len)?;
                if header.width % 8 != 0 && bitmap[bitmap_len - 1] >> (header.width % 8) != 0 {
                    return Err(CompactError::Encoding);
                }
                RunPayload::Bitmap(bitmap)
            }
            _ => return Err(CompactError::Encoding),
        };
        visit(RunView {
            offset,
            source,
            depth: steps + 1,
            len,
            readout_changed: tag & 1 != 0,
            payload,
        });
        steps += len;
    }
    Ok(())
}

// The offset callback is internal. No index is published until the
// complete report, including the suffix, has passed validation.
fn walk_sources<'a>(
    mut r: Reader<'a>,
    header: ReportHeader,
    mut visit: impl FnMut(RunView<'a>),
    mut offset: impl FnMut(usize, usize, usize),
) -> Result<(), CompactError> {
    let mut seen = [false; MAX_STATE_BITS];
    for _ in 0..header.count {
        let source = usize::from(r.byte()?);
        if source >= header.width || seen[source] {
            return Err(CompactError::Source);
        }
        seen[source] = true;
        let start = r.at;
        walk_source(&mut r, header, source, &mut visit)?;
        offset(source, start, r.at);
    }
    if r.at != r.bytes.len() {
        return Err(CompactError::Encoding);
    }
    Ok(())
}

fn walk_runs<'a>(
    r: Reader<'a>,
    header: ReportHeader,
    visit: impl FnMut(RunView<'a>),
) -> Result<(), CompactError> {
    walk_sources(r, header, visit, |_, _, _| {})
}

impl CompactReport {
    /// Encode exact ordered reports, rejecting malformed or over-budget data.
    pub fn encode(report: &InterventionReport) -> Result<Self, CompactError> {
        let width = report.width;
        let horizon = report.horizon;
        let cost = logical_cost(width, horizon, report.effects.len())?;
        if report.gate_evaluations != cost {
            return Err(CompactError::Budget);
        }
        let mut bytes = MAGIC.to_vec();
        put_u16(&mut bytes, width);
        put_u16(&mut bytes, horizon);
        put_u16(&mut bytes, report.effects.len());
        let mut seen = [false; MAX_STATE_BITS];
        let bitmap_len = width.div_ceil(8);
        for effect in &report.effects {
            if effect.source >= width || seen[effect.source] {
                return Err(CompactError::Source);
            }
            seen[effect.source] = true;
            if effect.steps.len() != horizon {
                return Err(CompactError::Step);
            }
            for (i, step) in effect.steps.iter().enumerate() {
                if step.depth != i + 1 || !valid_coordinates(&step.changed, width) {
                    return Err(CompactError::Step);
                }
            }
            bytes.push(effect.source as u8);
            let mut start = 0;
            while start < horizon {
                let step = &effect.steps[start];
                let mut end = start + 1;
                while end < horizon
                    && effect.steps[end].changed == step.changed
                    && effect.steps[end].readout_changed == step.readout_changed
                {
                    end += 1;
                }
                put_u16(&mut bytes, end - start);
                let readout = u8::from(step.readout_changed);
                if step.changed.len() < bitmap_len {
                    bytes.push(readout);
                    bytes.push(step.changed.len() as u8);
                    bytes.extend(step.changed.iter().map(|&i| i as u8));
                } else {
                    bytes.push(2 | readout);
                    let mut bitmap = [0_u8; MAX_STATE_BITS / 8];
                    for &i in &step.changed {
                        bitmap[i / 8] |= 1 << (i % 8);
                    }
                    bytes.extend_from_slice(&bitmap[..bitmap_len]);
                }
                start = end;
            }
        }
        Ok(Self { bytes })
    }

    /// BCD2 elides the run length for isolated steps. Repeated runs
    /// retain the same cost as BCD1. Legacy encoding remains available.
    pub fn encode_adaptive(report: &InterventionReport) -> Result<Self, CompactError> {
        Self::encode(report)?.into_adaptive()
    }

    /// Convert trusted compact output without expanding the full report.
    /// This temporarily retains both encoded byte vectors.
    pub fn into_adaptive(self) -> Result<Self, CompactError> {
        if self.bytes.starts_with(ADAPTIVE_MAGIC) {
            return Ok(self);
        }
        let mut r = Reader {
            bytes: &self.bytes,
            at: 0,
        };
        if r.take(4)? != MAGIC {
            return Err(CompactError::Encoding);
        }
        let width = r.u16()?;
        let horizon = r.u16()?;
        let count = r.u16()?;
        logical_cost(width, horizon, count)?;
        let mut bytes = ADAPTIVE_MAGIC.to_vec();
        put_u16(&mut bytes, width);
        put_u16(&mut bytes, horizon);
        put_u16(&mut bytes, count);
        for _ in 0..count {
            bytes.push(r.byte()?);
            let mut steps = 0;
            while steps < horizon {
                let run = r.u16()?;
                let tag = r.byte()?;
                if run == 0 || run > horizon - steps || tag > 3 {
                    return Err(CompactError::Encoding);
                }
                if run == 1 {
                    bytes.push(tag);
                } else {
                    bytes.push(tag | 4);
                    put_u16(&mut bytes, run);
                }
                if tag & 2 == 0 {
                    let n = r.byte()?;
                    bytes.push(n);
                    bytes.extend_from_slice(r.take(usize::from(n))?);
                } else {
                    bytes.extend_from_slice(r.take(width.div_ceil(8))?);
                }
                steps += run;
            }
        }
        if r.at != self.bytes.len() {
            return Err(CompactError::Encoding);
        }
        Ok(Self { bytes })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Retained byte capacity, excluding the Vec header and allocator metadata.
    pub fn capacity_bytes(&self) -> usize {
        self.bytes.capacity()
    }

    pub fn decode(&self) -> Result<InterventionReport, CompactError> {
        Self::decode_bytes(&self.bytes)
    }

    /// Bounded decoding of external data. This validates structure and
    /// logical cost, not the truth of an intervention claim.
    pub fn decode_bytes(bytes: &[u8]) -> Result<InterventionReport, CompactError> {
        let (reader, header) = read_header(bytes)?;
        let mut effects = Vec::with_capacity(header.count);
        walk_runs(reader, header, |run| {
            if run.depth == 1 {
                effects.push(SourceEffect {
                    source: run.source,
                    steps: Vec::with_capacity(header.horizon),
                });
            }
            let mut changed = Vec::new();
            run.coordinates(|i| changed.push(i));
            let steps = &mut effects.last_mut().expect("source began").steps;
            for depth in run.depth..run.depth + run.len {
                steps.push(StepEffect {
                    depth,
                    changed: changed.clone(),
                    readout_changed: run.readout_changed,
                });
            }
        })?;
        Ok(InterventionReport {
            width: header.width,
            horizon: header.horizon,
            gate_evaluations: header.gate_evaluations,
            effects,
        })
    }

    /// Summarize one source in an inclusive, one-based depth interval.
    pub fn summarize_source(
        &self,
        source: usize,
        first_depth: usize,
        last_depth: usize,
    ) -> Result<SourceSummary, CompactError> {
        Self::summarize_bytes(&self.bytes, source, first_depth, last_depth)
    }

    /// Scan and validate the ENTIRE encoded report, including unselected
    /// sources and the suffix. Return no partial summary on invalid data.
    /// Memory is bounded by the coordinate width, not the horizon or
    /// source count; repeated runs contribute via interval arithmetic.
    pub fn summarize_bytes(
        bytes: &[u8],
        source: usize,
        first_depth: usize,
        last_depth: usize,
    ) -> Result<SourceSummary, CompactError> {
        let (reader, header) = read_header(bytes)?;
        if source >= header.width {
            return Err(CompactError::Source);
        }
        if first_depth == 0 || first_depth > last_depth || last_depth > header.horizon {
            return Err(CompactError::Step);
        }
        let mut accumulator = SummaryAccumulator::new(source, first_depth, last_depth);
        let mut found = false;
        walk_runs(reader, header, |run| {
            if run.source == source {
                found = true;
                accumulator.add(run);
            }
        })?;
        if !found {
            return Err(CompactError::Source);
        }
        Ok(accumulator.finish(header.width))
    }
}

struct SummaryAccumulator {
    summary: SourceSummary,
    counts: [usize; MAX_STATE_BITS],
    first: [usize; MAX_STATE_BITS],
    last: [usize; MAX_STATE_BITS],
}

impl SummaryAccumulator {
    fn new(source: usize, first_depth: usize, last_depth: usize) -> Self {
        Self {
            summary: SourceSummary {
                source,
                first_depth,
                last_depth,
                state_changed_steps: 0,
                readout_changed_steps: 0,
                first_effect_depth: None,
                last_effect_depth: None,
                max_changed_coordinates: 0,
                coordinates: Vec::new(),
            },
            counts: [0; MAX_STATE_BITS],
            first: [0; MAX_STATE_BITS],
            last: [0; MAX_STATE_BITS],
        }
    }

    fn add(&mut self, run: RunView<'_>) {
        let lo = self.summary.first_depth.max(run.depth);
        let hi = self.summary.last_depth.min(run.depth + run.len - 1);
        if lo > hi {
            return;
        }
        let overlap = hi - lo + 1;
        let mut changed = 0;
        run.coordinates(|i| {
            changed += 1;
            self.counts[i] += overlap;
            if self.first[i] == 0 {
                self.first[i] = lo;
            }
            self.last[i] = hi;
        });
        if changed != 0 {
            self.summary.state_changed_steps += overlap;
        }
        if run.readout_changed {
            self.summary.readout_changed_steps += overlap;
        }
        if changed != 0 || run.readout_changed {
            self.summary.first_effect_depth.get_or_insert(lo);
            self.summary.last_effect_depth = Some(hi);
        }
        self.summary.max_changed_coordinates = self.summary.max_changed_coordinates.max(changed);
    }

    fn finish(mut self, width: usize) -> SourceSummary {
        self.summary.coordinates = (0..width)
            .filter(|&i| self.counts[i] != 0)
            .map(|i| CoordinateSummary {
                coordinate: i,
                changed_steps: self.counts[i],
                first_depth: self.first[i],
                last_depth: self.last[i],
            })
            .collect();
        self.summary
    }
}

/// Validated immutable source-offset index, borrowing the exact BCD1/BCD2
/// byte slice. The borrow prevents safe mutation while the index is live.
/// No full report or per-depth index is retained.
pub struct SourceIndex<'a> {
    bytes: &'a [u8],
    header: ReportHeader,
    starts: [u32; MAX_STATE_BITS],
    ends: [u32; MAX_STATE_BITS],
}

impl<'a> SourceIndex<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, CompactError> {
        let (reader, header) = read_header(bytes)?;
        let mut starts = [0; MAX_STATE_BITS];
        let mut ends = [0; MAX_STATE_BITS];
        // MAX_BYTES is strictly below u32::MAX. Zero is reserved for
        // missing sources; every payload begins after the header.
        walk_sources(
            reader,
            header,
            |_| {},
            |source, start, end| {
                starts[source] = start as u32;
                ends[source] = end as u32;
            },
        )?;
        Ok(Self {
            bytes,
            header,
            starts,
            ends,
        })
    }

    pub fn width(&self) -> usize {
        self.header.width
    }

    pub fn horizon(&self) -> usize {
        self.header.horizon
    }

    pub fn source_count(&self) -> usize {
        self.header.count
    }

    /// Retained offset table bytes, excluding metadata and borrowed input.
    pub fn offset_bytes(&self) -> usize {
        core::mem::size_of_val(&self.starts) + core::mem::size_of_val(&self.ends)
    }

    /// Return the encoded run slice length for a present source.
    pub fn source_bytes(&self, source: usize) -> Option<usize> {
        if source >= self.header.width || self.starts[source] == 0 {
            return None;
        }
        Some((self.ends[source] - self.starts[source]) as usize)
    }

    pub fn summarize_source(
        &self,
        source: usize,
        first_depth: usize,
        last_depth: usize,
    ) -> Result<SourceSummary, CompactError> {
        if self.source_bytes(source).is_none() {
            return Err(CompactError::Source);
        }
        if first_depth == 0 || first_depth > last_depth || last_depth > self.header.horizon {
            return Err(CompactError::Step);
        }
        let mut reader = Reader {
            bytes: &self.bytes[self.starts[source] as usize..self.ends[source] as usize],
            at: 0,
        };
        let mut accumulator = SummaryAccumulator::new(source, first_depth, last_depth);
        walk_source(&mut reader, self.header, source, |run| accumulator.add(run))?;
        if reader.at != reader.bytes.len() {
            return Err(CompactError::Encoding);
        }
        Ok(accumulator.finish(self.header.width))
    }
}

/// Fixed checkpoint interval; no measured optimality is assumed.
pub const TEMPORAL_STRIDE: usize = 16;

#[derive(Clone, Copy)]
struct Checkpoint {
    offset: u32,
    depth: u32,
}

/// Validated source and temporal index over immutable encoded bytes.
/// One checkpoint per 16-cycle block of each present source. A checkpoint
/// points to the run containing that block's first depth, not to an
/// invented boundary inside a repeated run.
pub struct TemporalIndex<'a> {
    source: SourceIndex<'a>,
    groups: [u32; MAX_STATE_BITS],
    checkpoints: Vec<Checkpoint>,
}

impl<'a> TemporalIndex<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, CompactError> {
        let (reader, header) = read_header(bytes)?;
        let mut starts = [0; MAX_STATE_BITS];
        let mut ends = [0; MAX_STATE_BITS];
        let mut groups = [u32::MAX; MAX_STATE_BITS];
        let blocks = header.horizon.div_ceil(TEMPORAL_STRIDE);
        let mut checkpoints = Vec::with_capacity(header.count * blocks);
        walk_sources(
            reader,
            header,
            |run| {
                if run.depth == 1 {
                    groups[run.source] = checkpoints.len() as u32;
                }
                // Block starts are 1,17,33,... . Find all such starts
                // inside this run; long runs may cover many blocks.
                let first = (run.depth - 1).div_ceil(TEMPORAL_STRIDE);
                let last = (run.depth + run.len - 2) / TEMPORAL_STRIDE;
                if first <= last {
                    for _ in first..=last {
                        checkpoints.push(Checkpoint {
                            offset: run.offset as u32,
                            depth: run.depth as u32,
                        });
                    }
                }
            },
            |source, start, end| {
                starts[source] = start as u32;
                ends[source] = end as u32;
            },
        )?;
        if checkpoints.len() != header.count * blocks {
            return Err(CompactError::Encoding);
        }
        Ok(Self {
            source: SourceIndex {
                bytes,
                header,
                starts,
                ends,
            },
            groups,
            checkpoints,
        })
    }

    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Retained table capacity in bytes, excluding metadata and input.
    pub fn index_bytes(&self) -> usize {
        self.source.offset_bytes()
            + core::mem::size_of_val(&self.groups)
            + self.checkpoints.capacity() * core::mem::size_of::<Checkpoint>()
    }

    pub fn summarize_source(
        &self,
        source: usize,
        first_depth: usize,
        last_depth: usize,
    ) -> Result<SourceSummary, CompactError> {
        let header = self.source.header;
        if self.source.source_bytes(source).is_none() {
            return Err(CompactError::Source);
        }
        if first_depth == 0 || first_depth > last_depth || last_depth > header.horizon {
            return Err(CompactError::Step);
        }
        let block = (first_depth - 1) / TEMPORAL_STRIDE;
        let checkpoint = self.checkpoints[self.groups[source] as usize + block];
        let mut reader = Reader {
            bytes: &self.source.bytes
                [checkpoint.offset as usize..self.source.ends[source] as usize],
            at: 0,
        };
        let mut accumulator = SummaryAccumulator::new(source, first_depth, last_depth);
        walk_window(
            &mut reader,
            header,
            source,
            checkpoint.depth as usize,
            last_depth,
            |run| accumulator.add(run),
        )?;
        Ok(accumulator.finish(header.width))
    }
}

/// Effect to retrieve. A coordinate is a state bit, not an input channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectTarget {
    Coordinate(usize),
    Readout,
}

/// An effect observed at anchor depth plus a nonnegative cycle offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaggedEffect {
    pub target: EffectTarget,
    pub lag: usize,
}

/// An effect observed at any inclusive offset in a bounded interval.
/// Each term has its own existential witness relative to the anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElasticEffect {
    pub target: EffectTarget,
    pub min_lag: usize,
    pub max_lag: usize,
}

impl From<LaggedEffect> for ElasticEffect {
    fn from(term: LaggedEffect) -> Self {
        Self {
            target: term.target,
            min_lag: term.lag,
            max_lag: term.lag,
        }
    }
}

/// Positive means at least one effect in the interval; negative means
/// no effect at any observed cycle in that interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedEffect {
    Present(ElasticEffect),
    Absent(ElasticEffect),
}

impl SignedEffect {
    fn effect(self) -> ElasticEffect {
        match self {
            Self::Present(effect) | Self::Absent(effect) => effect,
        }
    }
}

impl From<ElasticEffect> for SignedEffect {
    fn from(effect: ElasticEffect) -> Self {
        Self::Present(effect)
    }
}

/// Maximum input gates, before deduplication. Bounds compilation and scratch.
pub const MAX_TEMPORAL_GATES: usize = 256;

/// Gate references are indices into strictly earlier input gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalGate {
    Constant(bool),
    Literal(SignedEffect),
    Not(usize),
    And(usize, usize),
    Or(usize, usize),
    Xor(usize, usize),
}

/// Immutable, topologically ordered, structurally interned temporal circuit.
/// The last input gate is the output. Repeated commutative expressions
/// share a node. No report-specific assumptions are made at compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalCircuit {
    gates: Vec<TemporalGate>,
    output: usize,
}

impl TemporalCircuit {
    pub fn compile(input: &[TemporalGate]) -> Result<Self, CompactError> {
        if input.is_empty() {
            return Err(CompactError::Step);
        }
        if input.len() > MAX_TEMPORAL_GATES {
            return Err(CompactError::Budget);
        }
        let mut gates = Vec::with_capacity(input.len());
        let mut mapped: Vec<usize> = Vec::with_capacity(input.len());
        for &gate in input {
            let resolve = |i: usize| mapped.get(i).copied().ok_or(CompactError::Step);
            let pair = |a, b| {
                let a = resolve(a)?;
                let b = resolve(b)?;
                Ok::<_, CompactError>((a.min(b), a.max(b)))
            };
            let canonical = match gate {
                TemporalGate::Constant(_) | TemporalGate::Literal(_) => gate,
                TemporalGate::Not(a) => TemporalGate::Not(resolve(a)?),
                TemporalGate::And(a, b) => {
                    let (a, b) = pair(a, b)?;
                    TemporalGate::And(a, b)
                }
                TemporalGate::Or(a, b) => {
                    let (a, b) = pair(a, b)?;
                    TemporalGate::Or(a, b)
                }
                TemporalGate::Xor(a, b) => {
                    let (a, b) = pair(a, b)?;
                    TemporalGate::Xor(a, b)
                }
            };
            let id = if let Some(id) = gates.iter().position(|g| *g == canonical) {
                id
            } else {
                let id = gates.len();
                gates.push(canonical);
                id
            };
            mapped.push(id);
        }
        Ok(Self {
            gates,
            output: *mapped.last().ok_or(CompactError::Step)?,
        })
    }

    pub fn gate_count(&self) -> usize {
        self.gates.len()
    }

    /// Per-query reusable depth mask storage, excluding Vec metadata.
    pub fn scratch_bytes(&self) -> usize {
        self.gates.len() * core::mem::size_of::<[u64; DEPTH_WORDS]>()
    }

    fn validate(&self, header: ReportHeader, lo: usize, hi: usize) -> Result<(), CompactError> {
        validate_query(header, EffectTarget::Readout, lo, hi)?;
        for &gate in &self.gates {
            if let TemporalGate::Literal(term) = gate {
                validate_signed_motif(header, &[term], lo, hi)?;
            }
        }
        Ok(())
    }
}

/// Explicit research admission limits, not calibrated performance optima.
pub const MAX_ANF_ATOMS: usize = 64;
pub const MAX_ANF_MONOMIALS: usize = 4096;
pub const MAX_ANF_COMPILE_WORK: usize = 1_000_000;

type Polynomial = std::collections::BTreeSet<u64>;

// Toggle one coefficient in GF(2). A conservative intermediate bound
// may reject a circuit whose final polynomial would have been smaller.
fn anf_toggle(
    polynomial: &mut Polynomial,
    monomial: u64,
    remaining: &mut usize,
) -> Result<(), CompactError> {
    *remaining = remaining.checked_sub(1).ok_or(CompactError::Budget)?;
    if !polynomial.remove(&monomial) {
        if polynomial.len() == MAX_ANF_MONOMIALS {
            return Err(CompactError::Budget);
        }
        polynomial.insert(monomial);
    }
    Ok(())
}

fn anf_add(
    polynomial: &mut Polynomial,
    other: &Polynomial,
    remaining: &mut usize,
) -> Result<(), CompactError> {
    for &monomial in other {
        anf_toggle(polynomial, monomial, remaining)?;
    }
    Ok(())
}

fn anf_product(
    a: &Polynomial,
    b: &Polynomial,
    remaining: &mut usize,
) -> Result<Polynomial, CompactError> {
    let mut product = Polynomial::new();
    for &left in a {
        for &right in b {
            // Boolean variables are idempotent: x*x = x.
            anf_toggle(&mut product, left | right, remaining)?;
        }
    }
    Ok(product)
}

/// Canonical square-free polynomial over temporal presence predicates.
/// Absence is represented by 1 XOR presence. All original atoms are
/// retained for validation, including ones canceled from the output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalAnf {
    atoms: Vec<ElasticEffect>,
    monomials: Vec<u64>,
}

/// Exact structural descriptors of a canonical Boolean polynomial.
/// Pair counts describe potential interactions, not contextual activity.
/// Incidence and pair rows use original atom indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalAlgebraicProfile {
    pub atom_count: usize,
    pub support: u64,
    pub higher_support: u64,
    pub degree_histogram: [usize; MAX_ANF_ATOMS + 1],
    pub atom_incidence: [usize; MAX_ANF_ATOMS],
    pub higher_atom_incidence: [usize; MAX_ANF_ATOMS],
    pub monomial_count: usize,
    pub factor_occurrences: usize,
    pub pair_occurrences: usize,
    pub higher_pair_occurrences: usize,
    pub structural_pairs: usize,
    pub contextual_pairs: usize,
    pub constant_only_pairs: usize,
    pub pair_rows: [u64; MAX_ANF_ATOMS],
    pub contextual_pair_rows: [u64; MAX_ANF_ATOMS],
}

impl TemporalAnf {
    /// Profile the actual canonical ANF, including cancellations already
    /// resolved by compilation. No report access or empirical tuning.
    pub fn algebraic_profile(&self) -> TemporalAlgebraicProfile {
        let mut profile = TemporalAlgebraicProfile {
            atom_count: self.atoms.len(),
            support: 0,
            higher_support: 0,
            degree_histogram: [0; MAX_ANF_ATOMS + 1],
            atom_incidence: [0; MAX_ANF_ATOMS],
            higher_atom_incidence: [0; MAX_ANF_ATOMS],
            monomial_count: self.monomials.len(),
            factor_occurrences: 0,
            pair_occurrences: 0,
            higher_pair_occurrences: 0,
            structural_pairs: 0,
            contextual_pairs: 0,
            constant_only_pairs: 0,
            pair_rows: [0; MAX_ANF_ATOMS],
            contextual_pair_rows: [0; MAX_ANF_ATOMS],
        };
        for &term in &self.monomials {
            let degree = term.count_ones() as usize;
            profile.degree_histogram[degree] += 1;
            profile.support |= term;
            profile.factor_occurrences += degree;
            profile.pair_occurrences += pair_count(degree);
            if degree >= 3 {
                profile.higher_support |= term;
                profile.higher_pair_occurrences += pair_count(degree);
            }
            let mut active = term;
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                let bit = 1_u64 << i;
                active &= active - 1;
                profile.atom_incidence[i] += 1;
                profile.pair_rows[i] |= term & !bit;
                if degree >= 3 {
                    profile.higher_atom_incidence[i] += 1;
                    profile.contextual_pair_rows[i] |= term & !bit;
                }
            }
        }
        profile.structural_pairs = profile
            .pair_rows
            .iter()
            .map(|row| row.count_ones() as usize)
            .sum::<usize>()
            / 2;
        profile.contextual_pairs = profile
            .contextual_pair_rows
            .iter()
            .map(|row| row.count_ones() as usize)
            .sum::<usize>()
            / 2;
        profile.constant_only_pairs = profile.structural_pairs - profile.contextual_pairs;
        profile
    }

    pub fn compile(circuit: &TemporalCircuit) -> Result<Self, CompactError> {
        let mut atoms = Vec::new();
        let mut values: Vec<Polynomial> = Vec::with_capacity(circuit.gate_count());
        let mut remaining = MAX_ANF_COMPILE_WORK;
        for &gate in &circuit.gates {
            let polynomial = match gate {
                TemporalGate::Constant(false) => Polynomial::new(),
                TemporalGate::Constant(true) => Polynomial::from([0]),
                TemporalGate::Literal(signed) => {
                    let atom = signed.effect();
                    let id = if let Some(id) = atoms.iter().position(|a| *a == atom) {
                        id
                    } else {
                        if atoms.len() == MAX_ANF_ATOMS {
                            return Err(CompactError::Budget);
                        }
                        let id = atoms.len();
                        atoms.push(atom);
                        id
                    };
                    let mut polynomial = Polynomial::from([1_u64 << id]);
                    if matches!(signed, SignedEffect::Absent(_)) {
                        polynomial.insert(0);
                    }
                    polynomial
                }
                TemporalGate::Not(a) => {
                    let mut polynomial = values[a].clone();
                    anf_toggle(&mut polynomial, 0, &mut remaining)?;
                    polynomial
                }
                TemporalGate::And(a, b) => anf_product(&values[a], &values[b], &mut remaining)?,
                TemporalGate::Xor(a, b) => {
                    let mut polynomial = values[a].clone();
                    anf_add(&mut polynomial, &values[b], &mut remaining)?;
                    polynomial
                }
                TemporalGate::Or(a, b) => {
                    let mut polynomial = anf_product(&values[a], &values[b], &mut remaining)?;
                    anf_add(&mut polynomial, &values[a], &mut remaining)?;
                    anf_add(&mut polynomial, &values[b], &mut remaining)?;
                    polynomial
                }
            };
            values.push(polynomial);
        }
        Ok(Self {
            atoms,
            monomials: values[circuit.output].iter().copied().collect(),
        })
    }

    /// Atom ordering for the monomial bit positions, not state coordinates.
    pub fn atoms(&self) -> &[ElasticEffect] {
        &self.atoms
    }

    /// Sorted square-free monomials; zero is the constant monomial.
    pub fn monomials(&self) -> &[u64] {
        &self.monomials
    }

    pub fn support(&self) -> u64 {
        self.monomials.iter().fold(0, |mask, term| mask | term)
    }

    /// Exact mixed Boolean derivative with respect to distinct atom indices.
    /// The empty set is the identity. Repeated indices are rejected:
    /// applying the same derivative twice is not a mixed set derivative.
    /// Original atoms are retained so report validation cannot be bypassed.
    pub fn derivative(&self, indices: &[usize]) -> Result<Self, CompactError> {
        let mut mask = 0_u64;
        for &i in indices {
            if i >= self.atoms.len() {
                return Err(CompactError::Step);
            }
            let bit = 1_u64 << i;
            if mask & bit != 0 {
                return Err(CompactError::Step);
            }
            mask |= bit;
        }
        let monomials = self
            .monomials
            .iter()
            .copied()
            .filter(|&term| term & mask == mask)
            .map(|term| term & !mask)
            .collect();
        Ok(Self {
            atoms: self.atoms.clone(),
            monomials,
        })
    }

    /// Evaluate the polynomial on an abstract atom assignment.
    /// This does not claim that every assignment is reachable in SML.
    pub fn evaluate_assignment(&self, assignment: u64) -> Result<bool, CompactError> {
        if self.atoms.len() < 64 && assignment >> self.atoms.len() != 0 {
            return Err(CompactError::Step);
        }
        Ok(self
            .monomials
            .iter()
            .fold(false, |value, &term| value ^ (assignment & term == term)))
    }

    /// Maximum degree of a nonzero monomial; the zero polynomial has no degree.
    pub fn degree(&self) -> Option<u32> {
        self.monomials.iter().map(|term| term.count_ones()).max()
    }

    fn validate(&self, header: ReportHeader, lo: usize, hi: usize) -> Result<(), CompactError> {
        validate_query(header, EffectTarget::Readout, lo, hi)?;
        if !self.atoms.is_empty() {
            validate_elastic_motif(header, &self.atoms, lo, hi)?;
        }
        Ok(())
    }
}

/// Exact first-order sensitivities on a fully observed anchor window.
/// Bit i in signatures[t-lo] is the Boolean derivative for atom i.
/// Zero signatures are retained; missing sources are never synthesized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalSensitivity {
    pub source: usize,
    pub lo: usize,
    pub signatures: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JointBitsetMode {
    Separate,
    Fused,
    ZeroMasks,
    WordLocal,
    PopulationMasks,
}

struct SensitivityScratch {
    atoms: Vec<[u64; DEPTH_WORDS]>,
    derivatives: Vec<[u64; DEPTH_WORDS]>,
    prefix: Vec<[u64; DEPTH_WORDS]>,
}

impl SensitivityScratch {
    fn new(atom_count: usize) -> Self {
        Self::new_with_prefix(atom_count, true)
    }

    fn new_with_prefix(atom_count: usize, needs_prefix: bool) -> Self {
        Self {
            atoms: vec![[0; DEPTH_WORDS]; atom_count],
            derivatives: vec![[0; DEPTH_WORDS]; atom_count],
            prefix: vec![[0; DEPTH_WORDS]; if needs_prefix { atom_count + 1 } else { 0 }],
        }
    }

    // Prefix/suffix products exclude the differentiated atom without
    // dividing by its value. This remains exact even at zero-valued atoms.
    fn accumulate(&mut self, monomials: &[u64], window: [u64; DEPTH_WORDS]) {
        self.derivatives.fill([0; DEPTH_WORDS]);
        for &monomial in monomials {
            let mut ids = [0_usize; MAX_ANF_ATOMS];
            let mut count = 0;
            let mut bits = monomial;
            self.prefix[0] = window;
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                ids[count] = i;
                self.prefix[count + 1] =
                    core::array::from_fn(|w| self.prefix[count][w] & self.atoms[i][w]);
                count += 1;
            }
            let mut suffix = window;
            for k in (0..count).rev() {
                let i = ids[k];
                for (w, word) in suffix.iter_mut().enumerate() {
                    self.derivatives[i][w] ^= self.prefix[k][w] & *word;
                    *word &= self.atoms[i][w];
                }
            }
        }
    }

    fn signatures(&self, lo: usize, hi: usize) -> Vec<u64> {
        let mut signatures = vec![0_u64; hi - lo + 1];
        for (atom, words) in self.derivatives.iter().enumerate() {
            for (w, &word) in words.iter().enumerate() {
                let mut bits = word;
                while bits != 0 {
                    let depth = w * 64 + bits.trailing_zeros() as usize + 1;
                    bits &= bits - 1;
                    signatures[depth - lo] |= 1_u64 << atom;
                }
            }
        }
        signatures
    }
}

/// Experimental state-local first/second differential engine.
/// Tracks the number of zero factors in each canonical monomial.
/// A transition updates only monomials incident to changed atoms.
/// Results describe derivatives at the current assignment, not a
/// causal claim about the physical system that supplied the bits.
pub struct IncrementalDifferential<'a> {
    anf: &'a TemporalAnf,
    incident: Vec<Vec<usize>>,
    zeros: Vec<u8>,
    assignment: u64,
    gradient: u64,
    hessian: Vec<u64>,
}

impl<'a> IncrementalDifferential<'a> {
    pub fn new(anf: &'a TemporalAnf, assignment: u64) -> Result<Self, CompactError> {
        if anf.atoms.len() < 64 && assignment >> anf.atoms.len() != 0 {
            return Err(CompactError::Step);
        }
        let mut incident = vec![Vec::new(); anf.atoms.len()];
        for (index, &term) in anf.monomials.iter().enumerate() {
            let mut bits = term;
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                incident[i].push(index);
            }
        }
        let mut result = Self {
            anf,
            incident,
            zeros: vec![0; anf.monomials.len()],
            assignment: 0,
            gradient: 0,
            hessian: vec![0; anf.atoms.len()],
        };
        result.reset(assignment)?;
        Ok(result)
    }

    /// Reinitialize derivatives for an independent assignment while
    /// retaining the immutable incidence index and allocated state.
    /// No transition from the preceding source is counted or assumed.
    /// Invalid assignments leave all state unchanged.
    pub fn reset(&mut self, assignment: u64) -> Result<(), CompactError> {
        if self.anf.atoms.len() < 64 && assignment >> self.anf.atoms.len() != 0 {
            return Err(CompactError::Step);
        }
        self.assignment = assignment;
        self.gradient = 0;
        self.hessian.fill(0);
        for (index, &term) in self.anf.monomials.iter().enumerate() {
            let count = (term & !assignment).count_ones() as u8;
            self.zeros[index] = count;
            self.toggle_term(term, count, assignment);
        }
        Ok(())
    }

    fn for_source<'s>(
        slot: &'s mut Option<Self>,
        anf: &'a TemporalAnf,
        assignment: u64,
    ) -> Result<&'s mut Self, CompactError> {
        match slot {
            Some(engine) => {
                engine.reset(assignment)?;
                Ok(engine)
            }
            slot @ None => Ok(slot.insert(Self::new(anf, assignment)?)),
        }
    }

    fn toggle_term(&mut self, term: u64, zeros: u8, assignment: u64) {
        let missing = term & !assignment;
        self.gradient ^= match zeros {
            0 => term,
            1 => missing,
            _ => 0,
        };
        if zeros > 2 {
            return;
        }
        let mut left = if zeros == 0 { term } else { missing };
        while left != 0 {
            let first = left.trailing_zeros() as usize;
            let bit = 1_u64 << first;
            left &= left - 1;
            let partners = match zeros {
                0 => term & !(bit | (bit - 1)),
                1 => term & !bit,
                _ => left,
            };
            self.hessian[first] ^= partners;
            let mut right = partners;
            while right != 0 {
                let second = right.trailing_zeros() as usize;
                right &= right - 1;
                self.hessian[second] ^= bit;
            }
        }
    }

    pub fn assignment(&self) -> u64 {
        self.assignment
    }

    pub fn gradient(&self) -> u64 {
        self.gradient
    }

    /// Symmetric row masks; the diagonal is always zero.
    pub fn hessian_rows(&self) -> &[u64] {
        &self.hessian
    }

    /// Return the number of distinct monomials visited by the transition.
    /// Invalid assignments are rejected before modifying any state.
    pub fn update(&mut self, next: u64) -> Result<usize, CompactError> {
        if self.anf.atoms.len() < 64 && next >> self.anf.atoms.len() != 0 {
            return Err(CompactError::Step);
        }
        let mut changed = self.assignment ^ next;
        let mut visited = 0;
        while changed != 0 {
            let i = changed.trailing_zeros() as usize;
            let bit = 1_u64 << i;
            // Each affected monomial is visited once, even when several
            // of its factors changed. Its lowest changed bit owns it.
            for j in 0..self.incident[i].len() {
                let index = self.incident[i][j];
                let term = self.anf.monomials[index];
                if term & (self.assignment ^ next) & (bit - 1) != 0 {
                    continue;
                }
                let old_zeros = self.zeros[index];
                let new_zeros = (term & !next).count_ones() as u8;
                self.toggle_term(term, old_zeros, self.assignment);
                self.toggle_term(term, new_zeros, next);
                self.zeros[index] = new_zeros;
                visited += 1;
            }
            changed &= changed - 1;
        }
        self.assignment = next;
        Ok(visited)
    }
}

/// Conservative admission limit on monomial/pair/source contributions.
/// Each contribution operates on a bounded temporal bitset.
pub const MAX_HESSIAN_PAIR_UPDATES: usize = 8_000_000;

/// Exact nonzero mixed derivative summary over the requested anchor window.
/// Atom indices refer to the original ANF atom ordering (not state bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemporalInteraction {
    pub first_atom: usize,
    pub second_atom: usize,
    pub changed_steps: usize,
    pub first_depth: usize,
    pub last_depth: usize,
}

/// Strict upper triangle only. Omitted pairs are zero throughout the window.
/// Every observed source is retained, even if its triangle is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalHessian {
    pub source: usize,
    pub interactions: Vec<TemporalInteraction>,
}

/// Joint first- and second-order temporal results from the experimental
/// incremental backend. Uses the same source and anchor semantics as
/// the separate shared kernels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalDifferentials {
    pub sensitivities: Vec<TemporalSensitivity>,
    pub hessians: Vec<TemporalHessian>,
}

/// A maximal consecutive run of equal gradient signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemporalGradientRun {
    pub len: usize,
    pub signature: u64,
}

/// Lossless run-length representation of the gradient on an anchor window.
/// Runs include zero signatures and never cross source boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalSensitivityRuns {
    pub source: usize,
    pub lo: usize,
    pub runs: Vec<TemporalGradientRun>,
}

/// Joint differential output with compressed gradient signatures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalDifferentialRuns {
    pub sensitivities: Vec<TemporalSensitivityRuns>,
    pub hessians: Vec<TemporalHessian>,
}

/// Adaptive lossless gradient payload. Selection minimizes logical
/// element bytes, excluding vector capacity and enum metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalGradientPayload {
    Dense(Vec<u64>),
    Runs(Vec<TemporalGradientRun>),
}

impl TemporalGradientPayload {
    pub fn payload_bytes(&self) -> usize {
        match self {
            Self::Dense(values) => values.len() * core::mem::size_of::<u64>(),
            Self::Runs(runs) => runs.len() * core::mem::size_of::<TemporalGradientRun>(),
        }
    }
}

/// One observed source, with an explicit anchor window and adaptive payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalSensitivityAdaptive {
    pub source: usize,
    pub lo: usize,
    pub payload: TemporalGradientPayload,
}

impl TemporalSensitivityAdaptive {
    /// Summarize active gradient bits directly from either representation.
    /// Reject malformed externally constructed profiles before consumption.
    /// No dense expansion, no assumptions about unused atom bits.
    pub fn atom_hits(&self, atom_count: usize) -> Result<Vec<(usize, SourceHit)>, CompactError> {
        if atom_count > MAX_ANF_ATOMS
            || self.lo == 0
            || self.lo > MAX_HORIZON
            || self.source >= MAX_STATE_BITS
        {
            return Err(CompactError::Step);
        }
        let limit = MAX_HORIZON - self.lo + 1;
        let allowed = if atom_count == 64 {
            u64::MAX
        } else {
            (1_u64 << atom_count) - 1
        };
        let mut length = 0_usize;
        let mut previous = None;
        match &self.payload {
            TemporalGradientPayload::Dense(values) => {
                if values.is_empty()
                    || values.len() > limit
                    || values.iter().any(|&v| v & !allowed != 0)
                {
                    return Err(CompactError::Step);
                }
            }
            TemporalGradientPayload::Runs(runs) => {
                for run in runs {
                    if run.len == 0
                        || run.len > limit - length
                        || run.signature & !allowed != 0
                        || previous == Some(run.signature)
                    {
                        return Err(CompactError::Step);
                    }
                    previous = Some(run.signature);
                    length += run.len;
                }
                if length == 0 {
                    return Err(CompactError::Step);
                }
            }
        }
        let mut hits = vec![None; atom_count];
        let mut append = |offset: usize, len: usize, mut bits: u64| {
            let first = self.lo + offset;
            let last = first + len - 1;
            while bits != 0 {
                let atom = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let entry = hits[atom].get_or_insert(SourceHit {
                    source: self.source,
                    changed_steps: 0,
                    first_depth: first,
                    last_depth: first,
                });
                entry.changed_steps += len;
                entry.last_depth = last;
            }
        };
        match &self.payload {
            TemporalGradientPayload::Dense(values) => {
                for (offset, &signature) in values.iter().enumerate() {
                    append(offset, 1, signature);
                }
            }
            TemporalGradientPayload::Runs(runs) => {
                let mut offset = 0;
                for run in runs {
                    append(offset, run.len, run.signature);
                    offset += run.len;
                }
            }
        }
        Ok(hits
            .into_iter()
            .enumerate()
            .filter_map(|(atom, hit)| hit.map(|h| (atom, h)))
            .collect())
    }
}

/// Joint differential output with bounded logical gradient payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalDifferentialAdaptive {
    pub sensitivities: Vec<TemporalSensitivityAdaptive>,
    pub hessians: Vec<TemporalHessian>,
}

struct AdaptiveGradientOutput {
    anchors: usize,
    payload: TemporalGradientPayload,
}

impl GradientOutput for AdaptiveGradientOutput {
    type Profile = TemporalSensitivityAdaptive;

    fn for_anchors(anchors: usize) -> Self {
        Self {
            anchors,
            payload: TemporalGradientPayload::Runs(Vec::new()),
        }
    }

    fn append_interval(&mut self, offset: usize, end: usize, signature: u64) {
        let TemporalGradientPayload::Runs(runs) = &mut self.payload else {
            if let TemporalGradientPayload::Dense(values) = &mut self.payload {
                values.append_interval(offset, end, signature);
            }
            return;
        };
        if let Some(last) = runs.last_mut() {
            if last.signature == signature {
                last.len += end - offset;
                return;
            }
        }
        let next_bytes = (runs.len() + 1) * core::mem::size_of::<TemporalGradientRun>();
        let dense_bytes = self.anchors * core::mem::size_of::<u64>();
        // Run count is monotone. Once the threshold is crossed, no future
        // interval can make runs strictly smaller than the dense payload.
        // Ties prefer dense. Convert the prefix once, never oscillate.
        if next_bytes >= dense_bytes {
            let mut dense = Vec::with_capacity(self.anchors);
            for run in runs.iter() {
                dense.resize(dense.len() + run.len, run.signature);
            }
            debug_assert_eq!(dense.len(), offset);
            dense.resize(end, signature);
            self.payload = TemporalGradientPayload::Dense(dense);
        } else {
            runs.push(TemporalGradientRun {
                len: end - offset,
                signature,
            });
        }
    }

    fn finish(self, source: usize, lo: usize) -> Self::Profile {
        TemporalSensitivityAdaptive {
            source,
            lo,
            payload: self.payload,
        }
    }
}

trait GradientOutput {
    type Profile;

    fn for_anchors(anchors: usize) -> Self;
    fn append_interval(&mut self, offset: usize, end: usize, signature: u64);
    fn finish(self, source: usize, lo: usize) -> Self::Profile;
}

impl GradientOutput for Vec<u64> {
    type Profile = TemporalSensitivity;

    fn for_anchors(anchors: usize) -> Self {
        Self::with_capacity(anchors)
    }

    fn append_interval(&mut self, offset: usize, end: usize, signature: u64) {
        debug_assert_eq!(self.len(), offset);
        self.resize(end, signature);
    }

    fn finish(self, source: usize, lo: usize) -> Self::Profile {
        TemporalSensitivity {
            source,
            lo,
            signatures: self,
        }
    }
}

impl GradientOutput for Vec<TemporalGradientRun> {
    type Profile = TemporalSensitivityRuns;

    fn for_anchors(_anchors: usize) -> Self {
        Self::new()
    }

    fn append_interval(&mut self, offset: usize, end: usize, signature: u64) {
        let len = end - offset;
        if let Some(last) = self.last_mut() {
            if last.signature == signature {
                last.len += len;
                return;
            }
        }
        self.push(TemporalGradientRun { len, signature });
    }

    fn finish(self, source: usize, lo: usize) -> Self::Profile {
        TemporalSensitivityRuns {
            source,
            lo,
            runs: self,
        }
    }
}

/// Separate conservative work limit for scalar anchor-by-anchor updates.
/// Unlike the bitset budget, this admission includes the anchor count.
pub const MAX_INCREMENTAL_TEMPORAL_WORK: usize = 8_000_000;

fn admit_incremental_temporal(
    anf: &TemporalAnf,
    sources: usize,
    anchors: usize,
) -> Result<(), CompactError> {
    let n = anf.atoms.len();
    let term_work: usize = anf
        .monomials
        .iter()
        .map(|term| {
            let degree = term.count_ones() as usize;
            1 + 4 * degree + 4 * pair_count(degree)
        })
        .sum();
    let per_anchor = 1 + 2 * n + pair_count(n) + term_work;
    if per_anchor.saturating_mul(sources).saturating_mul(anchors) > MAX_INCREMENTAL_TEMPORAL_WORK {
        return Err(CompactError::Budget);
    }
    Ok(())
}

fn pair_count(n: usize) -> usize {
    n * n.saturating_sub(1) / 2
}

fn pair_offset(first: usize, second: usize) -> usize {
    pair_count(second) + first
}

fn admit_hessian(monomials: &[u64], sources: usize) -> Result<(), CompactError> {
    let per_source: usize = monomials
        .iter()
        .map(|term| pair_count(term.count_ones() as usize))
        .sum();
    if per_source.saturating_mul(sources) > MAX_HESSIAN_PAIR_UPDATES {
        return Err(CompactError::Budget);
    }
    Ok(())
}

// Compact structural pair layout, compiled once per admitted query.
// A pair can occur in a mixed derivative iff some canonical monomial
// contains both variables. Contextual cancellation is handled later.
struct HessianLayout {
    slots: Vec<u16>,
    coordinates: Vec<(usize, usize)>,
}

impl HessianLayout {
    fn new(atom_count: usize, monomials: &[u64]) -> Self {
        let mut slots = vec![u16::MAX; pair_count(atom_count)];
        for &term in monomials {
            let mut first_bits = term;
            while first_bits != 0 {
                let first = first_bits.trailing_zeros() as usize;
                first_bits &= first_bits - 1;
                let mut second_bits = first_bits;
                while second_bits != 0 {
                    let second = second_bits.trailing_zeros() as usize;
                    second_bits &= second_bits - 1;
                    slots[pair_offset(first, second)] = 0;
                }
            }
        }
        let mut coordinates = Vec::new();
        for second in 1..atom_count {
            for first in 0..second {
                let slot = &mut slots[pair_offset(first, second)];
                if *slot != u16::MAX {
                    *slot = u16::try_from(coordinates.len()).expect("bounded pair count");
                    coordinates.push((first, second));
                }
            }
        }
        Self { slots, coordinates }
    }

    fn slot(&self, pair: usize) -> usize {
        let slot = self.slots[pair];
        debug_assert_ne!(slot, u16::MAX);
        usize::from(slot)
    }
}

/// Reusable immutable structural plan for a canonical temporal ANF.
/// The borrowed polynomial cannot change while the plan exists.
/// Each execution still validates its report, window and work admission.
pub struct TemporalHessianPlan<'a> {
    anf: &'a TemporalAnf,
    constant_pairs: Vec<(usize, usize)>,
    higher_terms: Vec<u64>,
    higher_support: u64,
    layout: Option<HessianLayout>,
}

impl<'a> TemporalHessianPlan<'a> {
    pub fn new(anf: &'a TemporalAnf) -> Self {
        let mut constant_pairs = Vec::new();
        let mut higher_terms = Vec::new();
        let mut higher_support = 0_u64;
        for &term in &anf.monomials {
            match term.count_ones() {
                0 | 1 => {}
                2 => {
                    let first = term.trailing_zeros() as usize;
                    let second = (u64::BITS - 1 - term.leading_zeros()) as usize;
                    constant_pairs.push((first, second));
                }
                _ => {
                    higher_terms.push(term);
                    higher_support |= term;
                }
            }
        }
        constant_pairs.sort_unstable_by_key(|&(first, second)| (second, first));
        let layout = if higher_terms.is_empty() {
            None
        } else {
            Some(HessianLayout::new(anf.atoms.len(), &anf.monomials))
        };
        Self {
            anf,
            constant_pairs,
            higher_terms,
            higher_support,
            layout,
        }
    }

    // The chosen kernel owns only the arrays it actually reads.
    // Quadratic-only plans still use the ordinary gradient prefix path.
    fn joint_scratch(
        &self,
        mode: JointBitsetMode,
    ) -> (SensitivityScratch, Option<HessianScratch<'_>>) {
        let n = self.anf.atoms.len();
        let needs_prefix = self.layout.is_none()
            || !matches!(
                mode,
                JointBitsetMode::WordLocal | JointBitsetMode::PopulationMasks
            );
        (
            SensitivityScratch::new_with_prefix(n, needs_prefix),
            self.layout
                .as_ref()
                .map(|layout| HessianScratch::new_for_joint(n, layout, mode)),
        )
    }

    /// Number of temporal pair masks required by each execution.
    /// Constant-only plans need no pair masks.
    pub fn pair_mask_count(&self) -> usize {
        self.layout
            .as_ref()
            .map_or(0, |layout| layout.coordinates.len())
    }
}

/// Caller-owned reusable execution buffers bound to one immutable plan.
/// No report references or cached query results are retained. The buffers
/// are cleared after each execution (not a secure memory-erasure API).
pub struct TemporalHessianWorkspace<'p, 'a> {
    plan: &'p TemporalHessianPlan<'a>,
    scratch: Option<HessianScratch<'p>>,
}

impl<'p, 'a> TemporalHessianWorkspace<'p, 'a> {
    pub fn new(plan: &'p TemporalHessianPlan<'a>) -> Self {
        let scratch = plan
            .layout
            .as_ref()
            .map(|layout| HessianScratch::new(plan.anf.atoms.len(), layout));
        Self { plan, scratch }
    }

    /// Logical mask payload bytes, excluding vector metadata and capacity.
    pub fn scratch_bytes(&self) -> usize {
        self.scratch.as_ref().map_or(0, |scratch| {
            (scratch.atoms.len()
                + scratch.prefix.len()
                + scratch.suffix.len()
                + scratch.pairs.len())
                * core::mem::size_of::<[u64; DEPTH_WORDS]>()
        })
    }

    fn clear(&mut self) {
        if let Some(scratch) = &mut self.scratch {
            scratch.atoms.fill([0; DEPTH_WORDS]);
            scratch.prefix.fill([0; DEPTH_WORDS]);
            scratch.suffix.fill([0; DEPTH_WORDS]);
            scratch.pairs.fill([0; DEPTH_WORDS]);
        }
    }
}

struct HessianScratch<'a> {
    layout: &'a HessianLayout,
    atoms: Vec<[u64; DEPTH_WORDS]>,
    prefix: Vec<[u64; DEPTH_WORDS]>,
    suffix: Vec<[u64; DEPTH_WORDS]>,
    pairs: Vec<[u64; DEPTH_WORDS]>,
}

impl<'a> HessianScratch<'a> {
    fn new(atom_count: usize, layout: &'a HessianLayout) -> Self {
        Self::new_for_joint(atom_count, layout, JointBitsetMode::Separate)
    }

    fn new_for_joint(atom_count: usize, layout: &'a HessianLayout, mode: JointBitsetMode) -> Self {
        let separate = mode == JointBitsetMode::Separate;
        let needs_suffix = !matches!(
            mode,
            JointBitsetMode::WordLocal | JointBitsetMode::PopulationMasks
        );
        Self {
            layout,
            atoms: vec![[0; DEPTH_WORDS]; if separate { atom_count } else { 0 }],
            prefix: vec![[0; DEPTH_WORDS]; if separate { atom_count + 1 } else { 0 }],
            suffix: vec![[0; DEPTH_WORDS]; if needs_suffix { atom_count + 1 } else { 0 }],
            pairs: vec![[0; DEPTH_WORDS]; layout.coordinates.len()],
        }
    }

    fn accumulate(
        &mut self,
        constant_pairs: &[(usize, usize)],
        higher_terms: &[u64],
        window: [u64; DEPTH_WORDS],
    ) {
        self.pairs.fill([0; DEPTH_WORDS]);
        for &(first, second) in constant_pairs {
            self.pairs[self.layout.slot(pair_offset(first, second))] = window;
        }
        for &monomial in higher_terms {
            debug_assert!(monomial.count_ones() >= 3);
            let mut ids = [0_usize; MAX_ANF_ATOMS];
            let mut count = 0;
            let mut bits = monomial;
            self.prefix[0] = window;
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                ids[count] = i;
                self.prefix[count + 1] =
                    core::array::from_fn(|w| self.prefix[count][w] & self.atoms[i][w]);
                count += 1;
            }
            self.suffix[count] = window;
            for (k, &i) in ids[..count].iter().enumerate().rev() {
                self.suffix[k] = core::array::from_fn(|w| self.atoms[i][w] & self.suffix[k + 1][w]);
            }
            // The product for D_i D_j excludes both chosen factors.
            // Prefix and suffix are shared; extend the middle incrementally.
            for (k, &first) in ids[..count].iter().enumerate() {
                let mut middle = self.prefix[k];
                for (l, &second) in ids[..count].iter().enumerate().skip(k + 1) {
                    let pair = &mut self.pairs[self.layout.slot(pair_offset(first, second))];
                    for (w, word) in middle.iter_mut().enumerate() {
                        pair[w] ^= *word & self.suffix[l + 1][w];
                        *word &= self.atoms[second][w];
                    }
                }
            }
        }
    }

    // Accumulate both orders using the same products. The gradient
    // owns the atom masks and prefix buffer; this scratch supplies
    // suffix and pair storage. No atom-mask copy is needed.
    fn accumulate_fused(
        &mut self,
        gradient: &mut SensitivityScratch,
        monomials: &[u64],
        window: [u64; DEPTH_WORDS],
        specialize: bool,
    ) {
        self.pairs.fill([0; DEPTH_WORDS]);
        gradient.derivatives.fill([0; DEPTH_WORDS]);
        let mut zero_atoms = 0_u64;
        if specialize {
            for (i, mask) in gradient.atoms.iter().enumerate() {
                if mask.iter().all(|&word| word == 0) {
                    zero_atoms |= 1_u64 << i;
                }
            }
        }
        for &term in monomials {
            let degree = term.count_ones() as usize;
            if degree == 0 {
                continue;
            }
            let first = term.trailing_zeros() as usize;
            if degree == 1 {
                for (d, w) in gradient.derivatives[first].iter_mut().zip(window) {
                    *d ^= w;
                }
                continue;
            }
            if degree == 2 {
                let second = (u64::BITS - 1 - term.leading_zeros()) as usize;
                let pair = &mut self.pairs[self.layout.slot(pair_offset(first, second))];
                for (w, &active) in window.iter().enumerate() {
                    gradient.derivatives[first][w] ^= gradient.atoms[second][w];
                    gradient.derivatives[second][w] ^= gradient.atoms[first][w];
                    pair[w] ^= active;
                }
                continue;
            }
            let missing = term & zero_atoms;
            match missing.count_ones() {
                0 => {}
                1 => {
                    let absent = missing.trailing_zeros() as usize;
                    let mut ids = [0_usize; MAX_ANF_ATOMS];
                    let mut count = 0;
                    let mut bits = term & !missing;
                    gradient.prefix[0] = window;
                    while bits != 0 {
                        let i = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        ids[count] = i;
                        gradient.prefix[count + 1] = core::array::from_fn(|w| {
                            gradient.prefix[count][w] & gradient.atoms[i][w]
                        });
                        count += 1;
                    }
                    for (d, w) in gradient.derivatives[absent]
                        .iter_mut()
                        .zip(gradient.prefix[count])
                    {
                        *d ^= w;
                    }
                    let mut suffix = window;
                    for k in (0..count).rev() {
                        let other = ids[k];
                        let (first, second) = (absent.min(other), absent.max(other));
                        let pair = &mut self.pairs[self.layout.slot(pair_offset(first, second))];
                        for (w, word) in suffix.iter_mut().enumerate() {
                            pair[w] ^= gradient.prefix[k][w] & *word;
                            *word &= gradient.atoms[other][w];
                        }
                    }
                    continue;
                }
                2 => {
                    let first = missing.trailing_zeros() as usize;
                    let second = (u64::BITS - 1 - missing.leading_zeros()) as usize;
                    let mut product = window;
                    let mut bits = term & !missing;
                    while bits != 0 {
                        let i = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        for (word, factor) in product.iter_mut().zip(gradient.atoms[i]) {
                            *word &= factor;
                        }
                    }
                    let pair = &mut self.pairs[self.layout.slot(pair_offset(first, second))];
                    for (word, value) in pair.iter_mut().zip(product) {
                        *word ^= value;
                    }
                    continue;
                }
                // Differentiating at most two factors cannot remove
                // three identically zero factors from the product.
                _ => continue,
            }
            let mut ids = [0_usize; MAX_ANF_ATOMS];
            let mut count = 0;
            let mut bits = term;
            gradient.prefix[0] = window;
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                ids[count] = i;
                gradient.prefix[count + 1] =
                    core::array::from_fn(|w| gradient.prefix[count][w] & gradient.atoms[i][w]);
                count += 1;
            }
            self.suffix[count] = window;
            for (k, &i) in ids[..count].iter().enumerate().rev() {
                for w in 0..DEPTH_WORDS {
                    let right = self.suffix[k + 1][w];
                    gradient.derivatives[i][w] ^= gradient.prefix[k][w] & right;
                    self.suffix[k][w] = gradient.atoms[i][w] & right;
                }
            }
            for (k, &first) in ids[..count].iter().enumerate() {
                let mut middle = gradient.prefix[k];
                for (l, &second) in ids[..count].iter().enumerate().skip(k + 1) {
                    let pair = &mut self.pairs[self.layout.slot(pair_offset(first, second))];
                    for (w, word) in middle.iter_mut().enumerate() {
                        pair[w] ^= *word & self.suffix[l + 1][w];
                        *word &= gradient.atoms[second][w];
                    }
                }
            }
        }
    }

    // Word-local zero detection: absence on one word does not imply
    // absence on another. Products and XOR accumulation are lane-local.
    fn accumulate_word_local(
        &mut self,
        gradient: &mut SensitivityScratch,
        monomials: &[u64],
        window: [u64; DEPTH_WORDS],
    ) {
        self.pairs.fill([0; DEPTH_WORDS]);
        gradient.derivatives.fill([0; DEPTH_WORDS]);
        let mut ids = [0_usize; MAX_ANF_ATOMS];
        let mut prefix = [0_u64; MAX_ANF_ATOMS + 1];
        let mut suffix = [0_u64; MAX_ANF_ATOMS + 1];
        for (w, active) in window.into_iter().enumerate() {
            if active == 0 {
                continue;
            }
            let mut absent = 0_u64;
            for (i, mask) in gradient.atoms.iter().enumerate() {
                if mask[w] & active == 0 {
                    absent |= 1_u64 << i;
                }
            }
            for &term in monomials {
                if term == 0 {
                    continue;
                }
                let missing = term & absent;
                let zeros = missing.count_ones();
                if zeros > 2 {
                    continue;
                }
                let mut bits = term & !missing;
                let mut count = 0;
                prefix[0] = active;
                while bits != 0 {
                    let i = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    ids[count] = i;
                    prefix[count + 1] = prefix[count] & gradient.atoms[i][w];
                    count += 1;
                }
                if zeros == 2 {
                    let first = missing.trailing_zeros() as usize;
                    let second = (u64::BITS - 1 - missing.leading_zeros()) as usize;
                    self.pairs[self.layout.slot(pair_offset(first, second))][w] ^= prefix[count];
                    continue;
                }
                suffix[count] = active;
                for (k, &i) in ids[..count].iter().enumerate().rev() {
                    suffix[k] = suffix[k + 1] & gradient.atoms[i][w];
                }
                if zeros == 1 {
                    let first = missing.trailing_zeros() as usize;
                    gradient.derivatives[first][w] ^= prefix[count];
                    for (k, &i) in ids[..count].iter().enumerate() {
                        let pair = pair_offset(first.min(i), first.max(i));
                        self.pairs[self.layout.slot(pair)][w] ^= prefix[k] & suffix[k + 1];
                    }
                    continue;
                }
                for (k, &first) in ids[..count].iter().enumerate() {
                    gradient.derivatives[first][w] ^= prefix[k] & suffix[k + 1];
                    let mut middle = prefix[k];
                    for (l, &second) in ids[..count].iter().enumerate().skip(k + 1) {
                        let pair = pair_offset(first, second);
                        self.pairs[self.layout.slot(pair)][w] ^= middle & suffix[l + 1];
                        middle &= gradient.atoms[second][w];
                    }
                }
            }
        }
    }

    // Track disjoint populations of anchors with exactly zero, one,
    // or two missing factors. Anchors with more than two cannot
    // contribute to either order of derivative.
    fn accumulate_population_masks(
        &mut self,
        gradient: &mut SensitivityScratch,
        monomials: &[u64],
        window: [u64; DEPTH_WORDS],
    ) {
        self.pairs.fill([0; DEPTH_WORDS]);
        gradient.derivatives.fill([0; DEPTH_WORDS]);
        for (w, active) in window.into_iter().enumerate() {
            if active == 0 {
                continue;
            }
            for &term in monomials {
                if term == 0 {
                    continue;
                }
                let mut zero = active;
                let mut one = 0;
                let mut two = 0;
                let mut bits = term;
                while bits != 0 {
                    let i = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let present = gradient.atoms[i][w];
                    let missing = !present;
                    two = (two & present) | (one & missing);
                    one = (one & present) | (zero & missing);
                    zero &= present;
                    if zero | one | two == 0 {
                        break;
                    }
                }
                if zero | one | two == 0 {
                    continue;
                }
                let mut left = term;
                while left != 0 {
                    let first = left.trailing_zeros() as usize;
                    left &= left - 1;
                    let a = !gradient.atoms[first][w];
                    let grad = zero | (one & a);
                    gradient.derivatives[first][w] ^= grad;
                    // If neither a first-order population nor this
                    // factor can participate, skip its entire row.
                    if zero | one | (two & a) == 0 {
                        continue;
                    }
                    let mut right = left;
                    while right != 0 {
                        let second = right.trailing_zeros() as usize;
                        right &= right - 1;
                        let b = !gradient.atoms[second][w];
                        let mixed = grad | (one & b) | (two & a & b);
                        if mixed != 0 {
                            let slot = self.layout.slot(pair_offset(first, second));
                            self.pairs[slot][w] ^= mixed;
                        }
                    }
                }
            }
        }
    }

    fn summarize(&self, source: usize) -> TemporalHessian {
        let mut interactions = Vec::new();
        for (&(first, second), mask) in self.layout.coordinates.iter().zip(&self.pairs) {
            if let Some(hit) = summarize_depths(source, mask) {
                interactions.push(TemporalInteraction {
                    first_atom: first,
                    second_atom: second,
                    changed_steps: hit.changed_steps,
                    first_depth: hit.first_depth,
                    last_depth: hit.last_depth,
                });
            }
        }
        TemporalHessian {
            source,
            interactions,
        }
    }
}

/// A strictly later effect, with delay measured from the preceding event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainLink {
    pub target: EffectTarget,
    pub min_gap: usize,
    pub max_gap: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceHit {
    pub source: usize,
    pub changed_steps: usize,
    pub first_depth: usize,
    pub last_depth: usize,
}

fn validate_query(
    header: ReportHeader,
    target: EffectTarget,
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if matches!(target, EffectTarget::Coordinate(i) if i >= header.width) {
        return Err(CompactError::Step);
    }
    if lo == 0 || lo > hi || hi > header.horizon {
        return Err(CompactError::Step);
    }
    Ok(())
}

fn validate_joint_query(
    header: ReportHeader,
    targets: &[EffectTarget],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if targets.is_empty() {
        return Err(CompactError::Step);
    }
    for &target in targets {
        validate_query(header, target, lo, hi)?;
    }
    Ok(())
}

const DEPTH_WORDS: usize = MAX_HORIZON.div_ceil(64);

fn validate_motif(
    header: ReportHeader,
    terms: &[LaggedEffect],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if terms.is_empty() {
        return Err(CompactError::Step);
    }
    for term in terms {
        validate_query(header, term.target, lo, hi)?;
        if term.lag > header.horizon - hi {
            return Err(CompactError::Step);
        }
    }
    Ok(())
}

fn validate_elastic_motif(
    header: ReportHeader,
    terms: &[ElasticEffect],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if terms.is_empty() {
        return Err(CompactError::Step);
    }
    for term in terms {
        validate_query(header, term.target, lo, hi)?;
        if term.min_lag > term.max_lag || term.max_lag > header.horizon - hi {
            return Err(CompactError::Step);
        }
    }
    Ok(())
}

fn validate_signed_motif(
    header: ReportHeader,
    terms: &[SignedEffect],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if terms.is_empty() {
        return Err(CompactError::Step);
    }
    for &term in terms {
        validate_elastic_motif(header, &[term.effect()], lo, hi)?;
    }
    Ok(())
}

fn validate_clauses(
    header: ReportHeader,
    clauses: &[&[SignedEffect]],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    if clauses.is_empty() {
        return Err(CompactError::Step);
    }
    for clause in clauses {
        validate_signed_motif(header, clause, lo, hi)?;
    }
    Ok(())
}

fn validate_chain(
    header: ReportHeader,
    first: EffectTarget,
    links: &[ChainLink],
    lo: usize,
    hi: usize,
) -> Result<(), CompactError> {
    validate_query(header, first, lo, hi)?;
    let mut remaining = header.horizon - hi;
    for link in links {
        validate_query(header, link.target, lo, hi)?;
        if link.min_gap == 0 || link.min_gap > link.max_gap || link.max_gap > remaining {
            return Err(CompactError::Step);
        }
        remaining -= link.max_gap;
    }
    Ok(())
}

// Set inclusive one-based anchor depths. All callers clip to a
// validated horizon; neither shift can reach 64.
fn mark_depths(words: &mut [u64; DEPTH_WORDS], start: usize, end: usize) {
    let first = (start - 1) / 64;
    let last = (end - 1) / 64;
    let left = u64::MAX << ((start - 1) % 64);
    let right = u64::MAX >> (63 - (end - 1) % 64);
    if first == last {
        words[first] |= left & right;
    } else {
        words[first] |= left;
        words[first + 1..last].fill(u64::MAX);
        words[last] |= right;
    }
}

fn summarize_depths(source: usize, anchors: &[u64; DEPTH_WORDS]) -> Option<SourceHit> {
    let mut hit = None;
    for (i, &word) in anchors.iter().enumerate() {
        if word == 0 {
            continue;
        }
        let first = i * 64 + word.trailing_zeros() as usize + 1;
        let last = i * 64 + 64 - word.leading_zeros() as usize;
        let entry = hit.get_or_insert(SourceHit {
            source,
            changed_steps: 0,
            first_depth: first,
            last_depth: first,
        });
        entry.changed_steps += word.count_ones() as usize;
        entry.last_depth = last;
    }
    hit
}

fn depth_present(words: &[u64; DEPTH_WORDS], depth: usize) -> bool {
    words[(depth - 1) / 64] & (1_u64 << ((depth - 1) % 64)) != 0
}

/// Exact observed dynamics for a single source and anchor window.
/// Counts describe supported predicate assignments, not physical causes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalDynamicsProfile {
    pub source: usize,
    pub lo: usize,
    pub anchors: usize,
    pub support: u64,
    pub initial_assignment: u64,
    pub intervals: usize,
    pub atom_flips: usize,
    pub max_simultaneous_flips: usize,
    pub per_atom_flips: [usize; MAX_ANF_ATOMS],
    pub per_atom_active_anchors: [usize; MAX_ANF_ATOMS],
    /// Sum over transitions and changed atoms of their monomial incidence.
    /// Counts repeated incident terms separately.
    pub incident_term_visits: usize,
    /// Number of distinct affected monomials, summed over transitions.
    pub affected_terms: usize,
    /// Sum of degrees of distinct affected monomials.
    pub affected_factors: usize,
    /// Sum of choose(degree, 2) of distinct affected monomials.
    pub affected_pairs: usize,
}

/// BCD-67: comparable workload descriptors, not calibrated latency estimates.
/// Counts are deliberately separated by operation class; adding unlike
/// counts would silently assume equal machine costs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalSourceWork {
    pub source: usize,
    pub anchors: usize,
    /// Full fixed-width word visits in the profiler's activity pass.
    pub profile_activity_words: u64,
    /// Supported atom/word visits in the profiler's transition scan.
    pub profile_transition_words: u64,
    pub profile_atom_flips: u64,
    pub profile_incidence_visits: u64,
    /// Prefix and reverse factor/word loop iterations for the gradient.
    pub bitset_gradient_factor_words: u64,
    /// Prefix and suffix factor/word iterations for higher-order terms.
    pub bitset_hessian_factor_words: u64,
    /// Inner pair/word iterations for higher-order terms.
    pub bitset_hessian_pair_words: u64,
    /// Pair-mask words visited by the Hessian summary (zero for a
    /// constant-only plan, which does not allocate pair masks).
    pub bitset_hessian_summary_words: u64,
    pub incremental_initial_terms: u64,
    pub incremental_initial_factors: u64,
    pub incremental_incidence_visits: u64,
    pub incremental_affected_terms: u64,
    pub incremental_affected_factors: u64,
    /// Upper bound on unordered pair toggles inside initialization and
    /// old/new term contributions, before XOR cancellation.
    pub incremental_pair_toggle_bound: u64,
    /// All row observations, including the final interval closure.
    pub incremental_row_observations: u64,
    /// Dense gradient payload elements for either engine.
    pub dense_signature_elements: u64,
}

/// Exact count descriptors for an admitted joint gradient/Hessian query.
/// The profiler itself has a separate incidence build and per-source
/// mask pass. No automatic dispatch or measured speed claim is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalWorkModel {
    pub algebraic: TemporalAlgebraicProfile,
    pub profile_incidence_entries: u64,
    pub sources: Vec<TemporalSourceWork>,
}

/// BCD-69: opt-in policy for the two exact dense-output engines.
/// Coefficient order matches the BCD-68 calibration panel. No policy
/// is embedded in the library and no host's timings are assumed portable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalLinearCost<const N: usize> {
    pub intercept_ns: f64,
    pub coefficients_ns: [f64; N],
}

impl<const N: usize> TemporalLinearCost<N> {
    fn valid(&self) -> bool {
        self.intercept_ns.is_finite()
            && self.intercept_ns >= 0.0
            && self
                .coefficients_ns
                .iter()
                .all(|&c| c.is_finite() && c >= 0.0)
    }

    fn predict(&self, features: [u64; N]) -> f64 {
        self.coefficients_ns
            .iter()
            .zip(features)
            .fold(self.intercept_ns, |sum, (&c, x)| sum + c * x as f64)
    }
}

/// Feature order for importing BCD-68 calibration coefficients.
pub const BCD_BITSET_COST_FIELDS: [&str; 7] = [
    "sources",
    "report_bytes",
    "anchors",
    "gradient_words",
    "hessian_factor_words",
    "hessian_pair_words",
    "hessian_summary_words",
];

pub const BCD_EVENT_COST_FIELDS: [&str; 10] = [
    "sources",
    "report_bytes",
    "anchors",
    "initial_terms",
    "initial_factors",
    "incidence_visits",
    "affected_terms",
    "affected_factors",
    "pair_bound",
    "row_observations",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalDispatchPolicy {
    pub bitset: TemporalLinearCost<7>,
    pub event: TemporalLinearCost<10>,
    /// Caller-supplied estimate of the additional profiling cost for
    /// this query, in ns. It is not a measured or guaranteed upper bound.
    pub profile_cost_ns: f64,
    pub min_savings_ns: f64,
}

impl TemporalDispatchPolicy {
    fn valid(&self) -> bool {
        self.bitset.valid()
            && self.event.valid()
            && self.profile_cost_ns.is_finite()
            && self.profile_cost_ns >= 0.0
            && self.min_savings_ns.is_finite()
            && self.min_savings_ns >= 0.0
    }
}

/// BCD-70: static cost model without temporal mask reconstruction.
/// Both engines use identical cheap features, fitted on DEV only.
pub const BCD_STATIC_COST_FIELDS: [&str; 7] = [
    "sources",
    "report_bytes",
    "anchors",
    "atoms",
    "initial_terms",
    "initial_factors",
    "hessian_pair_words",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalStaticPolicy {
    pub bitset: TemporalLinearCost<7>,
    pub event: TemporalLinearCost<7>,
    pub min_savings_ns: f64,
}

impl TemporalStaticPolicy {
    fn valid(&self) -> bool {
        self.bitset.valid()
            && self.event.valid()
            && self.min_savings_ns.is_finite()
            && self.min_savings_ns >= 0.0
    }
}

fn static_cost_features(
    anf: &TemporalAnf,
    sources: usize,
    report_bytes: usize,
    anchors: usize,
) -> [u64; 7] {
    let mut factors = 0;
    let mut higher_pairs = 0;
    for &term in &anf.monomials {
        let degree = term.count_ones() as u64;
        factors += degree;
        if degree >= 3 {
            higher_pairs += degree * (degree - 1) / 2;
        }
    }
    let sources = sources as u64;
    [
        sources,
        report_bytes as u64,
        anchors as u64 * sources,
        anf.atoms.len() as u64,
        anf.monomials.len() as u64 * sources,
        factors * sources,
        higher_pairs * DEPTH_WORDS as u64 * sources,
    ]
}

/// BCD-77 ordered features: the BCD-70 contract plus active word count
/// across sources. No report mask extraction is needed for selection.
pub const BCD_MULTI_COST_FIELDS: [&str; 8] = [
    "sources",
    "report_bytes",
    "anchors",
    "atoms",
    "initial_terms",
    "initial_factors",
    "hessian_pair_words",
    "active_words",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalMultiEngine {
    WordLocal,
    Population,
    PairTransitions,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalMultiPolicy {
    /// Ordered costs: word-local, population, pair transitions.
    pub costs: [TemporalLinearCost<8>; 3],
    pub min_savings_ns: f64,
}

impl TemporalMultiPolicy {
    fn valid(&self) -> bool {
        self.costs.iter().all(TemporalLinearCost::valid)
            && self.min_savings_ns.is_finite()
            && self.min_savings_ns >= 0.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemporalMultiSelection {
    pub engine: TemporalMultiEngine,
    /// None means the estimate was nonfinite or the engine not admitted.
    pub estimates_ns: [Option<f64>; 3],
    pub result: TemporalDifferentials,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalEngine {
    Bitset,
    PairTransitions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalDispatchReason {
    NoPolicy,
    IncrementalBudget,
    NonFiniteEstimate,
    InsufficientSavings,
    PredictedSavings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemporalSelectedDifferentials {
    pub engine: TemporalEngine,
    pub reason: TemporalDispatchReason,
    /// Predicted bitset and event costs, excluding profiling.
    pub estimates_ns: Option<(f64, f64)>,
    pub result: TemporalDifferentials,
}

impl TemporalWorkModel {
    // Use the identical ordered feature contract as the offline model.
    fn cost_features(&self, report_bytes: usize) -> ([u64; 7], [u64; 10]) {
        let common = [
            self.sources.len() as u64,
            report_bytes as u64,
            self.sources.iter().map(|w| w.anchors as u64).sum(),
        ];
        let mut bitset = [0; 7];
        let mut event = [0; 10];
        bitset[..3].copy_from_slice(&common);
        event[..3].copy_from_slice(&common);
        for w in &self.sources {
            for (total, value) in bitset[3..].iter_mut().zip([
                w.bitset_gradient_factor_words,
                w.bitset_hessian_factor_words,
                w.bitset_hessian_pair_words,
                w.bitset_hessian_summary_words,
            ]) {
                *total += value;
            }
            for (total, value) in event[3..].iter_mut().zip([
                w.incremental_initial_terms,
                w.incremental_initial_factors,
                w.incremental_incidence_visits,
                w.incremental_affected_terms,
                w.incremental_affected_factors,
                w.incremental_pair_toggle_bound,
                w.incremental_row_observations,
            ]) {
                *total += value;
            }
        }
        (bitset, event)
    }
}

fn describe_source_work(
    algebraic: &TemporalAlgebraicProfile,
    dynamics: &TemporalDynamicsProfile,
) -> TemporalSourceWork {
    // All values originate from a bounded ANF and admitted report.
    // u64 keeps the counters independent of target pointer width.
    let words = DEPTH_WORDS as u64;
    let active = algebraic.support.count_ones() as u64;
    let factors = algebraic.factor_occurrences as u64;
    let higher_factors = algebraic.higher_atom_incidence.iter().sum::<usize>() as u64;
    let transition_words = if dynamics.anchors == 1 {
        0
    } else {
        let hi = dynamics.lo + dynamics.anchors - 1;
        ((hi - 1) / 64 - dynamics.lo / 64 + 1) as u64
    };
    TemporalSourceWork {
        source: dynamics.source,
        anchors: dynamics.anchors,
        profile_activity_words: active * words,
        profile_transition_words: active * transition_words,
        profile_atom_flips: dynamics.atom_flips as u64,
        profile_incidence_visits: dynamics.incident_term_visits as u64,
        bitset_gradient_factor_words: 2 * factors * words,
        bitset_hessian_factor_words: 2 * higher_factors * words,
        bitset_hessian_pair_words: algebraic.higher_pair_occurrences as u64 * words,
        bitset_hessian_summary_words: if higher_factors == 0 {
            0
        } else {
            algebraic.structural_pairs as u64 * words
        },
        incremental_initial_terms: algebraic.monomial_count as u64,
        incremental_initial_factors: factors,
        incremental_incidence_visits: dynamics.incident_term_visits as u64,
        incremental_affected_terms: dynamics.affected_terms as u64,
        incremental_affected_factors: dynamics.affected_factors as u64,
        incremental_pair_toggle_bound: algebraic.pair_occurrences as u64
            + 2 * dynamics.affected_pairs as u64,
        incremental_row_observations: algebraic.atom_count as u64 * (dynamics.intervals as u64 + 1),
        dense_signature_elements: dynamics.anchors as u64,
    }
}

// Query-local incidence index. Built once and reused across sources.
// Lowest changed atom owns a monomial when several factors flip.
struct DynamicsIncidence {
    terms: Vec<Vec<u64>>,
}

impl DynamicsIncidence {
    fn new(anf: &TemporalAnf) -> Self {
        let mut terms = vec![Vec::new(); anf.atoms.len()];
        for &term in &anf.monomials {
            let mut active = term;
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                active &= active - 1;
                terms[i].push(term);
            }
        }
        Self { terms }
    }

    fn observe(&self, delta: u64, profile: &mut TemporalDynamicsProfile) {
        profile.intervals += 1;
        let flips = delta.count_ones() as usize;
        profile.atom_flips += flips;
        profile.max_simultaneous_flips = profile.max_simultaneous_flips.max(flips);
        let mut active = delta;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            let bit = 1_u64 << i;
            active &= active - 1;
            profile.per_atom_flips[i] += 1;
            profile.incident_term_visits += self.terms[i].len();
            for &term in &self.terms[i] {
                if term & delta & (bit - 1) != 0 {
                    continue;
                }
                let degree = term.count_ones() as usize;
                profile.affected_terms += 1;
                profile.affected_factors += degree;
                profile.affected_pairs += pair_count(degree);
            }
        }
    }
}

fn describe_temporal_dynamics(
    masks: &[[u64; DEPTH_WORDS]],
    support: u64,
    incidence: &DynamicsIncidence,
    source: usize,
    lo: usize,
    hi: usize,
) -> TemporalDynamicsProfile {
    let mut profile = TemporalDynamicsProfile {
        source,
        lo,
        anchors: hi - lo + 1,
        support,
        initial_assignment: initial_assignment(masks, support, lo),
        intervals: 1,
        atom_flips: 0,
        max_simultaneous_flips: 0,
        per_atom_flips: [0; MAX_ANF_ATOMS],
        per_atom_active_anchors: [0; MAX_ANF_ATOMS],
        incident_term_visits: 0,
        affected_terms: 0,
        affected_factors: 0,
        affected_pairs: 0,
    };
    let mut window = [0; DEPTH_WORDS];
    mark_depths(&mut window, lo, hi);
    let mut active = support;
    while active != 0 {
        let i = active.trailing_zeros() as usize;
        active &= active - 1;
        profile.per_atom_active_anchors[i] = masks[i]
            .iter()
            .zip(window)
            .map(|(&word, allowed)| (word & allowed).count_ones() as usize)
            .sum();
    }
    visit_assignment_changes(masks, support, lo, hi, |_, delta| {
        incidence.observe(delta, &mut profile);
    });
    profile
}

// Exact transition stream, relative to the first requested anchor.
struct AssignmentTransitions {
    initial: u64,
    changes: Vec<(usize, u64)>,
}

impl AssignmentTransitions {
    fn from_masks(masks: &[[u64; DEPTH_WORDS]], support: u64, lo: usize, hi: usize) -> Self {
        let initial = initial_assignment(masks, support, lo);
        let mut changes = Vec::new();
        visit_assignment_changes(masks, support, lo, hi, |offset, delta| {
            changes.push((offset, delta));
        });
        Self { initial, changes }
    }
}

fn initial_assignment(masks: &[[u64; DEPTH_WORDS]], support: u64, lo: usize) -> u64 {
    let mut initial = 0;
    let mut active = support;
    while active != 0 {
        let i = active.trailing_zeros() as usize;
        active &= active - 1;
        if depth_present(&masks[i], lo) {
            initial |= 1_u64 << i;
        }
    }
    initial
}

// Stream ordered transitions with one fixed-size word-local accumulator.
// No horizon-sized event list, and no transition outside the anchor window.
fn visit_assignment_changes(
    masks: &[[u64; DEPTH_WORDS]],
    support: u64,
    lo: usize,
    hi: usize,
    mut visit: impl FnMut(usize, u64),
) {
    if lo == hi || support == 0 {
        return;
    }
    let mut window = [0; DEPTH_WORDS];
    mark_depths(&mut window, lo + 1, hi);
    for (w, &allowed) in window.iter().enumerate() {
        if allowed == 0 {
            continue;
        }
        let mut deltas = [0_u64; 64];
        let mut occupied = 0;
        let mut active = support;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            active &= active - 1;
            let current = masks[i][w];
            let carry = if w == 0 { 0 } else { masks[i][w - 1] >> 63 };
            let previous = (current << 1) | carry;
            let mut flips = (current ^ previous) & allowed;
            occupied |= flips;
            while flips != 0 {
                let bit = flips.trailing_zeros() as usize;
                flips &= flips - 1;
                deltas[bit] |= 1_u64 << i;
            }
        }
        while occupied != 0 {
            let bit = occupied.trailing_zeros() as usize;
            occupied &= occupied - 1;
            visit(w * 64 + bit + 1 - lo, deltas[bit]);
        }
    }
}

fn accumulate_differential_interval(
    engine: &IncrementalDifferential<'_>,
    signatures: &mut impl GradientOutput,
    interactions: &mut [Option<TemporalInteraction>],
    lo: usize,
    offset: usize,
    end: usize,
) {
    signatures.append_interval(offset, end, engine.gradient());
    let depth = lo + offset;
    let last_depth = lo + end - 1;
    for (first, &row) in engine.hessian_rows().iter().enumerate() {
        let bit = 1_u64 << first;
        let mut right = row & !(bit | (bit - 1));
        while right != 0 {
            let second = right.trailing_zeros() as usize;
            right &= right - 1;
            let entry =
                interactions[pair_offset(first, second)].get_or_insert(TemporalInteraction {
                    first_atom: first,
                    second_atom: second,
                    changed_steps: 0,
                    first_depth: depth,
                    last_depth: depth,
                });
            entry.changed_steps += end - offset;
            entry.last_depth = last_depth;
        }
    }
}

// Open intervals are closed only when the corresponding Hessian bit
// turns off, or at the exclusive end of the requested window.
struct HessianTransitionAccumulator {
    previous: [u64; MAX_ANF_ATOMS],
    opened: Vec<usize>,
}

impl HessianTransitionAccumulator {
    fn new(n: usize) -> Self {
        Self {
            previous: [0; MAX_ANF_ATOMS],
            opened: vec![0; pair_count(n)],
        }
    }

    fn observe(
        &mut self,
        rows: &[u64],
        depth: usize,
        interactions: &mut [Option<TemporalInteraction>],
    ) {
        for (first, &row) in rows.iter().enumerate() {
            let bit = 1_u64 << first;
            let upper = row & !(bit | (bit - 1));
            let mut changed = upper ^ self.previous[first];
            self.previous[first] = upper;
            while changed != 0 {
                let second = changed.trailing_zeros() as usize;
                let second_bit = 1_u64 << second;
                changed &= changed - 1;
                let slot = pair_offset(first, second);
                if upper & second_bit != 0 {
                    self.opened[slot] = depth;
                    interactions[slot].get_or_insert(TemporalInteraction {
                        first_atom: first,
                        second_atom: second,
                        changed_steps: 0,
                        first_depth: depth,
                        last_depth: depth,
                    });
                } else {
                    let entry = interactions[slot].as_mut().expect("open interaction");
                    entry.changed_steps += depth - self.opened[slot];
                    entry.last_depth = depth - 1;
                    self.opened[slot] = 0;
                }
            }
        }
    }
}

// Propagate valid suffix dates backwards. The nearest feasible successor
// at or after depth + min_gap is sufficient to decide the bounded edge.
fn retain_predecessors(
    current: &mut [u64; DEPTH_WORDS],
    suffix: &[u64; DEPTH_WORDS],
    horizon: usize,
    min_gap: usize,
    max_gap: usize,
) {
    let mut nearest = None;
    for depth in (1..=horizon).rev() {
        if depth <= horizon - min_gap && depth_present(suffix, depth + min_gap) {
            nearest = Some(depth + min_gap);
        }
        if nearest.is_none_or(|next| next - depth > max_gap) {
            current[(depth - 1) / 64] &= !(1_u64 << ((depth - 1) % 64));
        }
    }
}

// Query-local target routing: a coordinate can feed several distinct
// temporal predicates. Construct only after validating the complete ANF.
struct AtomTargetIndex {
    coordinates: [u64; MAX_STATE_BITS],
    requested: [u8; MAX_STATE_BITS / 8],
    readout: u64,
    support: u64,
}

impl AtomTargetIndex {
    fn new(anf: &TemporalAnf, support: u64) -> Self {
        let mut index = Self {
            coordinates: [0; MAX_STATE_BITS],
            requested: [0; MAX_STATE_BITS / 8],
            readout: 0,
            support,
        };
        let mut active = support;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            let bit = 1_u64 << i;
            active &= active - 1;
            match anf.atoms[i].target {
                EffectTarget::Coordinate(target) => {
                    index.coordinates[target] |= bit;
                    index.requested[target / 8] |= 1 << (target % 8);
                }
                EffectTarget::Readout => index.readout |= bit,
            }
        }
        index
    }

    fn matching(&self, run: &RunView<'_>, anf: &TemporalAnf) -> u64 {
        // Intersect encoded bitmaps with the requested coordinate mask.
        // Byte order is exactly the on-wire order; no alignment assumption.
        // Keep individual membership for small supports or wide sparse runs.
        // These dispatch thresholds are structural, not latency-tuned.
        if let RunPayload::Bitmap(bitmap) = run.payload {
            if bitmap.len() <= self.support.count_ones() as usize {
                let mut matching = if run.readout_changed { self.readout } else { 0 };
                for (j, (&observed, &requested)) in bitmap.iter().zip(&self.requested).enumerate() {
                    let mut bits = observed & requested;
                    while bits != 0 {
                        let coordinate = j * 8 + bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        matching |= self.coordinates[coordinate];
                    }
                }
                return matching;
            }
        }
        if let RunPayload::Sparse(indices) = run.payload {
            if indices.len() <= self.support.count_ones() as usize {
                let mut matching = if run.readout_changed { self.readout } else { 0 };
                for &coordinate in indices {
                    matching |= self.coordinates[usize::from(coordinate)];
                }
                return matching;
            }
        }
        let mut matching = 0;
        let mut active = self.support;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            active &= active - 1;
            if run.has_effect(anf.atoms[i].target) {
                matching |= 1_u64 << i;
            }
        }
        matching
    }
}

impl SourceIndex<'_> {
    fn effect_depths(
        &self,
        source: usize,
        target: EffectTarget,
    ) -> Result<[u64; DEPTH_WORDS], CompactError> {
        let bytes = &self.bytes[self.starts[source] as usize..self.ends[source] as usize];
        let mut reader = Reader { bytes, at: 0 };
        let mut words = [0_u64; DEPTH_WORDS];
        walk_source(&mut reader, self.header, source, |run| {
            if run.has_effect(target) {
                mark_depths(&mut words, run.depth, run.depth + run.len - 1);
            }
        })?;
        Ok(words)
    }

    fn chain_hit(
        &self,
        source: usize,
        first: EffectTarget,
        links: &[ChainLink],
        lo: usize,
        hi: usize,
    ) -> Result<Option<SourceHit>, CompactError> {
        let last = links.last().map_or(first, |link| link.target);
        let mut suffix = self.effect_depths(source, last)?;
        for (i, link) in links.iter().enumerate().rev() {
            if suffix.iter().all(|&word| word == 0) {
                return Ok(None);
            }
            let previous = if i == 0 { first } else { links[i - 1].target };
            let mut current = self.effect_depths(source, previous)?;
            retain_predecessors(
                &mut current,
                &suffix,
                self.header.horizon,
                link.min_gap,
                link.max_gap,
            );
            suffix = current;
        }
        let mut window = [0_u64; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        for (word, mask) in suffix.iter_mut().zip(window) {
            *word &= mask;
        }
        Ok(summarize_depths(source, &suffix))
    }

    // Requires a present source and validated motif. Reuse two fixed
    // horizon bitsets; no expanded report or per-term table is retained.
    fn literal_mask(
        &self,
        source: usize,
        signed: SignedEffect,
        lo: usize,
        hi: usize,
    ) -> Result<[u64; DEPTH_WORDS], CompactError> {
        let bytes = &self.bytes[self.starts[source] as usize..self.ends[source] as usize];
        let term = signed.effect();
        let mut matching = [0_u64; DEPTH_WORDS];
        let mut reader = Reader { bytes, at: 0 };
        let first = lo + term.min_lag;
        let last = hi + term.max_lag;
        walk_window(&mut reader, self.header, source, 1, last, |run| {
            let start = first.max(run.depth);
            let end = last.min(run.depth + run.len - 1);
            if start <= end && run.has_effect(term.target) {
                // For an observed interval [start,end], the union of
                // feasible anchors is [start-max_lag,end-min_lag].
                let anchor_start = lo.max(start.saturating_sub(term.max_lag));
                let anchor_end = hi.min(end - term.min_lag);
                if anchor_start <= anchor_end {
                    mark_depths(&mut matching, anchor_start, anchor_end);
                }
            }
        })?;
        if matches!(signed, SignedEffect::Absent(_)) {
            let mut window = [0_u64; DEPTH_WORDS];
            mark_depths(&mut window, lo, hi);
            for (word, mask) in matching.iter_mut().zip(window) {
                *word = !*word & mask;
            }
        }
        Ok(matching)
    }

    // All terms and the anchor window have already been validated.
    // Parse the source once up to the latest required observation.
    // Unsupported slots are untouched and must not be read by the caller.
    fn positive_atom_masks(
        &self,
        source: usize,
        anf: &TemporalAnf,
        targets: &AtomTargetIndex,
        window: (usize, usize),
        masks: &mut [[u64; DEPTH_WORDS]],
    ) -> Result<(), CompactError> {
        self.positive_atom_masks_routed(source, anf, targets.support, window, masks, |run| {
            targets.matching(run, anf)
        })
    }

    fn positive_atom_masks_routed(
        &self,
        source: usize,
        anf: &TemporalAnf,
        support: u64,
        window: (usize, usize),
        masks: &mut [[u64; DEPTH_WORDS]],
        mut route: impl FnMut(&RunView<'_>) -> u64,
    ) -> Result<(), CompactError> {
        if support == 0 {
            return Ok(());
        }
        let (lo, hi) = window;
        let mut active = support;
        let mut last = 0;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            active &= active - 1;
            masks[i].fill(0);
            last = last.max(hi + anf.atoms[i].max_lag);
        }
        let bytes = &self.bytes[self.starts[source] as usize..self.ends[source] as usize];
        let mut reader = Reader { bytes, at: 0 };
        walk_window(&mut reader, self.header, source, 1, last, |run| {
            let run_end = run.depth + run.len - 1;
            let mut active = route(&run);
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                active &= active - 1;
                let term = anf.atoms[i];
                let start = (lo + term.min_lag).max(run.depth);
                let end = (hi + term.max_lag).min(run_end);
                if start <= end {
                    let anchor_start = lo.max(start.saturating_sub(term.max_lag));
                    let anchor_end = hi.min(end - term.min_lag);
                    if anchor_start <= anchor_end {
                        mark_depths(&mut masks[i], anchor_start, anchor_end);
                    }
                }
            }
        })
    }

    fn motif_hit<T: Into<SignedEffect>>(
        &self,
        source: usize,
        terms: impl IntoIterator<Item = T>,
        lo: usize,
        hi: usize,
    ) -> Result<Option<SourceHit>, CompactError> {
        let mut anchors = [0_u64; DEPTH_WORDS];
        mark_depths(&mut anchors, lo, hi);
        for term in terms {
            let matching = self.literal_mask(source, term.into(), lo, hi)?;
            for (word, mask) in anchors.iter_mut().zip(matching) {
                *word &= mask;
            }
            if anchors.iter().all(|&word| word == 0) {
                return Ok(None);
            }
        }
        Ok(summarize_depths(source, &anchors))
    }

    fn sensitivity(
        &self,
        source: usize,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        scratch: &mut SensitivityScratch,
        targets: &AtomTargetIndex,
    ) -> Result<TemporalSensitivity, CompactError> {
        let mut window = [0_u64; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        self.positive_atom_masks(source, anf, targets, (lo, hi), &mut scratch.atoms)?;
        scratch.accumulate(&anf.monomials, window);
        Ok(TemporalSensitivity {
            source,
            lo,
            signatures: scratch.signatures(lo, hi),
        })
    }

    /// Validate before producing any result. Reuse scratch across sources.
    pub fn temporal_sensitivities(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalSensitivity>, CompactError> {
        anf.validate(self.header, lo, hi)?;
        let mut scratch = SensitivityScratch::new(anf.atoms.len());
        let targets = AtomTargetIndex::new(anf, anf.support());
        let mut profiles = Vec::new();
        for source in 0..self.width() {
            if self.source_bytes(source).is_some() {
                profiles.push(self.sensitivity(source, anf, lo, hi, &mut scratch, &targets)?);
            }
        }
        Ok(profiles)
    }

    /// Exact mixed second derivatives; no output-truth prefilter.
    /// For individual anchor matrices, query a singleton depth window.
    pub fn temporal_hessians(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        admit_hessian(&anf.monomials, sources)?;
        let plan = TemporalHessianPlan::new(anf);
        self.execute_hessian(&plan, lo, hi, sources)
    }

    pub fn temporal_hessians_prepared(
        &self,
        plan: &TemporalHessianPlan<'_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        plan.anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        admit_hessian(&plan.anf.monomials, sources)?;
        self.execute_hessian(plan, lo, hi, sources)
    }

    /// Execute against this report with a caller-owned reusable workspace.
    /// Admission is checked on every invocation, not only on plan creation.
    pub fn temporal_hessians_with_workspace(
        &self,
        workspace: &mut TemporalHessianWorkspace<'_, '_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        workspace.plan.anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        admit_hessian(&workspace.plan.anf.monomials, sources)?;
        let result = self.run_hessian(workspace, lo, hi, sources);
        workspace.clear();
        result
    }

    fn execute_hessian(
        &self,
        plan: &TemporalHessianPlan<'_>,
        lo: usize,
        hi: usize,
        sources: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        let mut workspace = TemporalHessianWorkspace::new(plan);
        self.run_hessian(&mut workspace, lo, hi, sources)
    }

    fn run_hessian(
        &self,
        workspace: &mut TemporalHessianWorkspace<'_, '_>,
        lo: usize,
        hi: usize,
        sources: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        let plan = workspace.plan;
        let Some(scratch) = &mut workspace.scratch else {
            let interactions: Vec<_> = plan
                .constant_pairs
                .iter()
                .map(|&(first_atom, second_atom)| TemporalInteraction {
                    first_atom,
                    second_atom,
                    changed_steps: hi - lo + 1,
                    first_depth: lo,
                    last_depth: hi,
                })
                .collect();
            return Ok((0..self.width())
                .filter(|&source| self.source_bytes(source).is_some())
                .map(|source| TemporalHessian {
                    source,
                    interactions: interactions.clone(),
                })
                .collect());
        };
        let mut window = [0_u64; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        let mut profiles = Vec::with_capacity(sources);
        let targets = AtomTargetIndex::new(plan.anf, plan.higher_support);
        for source in 0..self.width() {
            if self.source_bytes(source).is_none() {
                continue;
            }
            self.positive_atom_masks(source, plan.anf, &targets, (lo, hi), &mut scratch.atoms)?;
            scratch.accumulate(&plan.constant_pairs, &plan.higher_terms, window);
            profiles.push(scratch.summarize(source));
        }
        Ok(profiles)
    }

    // One routed extraction per source. Reuse the canonical higher-order
    // Hessian plan and existing arithmetic kernels; copy masks into the
    // Hessian scratch only when contextual terms require them.
    fn temporal_differentials_joint_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        mode: JointBitsetMode,
    ) -> Result<TemporalDifferentials, CompactError> {
        anf.validate(self.header, lo, hi)?;
        let sources = self.header.count;
        admit_hessian(&anf.monomials, sources)?;
        let plan = TemporalHessianPlan::new(anf);
        let (mut gradient, mut scratch) = plan.joint_scratch(mode);
        let targets = AtomTargetIndex::new(anf, anf.support());
        let mut window = [0; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        let constant = if scratch.is_none() {
            plan.constant_pairs
                .iter()
                .map(|&(first_atom, second_atom)| TemporalInteraction {
                    first_atom,
                    second_atom,
                    changed_steps: hi - lo + 1,
                    first_depth: lo,
                    last_depth: hi,
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let mut result = TemporalDifferentials {
            sensitivities: Vec::with_capacity(sources),
            hessians: Vec::with_capacity(sources),
        };
        for source in 0..self.width() {
            if self.source_bytes(source).is_none() {
                continue;
            }
            self.positive_atom_masks(source, anf, &targets, (lo, hi), &mut gradient.atoms)?;
            let hessian = if let Some(scratch) = &mut scratch {
                if mode == JointBitsetMode::PopulationMasks {
                    scratch.accumulate_population_masks(&mut gradient, &anf.monomials, window);
                } else if mode == JointBitsetMode::WordLocal {
                    scratch.accumulate_word_local(&mut gradient, &anf.monomials, window);
                } else if mode != JointBitsetMode::Separate {
                    scratch.accumulate_fused(
                        &mut gradient,
                        &anf.monomials,
                        window,
                        mode == JointBitsetMode::ZeroMasks,
                    );
                } else {
                    gradient.accumulate(&anf.monomials, window);
                    scratch.atoms.copy_from_slice(&gradient.atoms);
                    scratch.accumulate(&plan.constant_pairs, &plan.higher_terms, window);
                }
                scratch.summarize(source)
            } else {
                gradient.accumulate(&anf.monomials, window);
                TemporalHessian {
                    source,
                    interactions: constant.clone(),
                }
            };
            result.sensitivities.push(TemporalSensitivity {
                source,
                lo,
                signatures: gradient.signatures(lo, hi),
            });
            result.hessians.push(hessian);
        }
        Ok(result)
    }

    fn temporal_differentials_incremental(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        stable_intervals: bool,
    ) -> Result<TemporalDifferentials, CompactError> {
        anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        admit_hessian(&anf.monomials, sources)?;
        admit_incremental_temporal(anf, sources, hi - lo + 1)?;
        let n = anf.atoms.len();
        let support = anf.support();
        let targets = AtomTargetIndex::new(anf, support);
        let mut masks = vec![[0; DEPTH_WORDS]; n];
        let mut assignments = vec![0_u64; hi - lo + 1];
        let mut reusable = None;
        let mut result = TemporalDifferentials {
            sensitivities: Vec::with_capacity(sources),
            hessians: Vec::with_capacity(sources),
        };
        for source in 0..self.width() {
            if self.source_bytes(source).is_none() {
                continue;
            }
            self.positive_atom_masks(source, anf, &targets, (lo, hi), &mut masks)?;
            assignments.fill(0);
            let mut active = support;
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                active &= active - 1;
                for (offset, assignment) in assignments.iter_mut().enumerate() {
                    if depth_present(&masks[i], lo + offset) {
                        *assignment |= 1_u64 << i;
                    }
                }
            }
            // Reset all derivative state; retain only reusable storage.
            let engine = IncrementalDifferential::for_source(&mut reusable, anf, assignments[0])?;
            let mut signatures = Vec::with_capacity(assignments.len());
            let mut interactions = vec![None; pair_count(n)];
            let mut offset = 0;
            while offset < assignments.len() {
                let assignment = assignments[offset];
                let mut end = offset + 1;
                if stable_intervals {
                    while end < assignments.len() && assignments[end] == assignment {
                        end += 1;
                    }
                }
                engine.update(assignment)?;
                accumulate_differential_interval(
                    engine,
                    &mut signatures,
                    &mut interactions,
                    lo,
                    offset,
                    end,
                );
                offset = end;
            }
            result.sensitivities.push(TemporalSensitivity {
                source,
                lo,
                signatures,
            });
            result.hessians.push(TemporalHessian {
                source,
                interactions: interactions.into_iter().flatten().collect(),
            });
        }
        Ok(result)
    }

    fn temporal_differentials_events(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        streamed: bool,
        changed_pairs_only: bool,
    ) -> Result<TemporalDifferentials, CompactError> {
        let (sensitivities, hessians) = self.temporal_differentials_events_with::<Vec<u64>>(
            anf,
            lo,
            hi,
            streamed,
            changed_pairs_only,
        )?;
        Ok(TemporalDifferentials {
            sensitivities,
            hessians,
        })
    }

    fn temporal_dynamics_profiles(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalDynamicsProfile>, CompactError> {
        anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        // Keep profiling bounded by the existing conservative incremental
        // admission. Do not silently relax the execution budget.
        admit_incremental_temporal(anf, sources, hi - lo + 1)?;
        let support = anf.support();
        let incidence = DynamicsIncidence::new(anf);
        let targets = AtomTargetIndex::new(anf, support);
        let mut masks = vec![[0; DEPTH_WORDS]; anf.atoms.len()];
        let mut profiles = Vec::with_capacity(sources);
        for source in 0..self.width() {
            if self.source_bytes(source).is_none() {
                continue;
            }
            self.positive_atom_masks(source, anf, &targets, (lo, hi), &mut masks)?;
            profiles.push(describe_temporal_dynamics(
                &masks, support, &incidence, source, lo, hi,
            ));
        }
        Ok(profiles)
    }

    fn temporal_differentials_events_with<G: GradientOutput>(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        streamed: bool,
        changed_pairs_only: bool,
    ) -> Result<(Vec<G::Profile>, Vec<TemporalHessian>), CompactError> {
        anf.validate(self.header, lo, hi)?;
        let sources = (0..self.width())
            .filter(|&source| self.source_bytes(source).is_some())
            .count();
        admit_hessian(&anf.monomials, sources)?;
        admit_incremental_temporal(anf, sources, hi - lo + 1)?;
        let n = anf.atoms.len();
        let support = anf.support();
        let targets = AtomTargetIndex::new(anf, support);
        let mut masks = vec![[0; DEPTH_WORDS]; n];
        let mut sensitivities = Vec::with_capacity(sources);
        let mut hessians = Vec::with_capacity(sources);
        let anchors = hi - lo + 1;
        let mut reusable = None;
        for source in 0..self.width() {
            if self.source_bytes(source).is_none() {
                continue;
            }
            self.positive_atom_masks(source, anf, &targets, (lo, hi), &mut masks)?;
            let events =
                (!streamed).then(|| AssignmentTransitions::from_masks(&masks, support, lo, hi));
            let initial = events.as_ref().map_or_else(
                || initial_assignment(&masks, support, lo),
                |events| events.initial,
            );
            let engine = IncrementalDifferential::for_source(&mut reusable, anf, initial)?;
            let mut signatures = G::for_anchors(anchors);
            let mut interactions = vec![None; pair_count(n)];
            let mut offset = 0;
            let mut pair_tracker = changed_pairs_only.then(|| HessianTransitionAccumulator::new(n));
            let mut failure = None;
            let mut consume = |end, delta| {
                if failure.is_some() {
                    return;
                }
                if let Some(tracker) = &mut pair_tracker {
                    signatures.append_interval(offset, end, engine.gradient());
                    tracker.observe(engine.hessian_rows(), lo + offset, &mut interactions);
                } else {
                    accumulate_differential_interval(
                        engine,
                        &mut signatures,
                        &mut interactions,
                        lo,
                        offset,
                        end,
                    );
                }
                if end < anchors {
                    failure = engine.update(engine.assignment() ^ delta).err();
                }
                offset = end;
            };
            if let Some(events) = events {
                for (end, delta) in events.changes {
                    consume(end, delta);
                }
            } else {
                visit_assignment_changes(&masks, support, lo, hi, &mut consume);
            }
            consume(anchors, 0);
            if let Some(error) = failure {
                return Err(error);
            }
            if let Some(tracker) = &mut pair_tracker {
                tracker.observe(&[0; MAX_ANF_ATOMS][..n], hi + 1, &mut interactions);
            }
            sensitivities.push(signatures.finish(source, lo));
            hessians.push(TemporalHessian {
                source,
                interactions: interactions.into_iter().flatten().collect(),
            });
        }
        Ok((sensitivities, hessians))
    }

    fn anf_hit(
        &self,
        source: usize,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        scratch: &mut [[u64; DEPTH_WORDS]],
    ) -> Result<Option<SourceHit>, CompactError> {
        let mut window = [0_u64; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        let mut support = anf.support();
        while support != 0 {
            let i = support.trailing_zeros() as usize;
            support &= support - 1;
            scratch[i] = self.literal_mask(source, SignedEffect::Present(anf.atoms[i]), lo, hi)?;
        }
        let mut result = [0_u64; DEPTH_WORDS];
        for &monomial in &anf.monomials {
            let mut product = window;
            let mut variables = monomial;
            while variables != 0 {
                let i = variables.trailing_zeros() as usize;
                variables &= variables - 1;
                for (word, mask) in product.iter_mut().zip(scratch[i]) {
                    *word &= mask;
                }
                if product.iter().all(|&word| word == 0) {
                    break;
                }
            }
            for (word, mask) in result.iter_mut().zip(product) {
                *word ^= mask;
            }
        }
        Ok(summarize_depths(source, &result))
    }

    fn circuit_hit(
        &self,
        source: usize,
        circuit: &TemporalCircuit,
        lo: usize,
        hi: usize,
        scratch: &mut [[u64; DEPTH_WORDS]],
    ) -> Result<Option<SourceHit>, CompactError> {
        let mut window = [0_u64; DEPTH_WORDS];
        mark_depths(&mut window, lo, hi);
        for (i, &gate) in circuit.gates.iter().enumerate() {
            let mask = match gate {
                TemporalGate::Constant(true) => window,
                TemporalGate::Constant(false) => [0; DEPTH_WORDS],
                TemporalGate::Literal(term) => self.literal_mask(source, term, lo, hi)?,
                TemporalGate::Not(a) => core::array::from_fn(|w| !scratch[a][w] & window[w]),
                TemporalGate::And(a, b) => core::array::from_fn(|w| scratch[a][w] & scratch[b][w]),
                TemporalGate::Or(a, b) => core::array::from_fn(|w| scratch[a][w] | scratch[b][w]),
                TemporalGate::Xor(a, b) => core::array::from_fn(|w| scratch[a][w] ^ scratch[b][w]),
            };
            scratch[i] = mask;
        }
        Ok(summarize_depths(source, &scratch[circuit.output]))
    }

    fn clause_hit(
        &self,
        source: usize,
        clauses: &[&[SignedEffect]],
        lo: usize,
        hi: usize,
    ) -> Result<Option<SourceHit>, CompactError> {
        let mut anchors = [0_u64; DEPTH_WORDS];
        mark_depths(&mut anchors, lo, hi);
        for &clause in clauses {
            let mut alternatives = [0_u64; DEPTH_WORDS];
            for &literal in clause {
                let matching = self.literal_mask(source, literal, lo, hi)?;
                for (word, mask) in alternatives.iter_mut().zip(matching) {
                    *word |= mask;
                }
                // Stop when every surviving anchor already satisfies this clause.
                if alternatives
                    .iter()
                    .zip(anchors)
                    .all(|(&matched, needed)| matched & needed == needed)
                {
                    break;
                }
            }
            for (word, mask) in anchors.iter_mut().zip(alternatives) {
                *word &= mask;
            }
            if anchors.iter().all(|&word| word == 0) {
                return Ok(None);
            }
        }
        Ok(summarize_depths(source, &anchors))
    }
}

impl RunView<'_> {
    fn has_effect(&self, target: EffectTarget) -> bool {
        match target {
            EffectTarget::Readout => self.readout_changed,
            EffectTarget::Coordinate(i) => match self.payload {
                RunPayload::Sparse(indices) => indices.binary_search(&(i as u8)).is_ok(),
                RunPayload::Bitmap(bitmap) => bitmap[i / 8] & (1 << (i % 8)) != 0,
            },
        }
    }

    fn accumulate_hit(
        &self,
        target: EffectTarget,
        lo: usize,
        hi: usize,
        hit: &mut Option<SourceHit>,
    ) {
        self.accumulate_joint_hit(core::slice::from_ref(&target), lo, hi, hit);
    }

    fn accumulate_joint_hit(
        &self,
        targets: &[EffectTarget],
        lo: usize,
        hi: usize,
        hit: &mut Option<SourceHit>,
    ) {
        let start = lo.max(self.depth);
        let end = hi.min(self.depth + self.len - 1);
        if start > end || !targets.iter().all(|&target| self.has_effect(target)) {
            return;
        }
        let entry = hit.get_or_insert(SourceHit {
            source: self.source,
            changed_steps: 0,
            first_depth: start,
            last_depth: start,
        });
        entry.changed_steps += end - start + 1;
        entry.last_depth = end;
    }
}

impl CompactReport {
    /// Exact reverse lookup, validating the entire encoded report.
    /// Results are ordered by source coordinate, not original source order.
    pub fn sources_for(
        &self,
        target: EffectTarget,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_bytes(&self.bytes, target, lo, hi)
    }

    pub fn sources_for_bytes(
        bytes: &[u8],
        target: EffectTarget,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let (reader, header) = read_header(bytes)?;
        validate_query(header, target, lo, hi)?;
        let mut hits = [None; MAX_STATE_BITS];
        walk_runs(reader, header, |run| {
            run.accumulate_hit(target, lo, hi, &mut hits[run.source]);
        })?;
        Ok(hits.into_iter().flatten().collect())
    }

    /// Sources that affect every requested target in the same cycle.
    /// The empty conjunction is rejected; repeated targets are idempotent.
    pub fn sources_for_all(
        &self,
        targets: &[EffectTarget],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_all_bytes(&self.bytes, targets, lo, hi)
    }

    /// Linear oracle that validates the entire encoded report.
    pub fn sources_for_all_bytes(
        bytes: &[u8],
        targets: &[EffectTarget],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let (reader, header) = read_header(bytes)?;
        validate_joint_query(header, targets, lo, hi)?;
        let mut hits = [None; MAX_STATE_BITS];
        walk_runs(reader, header, |run| {
            run.accumulate_joint_hit(targets, lo, hi, &mut hits[run.source]);
        })?;
        Ok(hits.into_iter().flatten().collect())
    }
}

impl CompactReport {
    /// Exact lagged motif search over every present source.
    /// Returned depths/counts refer to anchors, not shifted observations.
    /// The entire shifted window must fit in the report.
    pub fn sources_for_motif(
        &self,
        terms: &[LaggedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_motif_bytes(&self.bytes, terms, lo, hi)
    }

    /// Validate the complete report before searching without inverse membership.
    pub fn sources_for_motif_bytes(
        bytes: &[u8],
        terms: &[LaggedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        validate_motif(index.header, terms, lo, hi)?;
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.motif_hit(
                    source,
                    terms.iter().copied().map(ElasticEffect::from),
                    lo,
                    hi,
                )? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Each term must occur at some offset in its inclusive lag interval.
    /// Witnesses are independent: overlapping intervals do not impose
    /// mutual order or distinct observation cycles.
    pub fn sources_for_elastic_motif(
        &self,
        terms: &[ElasticEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_elastic_motif_bytes(&self.bytes, terms, lo, hi)
    }

    /// Validate the complete encoded report before querying every source.
    pub fn sources_for_elastic_motif_bytes(
        bytes: &[u8],
        terms: &[ElasticEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        validate_elastic_motif(index.header, terms, lo, hi)?;
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.motif_hit(source, terms.iter().copied(), lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Match strictly ordered chains with inclusive relative gaps.
    /// The full maximum-gap window must fit in the observed horizon.
    /// Hits count distinct first-event depths, not witness paths.
    pub fn sources_for_chain(
        &self,
        first: EffectTarget,
        links: &[ChainLink],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_chain_bytes(&self.bytes, first, links, lo, hi)
    }

    /// Validate the complete report, then search all present sources.
    pub fn sources_for_chain_bytes(
        bytes: &[u8],
        first: EffectTarget,
        links: &[ChainLink],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        validate_chain(index.header, first, links, lo, hi)?;
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.chain_hit(source, first, links, lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Match existential positive terms and universally absent terms.
    /// All lag windows must be fully observed. Missing intervention
    /// sources are not evidence of absence.
    pub fn sources_for_signed_motif(
        &self,
        terms: &[SignedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_signed_motif_bytes(&self.bytes, terms, lo, hi)
    }

    /// Validate the complete report before accepting negative evidence.
    pub fn sources_for_signed_motif_bytes(
        bytes: &[u8],
        terms: &[SignedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        validate_signed_motif(index.header, terms, lo, hi)?;
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.motif_hit(source, terms.iter().copied(), lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// AND of nonempty OR clauses over signed temporal predicates.
    /// All clauses must match at the same observed anchor depth.
    /// Duplicate alternatives never multiply hit counts.
    pub fn sources_for_clauses(
        &self,
        clauses: &[&[SignedEffect]],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_clauses_bytes(&self.bytes, clauses, lo, hi)
    }

    /// Validate every clause and the entire report before matching.
    pub fn sources_for_clauses_bytes(
        bytes: &[u8],
        clauses: &[&[SignedEffect]],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        validate_clauses(index.header, clauses, lo, hi)?;
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.clause_hit(source, clauses, lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Evaluate a reusable compiled circuit against all observed sources.
    pub fn sources_for_circuit(
        &self,
        circuit: &TemporalCircuit,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_circuit_bytes(&self.bytes, circuit, lo, hi)
    }

    pub fn sources_for_circuit_bytes(
        bytes: &[u8],
        circuit: &TemporalCircuit,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        circuit.validate(index.header, lo, hi)?;
        let mut scratch = vec![[0_u64; DEPTH_WORDS]; circuit.gate_count()];
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.circuit_hit(source, circuit, lo, hi, &mut scratch)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Evaluate the exact algebraic form over observed sources only.
    pub fn sources_for_anf(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        Self::sources_for_anf_bytes(&self.bytes, anf, lo, hi)
    }

    pub fn sources_for_anf_bytes(
        bytes: &[u8],
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let index = SourceIndex::new(bytes)?;
        anf.validate(index.header, lo, hi)?;
        let mut scratch = vec![[0_u64; DEPTH_WORDS]; anf.atoms.len()];
        let mut hits = Vec::new();
        for source in 0..index.width() {
            if index.source_bytes(source).is_some() {
                if let Some(hit) = index.anf_hit(source, anf, lo, hi, &mut scratch)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl CompactReport {
    /// Return every observed source, including insensitive sources.
    pub fn temporal_sensitivities(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalSensitivity>, CompactError> {
        Self::temporal_sensitivities_bytes(&self.bytes, anf, lo, hi)
    }

    pub fn temporal_sensitivities_bytes(
        bytes: &[u8],
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalSensitivity>, CompactError> {
        SourceIndex::new(bytes)?.temporal_sensitivities(anf, lo, hi)
    }
}

impl CompactReport {
    /// Sparse upper-triangular mixed derivative summaries.
    pub fn temporal_hessians(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        Self::temporal_hessians_bytes(&self.bytes, anf, lo, hi)
    }

    pub fn temporal_hessians_bytes(
        bytes: &[u8],
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        SourceIndex::new(bytes)?.temporal_hessians(anf, lo, hi)
    }

    /// Validate the complete encoded report before executing a reused plan.
    pub fn temporal_hessians_prepared(
        &self,
        plan: &TemporalHessianPlan<'_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        Self::temporal_hessians_prepared_bytes(&self.bytes, plan, lo, hi)
    }

    pub fn temporal_hessians_prepared_bytes(
        bytes: &[u8],
        plan: &TemporalHessianPlan<'_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        SourceIndex::new(bytes)?.temporal_hessians_prepared(plan, lo, hi)
    }

    pub fn temporal_hessians_with_workspace(
        &self,
        workspace: &mut TemporalHessianWorkspace<'_, '_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        Self::temporal_hessians_with_workspace_bytes(&self.bytes, workspace, lo, hi)
    }

    pub fn temporal_hessians_with_workspace_bytes(
        bytes: &[u8],
        workspace: &mut TemporalHessianWorkspace<'_, '_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        SourceIndex::new(bytes)?.temporal_hessians_with_workspace(workspace, lo, hi)
    }
}

const SOURCE_WORDS: usize = MAX_STATE_BITS.div_ceil(64);

/// Exact whole-horizon inverse membership, followed by window-specific
/// verification. The backing BCD1/BCD2 bytes remain immutably borrowed.
/// No unvalidated index or approximate causal candidates are returned.
pub struct InverseIndex<'a> {
    source: SourceIndex<'a>,
    coordinates: Box<[[u64; SOURCE_WORDS]; MAX_STATE_BITS]>,
    readout: [u64; SOURCE_WORDS],
}

impl<'a> InverseIndex<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, CompactError> {
        let (reader, header) = read_header(bytes)?;
        let mut starts = [0; MAX_STATE_BITS];
        let mut ends = [0; MAX_STATE_BITS];
        let mut coordinates = Box::new([[0_u64; SOURCE_WORDS]; MAX_STATE_BITS]);
        let mut readout = [0_u64; SOURCE_WORDS];
        walk_sources(
            reader,
            header,
            |run| {
                let word = run.source / 64;
                let bit = 1_u64 << (run.source % 64);
                run.coordinates(|i| coordinates[i][word] |= bit);
                if run.readout_changed {
                    readout[word] |= bit;
                }
            },
            |source, start, end| {
                starts[source] = start as u32;
                ends[source] = end as u32;
            },
        )?;
        Ok(Self {
            source: SourceIndex {
                bytes,
                header,
                starts,
                ends,
            },
            coordinates,
            readout,
        })
    }

    /// Retained table bytes, excluding metadata and borrowed input.
    pub fn index_bytes(&self) -> usize {
        self.source.offset_bytes()
            + core::mem::size_of_val(self.coordinates.as_ref())
            + core::mem::size_of_val(&self.readout)
    }

    fn membership(&self, target: EffectTarget) -> &[u64; SOURCE_WORDS] {
        match target {
            EffectTarget::Coordinate(i) => &self.coordinates[i],
            EffectTarget::Readout => &self.readout,
        }
    }

    /// Exact number of sources affecting the target anywhere in the
    /// stored horizon. Does not imply effects in a narrower window.
    pub fn candidate_count(&self, target: EffectTarget) -> Result<usize, CompactError> {
        validate_query(self.source.header, target, 1, self.source.header.horizon)?;
        Ok(self
            .membership(target)
            .iter()
            .map(|w| w.count_ones() as usize)
            .sum())
    }

    fn joint_membership(&self, targets: &[EffectTarget]) -> [u64; SOURCE_WORDS] {
        let mut words = *self.membership(targets[0]);
        for &target in &targets[1..] {
            for (word, mask) in words.iter_mut().zip(self.membership(target)) {
                *word &= *mask;
            }
        }
        words
    }

    /// Whole-horizon intersection size, an upper bound on synchronous hits.
    pub fn joint_candidate_count(&self, targets: &[EffectTarget]) -> Result<usize, CompactError> {
        validate_joint_query(self.source.header, targets, 1, self.source.header.horizon)?;
        Ok(self
            .joint_membership(targets)
            .iter()
            .map(|w| w.count_ones() as usize)
            .sum())
    }

    /// Read only sources known to affect the target somewhere, then
    /// confirm each hit in the requested interval using the shared parser.
    pub fn sources_for(
        &self,
        target: EffectTarget,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        self.sources_for_all(core::slice::from_ref(&target), lo, hi)
    }

    /// Intersect whole-horizon membership, then verify synchronous effects.
    /// Membership alone never establishes co-occurrence.
    pub fn sources_for_all(
        &self,
        targets: &[EffectTarget],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        let header = self.source.header;
        validate_joint_query(header, targets, lo, hi)?;
        let mut hits = Vec::new();
        for (word, &membership) in self.joint_membership(targets).iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let mut reader = Reader {
                    bytes: &self.source.bytes
                        [self.source.starts[source] as usize..self.source.ends[source] as usize],
                    at: 0,
                };
                let mut hit = None;
                walk_window(&mut reader, header, source, 1, hi, |run| {
                    run.accumulate_joint_hit(targets, lo, hi, &mut hit);
                })?;
                if let Some(hit) = hit {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Whole-horizon membership is only a prefilter. Shift each term to
    /// the common anchor axis and intersect exact matching depth bitsets.
    /// No new persistent tables are required.
    pub fn sources_for_motif(
        &self,
        terms: &[LaggedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        validate_motif(self.source.header, terms, lo, hi)?;
        let mut candidates = *self.membership(terms[0].target);
        for term in &terms[1..] {
            for (word, mask) in candidates.iter_mut().zip(self.membership(term.target)) {
                *word &= *mask;
            }
        }
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self.source.motif_hit(
                    source,
                    terms.iter().copied().map(ElasticEffect::from),
                    lo,
                    hi,
                )? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Exact bounded existential lag query. Whole-horizon membership
    /// only excludes sources; the run-derived anchor masks prove matches.
    pub fn sources_for_elastic_motif(
        &self,
        terms: &[ElasticEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        validate_elastic_motif(self.source.header, terms, lo, hi)?;
        let mut candidates = *self.membership(terms[0].target);
        for term in &terms[1..] {
            for (word, mask) in candidates.iter_mut().zip(self.membership(term.target)) {
                *word &= *mask;
            }
        }
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self
                    .source
                    .motif_hit(source, terms.iter().copied(), lo, hi)?
                {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Inverse membership prefilter followed by exact suffix propagation.
    /// No persistent index growth; a zero-link chain is a single effect.
    pub fn sources_for_chain(
        &self,
        first: EffectTarget,
        links: &[ChainLink],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        validate_chain(self.source.header, first, links, lo, hi)?;
        let mut candidates = *self.membership(first);
        for link in links {
            for (word, mask) in candidates.iter_mut().zip(self.membership(link.target)) {
                *word &= *mask;
            }
        }
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self.source.chain_hit(source, first, links, lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Only positive membership can exclude a source at the prefilter.
    /// A target present elsewhere may still be absent in the query window.
    /// Negative-only queries consider every actually observed source.
    pub fn sources_for_signed_motif(
        &self,
        terms: &[SignedEffect],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        validate_signed_motif(self.source.header, terms, lo, hi)?;
        let mut candidates = [0_u64; SOURCE_WORDS];
        for source in 0..self.source.width() {
            if self.source.source_bytes(source).is_some() {
                candidates[source / 64] |= 1_u64 << (source % 64);
            }
        }
        for &term in terms {
            if let SignedEffect::Present(effect) = term {
                for (word, mask) in candidates.iter_mut().zip(self.membership(effect.target)) {
                    *word &= *mask;
                }
            }
        }
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self
                    .source
                    .motif_hit(source, terms.iter().copied(), lo, hi)?
                {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Positive-only clauses admit the union of their global memberships.
    /// Clauses with any negative alternative cannot safely exclude a source
    /// using whole-horizon membership alone.
    pub fn sources_for_clauses(
        &self,
        clauses: &[&[SignedEffect]],
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        validate_clauses(self.source.header, clauses, lo, hi)?;
        let mut candidates = [0_u64; SOURCE_WORDS];
        for source in 0..self.source.width() {
            if self.source.source_bytes(source).is_some() {
                candidates[source / 64] |= 1_u64 << (source % 64);
            }
        }
        for &clause in clauses {
            if clause
                .iter()
                .any(|term| matches!(term, SignedEffect::Absent(_)))
            {
                continue;
            }
            let mut alternatives = [0_u64; SOURCE_WORDS];
            for &term in clause {
                for (word, mask) in alternatives
                    .iter_mut()
                    .zip(self.membership(term.effect().target))
                {
                    *word |= *mask;
                }
            }
            for (word, mask) in candidates.iter_mut().zip(alternatives) {
                *word &= mask;
            }
        }
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self.source.clause_hit(source, clauses, lo, hi)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Conservative circuit-wide source prefilter. NOT and negative
    /// literals cannot exclude observed sources using global membership;
    /// XOR uses union, never symmetric difference, at this stage.
    pub fn sources_for_circuit(
        &self,
        circuit: &TemporalCircuit,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        circuit.validate(self.source.header, lo, hi)?;
        let mut observed = [0_u64; SOURCE_WORDS];
        for source in 0..self.source.width() {
            if self.source.source_bytes(source).is_some() {
                observed[source / 64] |= 1_u64 << (source % 64);
            }
        }
        let mut possible = vec![[0_u64; SOURCE_WORDS]; circuit.gate_count()];
        for (i, &gate) in circuit.gates.iter().enumerate() {
            let mask = match gate {
                TemporalGate::Constant(false) => [0; SOURCE_WORDS],
                TemporalGate::Constant(true)
                | TemporalGate::Not(_)
                | TemporalGate::Literal(SignedEffect::Absent(_)) => observed,
                TemporalGate::Literal(SignedEffect::Present(term)) => *self.membership(term.target),
                TemporalGate::And(a, b) => {
                    core::array::from_fn(|w| possible[a][w] & possible[b][w])
                }
                TemporalGate::Or(a, b) | TemporalGate::Xor(a, b) => {
                    core::array::from_fn(|w| possible[a][w] | possible[b][w])
                }
            };
            possible[i] = mask;
        }
        let candidates = possible[circuit.output];
        let mut scratch = vec![[0_u64; DEPTH_WORDS]; circuit.gate_count()];
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self
                    .source
                    .circuit_hit(source, circuit, lo, hi, &mut scratch)?
                {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Union of possible monomial memberships is a safe upper bound.
    /// XOR cancellation is performed only on exact temporal masks.
    pub fn sources_for_anf(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<SourceHit>, CompactError> {
        anf.validate(self.source.header, lo, hi)?;
        let mut observed = [0_u64; SOURCE_WORDS];
        for source in 0..self.source.width() {
            if self.source.source_bytes(source).is_some() {
                observed[source / 64] |= 1_u64 << (source % 64);
            }
        }
        let mut candidates = [0_u64; SOURCE_WORDS];
        for &monomial in &anf.monomials {
            let mut product = observed;
            let mut variables = monomial;
            while variables != 0 {
                let i = variables.trailing_zeros() as usize;
                variables &= variables - 1;
                for (word, mask) in product.iter_mut().zip(self.membership(anf.atoms[i].target)) {
                    *word &= *mask;
                }
            }
            for (word, mask) in candidates.iter_mut().zip(product) {
                *word |= mask;
            }
            if candidates == observed {
                break;
            }
        }
        let mut scratch = vec![[0_u64; DEPTH_WORDS]; anf.atoms.len()];
        let mut hits = Vec::new();
        for (word, membership) in candidates.into_iter().enumerate() {
            let mut bits = membership;
            while bits != 0 {
                let source = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(hit) = self.source.anf_hit(source, anf, lo, hi, &mut scratch)? {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }
}

impl InverseIndex<'_> {
    /// Do not filter by output truth: a false output can still be sensitive.
    /// No extra persistent index tables are required.
    pub fn temporal_sensitivities(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalSensitivity>, CompactError> {
        self.source.temporal_sensitivities(anf, lo, hi)
    }
}

impl InverseIndex<'_> {
    /// Experimental explicit incremental backend. Computes both orders
    /// together; the default bitset kernels are unchanged.
    pub fn temporal_differentials_incremental(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_incremental(anf, lo, hi, false)
    }

    /// Experimental exact interval backend. Consecutive equal assignments
    /// share one differential evaluation and weighted Hessian aggregation.
    /// The scalar admission bound and dense signature output are unchanged.
    pub fn temporal_differentials_stable_intervals(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_incremental(anf, lo, hi, true)
    }

    /// Experimental event-driven backend: derive transitions directly
    /// from temporal masks, with exact cross-word carry and window clipping.
    pub fn temporal_differentials_events(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_events(anf, lo, hi, false, false)
    }

    /// Experimental streaming transition backend. Uses fixed-size local
    /// event scratch instead of allocating a list of all transitions.
    pub fn temporal_differentials_streamed_events(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_events(anf, lo, hi, true, false)
    }

    /// Experimental streamed backend aggregating only Hessian pair transitions.
    /// Exact summaries include disjoint activation intervals and final closure.
    pub fn temporal_differentials_pair_transitions(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_events(anf, lo, hi, true, true)
    }

    /// Stream exact differential results with run-length encoded gradients.
    /// No dense gradient buffer is constructed; zero runs are retained.
    pub fn temporal_differential_runs(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentialRuns, CompactError> {
        let (sensitivities, hessians) = self
            .source
            .temporal_differentials_events_with::<Vec<TemporalGradientRun>>(
                anf, lo, hi, true, true,
            )?;
        Ok(TemporalDifferentialRuns {
            sensitivities,
            hessians,
        })
    }

    /// Describe exact supported-predicate dynamics without evaluating
    /// derivatives. Uses the same validated windows and bounded admission
    /// as the incremental engines; no automatic dispatch.
    pub fn temporal_dynamics_profiles(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalDynamicsProfile>, CompactError> {
        self.source.temporal_dynamics_profiles(anf, lo, hi)
    }

    /// Compute separate work counters for the two exact joint engines.
    /// Both existing admission limits remain in force. Profiling is
    /// additional work; these counters omit parsing, allocation, cache
    /// effects, and data-dependent output traversal. Do not rank engines
    /// by summing the fields without empirical calibration.
    pub fn temporal_work_model(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalWorkModel, CompactError> {
        anf.validate(self.source.header, lo, hi)?;
        admit_hessian(&anf.monomials, self.source.header.count)?;
        let dynamics = self.temporal_dynamics_profiles(anf, lo, hi)?;
        let algebraic = anf.algebraic_profile();
        let sources = dynamics
            .iter()
            .map(|profile| describe_source_work(&algebraic, profile))
            .collect();
        Ok(TemporalWorkModel {
            profile_incidence_entries: algebraic.factor_occurrences as u64,
            algebraic,
            sources,
        })
    }

    /// Explicit experimental dispatch. Without a policy, execute the
    /// bitset baseline without profiling. The incremental admission
    /// limit is never relaxed, and invalid queries/policies are rejected.
    /// Prediction is advisory: profiling may exceed its supplied cost.
    pub fn temporal_differentials_selected(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        policy: Option<&TemporalDispatchPolicy>,
    ) -> Result<TemporalSelectedDifferentials, CompactError> {
        anf.validate(self.source.header, lo, hi)?;
        let sources = self.source.header.count;
        admit_hessian(&anf.monomials, sources)?;
        let (engine, reason, estimates_ns) = if let Some(policy) = policy {
            if !policy.valid() {
                return Err(CompactError::Step);
            }
            if admit_incremental_temporal(anf, sources, hi - lo + 1).is_err() {
                (
                    TemporalEngine::Bitset,
                    TemporalDispatchReason::IncrementalBudget,
                    None,
                )
            } else {
                let work = self.temporal_work_model(anf, lo, hi)?;
                let (bitset, event) = work.cost_features(self.source.bytes.len());
                let b = policy.bitset.predict(bitset);
                let e = policy.event.predict(event);
                let threshold = e + policy.profile_cost_ns + policy.min_savings_ns;
                if !b.is_finite() || !threshold.is_finite() {
                    (
                        TemporalEngine::Bitset,
                        TemporalDispatchReason::NonFiniteEstimate,
                        None,
                    )
                } else if b > threshold {
                    (
                        TemporalEngine::PairTransitions,
                        TemporalDispatchReason::PredictedSavings,
                        Some((b, e)),
                    )
                } else {
                    (
                        TemporalEngine::Bitset,
                        TemporalDispatchReason::InsufficientSavings,
                        Some((b, e)),
                    )
                }
            }
        } else {
            (
                TemporalEngine::Bitset,
                TemporalDispatchReason::NoPolicy,
                None,
            )
        };
        let result = match engine {
            TemporalEngine::Bitset => TemporalDifferentials {
                sensitivities: self.temporal_sensitivities(anf, lo, hi)?,
                hessians: self.temporal_hessians(anf, lo, hi)?,
            },
            TemporalEngine::PairTransitions => {
                self.temporal_differentials_pair_transitions(anf, lo, hi)?
            }
        };
        Ok(TemporalSelectedDifferentials {
            engine,
            reason,
            estimates_ns,
            result,
        })
    }

    /// Profile-free experimental dispatch, using only report metadata
    /// and one pass over canonical monomials. Both existing admission
    /// limits remain enforced. No host-independent speed guarantee.
    pub fn temporal_differentials_static(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        policy: &TemporalStaticPolicy,
    ) -> Result<TemporalSelectedDifferentials, CompactError> {
        anf.validate(self.source.header, lo, hi)?;
        let sources = self.source.header.count;
        admit_hessian(&anf.monomials, sources)?;
        if !policy.valid() {
            return Err(CompactError::Step);
        }
        let (engine, reason, estimates_ns) =
            if admit_incremental_temporal(anf, sources, hi - lo + 1).is_err() {
                (
                    TemporalEngine::Bitset,
                    TemporalDispatchReason::IncrementalBudget,
                    None,
                )
            } else {
                let features =
                    static_cost_features(anf, sources, self.source.bytes.len(), hi - lo + 1);
                let b = policy.bitset.predict(features);
                let e = policy.event.predict(features);
                let threshold = e + policy.min_savings_ns;
                if !b.is_finite() || !threshold.is_finite() {
                    (
                        TemporalEngine::Bitset,
                        TemporalDispatchReason::NonFiniteEstimate,
                        None,
                    )
                } else if b > threshold {
                    (
                        TemporalEngine::PairTransitions,
                        TemporalDispatchReason::PredictedSavings,
                        Some((b, e)),
                    )
                } else {
                    (
                        TemporalEngine::Bitset,
                        TemporalDispatchReason::InsufficientSavings,
                        Some((b, e)),
                    )
                }
            };
        let result = match engine {
            TemporalEngine::Bitset => TemporalDifferentials {
                sensitivities: self.temporal_sensitivities(anf, lo, hi)?,
                hessians: self.temporal_hessians(anf, lo, hi)?,
            },
            TemporalEngine::PairTransitions => {
                self.temporal_differentials_pair_transitions(anf, lo, hi)?
            }
        };
        Ok(TemporalSelectedDifferentials {
            engine,
            reason,
            estimates_ns,
            result,
        })
    }

    /// Cheap, validated feature vector for offline calibration.
    pub fn temporal_multi_features(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<[u64; 8], CompactError> {
        anf.validate(self.source.header, lo, hi)?;
        let sources = self.source.header.count;
        admit_hessian(&anf.monomials, sources)?;
        let base = static_cost_features(anf, sources, self.source.bytes.len(), hi - lo + 1);
        let mut features = [0; 8];
        features[..7].copy_from_slice(&base);
        features[7] = (((hi - 1) / 64 - (lo - 1) / 64 + 1) * sources) as u64;
        Ok(features)
    }

    /// Explicit calibrated three-engine selection. Word-local is the
    /// conservative fallback and wins ties. A nonfinite estimate is
    /// never selected; the event engine must pass its own admission.
    pub fn temporal_differentials_multi(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
        policy: &TemporalMultiPolicy,
    ) -> Result<TemporalMultiSelection, CompactError> {
        let features = self.temporal_multi_features(anf, lo, hi)?;
        if !policy.valid() {
            return Err(CompactError::Step);
        }
        let event_admitted =
            admit_incremental_temporal(anf, self.source.header.count, hi - lo + 1).is_ok();
        let estimates_ns = core::array::from_fn(|i| {
            let prediction = policy.costs[i].predict(features);
            (prediction.is_finite() && (i != 2 || event_admitted)).then_some(prediction)
        });
        let mut chosen = 0;
        if let Some(base) = estimates_ns[0] {
            for i in 1..3 {
                if let Some(cost) = estimates_ns[i] {
                    if cost + policy.min_savings_ns < base
                        && cost < estimates_ns[chosen].unwrap_or(f64::INFINITY)
                    {
                        chosen = i;
                    }
                }
            }
        }
        let (engine, result) = match chosen {
            1 => (
                TemporalMultiEngine::Population,
                self.temporal_differentials_population_bitset(anf, lo, hi)?,
            ),
            2 => (
                TemporalMultiEngine::PairTransitions,
                self.temporal_differentials_pair_transitions(anf, lo, hi)?,
            ),
            _ => (
                TemporalMultiEngine::WordLocal,
                self.temporal_differentials_word_local_bitset(anf, lo, hi)?,
            ),
        };
        Ok(TemporalMultiSelection {
            engine,
            estimates_ns,
            result,
        })
    }

    /// Stream joint differential results, choosing the smaller gradient
    /// payload per source. Dense wins ties; no second differential pass.
    pub fn temporal_differentials_adaptive(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentialAdaptive, CompactError> {
        let (sensitivities, hessians) = self
            .source
            .temporal_differentials_events_with::<AdaptiveGradientOutput>(
                anf, lo, hi, true, true,
            )?;
        Ok(TemporalDifferentialAdaptive {
            sensitivities,
            hessians,
        })
    }

    /// Joint exact bitset gradient and Hessian with one mask extraction
    /// per observed source. Existing standalone and selector APIs remain
    /// unchanged; Hessian admission is checked before any execution.
    pub fn temporal_differentials_joint_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_joint_bitset(anf, lo, hi, JointBitsetMode::Separate)
    }

    /// Exact joint kernel sharing higher-order monomial products.
    /// No new admission limit or change to the default dispatch.
    pub fn temporal_differentials_fused_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_joint_bitset(anf, lo, hi, JointBitsetMode::Fused)
    }

    /// Fused joint kernel with exact zero-mask pruning. An identically
    /// absent factor may still contribute through a mixed derivative.
    pub fn temporal_differentials_zero_mask_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_joint_bitset(anf, lo, hi, JointBitsetMode::ZeroMasks)
    }

    /// Exact joint kernel with independent zero-factor pruning for
    /// every active 64-bit temporal word. No change to dispatch defaults.
    pub fn temporal_differentials_word_local_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source
            .temporal_differentials_joint_bitset(anf, lo, hi, JointBitsetMode::WordLocal)
    }

    /// Exact joint kernel using bit-parallel missing-factor populations.
    /// No default dispatch change or admission relaxation.
    pub fn temporal_differentials_population_bitset(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<TemporalDifferentials, CompactError> {
        self.source.temporal_differentials_joint_bitset(
            anf,
            lo,
            hi,
            JointBitsetMode::PopulationMasks,
        )
    }

    /// A zero first derivative does not imply zero mixed derivatives.
    pub fn temporal_hessians(
        &self,
        anf: &TemporalAnf,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        self.source.temporal_hessians(anf, lo, hi)
    }

    pub fn temporal_hessians_prepared(
        &self,
        plan: &TemporalHessianPlan<'_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        self.source.temporal_hessians_prepared(plan, lo, hi)
    }

    pub fn temporal_hessians_with_workspace(
        &self,
        workspace: &mut TemporalHessianWorkspace<'_, '_>,
        lo: usize,
        hi: usize,
    ) -> Result<Vec<TemporalHessian>, CompactError> {
        self.source
            .temporal_hessians_with_workspace(workspace, lo, hi)
    }
}

// Internal streaming assembly: a single current and previous bitmap per
// lane, plus that lane's encoded bytes. The kernel admits the entire
// panel before construction. This is not a public unvalidated writer.
const BITMAP_BYTES: usize = MAX_STATE_BITS / 8;

struct LaneWriter {
    bytes: Vec<u8>,
    current: [u8; BITMAP_BYTES],
    previous: [u8; BITMAP_BYTES],
    readout: bool,
    previous_readout: bool,
    run_offset: Option<usize>,
}

impl LaneWriter {
    fn new(source: usize) -> Self {
        Self {
            bytes: vec![source as u8],
            current: [0; BITMAP_BYTES],
            previous: [0; BITMAP_BYTES],
            readout: false,
            previous_readout: false,
            run_offset: None,
        }
    }

    fn reset_step(&mut self) {
        self.current.fill(0);
        self.readout = false;
    }

    fn append(&mut self, width: usize, run: usize) {
        if let Some(at) = self.run_offset {
            if self.current == self.previous && self.readout == self.previous_readout {
                let previous = u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]);
                let total = usize::from(previous) + run;
                debug_assert!(total <= MAX_HORIZON);
                self.bytes[at..at + 2].copy_from_slice(&(total as u16).to_le_bytes());
                return;
            }
        }
        self.run_offset = Some(self.bytes.len());
        put_u16(&mut self.bytes, run);
        let bitmap_len = width.div_ceil(8);
        let count = self
            .current
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>();
        let tag = u8::from(self.readout);
        if count < bitmap_len {
            self.bytes.push(tag);
            self.bytes.push(count as u8);
            for (byte_index, &word) in self.current[..bitmap_len].iter().enumerate() {
                let mut bits = word;
                while bits != 0 {
                    let bit = bits.trailing_zeros() as usize;
                    self.bytes.push((8 * byte_index + bit) as u8);
                    bits &= bits - 1;
                }
            }
        } else {
            self.bytes.push(2 | tag);
            self.bytes.extend_from_slice(&self.current[..bitmap_len]);
        }
        self.previous = self.current;
        self.previous_readout = self.readout;
    }
}

pub(super) struct StreamingBuilder {
    width: usize,
    bytes: Vec<u8>,
    lanes: Vec<LaneWriter>,
}

impl StreamingBuilder {
    pub(super) fn new(width: usize, horizon: usize, count: usize) -> Self {
        debug_assert!(logical_cost(width, horizon, count).is_ok());
        let mut bytes = MAGIC.to_vec();
        put_u16(&mut bytes, width);
        put_u16(&mut bytes, horizon);
        put_u16(&mut bytes, count);
        Self {
            width,
            bytes,
            lanes: Vec::new(),
        }
    }

    pub(super) fn begin_batch(&mut self, sources: &[usize]) {
        debug_assert!(self.lanes.is_empty());
        self.lanes
            .extend(sources.iter().map(|&s| LaneWriter::new(s)));
    }

    pub(super) fn begin_step(&mut self) {
        for lane in &mut self.lanes {
            lane.reset_step();
        }
    }

    pub(super) fn changed(&mut self, lane: usize, coordinate: usize) {
        self.lanes[lane].current[coordinate / 8] |= 1 << (coordinate % 8);
    }

    pub(super) fn readout(&mut self, lane: usize) {
        self.lanes[lane].readout = true;
    }

    pub(super) fn finish_step(&mut self) {
        for lane in &mut self.lanes {
            lane.append(self.width, 1);
        }
    }

    pub(super) fn extinct(&mut self, remaining: usize) {
        for lane in &mut self.lanes {
            lane.reset_step();
            lane.append(self.width, remaining);
        }
    }

    pub(super) fn end_batch(&mut self) {
        for lane in self.lanes.drain(..) {
            self.bytes.extend_from_slice(&lane.bytes);
        }
    }

    pub(super) fn finish(self) -> CompactReport {
        debug_assert!(self.lanes.is_empty());
        CompactReport { bytes: self.bytes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(width: usize, horizon: usize, changed: Vec<usize>) -> InterventionReport {
        InterventionReport {
            width,
            horizon,
            gate_evaluations: 2 * horizon as u64 * (width as u64 + 1),
            effects: vec![SourceEffect {
                source: width - 1,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: changed.clone(),
                        readout_changed: true,
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn exact_roundtrip_at_bitmap_boundaries_and_extinction() {
        for width in [1, 7, 8, 9, 63, 64, 65, 255, 256] {
            for changed in [vec![], vec![width - 1], (0..width).collect()] {
                let original = report(width, 17, changed);
                let encoded = CompactReport::encode(&original).unwrap();
                assert_eq!(encoded.decode().unwrap(), original);
                assert_eq!(
                    CompactReport::encode(&encoded.decode().unwrap()).unwrap(),
                    encoded
                );
            }
        }
        let mut original = report(256, 1024, vec![255]);
        for step in &mut original.effects[0].steps[1..] {
            step.changed.clear();
            step.readout_changed = false;
        }
        let encoded = CompactReport::encode(&original).unwrap();
        assert_eq!(encoded.as_bytes().len(), 20);
        assert_eq!(encoded.decode().unwrap(), original);
    }

    #[test]
    fn malformed_streams_and_reports_are_rejected() {
        let original = report(9, 2, (0..9).collect());
        let encoded = CompactReport::encode(&original).unwrap();
        for end in 0..encoded.as_bytes().len() {
            assert!(CompactReport::decode_bytes(&encoded.as_bytes()[..end]).is_err());
        }
        let mut bytes = encoded.as_bytes().to_vec();
        bytes.push(0);
        assert_eq!(
            CompactReport::decode_bytes(&bytes),
            Err(CompactError::Encoding)
        );
        let mut bytes = encoded.as_bytes().to_vec();
        bytes[11] = 0;
        assert_eq!(
            CompactReport::decode_bytes(&bytes),
            Err(CompactError::Encoding)
        );
        let mut bytes = encoded.as_bytes().to_vec();
        *bytes.last_mut().unwrap() |= 128;
        assert_eq!(
            CompactReport::decode_bytes(&bytes),
            Err(CompactError::Encoding)
        );
        let mut invalid = original.clone();
        invalid.effects[0].steps[0].changed = vec![1, 1];
        assert_eq!(CompactReport::encode(&invalid), Err(CompactError::Step));
        invalid = original;
        invalid.gate_evaluations += 1;
        assert_eq!(CompactReport::encode(&invalid), Err(CompactError::Budget));
    }

    #[test]
    fn adaptive_never_exceeds_legacy_or_declared_raw_size() {
        for width in [1, 7, 8, 9, 63, 64, 65, 255, 256] {
            for horizon in [1, 2, 17, 128] {
                for pattern in 0..4 {
                    let mut original = report(width, horizon, vec![]);
                    for step in &mut original.effects[0].steps {
                        step.changed = match pattern {
                            0 => vec![],
                            1 => vec![step.depth % width],
                            2 => (0..width).filter(|i| (i + step.depth) % 3 != 0).collect(),
                            _ => vec![width - 1],
                        };
                        step.readout_changed = pattern == 1 && step.depth % 2 == 0;
                    }
                    let legacy = CompactReport::encode(&original).unwrap();
                    let adaptive = CompactReport::encode_adaptive(&original).unwrap();
                    let raw = 11
                        + original.effects[0]
                            .steps
                            .iter()
                            .map(|s| 3 + s.changed.len())
                            .sum::<usize>();
                    assert!(adaptive.as_bytes().len() <= raw);
                    assert!(adaptive.as_bytes().len() <= legacy.as_bytes().len());
                    assert_eq!(adaptive.decode().unwrap(), original);
                    assert_eq!(legacy.decode().unwrap(), original);
                    assert_eq!(legacy.into_adaptive().unwrap(), adaptive);
                    assert_eq!(adaptive.clone().into_adaptive().unwrap(), adaptive);
                    for end in [0, 4, 9, adaptive.as_bytes().len() - 1] {
                        assert!(CompactReport::decode_bytes(&adaptive.as_bytes()[..end]).is_err());
                    }
                }
            }
        }
    }

    #[test]
    fn adaptive_rejects_bad_tags_and_nonpositive_or_single_runs() {
        let compact = CompactReport::encode_adaptive(&report(9, 2, vec![1])).unwrap();
        let mut bytes = compact.as_bytes().to_vec();
        bytes[11] = 8;
        assert_eq!(
            CompactReport::decode_bytes(&bytes),
            Err(CompactError::Encoding)
        );
        for count in [0, 1, 3] {
            let mut bytes = compact.as_bytes().to_vec();
            bytes[12] = count;
            assert_eq!(
                CompactReport::decode_bytes(&bytes),
                Err(CompactError::Encoding)
            );
        }
    }

    #[test]
    fn selective_summary_matches_full_report_in_both_formats() {
        for width in [1, 7, 8, 9, 64, 65, 256] {
            let mut original = report(width, 12, vec![width - 1]);
            for step in &mut original.effects[0].steps {
                step.changed = match step.depth {
                    1..=4 => vec![width - 1],
                    5..=8 => (0..width).collect(),
                    _ => vec![],
                };
                step.readout_changed = step.depth <= 2 || step.depth == 9;
            }
            for encoded in [
                CompactReport::encode(&original).unwrap(),
                CompactReport::encode_adaptive(&original).unwrap(),
            ] {
                for lo in 1..=12 {
                    for hi in lo..=12 {
                        let s = encoded.summarize_source(width - 1, lo, hi).unwrap();
                        let selected = &original.effects[0].steps[lo - 1..hi];
                        assert_eq!(
                            s.state_changed_steps,
                            selected.iter().filter(|x| !x.changed.is_empty()).count()
                        );
                        assert_eq!(
                            s.readout_changed_steps,
                            selected.iter().filter(|x| x.readout_changed).count()
                        );
                        assert_eq!(
                            s.max_changed_coordinates,
                            selected.iter().map(|x| x.changed.len()).max().unwrap()
                        );
                        let effect = |x: &&StepEffect| !x.changed.is_empty() || x.readout_changed;
                        assert_eq!(
                            s.first_effect_depth,
                            selected.iter().find(effect).map(|x| x.depth)
                        );
                        assert_eq!(
                            s.last_effect_depth,
                            selected.iter().rev().find(effect).map(|x| x.depth)
                        );
                        for i in 0..width {
                            let hits: Vec<_> =
                                selected.iter().filter(|x| x.changed.contains(&i)).collect();
                            let actual = s.coordinates.iter().find(|x| x.coordinate == i);
                            if hits.is_empty() {
                                assert!(actual.is_none());
                            } else {
                                assert_eq!(
                                    actual,
                                    Some(&CoordinateSummary {
                                        coordinate: i,
                                        changed_steps: hits.len(),
                                        first_depth: hits[0].depth,
                                        last_depth: hits.last().unwrap().depth,
                                    })
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn selective_scan_rejects_malformed_unselected_suffix() {
        let mut original = report(9, 2, vec![8]);
        original.effects.push(SourceEffect {
            source: 0,
            steps: original.effects[0].steps.clone(),
        });
        original.gate_evaluations = 60;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            assert!(encoded.summarize_source(8, 1, 2).is_ok());
            assert_eq!(encoded.summarize_source(1, 1, 2), Err(CompactError::Source));
            assert_eq!(encoded.summarize_source(8, 0, 2), Err(CompactError::Step));
            let mut bytes = encoded.as_bytes().to_vec();
            bytes.pop();
            assert!(CompactReport::summarize_bytes(&bytes, 8, 1, 2).is_err());
            let mut bytes = encoded.as_bytes().to_vec();
            bytes.push(0);
            assert_eq!(
                CompactReport::summarize_bytes(&bytes, 8, 1, 2),
                Err(CompactError::Encoding)
            );
        }
    }

    #[test]
    fn source_index_preserves_queries_and_rejects_bad_suffixes() {
        let mut original = report(65, 12, vec![0, 64]);
        for source in [0, 63, 1] {
            let mut effect = original.effects[0].clone();
            effect.source = source;
            for step in &mut effect.steps {
                step.changed = if step.depth % 3 == 0 {
                    (0..65).collect()
                } else {
                    vec![source]
                };
                step.readout_changed = step.depth % 2 == 0;
            }
            original.effects.push(effect);
        }
        original.gate_evaluations = 5 * 12 * 66;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = SourceIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.width(), 65);
            assert_eq!(index.horizon(), 12);
            assert_eq!(index.source_count(), 4);
            assert_eq!(index.offset_bytes(), 2048);
            for source in [64, 0, 63, 1] {
                assert!(index.source_bytes(source).unwrap() > 0);
                for lo in 1..=12 {
                    for hi in lo..=12 {
                        assert_eq!(
                            index.summarize_source(source, lo, hi),
                            encoded.summarize_source(source, lo, hi)
                        );
                    }
                }
            }
            assert_eq!(index.source_bytes(2), None);
            assert_eq!(index.source_bytes(65), None);
            assert_eq!(index.summarize_source(2, 1, 12), Err(CompactError::Source));
            assert_eq!(index.summarize_source(0, 0, 12), Err(CompactError::Step));
            assert_eq!(index.summarize_source(0, 1, 13), Err(CompactError::Step));
            for end in 0..encoded.as_bytes().len() {
                assert!(SourceIndex::new(&encoded.as_bytes()[..end]).is_err());
            }
            let mut bytes = encoded.as_bytes().to_vec();
            bytes.push(0);
            assert!(SourceIndex::new(&bytes).is_err());
        }
    }

    #[test]
    fn temporal_index_handles_long_runs_and_boundary_windows() {
        let width = 65;
        let horizon = 70;
        let mut original = report(width, horizon, vec![64]);
        for source in [0, 17] {
            let mut effect = original.effects[0].clone();
            effect.source = source;
            original.effects.push(effect);
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        for effect in &mut original.effects {
            for step in &mut effect.steps {
                step.changed = match step.depth {
                    1..=34 => vec![effect.source],
                    35..=49 => (0..width).collect(),
                    50..=67 => vec![],
                    _ => vec![0, 64],
                };
                step.readout_changed = step.depth == 16 || step.depth >= 68;
            }
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let temporal = TemporalIndex::new(encoded.as_bytes()).unwrap();
            let source_index = SourceIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(temporal.checkpoint_count(), 15);
            assert!(temporal.index_bytes() >= 3072 + 15 * 8);
            for source in [64, 0, 17] {
                for lo in 1..=horizon {
                    for hi in lo..=horizon {
                        assert_eq!(
                            temporal.summarize_source(source, lo, hi),
                            source_index.summarize_source(source, lo, hi)
                        );
                    }
                }
            }
            assert_eq!(
                temporal.summarize_source(1, 1, 70),
                Err(CompactError::Source)
            );
            assert_eq!(temporal.summarize_source(0, 0, 70), Err(CompactError::Step));
            assert_eq!(
                temporal.summarize_source(0, 70, 71),
                Err(CompactError::Step)
            );
            assert!(
                TemporalIndex::new(&encoded.as_bytes()[..encoded.as_bytes().len() - 1]).is_err()
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(TemporalIndex::new(&invalid).is_err());
        }
    }

    #[test]
    fn temporal_index_bounds_maximum_horizon_and_single_cycle() {
        for horizon in [1, 16, 17, 1024] {
            let original = report(256, horizon, vec![255]);
            let encoded = CompactReport::encode_adaptive(&original).unwrap();
            let temporal = TemporalIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(
                temporal.checkpoint_count(),
                horizon.div_ceil(TEMPORAL_STRIDE)
            );
            assert_eq!(
                temporal.summarize_source(255, horizon, horizon),
                encoded.summarize_source(255, horizon, horizon)
            );
        }
    }

    #[test]
    fn inverse_index_returns_exact_hits_and_rejects_bad_reports() {
        let width = 256;
        let horizon = 19;
        let mut original = report(width, horizon, vec![255]);
        for source in [0, 64, 63, 128, 191, 192, 254] {
            let mut effect = original.effects[0].clone();
            effect.source = source;
            original.effects.push(effect);
        }
        original.gate_evaluations = 9 * horizon as u64 * 257;
        for effect in &mut original.effects {
            for step in &mut effect.steps {
                step.changed = match step.depth {
                    1..=4 => vec![effect.source],
                    5..=9 => (0..width).filter(|i| i % 3 == effect.source % 3).collect(),
                    10..=13 => vec![],
                    _ => vec![1, 255],
                };
                step.readout_changed = effect.source % 2 == 0 && step.depth >= 12;
            }
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            for target in [
                EffectTarget::Readout,
                EffectTarget::Coordinate(0),
                EffectTarget::Coordinate(1),
                EffectTarget::Coordinate(2),
                EffectTarget::Coordinate(64),
                EffectTarget::Coordinate(255),
            ] {
                for lo in 1..=horizon {
                    for hi in lo..=horizon {
                        let mut expected = Vec::new();
                        for effect in &original.effects {
                            let steps: Vec<_> = effect.steps[lo - 1..hi]
                                .iter()
                                .filter(|s| match target {
                                    EffectTarget::Readout => s.readout_changed,
                                    EffectTarget::Coordinate(i) => s.changed.contains(&i),
                                })
                                .collect();
                            if let Some(first) = steps.first() {
                                expected.push(SourceHit {
                                    source: effect.source,
                                    changed_steps: steps.len(),
                                    first_depth: first.depth,
                                    last_depth: steps.last().unwrap().depth,
                                });
                            }
                        }
                        expected.sort_by_key(|hit| hit.source);
                        assert_eq!(encoded.sources_for(target, lo, hi).unwrap(), expected);
                        assert_eq!(index.sources_for(target, lo, hi).unwrap(), expected);
                        if lo == 1 && hi == horizon {
                            assert_eq!(index.candidate_count(target).unwrap(), expected.len());
                        }
                    }
                }
            }
            assert_eq!(
                index.sources_for(EffectTarget::Coordinate(256), 1, horizon),
                Err(CompactError::Step)
            );
            assert_eq!(
                index.sources_for(EffectTarget::Readout, 0, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(InverseIndex::new(&invalid).is_err());
            assert!(
                CompactReport::sources_for_bytes(&invalid, EffectTarget::Readout, 1, horizon)
                    .is_err()
            );
            assert!(InverseIndex::new(&invalid[..invalid.len() - 2]).is_err());
        }
    }

    #[test]
    fn joint_inverse_requires_same_cycle_in_both_formats() {
        use EffectTarget::{Coordinate, Readout};
        let horizon = 9;
        let mut original = report(256, horizon, vec![]);
        original.effects.clear();
        for source in [255, 64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0, 1..=4) => vec![1],
                            (0, _) => vec![2],
                            (63, 3..=6) => vec![1, 2],
                            (64, 2..=7) => (0..256).collect(),
                            (255, _) => vec![1, 2],
                            _ => vec![],
                        },
                        readout_changed: depth % 2 == 0 && source != 255,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 5 * horizon as u64 * 257;
        let queries: &[&[EffectTarget]] = &[
            &[Coordinate(1), Coordinate(2)],
            &[Coordinate(1), Coordinate(2), Readout],
            &[Readout, Coordinate(255)],
            &[Coordinate(1), Coordinate(1)],
            &[Coordinate(0), Coordinate(254)],
            &[Coordinate(1), Coordinate(2), Coordinate(255), Readout],
        ];
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            assert_eq!(index.joint_candidate_count(queries[0]).unwrap(), 4);
            let hits = index.sources_for_all(queries[0], 1, horizon).unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![63, 64, 255]
            );
            for &targets in queries {
                let candidates = index.joint_candidate_count(targets).unwrap();
                for lo in 1..=horizon {
                    for hi in lo..=horizon {
                        let mut expected = Vec::new();
                        for effect in &original.effects {
                            let steps: Vec<_> = effect.steps[lo - 1..hi]
                                .iter()
                                .filter(|s| {
                                    targets.iter().all(|target| match target {
                                        Coordinate(i) => s.changed.contains(i),
                                        Readout => s.readout_changed,
                                    })
                                })
                                .collect();
                            if let Some(first) = steps.first() {
                                expected.push(SourceHit {
                                    source: effect.source,
                                    changed_steps: steps.len(),
                                    first_depth: first.depth,
                                    last_depth: steps.last().unwrap().depth,
                                });
                            }
                        }
                        expected.sort_by_key(|hit| hit.source);
                        assert!(expected.len() <= candidates);
                        assert_eq!(encoded.sources_for_all(targets, lo, hi).unwrap(), expected);
                        assert_eq!(index.sources_for_all(targets, lo, hi).unwrap(), expected);
                    }
                }
            }
            assert_eq!(
                index.sources_for_all(&[], 1, horizon),
                Err(CompactError::Step)
            );
            assert_eq!(index.joint_candidate_count(&[]), Err(CompactError::Step));
            assert_eq!(
                index.sources_for_all(&[Coordinate(1), Coordinate(256)], 1, horizon),
                Err(CompactError::Step)
            );
            assert_eq!(
                index.sources_for_all(queries[0], 0, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(
                CompactReport::sources_for_all_bytes(&invalid, queries[0], 1, horizon).is_err()
            );
        }
    }

    #[test]
    fn lagged_motif_matches_full_oracle_at_depth_and_lane_boundaries() {
        use EffectTarget::{Coordinate, Readout};
        let horizon = 130;
        let mut original = report(256, horizon, vec![]);
        original.effects.clear();
        for source in [255, 64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0, 1..=64) => vec![1],
                            (0, _) => vec![2],
                            (63, 1..=64) => vec![2],
                            (63, _) => vec![1],
                            (64, 60..=68) => (0..256).collect(),
                            (255, _) => vec![1, 2],
                            _ => vec![],
                        },
                        readout_changed: depth % 3 == 0 && source != 255,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 5 * horizon as u64 * 257;
        let a = LaggedEffect {
            target: Coordinate(1),
            lag: 0,
        };
        let b = LaggedEffect {
            target: Coordinate(2),
            lag: 1,
        };
        let r = LaggedEffect {
            target: Readout,
            lag: 2,
        };
        let c = LaggedEffect {
            target: Coordinate(255),
            lag: 64,
        };
        let sync = LaggedEffect {
            target: Coordinate(2),
            lag: 0,
        };
        let queries: &[&[LaggedEffect]] = &[
            &[a, b],
            &[b, a],
            &[a, b, r],
            &[a, c],
            &[a, a],
            &[a, sync],
            &[r],
        ];
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            let hits = index.sources_for_motif(&[a, b], 64, 64).unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![0, 64, 255]
            );
            for &terms in queries {
                let max_lag = terms.iter().map(|term| term.lag).max().unwrap();
                for (lo, hi) in [
                    (1, 1),
                    (1, 63),
                    (1, horizon - max_lag),
                    (63, 64),
                    (64, 65),
                    (65, 66),
                    (66, 66),
                    (127, 128),
                    (129, 130),
                ] {
                    if hi > horizon - max_lag {
                        continue;
                    }
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let anchors: Vec<_> = (lo..=hi)
                            .filter(|&depth| {
                                terms.iter().all(|term| {
                                    let step = &effect.steps[depth + term.lag - 1];
                                    match term.target {
                                        Coordinate(i) => step.changed.contains(&i),
                                        Readout => step.readout_changed,
                                    }
                                })
                            })
                            .collect();
                        if let Some(&first) = anchors.first() {
                            expected.push(SourceHit {
                                source: effect.source,
                                changed_steps: anchors.len(),
                                first_depth: first,
                                last_depth: *anchors.last().unwrap(),
                            });
                        }
                    }
                    expected.sort_by_key(|hit| hit.source);
                    assert_eq!(encoded.sources_for_motif(terms, lo, hi).unwrap(), expected);
                    assert_eq!(index.sources_for_motif(terms, lo, hi).unwrap(), expected);
                }
            }
            assert_eq!(
                index.sources_for_motif(&[a, sync], 1, horizon),
                index.sources_for_all(&[Coordinate(1), Coordinate(2)], 1, horizon)
            );
            assert_eq!(
                index.sources_for_motif(&[a, b], 1, horizon),
                Err(CompactError::Step)
            );
            assert_eq!(index.sources_for_motif(&[], 1, 1), Err(CompactError::Step));
            let invalid_term = LaggedEffect {
                target: Coordinate(1),
                lag: usize::MAX,
            };
            assert_eq!(
                index.sources_for_motif(&[invalid_term], 1, 1),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_motif_bytes(&invalid, &[a, b], 1, 1).is_err());
        }
    }

    #[test]
    fn lagged_motif_maximum_horizon_has_no_wraparound() {
        let original = report(64, MAX_HORIZON, vec![63]);
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let term = LaggedEffect {
            target: EffectTarget::Coordinate(63),
            lag: MAX_HORIZON - 1,
        };
        assert_eq!(
            index.sources_for_motif(&[term], 1, 1).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 1,
                first_depth: 1,
                last_depth: 1,
            }]
        );
        assert_eq!(
            index.sources_for_motif(&[term], 1, 2),
            Err(CompactError::Step)
        );
    }

    #[test]
    fn elastic_motif_exhaustive_small_windows_match_independent_oracle() {
        use EffectTarget::{Coordinate, Readout};
        let horizon = 9;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0, 1..=3) => vec![1],
                            (0, 5..=6) => vec![2],
                            (63, 1..=3) => vec![2],
                            (63, 5..=6) => vec![1],
                            (64, 3..=7) => (0..65).collect(),
                            _ => vec![],
                        },
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        };
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            for target in [Coordinate(2), Readout, Coordinate(64)] {
                for min_lag in 0..horizon {
                    for max_lag in min_lag..horizon {
                        let b = ElasticEffect {
                            target,
                            min_lag,
                            max_lag,
                        };
                        let terms = [a, b];
                        for lo in 1..=horizon - max_lag {
                            for hi in lo..=horizon - max_lag {
                                let mut expected = Vec::new();
                                for effect in &original.effects {
                                    let anchors: Vec<_> = (lo..=hi)
                                        .filter(|&depth| {
                                            terms.iter().all(|term| {
                                                (term.min_lag..=term.max_lag).any(|lag| {
                                                    let step = &effect.steps[depth + lag - 1];
                                                    match term.target {
                                                        Coordinate(i) => step.changed.contains(&i),
                                                        Readout => step.readout_changed,
                                                    }
                                                })
                                            })
                                        })
                                        .collect();
                                    if let Some(&first) = anchors.first() {
                                        expected.push(SourceHit {
                                            source: effect.source,
                                            changed_steps: anchors.len(),
                                            first_depth: first,
                                            last_depth: *anchors.last().unwrap(),
                                        });
                                    }
                                }
                                expected.sort_by_key(|hit| hit.source);
                                assert_eq!(
                                    encoded.sources_for_elastic_motif(&terms, lo, hi).unwrap(),
                                    expected
                                );
                                assert_eq!(
                                    index.sources_for_elastic_motif(&terms, lo, hi).unwrap(),
                                    expected
                                );
                                if min_lag == max_lag {
                                    let fixed = [
                                        LaggedEffect {
                                            target: a.target,
                                            lag: 0,
                                        },
                                        LaggedEffect {
                                            target,
                                            lag: min_lag,
                                        },
                                    ];
                                    assert_eq!(
                                        index.sources_for_motif(&fixed, lo, hi).unwrap(),
                                        expected
                                    );
                                }
                            }
                        }
                    }
                }
            }
            for (min_lag, max_lag) in [(3, 2), (0, usize::MAX), (0, horizon)] {
                let bad = ElasticEffect {
                    target: Readout,
                    min_lag,
                    max_lag,
                };
                assert_eq!(
                    index.sources_for_elastic_motif(&[bad], 1, 1),
                    Err(CompactError::Step)
                );
            }
            assert_eq!(
                index.sources_for_elastic_motif(&[], 1, 1),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_elastic_motif_bytes(&invalid, &[a], 1, 1).is_err());
        }
    }

    #[test]
    fn elastic_motif_crosses_depth_words_and_saturates_at_first_cycle() {
        let horizon = 130;
        let mut original = report(64, horizon, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = if step.depth == 66 { vec![1] } else { vec![] };
        }
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let term = ElasticEffect {
            target: EffectTarget::Coordinate(1),
            min_lag: 0,
            max_lag: 65,
        };
        assert_eq!(
            index.sources_for_elastic_motif(&[term], 1, 65).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 65,
                first_depth: 1,
                last_depth: 65,
            }]
        );
        let term = ElasticEffect {
            max_lag: 100,
            ..term
        };
        assert_eq!(
            index.sources_for_elastic_motif(&[term], 1, 30).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 30,
                first_depth: 1,
                last_depth: 30,
            }]
        );
    }

    fn oracle_chain(steps: &[StepEffect], depth: usize, links: &[ChainLink]) -> bool {
        let Some((link, tail)) = links.split_first() else {
            return true;
        };
        (link.min_gap..=link.max_gap).any(|gap| {
            let next = depth + gap;
            steps.get(next - 1).is_some_and(|step| {
                let matches = match link.target {
                    EffectTarget::Coordinate(i) => step.changed.contains(&i),
                    EffectTarget::Readout => step.readout_changed,
                };
                matches && oracle_chain(steps, next, tail)
            })
        })
    }

    #[test]
    fn ordered_chain_requires_consistent_witnesses() {
        use EffectTarget::{Coordinate, Readout};
        let horizon = 9;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0 | 63, 1) => vec![1],
                            (0, 2 | 5) => vec![2],
                            (63, 3 | 5) => vec![2],
                            (64, 1..=7) => (0..65).collect(),
                            _ => vec![],
                        },
                        readout_changed: depth == 4 || (source == 64 && depth == 7),
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            let links = [
                ChainLink {
                    target: Coordinate(2),
                    min_gap: 1,
                    max_gap: 4,
                },
                ChainLink {
                    target: Readout,
                    min_gap: 1,
                    max_gap: 1,
                },
            ];
            let hits = index
                .sources_for_chain(Coordinate(1), &links, 1, 1)
                .unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![63, 64]
            );
            for target in [Coordinate(2), Readout, Coordinate(64)] {
                for min_a in 1..=3 {
                    for max_a in min_a..=3 {
                        for min_b in 1..=3 {
                            for max_b in min_b..=3 {
                                let links = [
                                    ChainLink {
                                        target,
                                        min_gap: min_a,
                                        max_gap: max_a,
                                    },
                                    ChainLink {
                                        target: Readout,
                                        min_gap: min_b,
                                        max_gap: max_b,
                                    },
                                ];
                                for lo in 1..=horizon - max_a - max_b {
                                    for hi in lo..=horizon - max_a - max_b {
                                        let mut expected = Vec::new();
                                        for effect in &original.effects {
                                            let anchors: Vec<_> = (lo..=hi)
                                                .filter(|&depth| {
                                                    effect.steps[depth - 1].changed.contains(&1)
                                                        && oracle_chain(
                                                            &effect.steps,
                                                            depth,
                                                            &links,
                                                        )
                                                })
                                                .collect();
                                            if let Some(&first) = anchors.first() {
                                                expected.push(SourceHit {
                                                    source: effect.source,
                                                    changed_steps: anchors.len(),
                                                    first_depth: first,
                                                    last_depth: *anchors.last().unwrap(),
                                                });
                                            }
                                        }
                                        expected.sort_by_key(|hit| hit.source);
                                        assert_eq!(
                                            encoded
                                                .sources_for_chain(Coordinate(1), &links, lo, hi)
                                                .unwrap(),
                                            expected
                                        );
                                        assert_eq!(
                                            index
                                                .sources_for_chain(Coordinate(1), &links, lo, hi)
                                                .unwrap(),
                                            expected
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            assert_eq!(
                index.sources_for_chain(Coordinate(1), &[], 1, horizon),
                index.sources_for(Coordinate(1), 1, horizon)
            );
            for (min_gap, max_gap) in [(0, 1), (2, 1), (1, usize::MAX), (1, horizon)] {
                let bad = ChainLink {
                    target: Readout,
                    min_gap,
                    max_gap,
                };
                assert_eq!(
                    index.sources_for_chain(Coordinate(1), &[bad], 1, 1),
                    Err(CompactError::Step)
                );
            }
            assert_eq!(
                index.sources_for_chain(Coordinate(1), &links, 1, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(
                CompactReport::sources_for_chain_bytes(&invalid, Coordinate(1), &links, 1, 1)
                    .is_err()
            );
        }
    }

    #[test]
    fn ordered_chain_crosses_bitset_words_without_reusing_events() {
        let horizon = 130;
        let mut original = report(64, horizon, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = if [63, 64, 66, 129].contains(&step.depth) {
                vec![1]
            } else {
                vec![]
            };
        }
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let first = EffectTarget::Coordinate(1);
        let links = [
            ChainLink {
                target: first,
                min_gap: 1,
                max_gap: 2,
            },
            ChainLink {
                target: first,
                min_gap: 1,
                max_gap: 2,
            },
        ];
        assert_eq!(
            index.sources_for_chain(first, &links, 1, 126).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 1,
                first_depth: 63,
                last_depth: 63,
            }]
        );
    }

    fn oracle_signed(steps: &[StepEffect], depth: usize, signed: SignedEffect) -> bool {
        let term = signed.effect();
        let any = (term.min_lag..=term.max_lag).any(|lag| {
            let step = &steps[depth + lag - 1];
            match term.target {
                EffectTarget::Coordinate(i) => step.changed.contains(&i),
                EffectTarget::Readout => step.readout_changed,
            }
        });
        match signed {
            SignedEffect::Present(_) => any,
            SignedEffect::Absent(_) => !any,
        }
    }

    #[test]
    fn signed_motif_matches_full_oracle_and_never_invents_missing_sources() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        let horizon = 7;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0 | 63, 1 | 3) => vec![1],
                            (63, 2) => vec![2],
                            (0, 6) => vec![2],
                            (64, 2..=4) => (0..65).collect(),
                            _ => vec![],
                        },
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        };
        let b = ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 1,
        };
        let later_a = ElasticEffect {
            min_lag: 2,
            max_lag: 2,
            ..a
        };
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            let terms = [Present(a), Absent(b), Present(later_a)];
            let hits = index.sources_for_signed_motif(&terms, 1, 1).unwrap();
            assert_eq!(
                hits,
                vec![SourceHit {
                    source: 0,
                    changed_steps: 1,
                    first_depth: 1,
                    last_depth: 1,
                }]
            );
            let absent_everywhere = Absent(ElasticEffect {
                target: Coordinate(2),
                min_lag: 0,
                max_lag: 0,
            });
            let hits = index
                .sources_for_signed_motif(&[absent_everywhere], 1, 1)
                .unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![0, 63, 64]
            );
            for target in [Coordinate(2), Readout, Coordinate(64)] {
                for min_lag in 0..horizon {
                    for max_lag in min_lag..horizon {
                        let term = ElasticEffect {
                            target,
                            min_lag,
                            max_lag,
                        };
                        let queries: &[&[SignedEffect]] = &[
                            &[Absent(term)],
                            &[Present(a), Absent(term)],
                            &[Absent(a), Present(term)],
                            &[Absent(a), Absent(term)],
                            &[Present(term), Absent(term)],
                            &[Present(a), Present(term)],
                        ];
                        for &terms in queries {
                            for lo in 1..=horizon - max_lag {
                                for hi in lo..=horizon - max_lag {
                                    let mut expected = Vec::new();
                                    for effect in &original.effects {
                                        let anchors: Vec<_> = (lo..=hi)
                                            .filter(|&depth| {
                                                terms.iter().all(|&signed| {
                                                    oracle_signed(&effect.steps, depth, signed)
                                                })
                                            })
                                            .collect();
                                        if let Some(&first) = anchors.first() {
                                            expected.push(SourceHit {
                                                source: effect.source,
                                                changed_steps: anchors.len(),
                                                first_depth: first,
                                                last_depth: *anchors.last().unwrap(),
                                            });
                                        }
                                    }
                                    expected.sort_by_key(|hit| hit.source);
                                    assert_eq!(
                                        encoded.sources_for_signed_motif(terms, lo, hi).unwrap(),
                                        expected
                                    );
                                    assert_eq!(
                                        index.sources_for_signed_motif(terms, lo, hi).unwrap(),
                                        expected
                                    );
                                }
                            }
                        }
                    }
                }
            }
            assert_eq!(
                index.sources_for_signed_motif(&[Present(a), Present(b)], 1, 6),
                index.sources_for_elastic_motif(&[a, b], 1, 6)
            );
            assert_eq!(
                index.sources_for_signed_motif(&[Absent(b)], 1, horizon),
                Err(CompactError::Step)
            );
            assert_eq!(
                index.sources_for_signed_motif(&[], 1, 1),
                Err(CompactError::Step)
            );
            let invalid_target = Absent(ElasticEffect {
                target: Coordinate(65),
                ..a
            });
            assert_eq!(
                index.sources_for_signed_motif(&[invalid_target], 1, 1),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_signed_motif_bytes(
                &invalid,
                &[absent_everywhere],
                1,
                1,
            )
            .is_err());
        }
    }

    #[test]
    fn negative_interval_crosses_word_boundary_without_padding_hits() {
        let horizon = 130;
        let mut original = report(64, horizon, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = if step.depth == 66 { vec![1] } else { vec![] };
        }
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let term = SignedEffect::Absent(ElasticEffect {
            target: EffectTarget::Coordinate(1),
            min_lag: 0,
            max_lag: 2,
        });
        assert_eq!(
            index.sources_for_signed_motif(&[term], 63, 68).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 3,
                first_depth: 63,
                last_depth: 68,
            }]
        );
    }

    #[test]
    fn boolean_clauses_match_decoded_oracle_and_preserve_anchor_identity() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        let horizon = 7;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: match (source, depth) {
                            (0 | 63, 1) => vec![1],
                            (0, 2) => vec![2],
                            (63, 3) => vec![3],
                            (64, 1) => vec![2, 3],
                            (64, 4) => (0..65).collect(),
                            _ => vec![],
                        },
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        };
        let b = ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 1,
        };
        let c = ElasticEffect {
            target: Coordinate(3),
            ..b
        };
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            let clauses: &[&[SignedEffect]] = &[&[Present(a)], &[Present(b), Present(c)]];
            assert_eq!(
                index.sources_for_clauses(clauses, 1, 1).unwrap(),
                vec![SourceHit {
                    source: 0,
                    changed_steps: 1,
                    first_depth: 1,
                    last_depth: 1,
                }]
            );
            let clauses: &[&[SignedEffect]] = &[&[Present(a), Absent(a)]];
            let hits = index.sources_for_clauses(clauses, 1, horizon).unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![0, 63, 64]
            );
            assert!(hits.iter().all(|hit| hit.changed_steps == horizon));
            for target in [Coordinate(2), Coordinate(3), Readout] {
                for min_lag in 0..horizon {
                    for max_lag in min_lag..horizon {
                        let term = ElasticEffect {
                            target,
                            min_lag,
                            max_lag,
                        };
                        let queries: &[&[&[SignedEffect]]] = &[
                            &[&[Present(a), Present(term)]],
                            &[&[Present(a)], &[Present(term), Absent(a)]],
                            &[&[Absent(a), Present(term)], &[Absent(term)]],
                            &[&[Present(term), Absent(term)]],
                            &[&[Present(term)], &[Absent(term)]],
                            &[&[Present(term), Present(term)]],
                            &[&[Absent(a), Absent(term)]],
                        ];
                        for &clauses in queries {
                            for lo in 1..=horizon - max_lag {
                                for hi in lo..=horizon - max_lag {
                                    let mut expected = Vec::new();
                                    for effect in &original.effects {
                                        let anchors: Vec<_> = (lo..=hi)
                                            .filter(|&depth| {
                                                clauses.iter().all(|clause| {
                                                    clause.iter().any(|&literal| {
                                                        oracle_signed(&effect.steps, depth, literal)
                                                    })
                                                })
                                            })
                                            .collect();
                                        if let Some(&first) = anchors.first() {
                                            expected.push(SourceHit {
                                                source: effect.source,
                                                changed_steps: anchors.len(),
                                                first_depth: first,
                                                last_depth: *anchors.last().unwrap(),
                                            });
                                        }
                                    }
                                    expected.sort_by_key(|hit| hit.source);
                                    assert_eq!(
                                        encoded.sources_for_clauses(clauses, lo, hi).unwrap(),
                                        expected
                                    );
                                    assert_eq!(
                                        index.sources_for_clauses(clauses, lo, hi).unwrap(),
                                        expected
                                    );
                                }
                            }
                        }
                    }
                }
            }
            assert_eq!(
                index.sources_for_clauses(&[&[Present(a)], &[Absent(b)]], 1, 6),
                index.sources_for_signed_motif(&[Present(a), Absent(b)], 1, 6)
            );
            assert_eq!(
                index.sources_for_clauses(&[], 1, 1),
                Err(CompactError::Step)
            );
            assert_eq!(
                index.sources_for_clauses(&[&[]], 1, 1),
                Err(CompactError::Step)
            );
            let bad = Absent(ElasticEffect {
                max_lag: usize::MAX,
                ..a
            });
            assert_eq!(
                index.sources_for_clauses(&[&[Present(a), Absent(a), bad]], 1, 1),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            let clauses: &[&[SignedEffect]] = &[&[Present(a), Absent(a)]];
            assert!(CompactReport::sources_for_clauses_bytes(&invalid, clauses, 1, 1).is_err());
        }
    }

    #[test]
    fn boolean_clause_complement_is_clipped_to_observed_anchors() {
        let horizon = 130;
        let original = report(64, horizon, vec![1]);
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let term = ElasticEffect {
            target: EffectTarget::Coordinate(1),
            min_lag: 0,
            max_lag: 1,
        };
        let clauses: &[&[SignedEffect]] =
            &[&[SignedEffect::Present(term), SignedEffect::Absent(term)]];
        assert_eq!(
            index.sources_for_clauses(clauses, 63, 129).unwrap(),
            vec![SourceHit {
                source: 63,
                changed_steps: 67,
                first_depth: 63,
                last_depth: 129,
            }]
        );
    }

    fn oracle_circuit(input: &[TemporalGate], steps: &[StepEffect], depth: usize) -> bool {
        let mut values: Vec<bool> = Vec::with_capacity(input.len());
        for &gate in input {
            let value = match gate {
                TemporalGate::Constant(value) => value,
                TemporalGate::Literal(term) => oracle_signed(steps, depth, term),
                TemporalGate::Not(a) => !values[a],
                TemporalGate::And(a, b) => values[a] && values[b],
                TemporalGate::Or(a, b) => values[a] || values[b],
                TemporalGate::Xor(a, b) => values[a] ^ values[b],
            };
            values.push(value);
        }
        *values.last().unwrap()
    }

    #[test]
    fn temporal_circuit_deduplicates_and_matches_independent_scalar_oracle() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Constant, Literal, Not, Or, Xor};
        let horizon = 70;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..65)
                            .filter(|&i| (depth + source) & (1 << (i % 4)) != 0)
                            .collect(),
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = Literal(Present(ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        }));
        let b = Literal(Present(ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 2,
        }));
        let r = Literal(Absent(ElasticEffect {
            target: Readout,
            min_lag: 0,
            max_lag: 1,
        }));
        let inputs: &[&[TemporalGate]] = &[
            &[a, b, And(0, 1), And(1, 0), Xor(2, 3)],
            &[a, b, Xor(0, 1)],
            &[a, b, r, Or(0, 1), Not(2), And(3, 4)],
            &[a, b, r, Or(0, 1), And(3, 2), Xor(4, 0)],
            &[a, a, Not(1), Or(0, 2)],
            &[Constant(false), Not(0)],
            &[Constant(true), Constant(false), Xor(0, 1)],
            &[a, b, And(0, 1), a],
        ];
        let dedup = TemporalCircuit::compile(inputs[0]).unwrap();
        assert_eq!(dedup.gate_count(), 4);
        assert_eq!(dedup.scratch_bytes(), 4 * DEPTH_WORDS * 8);
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            assert_eq!(index.index_bytes(), 10272);
            for &input in inputs {
                let circuit = TemporalCircuit::compile(input).unwrap();
                for (lo, hi) in [(1, 1), (1, 16), (1, 68), (63, 65), (65, 68)] {
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let anchors: Vec<_> = (lo..=hi)
                            .filter(|&depth| oracle_circuit(input, &effect.steps, depth))
                            .collect();
                        if let Some(&first) = anchors.first() {
                            expected.push(SourceHit {
                                source: effect.source,
                                changed_steps: anchors.len(),
                                first_depth: first,
                                last_depth: *anchors.last().unwrap(),
                            });
                        }
                    }
                    expected.sort_by_key(|hit| hit.source);
                    assert_eq!(
                        encoded.sources_for_circuit(&circuit, lo, hi).unwrap(),
                        expected
                    );
                    assert_eq!(
                        index.sources_for_circuit(&circuit, lo, hi).unwrap(),
                        expected
                    );
                }
            }
            let tautology = TemporalCircuit::compile(&[a, Not(0), Or(0, 1)]).unwrap();
            let hits = index.sources_for_circuit(&tautology, 1, horizon).unwrap();
            assert_eq!(
                hits.iter().map(|hit| hit.source).collect::<Vec<_>>(),
                vec![0, 63, 64]
            );
            assert!(hits.iter().all(|hit| hit.changed_steps == horizon));
            let bad = TemporalCircuit::compile(&[b, Constant(true)]).unwrap();
            assert_eq!(
                index.sources_for_circuit(&bad, 1, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_circuit_bytes(&invalid, &tautology, 1, 1).is_err());
        }
    }

    #[test]
    fn temporal_circuit_rejects_invalid_graphs_before_execution() {
        use TemporalGate::{And, Constant, Not};
        assert_eq!(TemporalCircuit::compile(&[]), Err(CompactError::Step));
        assert_eq!(TemporalCircuit::compile(&[Not(0)]), Err(CompactError::Step));
        assert_eq!(
            TemporalCircuit::compile(&[Constant(true), And(0, 2)]),
            Err(CompactError::Step)
        );
        assert_eq!(
            TemporalCircuit::compile(&[Constant(true), Not(usize::MAX)]),
            Err(CompactError::Step)
        );
        let excessive = vec![Constant(true); MAX_TEMPORAL_GATES + 1];
        assert_eq!(
            TemporalCircuit::compile(&excessive),
            Err(CompactError::Budget)
        );
        let admitted = vec![Constant(true); MAX_TEMPORAL_GATES];
        assert_eq!(TemporalCircuit::compile(&admitted).unwrap().gate_count(), 1);
    }

    #[test]
    fn temporal_anf_cancels_and_matches_scalar_oracle() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Constant, Literal, Not, Or, Xor};
        let horizon = 70;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..65)
                            .filter(|&i| (depth + source) & (1 << (i % 4)) != 0)
                            .collect(),
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        };
        let b = ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 2,
        };
        let r = ElasticEffect {
            target: Readout,
            min_lag: 0,
            max_lag: 1,
        };
        let x = Literal(Present(a));
        let y = Literal(Present(b));
        let z = Literal(Absent(r));
        let inputs: &[&[TemporalGate]] = &[
            &[x, y, Or(0, 1)],
            &[x, y, And(0, 1), And(1, 0), Xor(2, 3)],
            &[x, Literal(Absent(a)), Xor(0, 1)],
            &[x, y, z, Or(0, 1), Not(2), And(3, 4)],
            &[x, y, z, Or(0, 1), And(3, 2), Xor(4, 0)],
            &[x, And(0, 0)],
            &[x, Not(0), And(0, 1)],
            &[Constant(false), Not(0)],
            &[Constant(true), Constant(false), Xor(0, 1)],
            &[x, y, And(0, 1), x],
        ];
        let compile = |gates: &[TemporalGate]| {
            TemporalAnf::compile(&TemporalCircuit::compile(gates).unwrap()).unwrap()
        };
        assert_eq!(compile(inputs[0]).monomials(), &[1, 2, 3]);
        assert!(compile(inputs[1]).monomials().is_empty());
        assert_eq!(compile(inputs[2]).monomials(), &[0]);
        assert_eq!(compile(inputs[2]).support(), 0);
        assert_eq!(compile(inputs[2]).atoms(), &[a]);
        assert_eq!(compile(inputs[5]).monomials(), &[1]);
        assert!(compile(inputs[6]).monomials().is_empty());
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for &input in inputs {
                let circuit = TemporalCircuit::compile(input).unwrap();
                let anf = TemporalAnf::compile(&circuit).unwrap();
                for (lo, hi) in [(1, 1), (1, 16), (1, 68), (63, 65), (65, 68)] {
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let anchors: Vec<_> = (lo..=hi)
                            .filter(|&depth| oracle_circuit(input, &effect.steps, depth))
                            .collect();
                        if let Some(&first) = anchors.first() {
                            expected.push(SourceHit {
                                source: effect.source,
                                changed_steps: anchors.len(),
                                first_depth: first,
                                last_depth: *anchors.last().unwrap(),
                            });
                        }
                    }
                    expected.sort_by_key(|hit| hit.source);
                    assert_eq!(encoded.sources_for_anf(&anf, lo, hi).unwrap(), expected);
                    assert_eq!(index.sources_for_anf(&anf, lo, hi).unwrap(), expected);
                    assert_eq!(
                        index.sources_for_circuit(&circuit, lo, hi).unwrap(),
                        expected
                    );
                }
            }
            let canceled = compile(&[y, Xor(0, 0)]);
            assert_eq!(canceled.support(), 0);
            assert_eq!(
                index.sources_for_anf(&canceled, 1, horizon),
                Err(CompactError::Step)
            );
            let tautology = compile(&[x, Not(0), Or(0, 1)]);
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_anf_bytes(&invalid, &tautology, 1, 1).is_err());
        }
    }

    #[test]
    fn temporal_anf_rejects_expansion_and_atom_budgets() {
        use TemporalGate::{Literal, Or};
        let atom = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let excessive: Vec<_> = (0..=MAX_ANF_ATOMS).map(atom).collect();
        let circuit = TemporalCircuit::compile(&excessive).unwrap();
        assert_eq!(TemporalAnf::compile(&circuit), Err(CompactError::Budget));
        let mut gates = vec![atom(0)];
        let mut output = 0;
        for i in 1..13 {
            let next = gates.len();
            gates.push(atom(i));
            gates.push(Or(output, next));
            output = gates.len() - 1;
            let circuit = TemporalCircuit::compile(&gates).unwrap();
            if i < 12 {
                let anf = TemporalAnf::compile(&circuit).unwrap();
                assert_eq!(anf.monomials().len(), (1 << (i + 1)) - 1);
            } else {
                assert_eq!(TemporalAnf::compile(&circuit), Err(CompactError::Budget));
            }
        }
        let mut remaining = 0;
        assert_eq!(
            anf_toggle(&mut Polynomial::new(), 0, &mut remaining),
            Err(CompactError::Budget)
        );
    }

    // Independent scalar truth-table oracle: do not use ANF evaluation.
    fn oracle_assignment(input: &[TemporalGate], atoms: &[ElasticEffect], assignment: u64) -> bool {
        let mut values: Vec<bool> = Vec::with_capacity(input.len());
        for &gate in input {
            let value = match gate {
                TemporalGate::Constant(value) => value,
                TemporalGate::Literal(signed) => {
                    let i = atoms.iter().position(|a| *a == signed.effect()).unwrap();
                    let value = assignment & (1_u64 << i) != 0;
                    match signed {
                        SignedEffect::Present(_) => value,
                        SignedEffect::Absent(_) => !value,
                    }
                }
                TemporalGate::Not(a) => !values[a],
                TemporalGate::And(a, b) => values[a] && values[b],
                TemporalGate::Or(a, b) => values[a] || values[b],
                TemporalGate::Xor(a, b) => values[a] ^ values[b],
            };
            values.push(value);
        }
        *values.last().unwrap()
    }

    fn oracle_mixed_derivative(
        input: &[TemporalGate],
        atoms: &[ElasticEffect],
        assignment: u64,
        mask: u64,
    ) -> bool {
        let mut value = false;
        let mut subset = mask;
        loop {
            value ^= oracle_assignment(input, atoms, assignment ^ subset);
            if subset == 0 {
                return value;
            }
            subset = (subset - 1) & mask;
        }
    }

    #[test]
    fn temporal_derivatives_match_all_mixed_truth_table_differences() {
        use TemporalGate::{And, Literal, Not, Or, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let a = literal(0);
        let b = literal(1);
        let c = literal(2);
        let d = literal(3);
        let inputs: &[&[TemporalGate]] = &[
            &[a, b, c, d, And(0, 1), And(2, 3), Xor(4, 5)],
            &[a, b, c, d, Or(0, 1), Not(2), And(4, 5), Xor(6, 3)],
            &[a, b, c, d, And(0, 1), And(4, 2), And(5, 3)],
            &[a, b, c, d, Xor(0, 0), And(4, 1)],
        ];
        for &input in inputs {
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
            assert_eq!(anf.atoms().len(), 4);
            for mask in 0_u64..16 {
                let indices: Vec<_> = (0..4).filter(|&i| mask & (1 << i) != 0).collect();
                let derivative = anf.derivative(&indices).unwrap();
                assert_eq!(derivative.atoms(), anf.atoms());
                assert_eq!(derivative.support() & mask, 0);
                for assignment in 0..16 {
                    assert_eq!(
                        derivative.evaluate_assignment(assignment).unwrap(),
                        oracle_mixed_derivative(input, anf.atoms(), assignment, mask)
                    );
                }
                let mut reversed = indices;
                reversed.reverse();
                assert_eq!(anf.derivative(&reversed).unwrap(), derivative);
            }
            for i in 0..4 {
                let derivative = anf.derivative(&[i]).unwrap();
                assert_eq!(
                    derivative.monomials().is_empty(),
                    anf.support() & (1 << i) == 0
                );
                assert!(derivative.derivative(&[i]).unwrap().monomials().is_empty());
            }
            assert_eq!(anf.derivative(&[0, 0]), Err(CompactError::Step));
            assert_eq!(anf.derivative(&[4]), Err(CompactError::Step));
            assert_eq!(anf.derivative(&[usize::MAX]), Err(CompactError::Step));
            assert_eq!(anf.evaluate_assignment(16), Err(CompactError::Step));
        }
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(inputs[2]).unwrap()).unwrap();
        assert_eq!(anf.degree(), Some(4));
        assert_eq!(anf.derivative(&[0, 1]).unwrap().degree(), Some(2));
        let full = anf.derivative(&[0, 1, 2, 3]).unwrap();
        assert_eq!(full.monomials(), &[0]);
        assert_eq!(full.degree(), Some(0));
        assert_eq!(full.derivative(&[0]).unwrap().degree(), None);
    }

    #[test]
    fn temporal_derivative_queries_match_scalar_differences_on_observed_windows() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Literal, Not, Or, Xor};
        let horizon = 70;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..65)
                            .filter(|&i| (depth + source) & (1 << (i % 4)) != 0)
                            .collect(),
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        };
        let b = ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 2,
        };
        let r = ElasticEffect {
            target: Readout,
            min_lag: 0,
            max_lag: 1,
        };
        let input = [
            Literal(Present(a)),
            Literal(Present(b)),
            Literal(Absent(r)),
            Or(0, 1),
            And(3, 2),
            Not(0),
            Xor(4, 5),
        ];
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&input).unwrap()).unwrap();
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for mask in 0_u64..8 {
                let indices: Vec<_> = (0..3).filter(|&i| mask & (1 << i) != 0).collect();
                let derivative = anf.derivative(&indices).unwrap();
                for (lo, hi) in [(1, 1), (1, 16), (1, 68), (63, 65), (65, 68)] {
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let anchors: Vec<_> = (lo..=hi)
                            .filter(|&depth| {
                                let mut assignment = 0;
                                for (i, &atom) in anf.atoms().iter().enumerate() {
                                    if oracle_signed(&effect.steps, depth, Present(atom)) {
                                        assignment |= 1_u64 << i;
                                    }
                                }
                                oracle_mixed_derivative(&input, anf.atoms(), assignment, mask)
                            })
                            .collect();
                        if let Some(&first) = anchors.first() {
                            expected.push(SourceHit {
                                source: effect.source,
                                changed_steps: anchors.len(),
                                first_depth: first,
                                last_depth: *anchors.last().unwrap(),
                            });
                        }
                    }
                    expected.sort_by_key(|hit| hit.source);
                    assert_eq!(
                        encoded.sources_for_anf(&derivative, lo, hi).unwrap(),
                        expected
                    );
                    assert_eq!(
                        index.sources_for_anf(&derivative, lo, hi).unwrap(),
                        expected
                    );
                }
            }
            let canceled = anf.derivative(&[0, 1, 2]).unwrap();
            assert_eq!(
                index.sources_for_anf(&canceled, 1, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::sources_for_anf_bytes(&invalid, &canceled, 1, 1).is_err());
        }
    }

    #[test]
    fn temporal_derivative_supports_atom_bit_63() {
        use TemporalGate::{And, Literal};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.push(And(0, 63));
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        assert_eq!(anf.support(), 1 | (1_u64 << 63));
        assert_eq!(anf.derivative(&[63]).unwrap().monomials(), &[1]);
        assert_eq!(anf.derivative(&[0, 63]).unwrap().monomials(), &[0]);
        assert!(anf.evaluate_assignment(u64::MAX).unwrap());
        assert_eq!(anf.derivative(&[64]), Err(CompactError::Step));
    }

    #[test]
    fn temporal_sensitivity_matches_scalar_flips_on_both_codecs() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Constant, Literal, Not, Or, Xor};
        let horizon = 70;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..65)
                            .filter(|&i| (depth + source) & (1 << (i % 4)) != 0)
                            .collect(),
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = Literal(Present(ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        }));
        let b = Literal(Present(ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 2,
        }));
        let r = Literal(Absent(ElasticEffect {
            target: Readout,
            min_lag: 0,
            max_lag: 1,
        }));
        let inputs: &[&[TemporalGate]] = &[
            &[a, b, r, And(0, 1), And(3, 2), Xor(4, 0)],
            &[a, b, r, Or(0, 1), Not(2), And(3, 4)],
            &[a, b, Xor(0, 0)],
            &[a, Not(0), Or(0, 1)],
            &[Constant(true)],
            &[a, b, And(0, 1)],
        ];
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for &input in inputs {
                let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
                for (lo, hi) in [(1, 1), (1, 16), (1, 68), (63, 65), (65, 68)] {
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let signatures = (lo..=hi)
                            .map(|depth| {
                                let mut assignment = 0;
                                for (i, &atom) in anf.atoms().iter().enumerate() {
                                    if oracle_signed(&effect.steps, depth, Present(atom)) {
                                        assignment |= 1_u64 << i;
                                    }
                                }
                                let base = oracle_assignment(input, anf.atoms(), assignment);
                                let mut signature = 0;
                                for i in 0..anf.atoms().len() {
                                    let changed = oracle_assignment(
                                        input,
                                        anf.atoms(),
                                        assignment ^ (1_u64 << i),
                                    );
                                    if base != changed {
                                        signature |= 1_u64 << i;
                                    }
                                }
                                signature
                            })
                            .collect();
                        expected.push(TemporalSensitivity {
                            source: effect.source,
                            lo,
                            signatures,
                        });
                    }
                    expected.sort_by_key(|profile| profile.source);
                    assert_eq!(
                        encoded.temporal_sensitivities(&anf, lo, hi).unwrap(),
                        expected
                    );
                    assert_eq!(
                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                        expected
                    );
                }
            }
            let canceled =
                TemporalAnf::compile(&TemporalCircuit::compile(&[b, Xor(0, 0)]).unwrap()).unwrap();
            assert_eq!(
                index.temporal_sensitivities(&canceled, 1, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(
                CompactReport::temporal_sensitivities_bytes(&invalid, &canceled, 1, 1).is_err()
            );
        }
    }

    #[test]
    fn temporal_sensitivity_retains_zero_contexts_and_high_atom_bit() {
        use TemporalGate::{And, Literal};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.push(And(0, 63));
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let mut original = report(64, 70, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = match step.depth {
                63 => vec![0],
                64 => vec![63],
                65 => vec![0, 63],
                _ => vec![],
            };
        }
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        assert_eq!(
            encoded.temporal_sensitivities(&anf, 62, 66).unwrap(),
            vec![TemporalSensitivity {
                source: 63,
                lo: 62,
                signatures: vec![0, 1_u64 << 63, 1, 1 | (1_u64 << 63), 0],
            }]
        );
    }

    #[test]
    fn temporal_hessian_matches_scalar_mixed_differences() {
        use EffectTarget::{Coordinate, Readout};
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Constant, Literal, Or, Xor};
        let horizon = 70;
        let mut original = report(65, horizon, vec![]);
        original.effects.clear();
        for source in [64, 63, 0] {
            original.effects.push(SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..65)
                            .filter(|&i| (depth + source) & (1 << (i % 4)) != 0)
                            .collect(),
                        readout_changed: (depth + source) % 3 == 0,
                    })
                    .collect(),
            });
        }
        original.gate_evaluations = 4 * horizon as u64 * 66;
        let a = Literal(Present(ElasticEffect {
            target: Coordinate(1),
            min_lag: 0,
            max_lag: 0,
        }));
        let b = Literal(Present(ElasticEffect {
            target: Coordinate(2),
            min_lag: 1,
            max_lag: 2,
        }));
        let r = Literal(Absent(ElasticEffect {
            target: Readout,
            min_lag: 0,
            max_lag: 1,
        }));
        let inputs: &[&[TemporalGate]] = &[
            &[a, b, And(0, 1)],
            &[a, b, r, And(0, 1), And(3, 2), Xor(4, 3)],
            &[a, b, r, Or(0, 1), And(3, 2)],
            &[a, b, Xor(0, 1)],
            &[a, b, And(0, 1), Xor(2, 2)],
            &[Constant(true)],
        ];
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for &input in inputs {
                let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
                for (lo, hi) in [(1, 1), (1, 16), (1, 68), (63, 65), (65, 68)] {
                    let mut expected = Vec::new();
                    for effect in &original.effects {
                        let mut interactions = Vec::new();
                        for second in 1..anf.atoms().len() {
                            for first in 0..second {
                                let mask = (1_u64 << first) | (1_u64 << second);
                                let anchors: Vec<_> = (lo..=hi)
                                    .filter(|&depth| {
                                        let mut assignment = 0;
                                        for (i, &atom) in anf.atoms().iter().enumerate() {
                                            if oracle_signed(&effect.steps, depth, Present(atom)) {
                                                assignment |= 1_u64 << i;
                                            }
                                        }
                                        oracle_mixed_derivative(
                                            input,
                                            anf.atoms(),
                                            assignment,
                                            mask,
                                        )
                                    })
                                    .collect();
                                if let Some(&depth) = anchors.first() {
                                    interactions.push(TemporalInteraction {
                                        first_atom: first,
                                        second_atom: second,
                                        changed_steps: anchors.len(),
                                        first_depth: depth,
                                        last_depth: *anchors.last().unwrap(),
                                    });
                                }
                            }
                        }
                        expected.push(TemporalHessian {
                            source: effect.source,
                            interactions,
                        });
                    }
                    expected.sort_by_key(|profile| profile.source);
                    assert_eq!(encoded.temporal_hessians(&anf, lo, hi).unwrap(), expected);
                    assert_eq!(index.temporal_hessians(&anf, lo, hi).unwrap(), expected);
                }
            }
            let anf =
                TemporalAnf::compile(&TemporalCircuit::compile(&[b, Xor(0, 0)]).unwrap()).unwrap();
            assert_eq!(
                index.temporal_hessians(&anf, 1, horizon),
                Err(CompactError::Step)
            );
            let mut invalid = encoded.as_bytes().to_vec();
            invalid.push(0);
            assert!(CompactReport::temporal_hessians_bytes(&invalid, &anf, 1, 1).is_err());
        }
    }

    #[test]
    fn temporal_hessian_recovers_interactions_at_zero_first_derivatives() {
        use TemporalGate::{And, Literal};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.push(And(0, 63));
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let original = report(64, 70, vec![]);
        let encoded = CompactReport::encode_adaptive(&original).unwrap();
        let first = encoded.temporal_sensitivities(&anf, 63, 66).unwrap();
        assert_eq!(first[0].signatures, vec![0; 4]);
        assert_eq!(
            encoded.temporal_hessians(&anf, 63, 66).unwrap(),
            vec![TemporalHessian {
                source: 63,
                interactions: vec![TemporalInteraction {
                    first_atom: 0,
                    second_atom: 63,
                    changed_steps: 4,
                    first_depth: 63,
                    last_depth: 66,
                }],
            }]
        );
    }

    #[test]
    fn quadratic_hessian_is_exact_independent_of_context() {
        use EffectTarget::Coordinate;
        use SignedEffect::{Absent, Present};
        use TemporalGate::{And, Constant, Literal, Xor};
        let literal = |i| ElasticEffect {
            target: Coordinate(i),
            min_lag: 0,
            max_lag: 2,
        };
        let a = Literal(Present(literal(0)));
        let b = Literal(Absent(literal(1)));
        let c = Literal(Present(literal(63)));
        let input = [
            a,
            b,
            c,
            And(0, 1),
            And(0, 2),
            And(1, 2),
            Xor(3, 4),
            Xor(6, 5),
            Xor(7, 0),
        ];
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&input).unwrap()).unwrap();
        assert_eq!(anf.degree(), Some(2));
        let mut original = report(64, 130, vec![]);
        original.effects.push(SourceEffect {
            source: 0,
            steps: (1..=130)
                .map(|depth| StepEffect {
                    depth,
                    changed: vec![depth % 64],
                    readout_changed: depth % 2 == 0,
                })
                .collect(),
        });
        original.gate_evaluations = 3 * 130 * 65;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for (lo, hi) in [(1, 1), (63, 65), (1, 128), (128, 128)] {
                let mut expected = Vec::new();
                for source in [0, 63] {
                    let interactions = [(0, 1), (0, 2), (1, 2)]
                        .into_iter()
                        .map(|(first_atom, second_atom)| TemporalInteraction {
                            first_atom,
                            second_atom,
                            changed_steps: hi - lo + 1,
                            first_depth: lo,
                            last_depth: hi,
                        })
                        .collect();
                    expected.push(TemporalHessian {
                        source,
                        interactions,
                    });
                }
                assert_eq!(index.temporal_hessians(&anf, lo, hi).unwrap(), expected);
                assert_eq!(encoded.temporal_hessians(&anf, lo, hi).unwrap(), expected);
                for profile in &expected {
                    for pair in &profile.interactions {
                        let derivative = anf
                            .derivative(&[pair.first_atom, pair.second_atom])
                            .unwrap();
                        let hits = index.sources_for_anf(&derivative, lo, hi).unwrap();
                        assert!(hits.contains(&SourceHit {
                            source: profile.source,
                            changed_steps: pair.changed_steps,
                            first_depth: pair.first_depth,
                            last_depth: pair.last_depth,
                        }));
                    }
                }
            }
            // Even canceled predicates must retain their horizon validation.
            let zero =
                TemporalAnf::compile(&TemporalCircuit::compile(&[a, Xor(0, 0)]).unwrap()).unwrap();
            assert_eq!(
                index.temporal_hessians(&zero, 1, 130),
                Err(CompactError::Step)
            );
            let constant =
                TemporalAnf::compile(&TemporalCircuit::compile(&[Constant(true)]).unwrap())
                    .unwrap();
            assert_eq!(
                index.temporal_hessians(&constant, 1, 130).unwrap(),
                vec![
                    TemporalHessian {
                        source: 0,
                        interactions: vec![],
                    },
                    TemporalHessian {
                        source: 63,
                        interactions: vec![],
                    },
                ]
            );
        }
    }

    #[test]
    fn split_hessian_cancels_constant_pairs_before_summarization() {
        use TemporalGate::{And, Literal, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        // AB XOR ABC XOR DE XOR F: AB's derivative is 1 XOR C,
        // DE's derivative is constant and F has no second derivative.
        let input = [
            literal(0),
            literal(1),
            literal(2),
            literal(3),
            literal(4),
            literal(5),
            And(0, 1),
            And(6, 2),
            And(3, 4),
            Xor(6, 7),
            Xor(8, 9),
            Xor(10, 5),
        ];
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&input).unwrap()).unwrap();
        assert_eq!(anf.degree(), Some(3));
        let mut original = report(64, 130, vec![0, 1]);
        for step in &mut original.effects[0].steps {
            if step.depth % 2 == 0 {
                step.changed.push(2);
            }
        }
        original.effects.push(SourceEffect {
            source: 0,
            steps: (1..=130)
                .map(|depth| StepEffect {
                    depth,
                    changed: vec![2],
                    readout_changed: false,
                })
                .collect(),
        });
        original.gate_evaluations = 3 * 130 * 65;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for (lo, hi) in [(1, 1), (2, 2), (63, 66), (1, 130)] {
                let profiles = index.temporal_hessians(&anf, lo, hi).unwrap();
                assert_eq!(encoded.temporal_hessians(&anf, lo, hi).unwrap(), profiles);
                for second in 1..6 {
                    for first in 0..second {
                        let derivative = anf.derivative(&[first, second]).unwrap();
                        let expected = index.sources_for_anf(&derivative, lo, hi).unwrap();
                        let actual: Vec<_> = profiles
                            .iter()
                            .filter_map(|profile| {
                                profile.interactions.iter().find_map(|pair| {
                                    (pair.first_atom == first && pair.second_atom == second)
                                        .then_some(SourceHit {
                                            source: profile.source,
                                            changed_steps: pair.changed_steps,
                                            first_depth: pair.first_depth,
                                            last_depth: pair.last_depth,
                                        })
                                })
                            })
                            .collect();
                        assert_eq!(actual, expected);
                    }
                }
            }
            let profiles = index.temporal_hessians(&anf, 63, 66).unwrap();
            assert_eq!(profiles[0].source, 0);
            assert_eq!(profiles[0].interactions.len(), 1);
            assert_eq!(profiles[0].interactions[0].first_atom, 3);
            assert_eq!(profiles[0].interactions[0].second_atom, 4);
            assert_eq!(profiles[1].source, 63);
            assert_eq!(
                profiles[1].interactions[0],
                TemporalInteraction {
                    first_atom: 0,
                    second_atom: 1,
                    changed_steps: 2,
                    first_depth: 63,
                    last_depth: 65,
                }
            );
        }
    }

    #[test]
    fn sparse_hessian_layout_matches_canonical_derivative_support() {
        let monomials = [
            0,
            1,
            (1_u64 << 0) | (1_u64 << 31),
            (1_u64 << 0) | (1_u64 << 31) | (1_u64 << 63),
            (1_u64 << 1) | (1_u64 << 62),
        ];
        let layout = HessianLayout::new(64, &monomials);
        let scratch = HessianScratch::new(64, &layout);
        assert_eq!(scratch.pairs.len(), 4);
        assert_eq!(
            scratch.layout.coordinates,
            vec![(0, 31), (1, 62), (0, 63), (31, 63)]
        );
        assert_eq!(scratch.layout.slots.len(), 2016);
        for second in 1..64 {
            for first in 0..second {
                let mask = (1_u64 << first) | (1_u64 << second);
                let present = monomials.iter().any(|term| term & mask == mask);
                let slot = scratch.layout.slots[pair_offset(first, second)];
                assert_eq!(slot != u16::MAX, present);
                if present {
                    assert_eq!(
                        scratch.layout.coordinates[usize::from(slot)],
                        (first, second)
                    );
                }
            }
        }
        let dense_layout = HessianLayout::new(64, &[u64::MAX]);
        let dense = HessianScratch::new(64, &dense_layout);
        assert_eq!(dense.pairs.len(), 2016);
        assert_eq!(dense.layout.slot(2015), 2015);
        let empty_layout = HessianLayout::new(0, &[0]);
        let empty = HessianScratch::new(0, &empty_layout);
        assert!(empty.pairs.is_empty());
    }

    #[test]
    fn sparse_hessian_high_atoms_preserve_exact_cancellation() {
        use TemporalGate::{And, Literal, Xor};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.extend([
            And(0, 31),
            And(64, 63),
            Xor(64, 65),
            And(1, 62),
            Xor(66, 67),
        ]);
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        assert_eq!(anf.atoms().len(), 64);
        let mut original = report(64, 70, vec![0, 31]);
        for step in &mut original.effects[0].steps {
            if step.depth % 2 == 0 {
                step.changed.push(63);
            }
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let profiles = index.temporal_hessians(&anf, 63, 66).unwrap();
            assert_eq!(profiles.len(), 1);
            let expected = vec![
                TemporalInteraction {
                    first_atom: 0,
                    second_atom: 31,
                    changed_steps: 2,
                    first_depth: 63,
                    last_depth: 65,
                },
                TemporalInteraction {
                    first_atom: 1,
                    second_atom: 62,
                    changed_steps: 4,
                    first_depth: 63,
                    last_depth: 66,
                },
                TemporalInteraction {
                    first_atom: 0,
                    second_atom: 63,
                    changed_steps: 4,
                    first_depth: 63,
                    last_depth: 66,
                },
                TemporalInteraction {
                    first_atom: 31,
                    second_atom: 63,
                    changed_steps: 4,
                    first_depth: 63,
                    last_depth: 66,
                },
            ];
            assert_eq!(profiles[0].interactions, expected);
            assert_eq!(encoded.temporal_hessians(&anf, 63, 66).unwrap(), profiles);
        }
    }

    #[test]
    fn prepared_hessian_reuses_structure_across_reports_and_validates_every_call() {
        use TemporalGate::{And, Literal, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 1,
            }))
        };
        let gates = [
            literal(0),
            literal(1),
            literal(63),
            And(0, 1),
            And(3, 2),
            Xor(3, 4),
        ];
        for input in [&gates[..4], &gates[..]] {
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
            let plan = TemporalHessianPlan::new(&anf);
            let want_masks = if input.len() == 4 { 0 } else { 3 };
            assert_eq!(plan.pair_mask_count(), want_masks);
            for changed in [vec![], vec![0, 1], vec![0, 1, 63]] {
                let original = report(64, 70, changed);
                for encoded in [
                    CompactReport::encode(&original).unwrap(),
                    CompactReport::encode_adaptive(&original).unwrap(),
                ] {
                    let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                    for (lo, hi) in [(1, 1), (63, 66), (1, 69)] {
                        let expected = index.temporal_hessians(&anf, lo, hi).unwrap();
                        let prepared = index.temporal_hessians_prepared(&plan, lo, hi).unwrap();
                        assert_eq!(prepared, expected);
                        assert_eq!(
                            encoded.temporal_hessians_prepared(&plan, lo, hi).unwrap(),
                            expected
                        );
                    }
                    assert_eq!(
                        index.temporal_hessians_prepared(&plan, 1, 70),
                        Err(CompactError::Step)
                    );
                    let mut malformed = encoded.as_bytes().to_vec();
                    malformed.push(0);
                    assert!(CompactReport::temporal_hessians_prepared_bytes(
                        &malformed, &plan, 1, 1
                    )
                    .is_err());
                }
            }
            let narrow = CompactReport::encode(&report(32, 70, vec![])).unwrap();
            assert_eq!(
                narrow.temporal_hessians_prepared(&plan, 1, 69),
                Err(CompactError::Step)
            );
        }
    }

    #[test]
    fn reusable_hessian_workspace_clears_masks_and_preserves_owned_results() {
        use TemporalGate::{And, Literal, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 1,
            }))
        };
        let gates = [
            literal(0),
            literal(1),
            literal(63),
            And(0, 1),
            And(3, 2),
            Xor(3, 4),
        ];
        for input in [&gates[..4], &gates[..]] {
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
            let plan = TemporalHessianPlan::new(&anf);
            let mut workspace = TemporalHessianWorkspace::new(&plan);
            let bytes = workspace.scratch_bytes();
            assert_eq!(bytes == 0, input.len() == 4);
            let mut previous = Vec::new();
            for changed in [vec![0, 1], vec![0, 1, 63], vec![], vec![0, 1]] {
                let original = report(64, 70, changed);
                for encoded in [
                    CompactReport::encode(&original).unwrap(),
                    CompactReport::encode_adaptive(&original).unwrap(),
                ] {
                    let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                    for (lo, hi) in [(1, 69), (63, 66), (1, 1)] {
                        let expected = index.temporal_hessians_prepared(&plan, lo, hi).unwrap();
                        let result = index
                            .temporal_hessians_with_workspace(&mut workspace, lo, hi)
                            .unwrap();
                        assert_eq!(result, expected);
                        assert_eq!(
                            encoded
                                .temporal_hessians_with_workspace(&mut workspace, lo, hi)
                                .unwrap(),
                            expected
                        );
                        previous.push((result, expected));
                        if let Some(scratch) = &workspace.scratch {
                            for masks in [
                                &scratch.atoms,
                                &scratch.prefix,
                                &scratch.suffix,
                                &scratch.pairs,
                            ] {
                                assert!(masks.iter().flatten().all(|&word| word == 0));
                            }
                        }
                        assert_eq!(workspace.scratch_bytes(), bytes);
                    }
                    assert_eq!(
                        index.temporal_hessians_with_workspace(&mut workspace, 1, 70),
                        Err(CompactError::Step)
                    );
                    let mut malformed = encoded.as_bytes().to_vec();
                    malformed.push(0);
                    assert!(CompactReport::temporal_hessians_with_workspace_bytes(
                        &malformed,
                        &mut workspace,
                        1,
                        1
                    )
                    .is_err());
                }
            }
            assert!(previous.iter().all(|(actual, expected)| actual == expected));
        }
    }

    #[test]
    fn batched_atom_masks_match_individual_reads_across_lags_and_codecs() {
        use EffectTarget::{Coordinate, Readout};
        use TemporalGate::Literal;
        let atoms = [
            ElasticEffect {
                target: Coordinate(0),
                min_lag: 0,
                max_lag: 0,
            },
            ElasticEffect {
                target: Coordinate(0),
                min_lag: 1,
                max_lag: 3,
            },
            ElasticEffect {
                target: Coordinate(63),
                min_lag: 0,
                max_lag: 65,
            },
            ElasticEffect {
                target: Coordinate(64),
                min_lag: 2,
                max_lag: 7,
            },
            ElasticEffect {
                target: Readout,
                min_lag: 0,
                max_lag: 2,
            },
        ];
        let gates: Vec<_> = atoms
            .iter()
            .map(|&atom| Literal(SignedEffect::Present(atom)))
            .collect();
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        assert_eq!(anf.atoms(), &atoms);
        let mut original = report(65, 130, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = match step.depth % 4 {
                0 => (0..65).collect(),
                1 => vec![0, 64],
                2 => vec![63],
                _ => vec![],
            };
            step.readout_changed = step.depth % 5 == 0;
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = SourceIndex::new(encoded.as_bytes()).unwrap();
            for (lo, hi) in [(1, 1), (1, 65), (63, 65), (64, 64), (65, 65)] {
                anf.validate(index.header, lo, hi).unwrap();
                for support in 0..(1_u64 << atoms.len()) {
                    let targets = AtomTargetIndex::new(&anf, support);
                    let sentinel = [u64::MAX; DEPTH_WORDS];
                    let mut masks = vec![sentinel; atoms.len()];
                    index
                        .positive_atom_masks(64, &anf, &targets, (lo, hi), &mut masks)
                        .unwrap();
                    for (i, &atom) in atoms.iter().enumerate() {
                        let expected = if support & (1_u64 << i) == 0 {
                            sentinel
                        } else {
                            index
                                .literal_mask(64, SignedEffect::Present(atom), lo, hi)
                                .unwrap()
                        };
                        assert_eq!(masks[i], expected);
                    }
                    // Exercise a shorter window on the same buffers.
                    index
                        .positive_atom_masks(64, &anf, &targets, (lo, lo), &mut masks)
                        .unwrap();
                    for (i, &atom) in atoms.iter().enumerate() {
                        if support & (1_u64 << i) != 0 {
                            assert_eq!(
                                masks[i],
                                index
                                    .literal_mask(64, SignedEffect::Present(atom), lo, lo)
                                    .unwrap()
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn target_dispatch_preserves_duplicate_targets_and_high_atom_bits() {
        let gates: Vec<_> = (0..64)
            .map(|i| {
                let target = match i {
                    0 | 63 => EffectTarget::Coordinate(255),
                    31 => EffectTarget::Readout,
                    _ => EffectTarget::Coordinate(i),
                };
                TemporalGate::Literal(SignedEffect::Present(ElasticEffect {
                    target,
                    min_lag: 0,
                    max_lag: usize::from(i == 63),
                }))
            })
            .collect();
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        assert_eq!(anf.atoms().len(), 64);
        let support = 1 | (1_u64 << 31) | (1_u64 << 63);
        let targets = AtomTargetIndex::new(&anf, support);
        assert_eq!(targets.coordinates[255], 1 | (1_u64 << 63));
        assert_eq!(targets.readout, 1_u64 << 31);
        let mut original = report(256, 70, vec![]);
        for step in &mut original.effects[0].steps {
            step.changed = match step.depth % 4 {
                0 => (0..256).collect(),
                1 => vec![255],
                2 => vec![0, 1, 2, 255],
                _ => vec![],
            };
            step.readout_changed = step.depth % 3 == 0;
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = SourceIndex::new(encoded.as_bytes()).unwrap();
            anf.validate(index.header, 1, 69).unwrap();
            for support in [support, u64::MAX, 0, 1_u64 << 63] {
                let targets = AtomTargetIndex::new(&anf, support);
                let mut masks = vec![[0; DEPTH_WORDS]; 64];
                index
                    .positive_atom_masks(255, &anf, &targets, (1, 69), &mut masks)
                    .unwrap();
                for (i, &atom) in anf.atoms().iter().enumerate() {
                    let expected = if support & (1_u64 << i) == 0 {
                        [0; DEPTH_WORDS]
                    } else {
                        index
                            .literal_mask(255, SignedEffect::Present(atom), 1, 69)
                            .unwrap()
                    };
                    assert_eq!(masks[i], expected);
                }
            }
        }
    }

    #[test]
    fn bitmap_target_intersection_matches_membership_at_every_width() {
        for width in [1, 7, 8, 9, 63, 64, 65, 127, 128, 129, 255, 256] {
            let gates: Vec<_> = (0..64)
                .map(|i| {
                    let target = if i == 31 {
                        EffectTarget::Readout
                    } else {
                        EffectTarget::Coordinate((i * 17) % width)
                    };
                    TemporalGate::Literal(SignedEffect::Present(ElasticEffect {
                        target,
                        min_lag: 0,
                        max_lag: i,
                    }))
                })
                .collect();
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
            assert_eq!(anf.atoms().len(), 64);
            for support in [0, 1, 1_u64 << 63, 0x5555_5555_5555_5555, u64::MAX] {
                let targets = AtomTargetIndex::new(&anf, support);
                for pattern in 0..5 {
                    let coordinates: Vec<_> = (0..width)
                        .filter(|&i| match pattern {
                            0 => false,
                            1 => i == width - 1,
                            2 => i % 7 == 0,
                            3 => i % 3 != 0,
                            _ => true,
                        })
                        .collect();
                    let mut bitmap = vec![0_u8; width.div_ceil(8)];
                    for &coordinate in &coordinates {
                        bitmap[coordinate / 8] |= 1 << (coordinate % 8);
                    }
                    for readout_changed in [false, true] {
                        let run = RunView {
                            offset: 0,
                            source: 0,
                            depth: 1,
                            len: 1,
                            readout_changed,
                            payload: RunPayload::Bitmap(&bitmap),
                        };
                        let expected =
                            anf.atoms()
                                .iter()
                                .enumerate()
                                .fold(0_u64, |matching, (i, atom)| {
                                    let present = match atom.target {
                                        EffectTarget::Coordinate(c) => coordinates.contains(&c),
                                        EffectTarget::Readout => readout_changed,
                                    };
                                    matching | ((support & (1_u64 << i)) * u64::from(present))
                                });
                        assert_eq!(targets.matching(&run, &anf), expected);
                    }
                }
            }
        }
    }

    // Research-only routing candidates. Do not select a production path
    // using the timings from this panel until the holdout has been audited.
    fn bcd54_distinct(targets: &AtomTargetIndex, run: &RunView<'_>, distinct: &[usize]) -> u64 {
        let mut matching = if run.readout_changed {
            targets.readout
        } else {
            0
        };
        for &coordinate in distinct {
            if run.has_effect(EffectTarget::Coordinate(coordinate)) {
                matching |= targets.coordinates[coordinate];
            }
        }
        matching
    }

    fn bcd54_direct(targets: &AtomTargetIndex, run: &RunView<'_>) -> u64 {
        let mut matching = if run.readout_changed {
            targets.readout
        } else {
            0
        };
        match run.payload {
            RunPayload::Sparse(indices) => {
                for &coordinate in indices {
                    matching |= targets.coordinates[usize::from(coordinate)];
                }
            }
            RunPayload::Bitmap(bitmap) => {
                for (j, (&observed, &requested)) in
                    bitmap.iter().zip(&targets.requested).enumerate()
                {
                    let mut bits = observed & requested;
                    while bits != 0 {
                        let coordinate = j * 8 + bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        matching |= targets.coordinates[coordinate];
                    }
                }
            }
        }
        matching
    }

    fn bcd54_route(
        candidate: usize,
        targets: &AtomTargetIndex,
        run: &RunView<'_>,
        anf: &TemporalAnf,
        distinct: &[usize],
    ) -> u64 {
        match candidate {
            0 => targets.matching(run, anf),
            1 => bcd54_distinct(targets, run, distinct),
            2 => bcd54_direct(targets, run),
            3..=5 => {
                let cost = match run.payload {
                    RunPayload::Sparse(indices) => indices.len(),
                    RunPayload::Bitmap(bitmap) => {
                        bitmap.len()
                            + bitmap
                                .iter()
                                .zip(&targets.requested)
                                .map(|(&a, &b)| (a & b).count_ones() as usize)
                                .sum::<usize>()
                    }
                };
                if cost <= distinct.len() * (1 << (candidate - 3)) {
                    bcd54_direct(targets, run)
                } else {
                    bcd54_distinct(targets, run, distinct)
                }
            }
            _ => unreachable!("fixed research candidates"),
        }
    }

    #[test]
    #[ignore = "release-mode routing microbenchmark; dedicated CI audits DEV and holdout"]
    fn bcd54_routing_calibration_panel() {
        use std::hint::black_box;
        use std::time::Instant;

        const CALLS: usize = 128;
        println!("BCD54_HEADER split,width,atoms,sharing,density,codec,repeat,candidate,ns,distinct,observed");
        for split in 0..2 {
            let widths = if split == 0 {
                [32, 64, 128, 256]
            } else {
                [17, 65, 129, 255]
            };
            let counts = if split == 0 {
                [8, 16, 32, 64]
            } else {
                [5, 13, 29, 61]
            };
            for width in widths {
                for n in counts {
                    for sharing in [1, 2, 4] {
                        let target_count = (n / sharing).max(1).min(width);
                        let gates: Vec<_> = (0..n)
                            .map(|i| {
                                let target = if i == n - 1 {
                                    EffectTarget::Readout
                                } else {
                                    EffectTarget::Coordinate(
                                        (i % target_count * 17 + split * 3) % width,
                                    )
                                };
                                TemporalGate::Literal(SignedEffect::Present(ElasticEffect {
                                    target,
                                    min_lag: 0,
                                    max_lag: i,
                                }))
                            })
                            .collect();
                        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap())
                            .unwrap();
                        let support = u64::MAX >> (64 - n);
                        let targets = AtomTargetIndex::new(&anf, support);
                        let distinct: Vec<_> = (0..width)
                            .filter(|&i| targets.coordinates[i] != 0)
                            .collect();
                        for density in 0..5 {
                            let coordinates: Vec<_> = (0..width)
                                .filter(|&i| {
                                    let hash = (i * 73 + n * 19 + width * 11 + split * 31) % 257;
                                    match density {
                                        0 => false,
                                        1 => i == width - 1,
                                        2 => hash < 19,
                                        3 => hash < 128,
                                        _ => hash < 240,
                                    }
                                })
                                .collect();
                            let sparse: Vec<_> = coordinates.iter().map(|&i| i as u8).collect();
                            let mut bitmap = vec![0_u8; width.div_ceil(8)];
                            for &i in &coordinates {
                                bitmap[i / 8] |= 1 << (i % 8);
                            }
                            for codec in 0..2 {
                                let run = RunView {
                                    offset: 0,
                                    source: 0,
                                    depth: 1,
                                    len: 1,
                                    readout_changed: (density + split) % 2 == 0,
                                    payload: if codec == 0 {
                                        RunPayload::Sparse(&sparse)
                                    } else {
                                        RunPayload::Bitmap(&bitmap)
                                    },
                                };
                                let expected = anf.atoms().iter().enumerate().fold(
                                    0_u64,
                                    |bits, (i, atom)| {
                                        let present = match atom.target {
                                            EffectTarget::Coordinate(c) => coordinates.contains(&c),
                                            EffectTarget::Readout => run.readout_changed,
                                        };
                                        bits | (u64::from(present) << i)
                                    },
                                );
                                for repeat in 0..6 {
                                    // Every candidate occupies every timing position once.
                                    for offset in 0..6 {
                                        let candidate = (repeat + offset) % 6;
                                        assert_eq!(
                                            bcd54_route(candidate, &targets, &run, &anf, &distinct),
                                            expected
                                        );
                                        let start = Instant::now();
                                        let mut checksum = 0;
                                        for _ in 0..CALLS {
                                            checksum ^= black_box(bcd54_route(
                                                black_box(candidate),
                                                black_box(&targets),
                                                black_box(&run),
                                                black_box(&anf),
                                                black_box(&distinct),
                                            ));
                                        }
                                        let ns = start.elapsed().as_nanos();
                                        assert_eq!(black_box(checksum), 0);
                                        println!(
                                            "BCD54_ROW {split},{width},{n},{sharing},{density},{codec},{repeat},{candidate},{ns},{},{}",
                                            distinct.len(),
                                            coordinates.len()
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // The chosen IDs are supplied by the BCD54 DEV-only audit.
    // These fixtures are a third, report-level panel, not calibration data.
    #[test]
    #[ignore = "release-mode complete temporal extraction comparison"]
    fn bcd55_report_routing_holdout() {
        use std::hint::black_box;
        use std::time::Instant;

        let selected = ["BCD54_SPARSE", "BCD54_BITMAP"].map(|name| {
            let value: usize = std::env::var(name).unwrap().parse().unwrap();
            assert!(value < 6);
            value
        });
        println!("BCD55_HEADER width,atoms,sharing,pattern,horizon,sources,codec,window,repeat,first,baseline_ns,selected_ns");
        for width in [24_usize, 96, 193] {
            for n in [7, 23, 47] {
                for sharing in [1, 4] {
                    let gates: Vec<_> = (0..n)
                        .map(|i| {
                            let target = if i == n - 1 {
                                EffectTarget::Readout
                            } else {
                                EffectTarget::Coordinate((i / sharing * 11 + 7) % width)
                            };
                            TemporalGate::Literal(SignedEffect::Present(ElasticEffect {
                                target,
                                min_lag: i % 2,
                                max_lag: i % 2 + i % 5,
                            }))
                        })
                        .collect();
                    let anf =
                        TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
                    let support = u64::MAX >> (64 - anf.atoms().len());
                    for pattern in 0..3 {
                        for horizon in [24, 96] {
                            for sources in [1, 4] {
                                let mut original = report(width, horizon, vec![]);
                                original.effects = (0..sources)
                                    .map(|source| SourceEffect {
                                        source,
                                        steps: (1..=horizon)
                                            .map(|depth| StepEffect {
                                                depth,
                                                changed: (0..width)
                                                    .filter(|&i| {
                                                        let phase =
                                                            (i * 43 + depth * 17 + source * 29)
                                                                % 101;
                                                        match pattern {
                                                            0 => phase < 5,
                                                            1 => phase < 80,
                                                            _ => {
                                                                (i * 43
                                                                    + (depth / 8) * 17
                                                                    + source * 29)
                                                                    % 101
                                                                    < 40
                                                            }
                                                        }
                                                    })
                                                    .collect(),
                                                readout_changed: (depth + source) % 3 == 0,
                                            })
                                            .collect(),
                                    })
                                    .collect();
                                original.gate_evaluations =
                                    (sources as u64 + 1) * horizon as u64 * (width as u64 + 1);
                                for (codec, encoded) in [
                                    (1, CompactReport::encode(&original).unwrap()),
                                    (2, CompactReport::encode_adaptive(&original).unwrap()),
                                ] {
                                    let index = SourceIndex::new(encoded.as_bytes()).unwrap();
                                    for (window, lo, hi) in
                                        [(0, 1, horizon - 5), (1, horizon - 8, horizon - 5)]
                                    {
                                        anf.validate(index.header, lo, hi).unwrap();
                                        let expected: Vec<Vec<_>> = (0..sources)
                                            .map(|source| {
                                                anf.atoms()
                                                    .iter()
                                                    .map(|&atom| {
                                                        index
                                                            .literal_mask(
                                                                source,
                                                                SignedEffect::Present(atom),
                                                                lo,
                                                                hi,
                                                            )
                                                            .unwrap()
                                                    })
                                                    .collect()
                                            })
                                            .collect();
                                        let baseline = || {
                                            let targets = AtomTargetIndex::new(&anf, support);
                                            (0..sources)
                                                .map(|source| {
                                                    let mut masks =
                                                        vec![[0; DEPTH_WORDS]; anf.atoms().len()];
                                                    index
                                                        .positive_atom_masks(
                                                            source,
                                                            &anf,
                                                            &targets,
                                                            (lo, hi),
                                                            &mut masks,
                                                        )
                                                        .unwrap();
                                                    masks
                                                })
                                                .collect::<Vec<_>>()
                                        };
                                        let candidate = || {
                                            let targets = AtomTargetIndex::new(&anf, support);
                                            let distinct: Vec<_> =
                                                if selected.iter().any(|&id| id == 1 || id >= 3) {
                                                    (0..width)
                                                        .filter(|&i| targets.coordinates[i] != 0)
                                                        .collect()
                                                } else {
                                                    Vec::new()
                                                };
                                            (0..sources)
                                                .map(|source| {
                                                    let mut masks =
                                                        vec![[0; DEPTH_WORDS]; anf.atoms().len()];
                                                    index
                                                        .positive_atom_masks_routed(
                                                            source,
                                                            &anf,
                                                            support,
                                                            (lo, hi),
                                                            &mut masks,
                                                            |run| {
                                                                let id = match run.payload {
                                                                    RunPayload::Sparse(_) => {
                                                                        selected[0]
                                                                    }
                                                                    RunPayload::Bitmap(_) => {
                                                                        selected[1]
                                                                    }
                                                                };
                                                                bcd54_route(
                                                                    id, &targets, run, &anf,
                                                                    &distinct,
                                                                )
                                                            },
                                                        )
                                                        .unwrap();
                                                    masks
                                                })
                                                .collect::<Vec<_>>()
                                        };
                                        assert_eq!(baseline(), expected);
                                        assert_eq!(candidate(), expected);
                                        for repeat in 0..5 {
                                            let timed =
                                                |f: &dyn Fn() -> Vec<Vec<[u64; DEPTH_WORDS]>>| {
                                                    let start = Instant::now();
                                                    let result = black_box(f());
                                                    let elapsed = start.elapsed().as_nanos();
                                                    assert_eq!(result, expected);
                                                    elapsed
                                                };
                                            let (a, b) = if repeat % 2 == 0 {
                                                (timed(&baseline), timed(&candidate))
                                            } else {
                                                let b = timed(&candidate);
                                                (timed(&baseline), b)
                                            };
                                            println!("BCD55_ROW {width},{n},{sharing},{pattern},{horizon},{sources},{codec},{window},{repeat},{},{a},{b}", repeat % 2);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn incremental_differentials_match_independent_flips_at_every_transition() {
        use TemporalGate::{And, Literal, Not, Or, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let a = literal(0);
        let b = literal(1);
        let c = literal(2);
        let d = literal(3);
        let inputs: &[&[TemporalGate]] = &[
            &[a, b, c, d, And(0, 1), And(2, 3), Xor(4, 5)],
            &[a, b, c, d, Or(0, 1), Not(2), And(4, 5), Xor(6, 3)],
            &[a, b, c, d, And(0, 1), And(4, 2), And(5, 3)],
            &[a, b, c, d, Xor(0, 0), And(4, 1)],
        ];
        for &input in inputs {
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
            let mut engine = IncrementalDifferential::new(&anf, 0).unwrap();
            for previous in 0..16_u64 {
                engine.update(previous).unwrap();
                for next in 0..16_u64 {
                    engine.update(previous).unwrap();
                    let expected_visits = anf
                        .monomials()
                        .iter()
                        .filter(|&&term| term & (previous ^ next) != 0)
                        .count();
                    assert_eq!(engine.update(next).unwrap(), expected_visits);
                    assert_eq!(engine.assignment(), next);
                    for i in 0..4 {
                        let bit = 1_u64 << i;
                        assert_eq!(
                            engine.gradient() & bit != 0,
                            oracle_mixed_derivative(input, anf.atoms(), next, bit)
                        );
                        for j in 0..4 {
                            let other = 1_u64 << j;
                            let expected = i != j
                                && oracle_mixed_derivative(input, anf.atoms(), next, bit | other);
                            assert_eq!(engine.hessian_rows()[i] & other != 0, expected);
                        }
                    }
                    assert_eq!(engine.update(next).unwrap(), 0);
                    let before = (engine.gradient(), engine.hessian_rows().to_vec());
                    assert!(matches!(engine.update(16), Err(CompactError::Step)));
                    assert_eq!(engine.assignment(), next);
                    assert_eq!(engine.gradient(), before.0);
                    assert_eq!(engine.hessian_rows(), before.1);
                }
            }
        }
    }

    #[test]
    fn incremental_reset_reuses_storage_and_restarts_exactly() {
        use TemporalGate::{And, Literal, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let input = [
            literal(0),
            literal(1),
            literal(2),
            And(0, 1),
            And(3, 2),
            Xor(3, 4),
        ];
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&input).unwrap()).unwrap();
        let mut engine = IncrementalDifferential::new(&anf, 0).unwrap();
        let incident = engine.incident.as_ptr();
        let rows: Vec<_> = engine.incident.iter().map(|row| row.as_ptr()).collect();
        let zeros = engine.zeros.as_ptr();
        let hessian = engine.hessian.as_ptr();
        for previous in 0..8 {
            for next in 0..8 {
                engine.update(previous).unwrap();
                engine.reset(next).unwrap();
                assert_eq!(engine.assignment(), next);
                assert_eq!(engine.incident.as_ptr(), incident);
                assert_eq!(
                    engine
                        .incident
                        .iter()
                        .map(|row| row.as_ptr())
                        .collect::<Vec<_>>(),
                    rows
                );
                assert_eq!(engine.zeros.as_ptr(), zeros);
                assert_eq!(engine.hessian.as_ptr(), hessian);
                let fresh = IncrementalDifferential::new(&anf, next).unwrap();
                assert_eq!(engine.zeros, fresh.zeros);
                assert_eq!(engine.gradient(), fresh.gradient());
                assert_eq!(engine.hessian_rows(), fresh.hessian_rows());
                for i in 0..3 {
                    let bit = 1_u64 << i;
                    assert_eq!(
                        engine.gradient() & bit != 0,
                        oracle_mixed_derivative(&input, anf.atoms(), next, bit)
                    );
                    for j in 0..3 {
                        let other = 1_u64 << j;
                        assert_eq!(
                            engine.hessian_rows()[i] & other != 0,
                            i != j
                                && oracle_mixed_derivative(&input, anf.atoms(), next, bit | other)
                        );
                    }
                }
                assert_eq!(engine.reset(8), Err(CompactError::Step));
                assert_eq!(engine.assignment(), next);
                assert_eq!(engine.zeros, fresh.zeros);
                assert_eq!(engine.gradient(), fresh.gradient());
                assert_eq!(engine.hessian_rows(), fresh.hessian_rows());
            }
        }
    }

    #[test]
    fn incremental_differential_handles_high_bit_and_empty_support() {
        use TemporalGate::{And, Constant, Literal};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.extend([And(0, 63), And(64, 31)]);
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let mut engine = IncrementalDifferential::new(&anf, u64::MAX).unwrap();
        for assignment in [u64::MAX, 0, 1_u64 << 63, 1 | (1_u64 << 31), u64::MAX] {
            engine.update(assignment).unwrap();
            for i in [0, 31, 63] {
                assert_eq!(
                    engine.gradient() & (1_u64 << i) != 0,
                    anf.derivative(&[i])
                        .unwrap()
                        .evaluate_assignment(assignment)
                        .unwrap()
                );
                for j in [0, 31, 63] {
                    if i != j {
                        assert_eq!(
                            engine.hessian_rows()[i] & (1_u64 << j) != 0,
                            anf.derivative(&[i, j])
                                .unwrap()
                                .evaluate_assignment(assignment)
                                .unwrap()
                        );
                    }
                }
            }
        }
        let zero =
            TemporalAnf::compile(&TemporalCircuit::compile(&[Constant(false)]).unwrap()).unwrap();
        let mut engine = IncrementalDifferential::new(&zero, 0).unwrap();
        assert_eq!(engine.update(0).unwrap(), 0);
        assert_eq!(engine.gradient(), 0);
        assert!(engine.hessian_rows().is_empty());
        assert_eq!(engine.update(1), Err(CompactError::Step));
    }

    #[test]
    fn incremental_temporal_matches_shared_kernels_across_sources_and_windows() {
        use TemporalGate::{And, Constant, Literal, Xor};
        let literal = |i, max_lag| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag,
            }))
        };
        let a = literal(0, 0);
        let b = literal(63, 1);
        let c = literal(64, 2);
        let inputs: &[&[TemporalGate]] = &[
            &[Constant(false)],
            &[a, b, Xor(0, 1)],
            &[a, b, And(0, 1)],
            &[a, b, c, And(0, 1), And(3, 2), Xor(3, 4)],
            &[a, b, c, Xor(0, 0)],
        ];
        let mut original = report(65, 130, vec![0, 63]);
        for step in &mut original.effects[0].steps {
            if step.depth % 3 == 0 {
                step.changed.push(64);
            }
        }
        original.effects.push(SourceEffect {
            source: 0,
            steps: (1..=130)
                .map(|depth| StepEffect {
                    depth,
                    changed: if depth % 2 == 0 { vec![64] } else { vec![] },
                    readout_changed: false,
                })
                .collect(),
        });
        original.gate_evaluations = 3 * 130 * 66;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            for &input in inputs {
                let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
                for (lo, hi) in [(1, 1), (63, 66), (1, 128), (128, 128)] {
                    let result = index
                        .temporal_differentials_incremental(&anf, lo, hi)
                        .unwrap();
                    assert_eq!(
                        index
                            .temporal_differentials_stable_intervals(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index.temporal_differentials_events(&anf, lo, hi).unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_streamed_events(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_pair_transitions(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_joint_bitset(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_fused_bitset(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_zero_mask_bitset(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_word_local_bitset(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    assert_eq!(
                        index
                            .temporal_differentials_population_bitset(&anf, lo, hi)
                            .unwrap(),
                        result
                    );
                    let compressed = index.temporal_differential_runs(&anf, lo, hi).unwrap();
                    let adaptive = index.temporal_differentials_adaptive(&anf, lo, hi).unwrap();
                    assert_eq!(adaptive.hessians, result.hessians);
                    assert_eq!(adaptive.sensitivities.len(), result.sensitivities.len());
                    for ((a, d), r) in adaptive
                        .sensitivities
                        .iter()
                        .zip(&result.sensitivities)
                        .zip(&compressed.sensitivities)
                    {
                        assert_eq!((a.source, a.lo), (d.source, d.lo));
                        let dense_bytes = d.signatures.len() * core::mem::size_of::<u64>();
                        let run_bytes = r.runs.len() * core::mem::size_of::<TemporalGradientRun>();
                        assert_eq!(a.payload.payload_bytes(), dense_bytes.min(run_bytes));
                        match &a.payload {
                            TemporalGradientPayload::Dense(values) => {
                                assert_eq!(values, &d.signatures);
                                assert!(dense_bytes <= run_bytes);
                            }
                            TemporalGradientPayload::Runs(runs) => {
                                assert_eq!(runs, &r.runs);
                                assert!(run_bytes < dense_bytes);
                            }
                        }
                    }
                    assert_eq!(compressed.hessians, result.hessians);
                    assert_eq!(compressed.sensitivities.len(), result.sensitivities.len());
                    for (runs, dense) in compressed.sensitivities.iter().zip(&result.sensitivities)
                    {
                        assert_eq!((runs.source, runs.lo), (dense.source, dense.lo));
                        assert!(runs.runs.iter().all(|r| r.len > 0));
                        assert!(runs
                            .runs
                            .windows(2)
                            .all(|p| p[0].signature != p[1].signature));
                        let expanded: Vec<_> = runs
                            .runs
                            .iter()
                            .flat_map(|r| std::iter::repeat_n(r.signature, r.len))
                            .collect();
                        assert_eq!(expanded, dense.signatures);
                    }
                    assert_eq!(
                        result.sensitivities,
                        index.temporal_sensitivities(&anf, lo, hi).unwrap()
                    );
                    assert_eq!(
                        result.hessians,
                        index.temporal_hessians(&anf, lo, hi).unwrap()
                    );
                }
                assert!(index
                    .temporal_differentials_incremental(&anf, 0, 1)
                    .is_err());
            }
        }
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(inputs[2]).unwrap()).unwrap();
        assert!(admit_incremental_temporal(&anf, 2, 128).is_ok());
        assert_eq!(
            admit_incremental_temporal(&anf, usize::MAX, 128),
            Err(CompactError::Budget)
        );
    }

    #[test]
    fn stable_intervals_preserve_disjoint_hits_and_exact_anchor_counts() {
        use TemporalGate::{And, Literal};
        let gates: Vec<_> = (0..3)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .chain([And(0, 1), And(3, 2)])
            .collect();
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let mut original = report(64, 130, vec![]);
        for step in &mut original.effects[0].steps {
            if (1..=64).contains(&step.depth) || (96..=130).contains(&step.depth) {
                step.changed = vec![2];
            }
        }
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let result = index
                .temporal_differentials_stable_intervals(&anf, 63, 100)
                .unwrap();
            assert_eq!(result.sensitivities[0].signatures, vec![0; 38]);
            assert_eq!(
                result.hessians[0].interactions,
                vec![TemporalInteraction {
                    first_atom: 0,
                    second_atom: 1,
                    changed_steps: 7,
                    first_depth: 63,
                    last_depth: 100,
                }]
            );
            assert_eq!(
                result,
                index
                    .temporal_differentials_incremental(&anf, 63, 100)
                    .unwrap()
            );
            let stationary = index
                .temporal_differentials_stable_intervals(&anf, 65, 95)
                .unwrap();
            assert!(stationary.hessians[0].interactions.is_empty());
            assert_eq!(stationary.sensitivities[0].signatures, vec![0; 31]);
        }
    }

    #[test]
    fn transition_events_match_scalar_assignments_at_every_word_boundary() {
        let mut masks = vec![[0; DEPTH_WORDS]; 64];
        for depth in 1..=1024 {
            for (i, words) in masks.iter_mut().enumerate() {
                if (depth / (i + 1) + i) % 3 == 0 {
                    mark_depths(words, depth, depth);
                }
            }
        }
        for support in [0, 1, 1_u64 << 63, 0x5555_5555_5555_5555, u64::MAX] {
            for (lo, hi) in [
                (1, 1),
                (1, 1024),
                (63, 66),
                (64, 65),
                (65, 65),
                (127, 129),
                (1023, 1024),
            ] {
                let expected: Vec<_> = (lo..=hi)
                    .map(|depth| {
                        masks.iter().enumerate().fold(0_u64, |bits, (i, words)| {
                            bits | (u64::from(depth_present(words, depth)) << i)
                        }) & support
                    })
                    .collect();
                let events = AssignmentTransitions::from_masks(&masks, support, lo, hi);
                assert_eq!(events.initial, expected[0]);
                let changes: Vec<_> = expected
                    .windows(2)
                    .enumerate()
                    .filter_map(|(i, pair)| {
                        let delta = pair[0] ^ pair[1];
                        (delta != 0).then_some((i + 1, delta))
                    })
                    .collect();
                assert_eq!(events.changes, changes);
                let mut streamed = Vec::new();
                visit_assignment_changes(&masks, support, lo, hi, |offset, delta| {
                    streamed.push((offset, delta));
                });
                assert_eq!(streamed, changes);
                assert_eq!(initial_assignment(&masks, support, lo), expected[0]);
            }
        }
    }

    #[test]
    fn pair_transition_aggregation_closes_disjoint_high_bit_intervals() {
        let mut tracker = HessianTransitionAccumulator::new(64);
        let mut summaries = vec![None; pair_count(64)];
        let mut rows = [0_u64; 64];
        rows[0] = 1_u64 << 63;
        rows[63] = 1;
        tracker.observe(&rows, 63, &mut summaries);
        tracker.observe(&rows, 64, &mut summaries);
        tracker.observe(&[0; 64], 65, &mut summaries);
        tracker.observe(&rows, 96, &mut summaries);
        rows[1] = 1_u64 << 63;
        rows[63] |= 2;
        tracker.observe(&rows, 98, &mut summaries);
        tracker.observe(&[0; 64], 101, &mut summaries);
        assert!(tracker.opened.iter().all(|&depth| depth == 0));
        assert_eq!(
            summaries.into_iter().flatten().collect::<Vec<_>>(),
            vec![
                TemporalInteraction {
                    first_atom: 0,
                    second_atom: 63,
                    changed_steps: 7,
                    first_depth: 63,
                    last_depth: 100,
                },
                TemporalInteraction {
                    first_atom: 1,
                    second_atom: 63,
                    changed_steps: 3,
                    first_depth: 98,
                    last_depth: 100,
                },
            ]
        );
    }

    #[test]
    fn compressed_gradient_merges_equal_signatures_even_when_assignments_change() {
        let mut runs = Vec::<TemporalGradientRun>::for_anchors(1024);
        runs.append_interval(0, 1, 0);
        runs.append_interval(1, 64, 0);
        runs.append_interval(64, 65, 1_u64 << 63);
        runs.append_interval(65, 1023, 1_u64 << 63);
        runs.append_interval(1023, 1024, 0);
        assert_eq!(
            runs.finish(7, 1),
            TemporalSensitivityRuns {
                source: 7,
                lo: 1,
                runs: vec![
                    TemporalGradientRun {
                        len: 64,
                        signature: 0
                    },
                    TemporalGradientRun {
                        len: 959,
                        signature: 1_u64 << 63
                    },
                    TemporalGradientRun {
                        len: 1,
                        signature: 0
                    },
                ],
            }
        );
    }

    #[test]
    fn adaptive_gradient_selects_minimum_payload_exhaustively() {
        for anchors in 1..=12 {
            for bits in 0..(1_u64 << anchors) {
                let mut output = AdaptiveGradientOutput::for_anchors(anchors);
                let mut reference = Vec::<TemporalGradientRun>::for_anchors(anchors);
                let dense: Vec<_> = (0..anchors).map(|i| (bits >> i) & 1).collect();
                for (offset, &signature) in dense.iter().enumerate() {
                    output.append_interval(offset, offset + 1, signature);
                    reference.append_interval(offset, offset + 1, signature);
                }
                let selected = output.finish(3, 63);
                let dense_bytes = anchors * core::mem::size_of::<u64>();
                let run_bytes = reference.len() * core::mem::size_of::<TemporalGradientRun>();
                assert_eq!(selected.payload.payload_bytes(), dense_bytes.min(run_bytes));
                assert_eq!((selected.source, selected.lo), (3, 63));
                if run_bytes < dense_bytes {
                    assert_eq!(selected.payload, TemporalGradientPayload::Runs(reference));
                } else {
                    assert_eq!(selected.payload, TemporalGradientPayload::Dense(dense));
                }
            }
        }
    }

    #[test]
    fn adaptive_gradient_preserves_long_prefix_during_single_conversion() {
        let mut output = AdaptiveGradientOutput::for_anchors(8);
        output.append_interval(0, 3, 0);
        output.append_interval(3, 5, 1_u64 << 63);
        output.append_interval(5, 6, 0);
        output.append_interval(6, 7, 1);
        output.append_interval(7, 8, 1);
        assert_eq!(
            output.finish(0, 1).payload,
            TemporalGradientPayload::Dense(vec![0, 0, 0, 1_u64 << 63, 1_u64 << 63, 0, 1, 1])
        );
    }

    #[test]
    fn adaptive_gradient_consumption_matches_scalar_hits_and_rejects_malformed_profiles() {
        for anchors in 1..=12 {
            for bits in 0..(1_u64 << anchors) {
                let values: Vec<_> = (0..anchors)
                    .map(|i| {
                        let bit = (bits >> i) & 1;
                        bit | ((1 ^ bit) << 63)
                    })
                    .collect();
                let mut runs = Vec::<TemporalGradientRun>::for_anchors(anchors);
                let mut adaptive = AdaptiveGradientOutput::for_anchors(anchors);
                for (offset, &signature) in values.iter().enumerate() {
                    runs.append_interval(offset, offset + 1, signature);
                    adaptive.append_interval(offset, offset + 1, signature);
                }
                let expected: Vec<_> = [0, 63]
                    .into_iter()
                    .filter_map(|atom| {
                        let depths: Vec<_> = values
                            .iter()
                            .enumerate()
                            .filter(|&(_, &v)| v & (1_u64 << atom) != 0)
                            .map(|(i, _)| 63 + i)
                            .collect();
                        depths.first().map(|&first| {
                            (
                                atom,
                                SourceHit {
                                    source: 7,
                                    changed_steps: depths.len(),
                                    first_depth: first,
                                    last_depth: *depths.last().unwrap(),
                                },
                            )
                        })
                    })
                    .collect();
                for profile in [
                    TemporalSensitivityAdaptive {
                        source: 7,
                        lo: 63,
                        payload: TemporalGradientPayload::Dense(values),
                    },
                    TemporalSensitivityAdaptive {
                        source: 7,
                        lo: 63,
                        payload: TemporalGradientPayload::Runs(runs),
                    },
                    adaptive.finish(7, 63),
                ] {
                    assert_eq!(profile.atom_hits(64).unwrap(), expected);
                    if bits != (1_u64 << anchors) - 1 {
                        assert_eq!(profile.atom_hits(63), Err(CompactError::Step));
                    }
                }
            }
        }
        for payload in [
            TemporalGradientPayload::Dense(vec![]),
            TemporalGradientPayload::Dense(vec![0; MAX_HORIZON + 1]),
            TemporalGradientPayload::Runs(vec![]),
            TemporalGradientPayload::Runs(vec![TemporalGradientRun {
                len: 0,
                signature: 0,
            }]),
            TemporalGradientPayload::Runs(vec![TemporalGradientRun {
                len: usize::MAX,
                signature: 0,
            }]),
            TemporalGradientPayload::Runs(vec![
                TemporalGradientRun {
                    len: 1,
                    signature: 0
                };
                2
            ]),
            TemporalGradientPayload::Runs(vec![TemporalGradientRun {
                len: 1,
                signature: 4,
            }]),
        ] {
            let profile = TemporalSensitivityAdaptive {
                source: 0,
                lo: 1,
                payload,
            };
            assert_eq!(profile.atom_hits(2), Err(CompactError::Step));
        }
        let profile = TemporalSensitivityAdaptive {
            source: 0,
            lo: MAX_HORIZON,
            payload: TemporalGradientPayload::Runs(vec![TemporalGradientRun {
                len: 1,
                signature: 0,
            }]),
        };
        assert_eq!(profile.atom_hits(0).unwrap(), vec![]);
        assert_eq!(profile.atom_hits(65), Err(CompactError::Step));
    }

    #[test]
    fn algebraic_profile_matches_canonical_derivative_support() {
        use TemporalGate::{And, Constant, Literal, Not, Or, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let a = literal(0);
        let b = literal(1);
        let c = literal(2);
        let d = literal(3);
        let inputs: &[&[TemporalGate]] = &[
            &[Constant(false)],
            &[Constant(true)],
            &[a, b, c, d, Xor(0, 0)],
            &[a, b, c, d, And(0, 1), And(2, 3), Xor(4, 5)],
            &[a, b, c, d, Or(0, 1), Not(2), And(4, 5), Xor(6, 3)],
            &[a, b, c, d, And(0, 1), And(4, 2), Xor(4, 5)],
            &[a, b, c, d, And(0, 1), And(4, 2), And(5, 3)],
        ];
        for &input in inputs {
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(input).unwrap()).unwrap();
            let profile = anf.algebraic_profile();
            assert_eq!(profile.atom_count, anf.atoms().len());
            assert_eq!(profile.support, anf.support());
            assert_eq!(profile.monomial_count, anf.monomials().len());
            assert_eq!(
                profile.degree_histogram.iter().sum::<usize>(),
                profile.monomial_count
            );
            assert_eq!(
                profile.degree_histogram.iter().rposition(|&n| n != 0),
                anf.degree().map(|d| d as usize)
            );
            assert_eq!(
                profile.factor_occurrences,
                profile.atom_incidence.iter().sum::<usize>()
            );
            let mut structural = 0;
            let mut contextual = 0;
            let mut occurrences = 0;
            let mut higher_occurrences = 0;
            for i in 0..profile.atom_count {
                let derivative = anf.derivative(&[i]).unwrap();
                assert_eq!(profile.atom_incidence[i], derivative.monomials().len());
                let higher = derivative
                    .monomials()
                    .iter()
                    .filter(|m| m.count_ones() >= 2)
                    .count();
                assert_eq!(profile.higher_atom_incidence[i], higher);
                assert_eq!(profile.higher_support & (1_u64 << i) != 0, higher != 0);
                assert_eq!(profile.pair_rows[i] & (1_u64 << i), 0);
                assert_eq!(profile.contextual_pair_rows[i] & (1_u64 << i), 0);
                for j in i + 1..profile.atom_count {
                    let mixed = anf.derivative(&[i, j]).unwrap();
                    let present = !mixed.monomials().is_empty();
                    let varies = mixed.support() != 0;
                    structural += usize::from(present);
                    contextual += usize::from(varies);
                    occurrences += mixed.monomials().len();
                    higher_occurrences += mixed.monomials().iter().filter(|&&m| m != 0).count();
                    for (left, right) in [(i, j), (j, i)] {
                        assert_eq!(profile.pair_rows[left] & (1_u64 << right) != 0, present);
                        assert_eq!(
                            profile.contextual_pair_rows[left] & (1_u64 << right) != 0,
                            varies
                        );
                    }
                }
            }
            assert_eq!(profile.structural_pairs, structural);
            assert_eq!(profile.contextual_pairs, contextual);
            assert_eq!(profile.constant_only_pairs, structural - contextual);
            assert_eq!(profile.pair_occurrences, occurrences);
            assert_eq!(profile.higher_pair_occurrences, higher_occurrences);
        }
    }

    #[test]
    fn algebraic_profile_preserves_atom_63_and_overlapping_pair_classes() {
        use TemporalGate::{And, Literal, Xor};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        gates.extend([And(0, 63), And(64, 31), Xor(64, 65)]);
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let profile = anf.algebraic_profile();
        assert_eq!(profile.atom_count, 64);
        assert_eq!(profile.support, 1 | (1_u64 << 31) | (1_u64 << 63));
        assert_eq!(profile.higher_support, profile.support);
        assert_eq!(profile.degree_histogram[2], 1);
        assert_eq!(profile.degree_histogram[3], 1);
        assert_eq!(profile.factor_occurrences, 5);
        assert_eq!(profile.pair_occurrences, 4);
        assert_eq!(profile.higher_pair_occurrences, 3);
        assert_eq!(profile.structural_pairs, 3);
        assert_eq!(profile.contextual_pairs, 3);
        assert_eq!(profile.constant_only_pairs, 0);
        assert_eq!(profile.atom_incidence[63], 2);
        assert_eq!(profile.pair_rows[63], 1 | (1_u64 << 31));
    }

    #[test]
    fn dynamics_profile_counts_exact_distinct_incidence_and_activity() {
        use TemporalGate::{And, Literal, Xor};
        let gates: Vec<_> = (0..4)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .chain([And(0, 1), And(4, 2), And(1, 3), Xor(5, 6)])
            .collect();
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let incidence = DynamicsIncidence::new(&anf);
        for pattern in 0..4 {
            let mut masks = vec![[0; DEPTH_WORDS]; 4];
            for depth in 1..=130 {
                for (i, words) in masks.iter_mut().enumerate() {
                    let active = match pattern {
                        0 => false,
                        1 => true,
                        2 => (depth + i) % 2 == 0,
                        _ => (depth / (i + 1) + i) % 3 == 0,
                    };
                    if active {
                        mark_depths(words, depth, depth);
                    }
                }
            }
            for (lo, hi) in [(1, 1), (1, 130), (63, 66), (64, 65), (129, 130)] {
                let profile =
                    describe_temporal_dynamics(&masks, anf.support(), &incidence, 7, lo, hi);
                let assignments: Vec<_> = (lo..=hi)
                    .map(|depth| {
                        masks.iter().enumerate().fold(0_u64, |bits, (i, words)| {
                            bits | (u64::from(depth_present(words, depth)) << i)
                        })
                    })
                    .collect();
                assert_eq!(profile.initial_assignment, assignments[0]);
                assert_eq!(profile.anchors, assignments.len());
                let changes: Vec<_> = assignments.windows(2).map(|w| w[0] ^ w[1]).collect();
                assert_eq!(
                    profile.intervals,
                    1 + changes.iter().filter(|&&d| d != 0).count()
                );
                assert_eq!(
                    profile.atom_flips,
                    changes
                        .iter()
                        .map(|d| d.count_ones() as usize)
                        .sum::<usize>()
                );
                assert_eq!(
                    profile.max_simultaneous_flips,
                    changes
                        .iter()
                        .map(|d| d.count_ones() as usize)
                        .max()
                        .unwrap_or(0)
                );
                for i in 0..4 {
                    let bit = 1_u64 << i;
                    assert_eq!(
                        profile.per_atom_flips[i],
                        changes.iter().filter(|&&d| d & bit != 0).count()
                    );
                    assert_eq!(
                        profile.per_atom_active_anchors[i],
                        assignments.iter().filter(|&&x| x & bit != 0).count()
                    );
                }
                let mut visits = 0;
                let mut affected = 0;
                let mut factors = 0;
                let mut pairs = 0;
                for delta in changes {
                    for &term in anf.monomials() {
                        visits += (term & delta).count_ones() as usize;
                        if term & delta != 0 {
                            affected += 1;
                            factors += term.count_ones() as usize;
                            pairs += pair_count(term.count_ones() as usize);
                        }
                    }
                }
                assert_eq!(
                    (
                        profile.incident_term_visits,
                        profile.affected_terms,
                        profile.affected_factors,
                        profile.affected_pairs
                    ),
                    (visits, affected, factors, pairs)
                );
            }
        }
    }

    #[test]
    fn temporal_work_model_counts_overlap_and_word_boundaries() {
        use TemporalGate::{And, Literal, Xor};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let gates = [
            literal(0),
            literal(1),
            literal(2),
            And(0, 1),
            And(3, 2),
            Xor(3, 4),
        ];
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let mut original = report(64, 65, vec![]);
        original.effects[0].steps[63].changed = vec![0];
        original.effects[0].steps[64].changed = vec![0, 1, 2];
        let words = DEPTH_WORDS as u64;
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let model = index.temporal_work_model(&anf, 63, 65).unwrap();
            assert_eq!(model.profile_incidence_entries, 5);
            assert_eq!(
                model.sources,
                vec![TemporalSourceWork {
                    source: 63,
                    anchors: 3,
                    profile_activity_words: 3 * words,
                    profile_transition_words: 6,
                    profile_atom_flips: 3,
                    profile_incidence_visits: 5,
                    bitset_gradient_factor_words: 10 * words,
                    bitset_hessian_factor_words: 6 * words,
                    bitset_hessian_pair_words: 3 * words,
                    bitset_hessian_summary_words: 3 * words,
                    incremental_initial_terms: 2,
                    incremental_initial_factors: 5,
                    incremental_incidence_visits: 5,
                    incremental_affected_terms: 4,
                    incremental_affected_factors: 10,
                    incremental_pair_toggle_bound: 20,
                    incremental_row_observations: 12,
                    dense_signature_elements: 3,
                }]
            );
            let single = index.temporal_work_model(&anf, 64, 64).unwrap();
            assert_eq!(single.sources[0].profile_transition_words, 0);
            assert_eq!(single.sources[0].incremental_pair_toggle_bound, 4);
            assert_eq!(single.sources[0].incremental_row_observations, 6);
            assert_eq!(
                index.temporal_work_model(&anf, 0, 65),
                Err(CompactError::Step)
            );
        }
    }

    #[test]
    fn temporal_work_model_constant_hessian_needs_no_pair_words() {
        use TemporalGate::{And, Literal};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let anf = TemporalAnf::compile(
            &TemporalCircuit::compile(&[literal(0), literal(1), And(0, 1)]).unwrap(),
        )
        .unwrap();
        let encoded = CompactReport::encode(&report(2, 10, vec![0, 1])).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        let model = index.temporal_work_model(&anf, 1, 10).unwrap();
        let work = &model.sources[0];
        assert_eq!(work.bitset_hessian_factor_words, 0);
        assert_eq!(work.bitset_hessian_pair_words, 0);
        assert_eq!(work.bitset_hessian_summary_words, 0);
        assert_eq!(work.incremental_pair_toggle_bound, 1);
        assert_eq!(work.incremental_affected_terms, 0);
        assert_eq!(work.incremental_row_observations, 4);
    }

    #[test]
    fn temporal_dispatch_preserves_exact_outputs_and_charges_profile() {
        use TemporalGate::{And, Literal};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let anf = TemporalAnf::compile(
            &TemporalCircuit::compile(&[literal(0), literal(1), And(0, 1)]).unwrap(),
        )
        .unwrap();
        let original = report(2, 10, vec![0, 1]);
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let baseline = index
                .temporal_differentials_selected(&anf, 1, 10, None)
                .unwrap();
            assert_eq!(baseline.reason, TemporalDispatchReason::NoPolicy);
            assert_eq!(baseline.engine, TemporalEngine::Bitset);
            assert_eq!(baseline.estimates_ns, None);
            let work = index.temporal_work_model(&anf, 1, 10).unwrap();
            let bytes = encoded.as_bytes().len() as u64;
            let words = DEPTH_WORDS as u64;
            assert_eq!(
                work.cost_features(bytes as usize),
                (
                    [1, bytes, 10, 4 * words, 0, 0, 0],
                    [1, bytes, 10, 1, 2, 0, 0, 0, 1, 4]
                )
            );
            let mut policy = TemporalDispatchPolicy {
                bitset: TemporalLinearCost {
                    intercept_ns: 100.0,
                    coefficients_ns: [0.0; 7],
                },
                event: TemporalLinearCost {
                    intercept_ns: 20.0,
                    coefficients_ns: [0.0; 10],
                },
                profile_cost_ns: 60.0,
                min_savings_ns: 10.0,
            };
            let selected = index
                .temporal_differentials_selected(&anf, 1, 10, Some(&policy))
                .unwrap();
            assert_eq!(selected.engine, TemporalEngine::PairTransitions);
            assert_eq!(selected.reason, TemporalDispatchReason::PredictedSavings);
            assert_eq!(selected.estimates_ns, Some((100.0, 20.0)));
            assert_eq!(selected.result, baseline.result);
            policy.profile_cost_ns = 70.0;
            let selected = index
                .temporal_differentials_selected(&anf, 1, 10, Some(&policy))
                .unwrap();
            assert_eq!(selected.engine, TemporalEngine::Bitset);
            assert_eq!(selected.reason, TemporalDispatchReason::InsufficientSavings);
            assert_eq!(selected.result, baseline.result);
            policy.bitset.coefficients_ns[0] = f64::NAN;
            assert_eq!(
                index.temporal_differentials_selected(&anf, 1, 10, Some(&policy)),
                Err(CompactError::Step)
            );
            policy.bitset.coefficients_ns[0] = 0.0;
            policy.event.coefficients_ns[1] = f64::MAX;
            let selected = index
                .temporal_differentials_selected(&anf, 1, 10, Some(&policy))
                .unwrap();
            assert_eq!(selected.reason, TemporalDispatchReason::NonFiniteEstimate);
            assert_eq!(selected.result, baseline.result);
            assert_eq!(
                index.temporal_differentials_selected(&anf, 0, 10, None),
                Err(CompactError::Step)
            );
        }
    }

    #[test]
    fn temporal_dispatch_falls_back_when_incremental_budget_is_exceeded() {
        use TemporalGate::{And, Literal};
        let mut gates: Vec<_> = (0..64)
            .map(|i| {
                Literal(SignedEffect::Present(ElasticEffect {
                    target: EffectTarget::Coordinate(i),
                    min_lag: 0,
                    max_lag: 0,
                }))
            })
            .collect();
        let mut last = 0;
        for i in 1..64 {
            gates.push(And(last, i));
            last = gates.len() - 1;
        }
        let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
        let encoded = CompactReport::encode(&report(64, MAX_HORIZON, vec![])).unwrap();
        let index = InverseIndex::new(encoded.as_bytes()).unwrap();
        assert_eq!(
            index.temporal_work_model(&anf, 1, MAX_HORIZON),
            Err(CompactError::Budget)
        );
        let policy = TemporalDispatchPolicy {
            bitset: TemporalLinearCost {
                intercept_ns: 100.0,
                coefficients_ns: [0.0; 7],
            },
            event: TemporalLinearCost {
                intercept_ns: 1.0,
                coefficients_ns: [0.0; 10],
            },
            profile_cost_ns: 0.0,
            min_savings_ns: 0.0,
        };
        let selected = index
            .temporal_differentials_selected(&anf, 1, MAX_HORIZON, Some(&policy))
            .unwrap();
        assert_eq!(selected.engine, TemporalEngine::Bitset);
        assert_eq!(selected.reason, TemporalDispatchReason::IncrementalBudget);
        assert_eq!(selected.estimates_ns, None);
        let baseline = index
            .temporal_differentials_selected(&anf, 1, MAX_HORIZON, None)
            .unwrap();
        assert_eq!(selected.result, baseline.result);
    }

    #[test]
    fn multi_dispatch_selects_each_engine_and_preserves_exact_output() {
        use TemporalGate::{And, Literal};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let anf = TemporalAnf::compile(
            &TemporalCircuit::compile(&[literal(0), literal(1), literal(2), And(0, 1), And(3, 2)])
                .unwrap(),
        )
        .unwrap();
        let original = report(3, 130, vec![0, 1]);
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let features = index.temporal_multi_features(&anf, 63, 66).unwrap();
            assert_eq!(features[2], 4);
            assert_eq!(features[7], 2);
            let expected = index
                .temporal_differentials_joint_bitset(&anf, 63, 66)
                .unwrap();
            let mut policy = TemporalMultiPolicy {
                costs: [TemporalLinearCost {
                    intercept_ns: 100.0,
                    coefficients_ns: [0.0; 8],
                }; 3],
                min_savings_ns: 0.0,
            };
            for (i, engine) in [
                TemporalMultiEngine::WordLocal,
                TemporalMultiEngine::Population,
                TemporalMultiEngine::PairTransitions,
            ]
            .into_iter()
            .enumerate()
            {
                policy.costs[i].intercept_ns = 10.0;
                let result = index
                    .temporal_differentials_multi(&anf, 63, 66, &policy)
                    .unwrap();
                assert_eq!(result.engine, engine);
                assert_eq!(result.result, expected);
                policy.costs[i].intercept_ns = 100.0;
            }
            policy.costs[1].intercept_ns = 10.0;
            policy.min_savings_ns = 90.0;
            let result = index
                .temporal_differentials_multi(&anf, 63, 66, &policy)
                .unwrap();
            assert_eq!(result.engine, TemporalMultiEngine::WordLocal);
            policy.costs[0].coefficients_ns[1] = f64::MAX;
            let result = index
                .temporal_differentials_multi(&anf, 63, 66, &policy)
                .unwrap();
            assert_eq!(result.estimates_ns[0], None);
            assert_eq!(result.engine, TemporalMultiEngine::WordLocal);
            policy.costs[1].coefficients_ns[0] = -1.0;
            assert_eq!(
                index.temporal_differentials_multi(&anf, 63, 66, &policy),
                Err(CompactError::Step)
            );
        }
    }

    #[test]
    fn static_dispatch_matches_profile_features_without_observing_masks() {
        use TemporalGate::{And, Literal};
        let literal = |i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: 0,
                max_lag: 0,
            }))
        };
        let anf = TemporalAnf::compile(
            &TemporalCircuit::compile(&[literal(0), literal(1), literal(2), And(0, 1), And(3, 2)])
                .unwrap(),
        )
        .unwrap();
        let original = report(3, 10, vec![0, 1]);
        for encoded in [
            CompactReport::encode(&original).unwrap(),
            CompactReport::encode_adaptive(&original).unwrap(),
        ] {
            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
            let bytes = encoded.as_bytes().len();
            let features = static_cost_features(&anf, 1, bytes, 10);
            assert_eq!(
                features,
                [1, bytes as u64, 10, 3, 1, 3, 3 * DEPTH_WORDS as u64]
            );
            let work = index.temporal_work_model(&anf, 1, 10).unwrap();
            let w = &work.sources[0];
            assert_eq!(features[4], w.incremental_initial_terms);
            assert_eq!(features[5], w.incremental_initial_factors);
            assert_eq!(features[6], w.bitset_hessian_pair_words);
            let baseline = index
                .temporal_differentials_selected(&anf, 1, 10, None)
                .unwrap();
            let mut policy = TemporalStaticPolicy {
                bitset: TemporalLinearCost {
                    intercept_ns: 100.0,
                    coefficients_ns: [0.0; 7],
                },
                event: TemporalLinearCost {
                    intercept_ns: 20.0,
                    coefficients_ns: [0.0; 7],
                },
                min_savings_ns: 0.0,
            };
            let selected = index
                .temporal_differentials_static(&anf, 1, 10, &policy)
                .unwrap();
            assert_eq!(selected.engine, TemporalEngine::PairTransitions);
            assert_eq!(selected.result, baseline.result);
            policy.min_savings_ns = 80.0;
            let selected = index
                .temporal_differentials_static(&anf, 1, 10, &policy)
                .unwrap();
            assert_eq!(selected.engine, TemporalEngine::Bitset);
            assert_eq!(selected.result, baseline.result);
            policy.event.coefficients_ns[0] = -1.0;
            assert_eq!(
                index.temporal_differentials_static(&anf, 1, 10, &policy),
                Err(CompactError::Step)
            );
        }
    }

    #[test]
    fn zero_mask_specialization_exhaustive_two_anchor_masks() {
        let terms: Vec<u64> = (0..16).collect();
        let layout = HessianLayout::new(4, &terms);
        let mut generic = HessianScratch::new(4, &layout);
        let mut specialized = HessianScratch::new(4, &layout);
        let mut g = SensitivityScratch::new(4);
        let mut h = SensitivityScratch::new(4);
        let mut window = [0; DEPTH_WORDS];
        window[0] = 1 << 63;
        window[1] = 1;
        for packed in 0..256 {
            for i in 0..4 {
                let pattern = (packed >> (2 * i)) & 3;
                g.atoms[i][0] = if pattern & 1 != 0 { window[0] } else { 0 };
                g.atoms[i][1] = if pattern & 2 != 0 { window[1] } else { 0 };
            }
            h.atoms.copy_from_slice(&g.atoms);
            // Test every nonempty monomial independently, then the
            // complete polynomial to exercise XOR cancellation.
            for term in 1..16 {
                generic.accumulate_fused(&mut g, &[term], window, false);
                specialized.accumulate_fused(&mut h, &[term], window, true);
                assert_eq!(g.derivatives, h.derivatives);
                assert_eq!(generic.pairs, specialized.pairs);
            }
            generic.accumulate_fused(&mut g, &terms, window, false);
            specialized.accumulate_fused(&mut h, &terms, window, true);
            assert_eq!(g.derivatives, h.derivatives);
            assert_eq!(generic.pairs, specialized.pairs);
        }
    }

    #[test]
    fn word_local_pruning_matches_independent_products_on_three_anchors() {
        let terms: Vec<u64> = (0..16).collect();
        let layout = HessianLayout::new(4, &terms);
        let mut scratch = HessianScratch::new(4, &layout);
        let mut gradient = SensitivityScratch::new(4);
        let mut window = [0; DEPTH_WORDS];
        // Nonadjacent bits, two in the same word and one in another.
        window[0] = (1 << 60) | (1 << 63);
        window[2] = 1 << 5;
        let anchors = [(0, 60), (0, 63), (2, 5)];
        for packed in 0..4096_u64 {
            for i in 0..4 {
                gradient.atoms[i].fill(0);
                for (a, &(word, bit)) in anchors.iter().enumerate() {
                    if packed & (1 << (3 * i + a)) != 0 {
                        gradient.atoms[i][word] |= 1 << bit;
                    }
                }
            }
            for term in 1..=16 {
                let single = [term];
                let polynomial = if term == 16 {
                    terms.as_slice()
                } else {
                    single.as_slice()
                };
                scratch.accumulate_word_local(&mut gradient, polynomial, window);
                let mut expected_gradient = [[0; DEPTH_WORDS]; 4];
                let mut expected_pairs = [[0; DEPTH_WORDS]; 6];
                for (a, &(word, bit)) in anchors.iter().enumerate() {
                    let mut assignment = 0;
                    for i in 0..4 {
                        assignment |= ((packed >> (3 * i + a)) & 1) << i;
                    }
                    let derivative = |removed: u64| {
                        polynomial.iter().fold(false, |value, &m| {
                            value
                                ^ (m & removed == removed
                                    && assignment & (m & !removed) == m & !removed)
                        })
                    };
                    for (i, mask) in expected_gradient.iter_mut().enumerate() {
                        if derivative(1 << i) {
                            mask[word] |= 1 << bit;
                        }
                    }
                    for (&(i, j), mask) in layout.coordinates.iter().zip(&mut expected_pairs) {
                        if derivative((1 << i) | (1 << j)) {
                            mask[word] |= 1 << bit;
                        }
                    }
                }
                assert_eq!(gradient.derivatives.as_slice(), &expected_gradient);
                assert_eq!(scratch.pairs.as_slice(), &expected_pairs);
                scratch.accumulate_population_masks(&mut gradient, polynomial, window);
                assert_eq!(gradient.derivatives.as_slice(), &expected_gradient);
                assert_eq!(scratch.pairs.as_slice(), &expected_pairs);
            }
        }
    }

    #[test]
    fn joint_scratch_allocates_only_arrays_read_by_each_kernel() {
        use TemporalGate::{And, Literal};
        for n in [3, 8, 32, 64] {
            let mut gates: Vec<_> = (0..n)
                .map(|i| {
                    Literal(SignedEffect::Present(ElasticEffect {
                        target: EffectTarget::Coordinate(i),
                        min_lag: 0,
                        max_lag: 0,
                    }))
                })
                .collect();
            gates.push(And(0, 1));
            let mut last = n;
            for i in 2..n {
                gates.push(And(last, i));
                last = gates.len() - 1;
            }
            let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
            let plan = TemporalHessianPlan::new(&anf);
            let pairs = pair_count(n);
            for (mode, expected) in [
                (JointBitsetMode::Separate, 6 * n + 3 + pairs),
                (JointBitsetMode::Fused, 4 * n + 2 + pairs),
                (JointBitsetMode::ZeroMasks, 4 * n + 2 + pairs),
                (JointBitsetMode::WordLocal, 2 * n + pairs),
                (JointBitsetMode::PopulationMasks, 2 * n + pairs),
            ] {
                let (gradient, scratch) = plan.joint_scratch(mode);
                let scratch = scratch.unwrap();
                let arrays = [
                    &gradient.atoms,
                    &gradient.derivatives,
                    &gradient.prefix,
                    &scratch.atoms,
                    &scratch.prefix,
                    &scratch.suffix,
                    &scratch.pairs,
                ];
                assert_eq!(arrays.iter().map(|v| v.len()).sum::<usize>(), expected);
                assert_eq!(
                    arrays.iter().map(|v| v.capacity()).sum::<usize>(),
                    expected
                );
                assert_eq!(scratch.pairs.len(), pairs);
            }
        }
        let anf = TemporalAnf::compile(
            &TemporalCircuit::compile(&[Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(0),
                min_lag: 0,
                max_lag: 0,
            }))])
            .unwrap(),
        )
        .unwrap();
        let plan = TemporalHessianPlan::new(&anf);
        for mode in [JointBitsetMode::WordLocal, JointBitsetMode::PopulationMasks] {
            let (mut gradient, scratch) = plan.joint_scratch(mode);
            assert!(scratch.is_none());
            assert_eq!(gradient.prefix.len(), 2);
            gradient.accumulate(&anf.monomials, [1; DEPTH_WORDS]);
            assert_eq!(gradient.derivatives[0], [1; DEPTH_WORDS]);
        }
    }

    #[test]
    fn temporal_hessian_pair_storage_and_work_are_bounded() {
        assert_eq!(pair_count(64), 2016);
        assert_eq!(pair_offset(62, 63), 2015);
        let monomials: Vec<_> = (0..MAX_ANF_MONOMIALS as u64)
            .map(|mask| (u64::MAX << 12) | mask)
            .collect();
        assert!(admit_hessian(&monomials, 1).is_ok());
        assert_eq!(admit_hessian(&monomials, 256), Err(CompactError::Budget));
        assert!(admit_hessian(&[0, 1], 256).is_ok());
    }

    #[test]
    fn alternating_readout_is_not_merged() {
        let mut original = report(64, 8, vec![0, 63]);
        for step in &mut original.effects[0].steps {
            step.readout_changed = step.depth % 2 == 0;
        }
        let encoded = CompactReport::encode(&original).unwrap();
        assert_eq!(encoded.as_bytes().len(), 11 + 8 * 6);
        assert_eq!(encoded.decode().unwrap(), original);
    }
}
