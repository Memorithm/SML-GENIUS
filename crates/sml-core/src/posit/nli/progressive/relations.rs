//! Optional native MOR selection and directed relation readout. Both candidate
//! lists and all votes are computed in every matched arm, before Delta-KV.
use super::{
    describe, run_semantic_recurrent, winner, Arm, Bank, Digest, Encoding, Features, HaltingPolicy,
    Inference, Mode, MorDecision, PageId, PositLoop, Receipt, Result, Session, Source, Vector,
};
use crate::tutor::posit_nli::relations::{Coach, Policy};
pub(crate) mod syntax;
use syntax::{evidence, Evidence};

impl Bank {
    pub(crate) fn generation(&self) -> Digest {
        self.pin
    }
    pub(crate) fn support(&self, id: usize) -> usize {
        self.members[id].support as usize
    }
    pub(crate) fn observe_contexts(
        &self,
        lang: usize,
        p: &str,
        h: &str,
        mut visit: impl FnMut(usize),
    ) -> Result<(Features, Evidence)> {
        let e = Encoding::from_text(p, h)?;
        let (x, keys) = describe(p, h, &e);
        for key in keys {
            if let Some(&id) = self.index[lang].get(&key) {
                visit(id);
            }
        }
        Ok((x, evidence(p, h, &e)))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Observe,
    Selection,
    Relations,
    Joint,
    Conservative,
}

#[derive(Clone)]
struct Routed {
    page: u32,
    value: Vector,
    original: Vec<PageId>,
    learned: Vec<PageId>,
    switched: bool,
    applied: bool,
}
impl Receipt for Routed {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)> {
        std::iter::once((self.page, self.value))
    }
}
struct Trial<'a> {
    session: Session<'a>,
    policy: &'a Policy,
    evidence: Evidence,
    variant: Variant,
}
impl Source for Trial<'_> {
    type Error = &'static str;
    type Receipt = Routed;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<Routed> {
        let s = &self.session;
        let prior = s.anchors.evaluate(decision, input)?;
        let lang = prior.page as usize;
        let original = s.bank.route(lang, &s.keys, s.limit)?;
        let learned = s.bank.route_with(lang, &s.keys, s.limit, |id, base| {
            self.policy.rank(id, self.evidence.family, base)
        })?;
        if original.len() != learned.len() {
            return Err("selection work drift");
        }
        let old = std::hint::black_box(s.aggregate(prior.value, &original)?);
        let tuned = std::hint::black_box(s.aggregate(prior.value, &learned)?);
        let mut support = std::hint::black_box(self.policy.scores(&self.evidence.features));
        if let Some(label) = self.evidence.direct {
            // Only a supported directed clause can bypass the statistical
            // score. The maximum possible old sum is 5*255+8*255/4.
            support = [0; 3];
            support[usize::from(label)] = 2048;
        }
        let (switched, applied) = match self.variant {
            Variant::Observe => (false, false),
            Variant::Selection => (true, false),
            Variant::Relations => (false, true),
            Variant::Joint => (true, true),
            Variant::Conservative => {
                let use_direct = self.evidence.direct.is_some() && !learned.is_empty();
                (use_direct, use_direct)
            }
        };
        let mut value = if switched { tuned } else { old };
        for (c, v) in support.into_iter().enumerate() {
            value[21 + 2 * c..23 + 2 * c]
                .copy_from_slice(&if applied { v } else { 0 }.to_le_bytes());
        }
        Ok(Routed {
            page: prior.page,
            value,
            original,
            learned,
            switched,
            applied,
        })
    }
}
pub struct Answer {
    pub class: u8,
    pub page: u32,
    pub original: Vec<PageId>,
    pub learned: Vec<PageId>,
    pub switched: bool,
    pub applied: bool,
    pub direct: Option<u8>,
}
impl Inference {
    pub fn relation_tutor<'a>(&self, bank: &'a Bank) -> Result<Coach<'a>> {
        if self.candidates.is_none() {
            return Err("missing anchors");
        }
        Coach::new(bank)
    }
    pub fn predict_relations(
        &self,
        p: &str,
        h: &str,
        bank: &Bank,
        policy: &Policy,
        variant: Variant,
    ) -> Result<Answer> {
        if !policy.matches(bank) {
            return Err("wrong generation");
        }
        let e = Encoding::from_text(p, h)?;
        let (x, keys) = describe(p, h, &e);
        let trial = Trial {
            session: Session {
                anchors: self.candidates.as_ref().ok_or("missing anchors")?,
                bank,
                limit: bank.count(),
                keys,
                x,
                arm: Arm::Full,
            },
            policy,
            evidence: evidence(p, h, &e),
            variant,
        };
        let mut k =
            PositLoop::new(self.template.clone(), &trial, Mode::Apply).map_err(|_| "binding")?;
        let end = run_semantic_recurrent(
            e.state(),
            &mut k,
            HaltingPolicy {
                min_depth: 1,
                max_depth: 1,
                stable_hamming_threshold: 0,
            },
        )
        .map_err(|_| "recurrence")?;
        let r = k.last().ok_or("no receipt")?;
        let byte = |i: usize| ((end.state.value.words()[i / 8] >> (8 * (i % 8))) & 255) as u16;
        let pair = |i: usize| byte(i) + 256 * byte(i + 1);
        let scores = std::array::from_fn(|c| {
            (0..5).map(|g| byte(g * 3 + c)).sum::<u16>() + pair(15 + 2 * c) + pair(21 + 2 * c)
        });
        Ok(Answer {
            class: winner(scores) as u8,
            page: r.page,
            original: r.original.clone(),
            learned: r.learned.clone(),
            switched: r.switched,
            applied: r.applied,
            direct: trial.evidence.direct,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{term, Member, Sparse};
    use super::*;
    use crate::posit::{Posit256, DENSE_BYTES};
    use crate::tutor::posit_nli::relations::fixture;
    #[test]
    fn matched_native_readout_and_generation_binding() {
        let prior = || Posit256::restore(&vec![0; DENSE_BYTES], DENSE_BYTES).unwrap();
        let model = Inference::new([0; 16], Some([prior(), prior()])).unwrap();
        let p = "The crane lifted the load near the tower";
        let h = "The load lifted the crane";
        let (x, _) = describe(p, h, &Encoding::from_text(p, h).unwrap());
        let mut b = Bank {
            revision: Digest::of(b"plan"),
            pin: Digest::of(b"weights"),
            index: Default::default(),
            members: (0..25000)
                .map(|_| Member {
                    support: 50,
                    dense: Digest::of(b"mock"),
                    weights: Sparse(vec![]),
                })
                .collect(),
        };
        for (i, key) in ["h:load", "h:crane", "h:lifted", "h:the load", "p:tower"]
            .iter()
            .enumerate()
        {
            b.index[0].insert((*key).into(), 2 * i);
        }
        b.members[8].weights = Sparse((0..8).map(|i| (term(&x, i), [0, 0, 255, 50])).collect());
        let data = fixture(&b, 8);
        let pin = Digest::of(&data);
        assert!(Policy::restore(&b, &data, Digest::ZERO).is_err());
        let coach = Policy::restore(&b, &data, pin).unwrap();
        let run = |v| model.predict_relations(p, h, &b, &coach, v).unwrap();
        let baseline = run(Variant::Observe);
        assert!(!baseline.original.contains(&PageId(8)));
        assert!(baseline.learned.contains(&PageId(8)));
        assert_eq!(baseline.class, 0);
        assert_eq!(run(Variant::Selection).class, 2);
        assert_eq!(run(Variant::Conservative).class, 1);
        assert_eq!(run(Variant::Joint).class, 1);
        assert_eq!(
            model
                .predict_progressive(p, h, &b, 25000, Arm::Full)
                .unwrap()
                .class,
            0
        );
        assert!(model.relation_tutor(&b).unwrap().freeze().is_err());
        b.pin = Digest::of(b"other");
        assert!(Policy::restore(&b, &data, pin).is_err());
        assert!(model
            .predict_relations(p, h, &b, &coach, Variant::Joint)
            .is_err());
    }
}
