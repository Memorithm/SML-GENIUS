//! Three-way textual inference probe on the native 256-bit SBG cycle.
//! No target, domain ID, expected route or corpus identity enters inference.
//! The low 120 bits are five groups of three integer votes. Delta-KV owns bit 254.
//! This is an experimental classification head, not a language generator.
use super::{
    coupled::{Mode, PositLoop, Receipt, Source},
    Posit256, Vector, ROWS,
};
use crate::{
    anf_local::{LocalAnfGate, LocalAnfNetwork, LocalAnfRewriter},
    delta_kv::DeltaKvMemory,
    delta_kv_dynamic::DeltaKvDynamicRekeyKernel,
    delta_kv_recurrent::DeltaKvRecurrentPolicy,
    delta_kv_semantic::{DeltaKvSemanticProjectionPolicy, DeltaKvSemanticProjector},
    mor::{MixtureOfRouters, MorDecision, MorPolicy, PreviousRoute, RouterId},
    mor_registry::{MorRegistryPolicy, MorRouterRegistry, RouterSpecialization},
    pascal_vector_projection::Pvp6PopulationProfile,
    pvp6_executor::{Pvp6Bank, Pvp6Gate},
    pvp6_sbg::{SbgAnfPlan, SbgCoordinate, SbgField},
    pvp6_sbg_atlas::{SbgExpertAtlas, SbgExpertWork},
    pvp6_sbg_coupled::CoupledSbgLoop,
    pvp6_sbg_expert_loop::RoutedExpertSemantic,
    pvp6_sbg_experts::SbgAnfExpert,
    pvp6_sbg_routing::{RoutedSemantic, SbgRoutingContext},
    semantic::{
        run_semantic_recurrent, SemanticBitField, SemanticExpertSignature, SemanticMorBridge,
        SemanticMorTopK, SemanticRouterSignature, SemanticState,
    },
    HaltingPolicy, PageId,
};
use std::collections::BTreeSet;

type Model = CoupledSbgLoop<LocalAnfRewriter<256>, 256, 64, 8>;
type State = SemanticState<256>;
use super::DENSE_BYTES;
use crate::learning::hash::Digest;
pub const BASE_BYTES: usize = 16;
pub const TRIAL_BYTES: usize = BASE_BYTES + 2 * DENSE_BYTES;

/// A separately pinned 16-byte reference or a full, independently pinned trial.
/// The loader is deliberately disjoint from the 25,000-slot store.
pub fn restore(bytes: &[u8], expected: Digest) -> Result<Inference, &'static str> {
    if !matches!(bytes.len(), BASE_BYTES | TRIAL_BYTES)
        || expected == Digest::ZERO
        || Digest::of(bytes) != expected
    {
        return Err("unbound experimental checkpoint");
    }
    let baseline = bytes[..BASE_BYTES].try_into().map_err(|_| "reference")?;
    let candidates = if bytes.len() == BASE_BYTES {
        None
    } else {
        let (a, b) = bytes[BASE_BYTES..].split_at(DENSE_BYTES);
        if a == b {
            return Err("duplicate candidates");
        }
        let decode = |s: &[u8]| Posit256::restore(s, DENSE_BYTES).map_err(|_| "POSIT checkpoint");
        Some([decode(a)?, decode(b)?])
    };
    Inference::new(baseline, candidates)
}

pub const OFFSETS: [usize; 10] = [120, 136, 152, 154, 170, 186, 202, 218, 226, 234];

/// Ten categorical observations. Training and inference share this exact encoder.
pub struct Encoding {
    fields: [usize; 10],
    neg: [bool; 2],
    french: bool,
}
fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}
fn flag(words: &[String], lex: &[&str]) -> bool {
    words.iter().any(|w| lex.contains(&w.as_str()))
}
fn polarity(words: &[String]) -> bool {
    flag(
        words,
        &[
            "no", "not", "never", "none", "nothing", "nobody", "neither", "without", "cannot",
            "pas", "aucun", "aucune", "jamais", "rien", "personne", "sans", "ni",
        ],
    ) || words.windows(2).any(|p| p[0].ends_with('n') && p[1] == "t")
}
fn quantifier(words: &[String]) -> usize {
    let absolute = flag(
        words,
        &[
            "every",
            "everyone",
            "always",
            "all",
            "only",
            "each",
            "tout",
            "toute",
            "seulement",
            "toujours",
            "chaque",
            "tous",
            "toutes",
        ],
    );
    let partial = flag(
        words,
        &[
            "some",
            "sometimes",
            "many",
            "several",
            "few",
            "often",
            "des",
            "parfois",
            "souvent",
            "quelques",
            "plusieurs",
            "beaucoup",
        ],
    );
    let modal = flag(
        words,
        &[
            "might", "could", "would", "must", "should", "may", "can", "peut", "pourrait", "doit",
            "devrait", "possible",
        ],
    );
    absolute as usize + 2 * partial as usize + 4 * modal as usize
}
fn bucket(n: usize, d: usize, bins: usize) -> usize {
    (n * bins / d.max(1)).min(bins - 1)
}

impl Encoding {
    pub fn from_text(premise: &str, hypothesis: &str) -> Result<Self, &'static str> {
        if premise.len() > 8192 || hypothesis.len() > 8192 || hypothesis.trim().is_empty() {
            return Err("invalid text width");
        }
        let p = tokens(premise);
        let h = tokens(hypothesis);
        let vocab: BTreeSet<_> = p.iter().collect();
        let pairs: BTreeSet<_> = p.windows(2).collect();
        let common = h.iter().filter(|w| vocab.contains(*w)).count();
        let shared = h.windows(2).filter(|x| pairs.contains(x)).count();
        let neg = [polarity(&p), polarity(&h)];
        let numeric = h
            .iter()
            .any(|w| w.bytes().any(|b| b.is_ascii_digit()) && !vocab.contains(w));
        let fr = [
            "le", "la", "les", "de", "des", "une", "du", "est", "et", "il", "elle", "en", "un",
            "qui", "que", "dans", "sur", "pour", "au", "aux", "pas", "à", "ce", "je", "ne",
        ];
        let en = [
            "the", "a", "an", "is", "are", "of", "and", "it", "he", "she", "to", "in", "on", "for",
            "at", "this", "that", "not", "was", "have", "has", "i",
        ];
        let count = |list: &[&str]| {
            p.iter()
                .chain(&h)
                .filter(|t| list.contains(&t.as_str()))
                .count()
        };
        let french = count(&fr) > count(&en)
            || (count(&fr) == count(&en) && (!premise.is_ascii() || !hypothesis.is_ascii()));
        let mut stems = BTreeSet::new();
        let stem = |s: &String| s.chars().take(4).collect::<String>();
        stems.extend(p.iter().filter(|t| t.len() > 3).map(stem));
        let content = h
            .iter()
            .filter(|w| w.len() > 3)
            .map(stem)
            .collect::<Vec<_>>();
        let matches = content.iter().filter(|t| stems.contains(*t)).count();
        let extra = flag(
            &h,
            &[
                "because", "since", "before", "after", "first", "last", "more", "most", "less",
                "better", "avant", "après", "parce", "car", "plus", "moins", "depuis", "premier",
                "dernier",
            ],
        );
        let fields = [
            bucket(common, h.len(), 16),
            (h.len() - common).min(15),
            usize::from(neg[0] != neg[1]),
            neg[0] as usize + 2 * neg[1] as usize + 4 * numeric as usize + 8 * extra as usize,
            (p.len() / 3).min(15),
            h.len().min(15),
            bucket(matches, content.len(), 16),
            bucket(shared, h.len().saturating_sub(1), 8),
            quantifier(&p),
            quantifier(&h),
        ];
        Ok(Self {
            fields,
            neg,
            french,
        })
    }
    pub fn pairs(&self) -> [(usize, usize); 5] {
        std::array::from_fn(|i| {
            (
                OFFSETS[2 * i] + self.fields[2 * i],
                OFFSETS[2 * i + 1] + self.fields[2 * i + 1],
            )
        })
    }
    pub fn overlap(&self) -> usize {
        self.fields[0]
    }
    fn state(&self) -> State {
        let mut s = State::zeroed().expect("fixed SBG width");
        for (i, &f) in self.fields.iter().enumerate() {
            // The native PVP page derives equality and inequality in 152/153.
            if i != 2 {
                s.value.set(OFFSETS[i] + f, true).unwrap();
            }
        }
        for (i, v) in [self.neg[0], !self.neg[0], self.neg[1]]
            .into_iter()
            .enumerate()
        {
            s.value.set(245 + i, v).unwrap();
        }
        for bit in 0..4 {
            s.value
                .set(248 + bit, (self.overlap() >> bit) & 1 == 1)
                .unwrap();
        }
        if self.french {
            s.routing = SemanticBitField::ones().unwrap();
        }
        s
    }
}

struct Candidates([Posit256; 2]);
#[derive(Clone)]
struct TrialReceipt {
    page: u32,
    value: Vector,
    terms: usize,
}
impl Receipt for TrialReceipt {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)> {
        std::iter::once((self.page, self.value))
    }
}
impl Source for Candidates {
    type Error = &'static str;
    type Receipt = TrialReceipt;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<TrialReceipt, Self::Error> {
        let [page] = decision.selected_experts.as_slice() else {
            return Err("expected one route");
        };
        let model = self.0.get(page.0 as usize).ok_or("unknown route")?;
        let n = input.iter().map(|b| b.count_ones() as usize).sum::<usize>();
        let value = model
            .evaluate(input, ROWS as usize)
            .map_err(|_| "POSIT evaluation")?;
        Ok(TrialReceipt {
            page: page.0,
            value,
            terms: 1 + n * (n + 1) / 2,
        })
    }
}

/// Fresh recurrent state per premise. Explicitly experimental, with no store writer.
pub struct Inference {
    pub(crate) reference: [u8; 16],
    template: Model,
    candidates: Option<Candidates>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Prediction {
    pub class: u8,
    pub page: u32,
    pub terms: usize,
    pub scores: [u16; 3],
}
impl Inference {
    pub(crate) fn has_anchors(&self) -> bool {
        self.candidates.is_some()
    }

    /// The reference is learned on the same TRAIN pairs and has no G25 weights.
    pub fn new(
        reference: [u8; 16],
        candidates: Option<[Posit256; 2]>,
    ) -> Result<Self, &'static str> {
        if reference.iter().any(|&v| v > 2) {
            return Err("invalid baseline class");
        }
        Ok(Self {
            reference,
            template: network(reference),
            candidates: candidates.map(Candidates),
        })
    }

    /// The reference, observation and application share exactly the same readout.
    pub fn predict(
        &self,
        p: &str,
        h: &str,
        mode: Option<Mode>,
    ) -> Result<Prediction, &'static str> {
        let state = Encoding::from_text(p, h)?.state();
        let policy = HaltingPolicy {
            min_depth: 1,
            max_depth: 1,
            stable_hamming_threshold: 0,
        };
        let model = self.template.clone();
        let (end, page, terms) = if let Some(mode) = mode {
            let mut k = PositLoop::new(
                model,
                self.candidates.as_ref().ok_or("missing candidates")?,
                mode,
            )
            .map_err(|_| "binding")?;
            let end =
                run_semantic_recurrent(state, &mut k, policy).map_err(|_| "POSIT recurrence")?;
            let r = k.last().ok_or("absent POSIT receipt")?;
            (end.state, r.page, r.terms)
        } else {
            let mut k = model;
            let end = run_semantic_recurrent(state, &mut k, policy)
                .map_err(|_| "reference recurrence")?;
            (end.state, k.cycles()[0].selected[0].0, 0)
        };
        let scores = std::array::from_fn(|class| {
            (0..5)
                .map(|g| {
                    let byte = 3 * g + class;
                    ((end.value.words()[byte / 8] >> (8 * (byte % 8))) & 255) as u16
                })
                .sum()
        });
        let class = (0..3).max_by_key(|&i| (scores[i], 3 - i)).unwrap() as u8;
        Ok(Prediction {
            class,
            page,
            terms,
            scores,
        })
    }
}
// All wiring constants are local to the fixed, two-page NLI head.
fn network(reference: [u8; 16]) -> Model {
    const HIGH: u32 = 1;
    let identity = |i| LocalAnfGate::new(vec![i], vec![2], 256).unwrap();
    let mut gates: Vec<_> = (0..255).map(identity).collect();
    for class in 0..3 {
        let table = reference.map(|c| c as usize == class);
        gates[8 * class] =
            LocalAnfGate::from_truth_table(vec![248, 249, 250, 251], &table, 256).unwrap();
    }
    let network = LocalAnfNetwork::new(255, gates, identity(0)).unwrap();
    let registry = MorRouterRegistry::new(
        vec![RouterSpecialization {
            router_id: RouterId(0),
            experts: vec![PageId(0), PageId(HIGH)],
        }],
        MorRegistryPolicy {
            expert_count: 2,
            max_routers: 1,
            max_edges: 2,
            max_fanout: 2,
            require_full_coverage: true,
        },
    )
    .unwrap();
    let bridge = SemanticMorBridge::new(
        vec![SemanticRouterSignature {
            router_id: RouterId(0),
            signature: SemanticBitField::from_set_indices(&(0..128).collect::<Vec<_>>()).unwrap(),
        }],
        vec![
            SemanticExpertSignature {
                page_id: PageId(0),
                signature: SemanticBitField::zeroed().unwrap(),
            },
            SemanticExpertSignature {
                page_id: PageId(HIGH),
                signature: SemanticBitField::ones().unwrap(),
            },
        ],
        SemanticMorTopK::One,
    )
    .unwrap();
    let engine = MixtureOfRouters::new(MorPolicy::default()).unwrap();
    let seed = State::zeroed().unwrap();
    let route = bridge
        .route(&seed, &registry, &engine, &[], &PreviousRoute::default())
        .unwrap()
        .decision;
    let context = SbgRoutingContext {
        bridge,
        registry,
        engine,
        runtime_hints: vec![],
    };
    let routed = RoutedSemantic::new(LocalAnfRewriter::new(network).unwrap(), context, 1).unwrap();
    // Two ANF outputs: (!negative_p XOR negative_h), (negative_p XOR negative_h).
    let page = |id| {
        let v = |bit| SbgCoordinate {
            field: SbgField::Value,
            bit,
        };
        let plan =
            SbgAnfPlan::new(vec![(245..251).map(v).collect()], vec![v(152), v(153)]).unwrap();
        let bank = Pvp6Bank::new(vec![
            Pvp6Gate::from_monomials(&[2, 4]).unwrap(),
            Pvp6Gate::from_monomials(&[1, 4]).unwrap(),
        ])
        .unwrap();
        SbgAnfExpert::new(PageId(id), bank, plan, Pvp6PopulationProfile::AffineUniform).unwrap()
    };
    let atlas = SbgExpertAtlas::new(vec![page(0), page(HIGH)], 2).unwrap();
    let experts = RoutedExpertSemantic::new(
        routed,
        atlas,
        SbgExpertWork {
            pages: 1,
            gate_queries: 2,
            retained_words: 2,
        },
    )
    .unwrap();
    let projector = DeltaKvSemanticProjector::new(
        DeltaKvSemanticProjectionPolicy {
            semantic_weight: 1,
            mor_weight: 32,
        },
        17,
    )
    .unwrap();
    // No answer, training record or previous premise is installed in memory.
    let memory = DeltaKvMemory::new(8, 1).unwrap();
    let memory = DeltaKvDynamicRekeyKernel::new(
        memory,
        projector,
        route,
        None,
        vec![254],
        DeltaKvRecurrentPolicy::default(),
    )
    .unwrap();
    CoupledSbgLoop::new(experts, memory).unwrap()
}
pub mod progressive;

/// Experimental native NLI bridge, disabled by default.
pub mod semantic_r2;
