//! Non-actuating carrier for #1297 Full. No GPU library is linked into sml-core.
//! Only the separate study runner may dispatch. A reply is opaque until checked
//! against both the actual CPU route and the 256 bits before Delta-KV.
use super::{
    describe, run_semantic_recurrent, term, winner, Arm, Bank, Decision, Encoding, HaltingPolicy,
    Inference, Mode, MorDecision, PositLoop, Result, Routed, Session, Source, Vector, DENSE_BYTES,
    STAGES,
};
use crate::{posit::ROWS, semantic::SemanticRewriter, PageId};

pub const QUERY_BYTES: usize = 96;
pub const REPLY_BYTES: usize = 40;
pub const WGSL: &str = include_str!("full.wgsl");

/// Two canonical dense anchors and one sparse bank. Offsets point to the first
/// word of each member's sorted (term, vote) pairs, plus one final sentinel.
pub fn weights(model: &Inference, bank: &Bank) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut anchors = Vec::with_capacity(2 * DENSE_BYTES);
    for a in &model.candidates.as_ref().ok_or("missing anchors")?.0 {
        anchors.extend(a.checkpoint(DENSE_BYTES).map_err(|_| "anchor")?);
    }
    let entries: usize = bank.members.iter().map(|m| m.weights.0.len()).sum();
    let words = bank.count() + 1 + 2 * entries;
    if !STAGES.contains(&bank.count()) || words > (128 << 20) / 4 {
        return Err("unsupported device bank");
    }
    let mut table = Vec::with_capacity(4 * words);
    let mut at = (bank.count() + 1) as u32;
    for member in &bank.members {
        table.extend(at.to_le_bytes());
        at += 2 * member.weights.0.len() as u32;
    }
    table.extend(at.to_le_bytes());
    for member in &bank.members {
        for &(key, row) in &member.weights.0 {
            table.extend(u32::from(key).to_le_bytes());
            table.extend(row);
        }
    }
    Ok((anchors, table))
}

pub struct Query<'a> {
    model: &'a Inference,
    encoding: Encoding,
    session: Session<'a>,
    input: Vector,
    page: u32,
    units: Vec<PageId>,
    tag: [u8; 8],
}

impl<'a> Query<'a> {
    /// Stage native MOR and SBG once to form a batch of pre-POSIT queries.
    pub fn new(
        model: &'a Inference,
        bank: &'a Bank,
        p: &str,
        h: &str,
        serial: u32,
        slot: u32,
    ) -> Result<Self> {
        if serial == 0 || !STAGES.contains(&bank.count()) {
            return Err("dispatch identity");
        }
        let encoding = Encoding::from_text(p, h)?;
        let (x, keys) = describe(p, h, &encoding);
        let mut experts = model.template.experts().clone();
        let step = experts
            .rewrite(&encoding.state(), 1)
            .map_err(|_| "native route")?;
        let mut input = [0; 32];
        for (bytes, word) in input.chunks_exact_mut(8).zip(step.state.value.words()) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
        let [page] = experts.cycles()[0].selected.as_slice() else {
            return Err("expected one anchor");
        };
        let page = page.0;
        if page > 1 {
            return Err("anchor bounds");
        }
        let units = bank.route(page as usize, &keys, bank.count())?;
        if units.len() > 4 {
            return Err("expert count");
        }
        let session = Session {
            anchors: model.candidates.as_ref().ok_or("missing anchors")?,
            bank,
            x,
            keys,
            limit: bank.count(),
            arm: Arm::Full,
            admitted: None,
        };
        let mut tag = [0; 8];
        tag[..4].copy_from_slice(&serial.to_le_bytes());
        tag[4..].copy_from_slice(&slot.to_le_bytes());
        Ok(Self {
            model,
            encoding,
            session,
            input,
            page,
            units,
            tag,
        })
    }

    pub fn encode(&self) -> [u8; QUERY_BYTES] {
        let mut bytes = [0; QUERY_BYTES];
        bytes[..8].copy_from_slice(&self.tag);
        bytes[8..12].copy_from_slice(&self.page.to_le_bytes());
        bytes[12..16].copy_from_slice(&(self.units.len() as u32).to_le_bytes());
        for (slot, unit) in bytes[16..32].chunks_exact_mut(4).zip(&self.units) {
            slot.copy_from_slice(&unit.0.to_le_bytes());
        }
        for (i, slot) in bytes[32..64].chunks_exact_mut(4).enumerate() {
            slot.copy_from_slice(&u32::from(term(&self.session.x, i)).to_le_bytes());
        }
        bytes[64..].copy_from_slice(&self.input);
        bytes
    }

    /// Replay the same native prefix and inject the device vector at the
    /// existing PositLoop hook. The replay cost is charged to the GPU path.
    pub fn readback(&self, bytes: &[u8]) -> Result<Observation> {
        if bytes.len() != REPLY_BYTES || bytes[..8] != self.tag {
            return Err("stale, reordered or truncated reply");
        }
        let value: Vector = bytes[8..].try_into().map_err(|_| "reply width")?;
        let device = Reply { query: self, value };
        let mut k = PositLoop::new(self.model.template.clone(), &device, Mode::Apply)
            .map_err(|_| "binding")?;
        let end = run_semantic_recurrent(
            self.encoding.state(),
            &mut k,
            HaltingPolicy {
                min_depth: 1,
                max_depth: 1,
                stable_hamming_threshold: 0,
            },
        )
        .map_err(|_| "native recurrence")?;
        let byte = |i: usize| ((end.state.value.words()[i / 8] >> (8 * (i % 8))) & 255) as u16;
        let mut scores = [0u16; 3];
        for (c, score) in scores.iter_mut().enumerate() {
            let base: u16 = (0..5).map(|g| byte(3 * g + c)).sum();
            let extra = byte(15 + 2 * c) + 256 * byte(16 + 2 * c);
            // Eight averages of bytes summed then divided by four. Refuse
            // malformed device data before adding the five anchor votes.
            if extra > 8 * 255 / 4 {
                return Err("invalid device contribution");
            }
            *score = base + extra;
        }
        Ok(Observation {
            class: winner(scores) as u8,
            value,
            tag: self.tag,
        })
    }

    // Independent CPU evaluation, only used for post-timing verification.
    fn oracle(&self) -> Result<Vector> {
        let anchor = self.session.anchors.0[self.page as usize]
            .evaluate(self.input, ROWS as usize)
            .map_err(|_| "anchor evaluation")?;
        self.session.aggregate(anchor, &self.units)
    }

    pub fn verify(&self, observation: Observation, native: &Decision) -> Result<Decision> {
        if self.tag != observation.tag
            || self.page != native.page
            || self.units != native.units
            || observation.class != native.class
            || observation.value != self.oracle()?
        {
            return Err("device reply differs from native Full");
        }
        Ok(Decision {
            class: observation.class,
            page: self.page,
            units: self.units.clone(),
        })
    }
}

pub struct Observation {
    class: u8,
    value: Vector,
    tag: [u8; 8],
}

struct Reply<'a> {
    query: &'a Query<'a>,
    value: Vector,
}
impl Source for Reply<'_> {
    type Receipt = Routed;
    type Error = &'static str;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<Routed> {
        let q = self.query;
        if decision.selected_experts != [PageId(q.page)] || input != q.input {
            return Err("request changed during dispatch");
        }
        Ok(Routed {
            page: q.page,
            value: self.value,
            selected: q.units.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        learning::hash::Digest,
        posit::{
            nli::progressive::{Member, Sparse},
            Posit256,
        },
    };

    #[test]
    fn native_full_replay_rejects_bad_route_stale_slot_and_one_changed_bit() {
        let anchor = || Posit256::restore(&vec![0; DENSE_BYTES], DENSE_BYTES).unwrap();
        let model = Inference::new([0; 16], Some([anchor(), anchor()])).unwrap();
        let (p, h) = ("The crane lifts the crate", "The crate lifts the crane");
        let (x, _) = describe(p, h, &Encoding::from_text(p, h).unwrap());
        let members = (0..64)
            .map(|_| Member {
                support: 32,
                dense: Digest::ZERO,
                weights: Sparse(
                    (0..8)
                        .map(|lane| (term(&x, lane), [0, 0, 255, 41]))
                        .collect(),
                ),
            })
            .collect();
        let mut bank = Bank {
            members,
            index: Default::default(),
            pin: Digest::ZERO,
            revision: Digest::ZERO,
        };
        bank.index[0].insert("p:crane".into(), 6);
        let (a, t) = weights(&model, &bank).unwrap();
        assert_eq!(a.len(), 2 * DENSE_BYTES);
        let word = |i: usize| u32::from_le_bytes(t[4 * i..4 * i + 4].try_into().unwrap()) as usize;
        assert_eq!(word(0), 65);
        assert_eq!(word(64) * 4, t.len());
        let mut cpu = model
            .predict_progressive(p, h, &bank, 64, Arm::Full)
            .unwrap();
        assert_eq!(cpu.class, 2);
        let q = Query::new(&model, &bank, p, h, 1, 7).unwrap();
        let request = q.encode();
        assert_eq!(request[12], 1);
        assert_eq!(request[16], 6);
        for lane in 0..8 {
            let i = word(6) + 2 * lane;
            assert_eq!(t[4 * i..4 * i + 4], request[32 + lane * 4..36 + lane * 4]);
            assert_eq!(t[4 * i + 4..4 * i + 8], [0, 0, 255, 41]);
        }
        let mut answer = [q.tag.as_slice(), &q.oracle().unwrap()].concat();
        assert_eq!(
            q.verify(q.readback(&answer).unwrap(), &cpu).unwrap().class,
            2
        );
        assert!(q.readback(&answer[..39]).is_err());
        let mut malformed = answer.clone();
        malformed[8..].fill(0xff);
        assert!(q.readback(&malformed).is_err());
        for c in 0..3 {
            let mut oversized = answer.clone();
            let at = 8 + 15 + 2 * c;
            oversized[at..at + 2].copy_from_slice(&511u16.to_le_bytes());
            assert!(q.readback(&oversized).is_err());
        }
        answer[0] ^= 1;
        assert!(q.readback(&answer).is_err());
        answer[0] ^= 1;
        answer[4] ^= 1;
        assert!(q.readback(&answer).is_err());
        answer[4] ^= 1;
        answer[38] ^= 1;
        assert!(q.verify(q.readback(&answer).unwrap(), &cpu).is_err());
        answer[38] ^= 1;
        cpu.units.clear();
        assert!(q.verify(q.readback(&answer).unwrap(), &cpu).is_err());
    }
}
