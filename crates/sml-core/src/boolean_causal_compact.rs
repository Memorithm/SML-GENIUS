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
        let bitmap_len = width.div_ceil(8);
        let mut seen = [false; MAX_STATE_BITS];
        let mut effects = Vec::with_capacity(count);
        for _ in 0..count {
            let source = usize::from(r.byte()?);
            if source >= width || seen[source] {
                return Err(CompactError::Source);
            }
            seen[source] = true;
            let mut steps = Vec::with_capacity(horizon);
            while steps.len() < horizon {
                let (run, tag) = if adaptive {
                    let tag = r.byte()?;
                    if tag > 7 {
                        return Err(CompactError::Encoding);
                    }
                    if tag & 4 != 0 {
                        let run = r.u16()?;
                        if run < 2 {
                            return Err(CompactError::Encoding);
                        }
                        (run, tag & 3)
                    } else {
                        (1, tag)
                    }
                } else {
                    (r.u16()?, r.byte()?)
                };
                if run == 0 || run > horizon - steps.len() {
                    return Err(CompactError::Encoding);
                }
                let changed: Vec<usize> = match tag {
                    0 | 1 => {
                        let n = usize::from(r.byte()?);
                        r.take(n)?.iter().map(|&i| usize::from(i)).collect()
                    }
                    2 | 3 => {
                        let bitmap = r.take(bitmap_len)?;
                        if width % 8 != 0 && bitmap[bitmap_len - 1] >> (width % 8) != 0 {
                            return Err(CompactError::Encoding);
                        }
                        (0..width)
                            .filter(|&i| bitmap[i / 8] & (1 << (i % 8)) != 0)
                            .collect()
                    }
                    _ => return Err(CompactError::Encoding),
                };
                if !valid_coordinates(&changed, width) {
                    return Err(CompactError::Step);
                }
                for _ in 0..run {
                    steps.push(StepEffect {
                        depth: steps.len() + 1,
                        changed: changed.clone(),
                        readout_changed: tag & 1 != 0,
                    });
                }
            }
            effects.push(SourceEffect { source, steps });
        }
        if r.at != bytes.len() {
            return Err(CompactError::Encoding);
        }
        Ok(InterventionReport {
            width,
            horizon,
            gate_evaluations,
            effects,
        })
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
