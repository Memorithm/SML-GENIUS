//! ANF-04. Protect the action even if no contextual split is useful.
//! TRAIN is pinned. Inference returns search priorities, never proofs.
use super::gates::{project, select, ALPHA, MAX_GATES};
use super::routing::{
    address, conclusion, conclusion_rows, context, legacy, prepare, FEATURES, TAILS,
};
use serde::{Deserialize, Serialize};
use sml_core::{
    anf_sparse_readout::{CompiledSparseBinaryReadout, SparseBinaryReadout},
    elastic_ngram_paged_sha::{hex, sha256},
};
use std::collections::BTreeMap;

pub const TRAIN: &str = "da030ec9208afc45cbe0ce79b85391609e86435bfe1191c0ddcff8b6fda26e4b";
pub const ARMS: [&str; 10] = [
    "static",
    "fixed03",
    "linear03",
    "blind03",
    "learned03",
    "fixed",
    "linear",
    "blind",
    "conclusion",
    "learned",
];
const GOAL: usize = ARMS.len() - 2;
const ACTIONS: usize = TAILS.len();
const ID_BITS: usize = 3;
const ID_MASK: u8 = (1 << ID_BITS) - 1;
const WIDTH: usize = MAX_GATES - ID_BITS;
const MAX_NODES: usize = (2 << WIDTH) - 1;
const LEGACY: [u64; 8] = [1088, 1040, 2112, 1032, 66, 32768, 576, 16384];

fn action(x: u64) -> Result<usize, String> {
    let a = x & ((1 << ACTIONS) - 1);
    if x >= 1 << 16 || !a.is_power_of_two() {
        return Err("expected exactly one action in a 16-bit signature".into());
    }
    Ok(a.trailing_zeros() as usize)
}

// One-hot to binary by XOR, followed by pure context products. Check
// factorization for the entire domain, then keep only the valid SBG cells.
fn routes(masks: &[u64]) -> Result<Vec<u8>, String> {
    if masks.len() > WIDTH || masks.iter().any(|m| *m == 0 || m & !0xffc0 != 0) {
        return Err("invalid context mask".into());
    }
    let mut terms: Vec<Vec<u16>> = (0..ID_BITS)
        .map(|bit| {
            (0..ACTIONS)
                .filter(|a| a & (1 << bit) != 0)
                .map(|a| 1 << a)
                .collect()
        })
        .collect();
    terms.extend(masks.iter().map(|m| vec![*m as u16]));
    let raw = project(&terms)?;
    let mut valid = Vec::with_capacity(FEATURES * ACTIONS);
    for s in 0..FEATURES {
        let c = raw[address(s, 0) as usize] & !ID_MASK;
        for a in 0..ACTIONS {
            let code = raw[address(s, a) as usize];
            if code != c | a as u8 {
                return Err("action and context are not factored".into());
            }
            valid.push(code);
        }
    }
    Ok(valid)
}

struct Bank {
    masks: Vec<u64>,
    routes: Vec<u8>,
    counts: Vec<SparseBinaryReadout>,
    tries: Vec<CompiledSparseBinaryReadout>,
}

impl Bank {
    fn fit(rows: &[(u64, bool)], degree: u8) -> Result<Self, String> {
        let mut totals = [[0; 2]; ACTIONS];
        let mut grouped = BTreeMap::<u64, [u32; 2]>::new();
        for &(x, y) in rows {
            totals[action(x)?][usize::from(y)] += 1;
            grouped.entry(x).or_default()[usize::from(y)] += 1;
        }
        let masks = if degree == 0 {
            (ACTIONS..ACTIONS + WIDTH).map(|i| 1 << i).collect()
        } else {
            select(&grouped, &totals, degree, ACTIONS as u8, WIDTH)
        };
        let routes = routes(&masks)?;
        let mut bins = [const { (Vec::new(), Vec::new()) }; ACTIONS];
        for &(x, y) in rows {
            let code = routes[(x as usize >> ACTIONS) * ACTIONS + action(x)?];
            let (prefixes, labels) = &mut bins[(code & ID_MASK) as usize];
            prefixes.push(u64::from(code >> ID_BITS));
            labels.push(y);
        }
        let mut counts = Vec::new();
        let mut tries = Vec::new();
        for (prefixes, labels) in bins {
            let tree = SparseBinaryReadout::fit(&prefixes, &labels, masks.len())
                .map_err(|e| format!("action counts: {e:?}"))?;
            tries.push(
                tree.compile_with_alpha(ALPHA, MAX_NODES)
                    .map_err(|e| format!("action trie: {e:?}"))?,
            );
            counts.push(tree);
        }
        let model = Self {
            masks,
            routes,
            counts,
            tries,
        };
        for s in 0..FEATURES {
            for a in 0..ACTIONS {
                if model.score(s, a, true).to_bits() != model.score(s, a, false).to_bits() {
                    return Err("compiled action score differs from reference".into());
                }
            }
        }
        Ok(model)
    }

    fn score(&self, s: usize, a: usize, compiled: bool) -> f64 {
        let code = self.routes[s * ACTIONS + a];
        let bank = (code & ID_MASK) as usize;
        let x = u64::from(code >> ID_BITS);
        if compiled {
            self.tries[bank].predict_one(x)
        } else {
            self.counts[bank].predict_with_alpha(x, ALPHA)
        }
        .expect("validated action and context")
    }

    fn bytes(&self) -> usize {
        self.tries.iter().map(|t| t.node_bytes()).sum()
    }
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct Audit {
    // Index k counts contexts with exactly k distinct action addresses.
    distinct_histogram: [usize; ACTIONS + 1],
    triple_collisions: usize,
    pair_collisions: usize,
    pairs: usize,
}

fn audit(route: impl Fn(usize, usize) -> u8) -> Audit {
    let mut out = Audit {
        distinct_histogram: [0; ACTIONS + 1],
        triple_collisions: 0,
        pair_collisions: 0,
        pairs: 0,
    };
    for s in 0..FEATURES {
        let codes: [u8; ACTIONS] = std::array::from_fn(|a| route(s, a));
        if codes[0] == codes[2] && codes[2] == codes[5] {
            out.triple_collisions += 1;
        }
        let mut distinct = 0;
        for (i, c) in codes.iter().enumerate() {
            distinct += usize::from(!codes[..i].contains(c));
            out.pairs += i;
            out.pair_collisions += codes[..i].iter().filter(|v| *v == c).count();
        }
        out.distinct_histogram[distinct] += 1;
    }
    out
}

fn top(score: impl Fn(usize) -> f64) -> [u8; 2] {
    let mut ids: [u8; ACTIONS] = std::array::from_fn(|i| i as u8);
    let scores: [f64; ACTIONS] = std::array::from_fn(score);
    // Stable sort preserves ANF-03 grammar order on exact ties.
    ids.sort_by(|&a, &b| scores[b as usize].total_cmp(&scores[a as usize]));
    [ids[0], ids[1]]
}

type Plan = [[u8; 2]; ARMS.len()];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    relevance: Vec<u64>,
    plans: Vec<Plan>,
}

impl Policy {
    /// Input is the statement body with theorem and identifier removed.
    pub fn choices(&self, body: &str) -> Result<Plan, String> {
        if self.relevance.len() != 256 || self.plans.len() != FEATURES {
            return Err("incomplete policy".into());
        }
        let mut plan = self.plans[context(body, &self.relevance)];
        plan[GOAL] = self.plans[conclusion(body)][GOAL];
        if plan
            .iter()
            .any(|p| p[0] == p[1] || p.iter().any(|&a| a as usize >= ACTIONS))
        {
            return Err("invalid or duplicate action".into());
        }
        Ok(plan)
    }
}

// Median of nine alternating measurements of the same 6,144 valid inputs.
fn timing(score: impl Fn(usize, usize, bool) -> f64) -> [u128; 2] {
    use std::{hint::black_box, time::Instant};
    let mut times = [[0; 9]; 2];
    for trial in 0..9 {
        for i in [trial % 2, 1 - trial % 2] {
            let start = Instant::now();
            for s in 0..FEATURES {
                for a in 0..ACTIONS {
                    black_box(score(black_box(s), a, i == 0));
                }
            }
            times[i][trial] = start.elapsed().as_nanos();
        }
    }
    times.map(|mut t| {
        t.sort_unstable();
        t[4]
    })
}

/// Refit historical and factored arms on the same authorized Tutor rows.
/// No DEV statement, receipt or split argument is accepted.
pub fn fit(raw: &[u8]) -> Result<(Policy, serde_json::Value), String> {
    if hex(&sha256(raw)) != TRAIN {
        return Err("unapproved TRAIN bytes".into());
    }
    let data = prepare(raw)?;
    let old = legacy(&data)?;
    if old[3].selected() != LEGACY {
        return Err("unexpected ANF-03 reproduction".into());
    }
    let banks = [
        Bank::fit(&data.joint, 0)?,
        Bank::fit(&data.joint, 1)?,
        Bank::fit(&data.blind, 2)?,
        Bank::fit(&conclusion_rows(raw)?, 2)?,
        Bank::fit(&data.joint, 2)?,
    ];
    let before = audit(|s, a| old[3].route(address(s, a)));
    let after = audit(|s, a| banks[4].routes[s * ACTIONS + a]);
    if before.triple_collisions != FEATURES
        || before.pair_collisions != 8704
        || after.pair_collisions != 0
    {
        return Err("unexpected collision counts".into());
    }
    let plans: Vec<Plan> = (0..FEATURES)
        .map(|s| {
            let mut plan = [[4, 1]; ARMS.len()];
            for i in 0..4 {
                let shape = if i == 2 { s & 255 } else { s };
                plan[i + 1] = top(|a| old[i].score(address(shape, a)));
            }
            for (i, bank) in banks.iter().enumerate() {
                let shape = if i == 2 || i == 3 { s & 255 } else { s };
                plan[i + 5] = top(|a| bank.score(shape, a, true));
            }
            plan
        })
        .collect();
    // Reconstruct the accepted policy from the actual rankings used as
    // controls, including tie order, over all 4 x 1024 historical choices.
    let baseline = super::routing::Policy {
        relevance: data.relevance.clone(),
        table: plans
            .iter()
            .map(|plan| std::array::from_fn(|i| plan[1 + i][0]))
            .collect(),
    };
    let legacy_sha = hex(&sha256(
        &serde_json::to_vec(&baseline).map_err(|e| e.to_string())?,
    ));
    if legacy_sha != "93748e499da973eb7318c60a7f9f23b9792062776851274d5b90aa5d7c1643c2" {
        return Err("historical policy disagreement".into());
    }
    let stats = serde_json::json!({
        "legacy_policy":legacy_sha,
        "same_top_two_as_blind":plans.iter().filter(|p|p[7]==p[9]).count(),
        "goals":data.joint.len()/ACTIONS,"occurrences":data.occurrences,
        "unused":data.unused, "premise_masks":data.ranker.selected(),
        "premise_bytes":[data.ranker.routing_bytes(),data.ranker.node_bytes()],
        "arms":ARMS,"legacy_masks":old.each_ref().map(|m|m.selected()),
        "context_masks":banks.each_ref().map(|m|&m.masks),
        "audits":[before,after],
        "action_bytes_03":old.each_ref().map(|m|[m.routing_bytes(),m.node_bytes()]),
        "action_bytes_04":banks.each_ref().map(|m|[m.routes.len(),m.bytes()]),
        "compiled_reference_ns_03":timing(|s,a,c|if c{old[3].score(address(s,a))}else{old[3].reference_score(address(s,a))}),
        "compiled_reference_ns_04":timing(|s,a,c|banks[4].score(s,a,c)),
    });
    Ok((
        Policy {
            relevance: data.relevance,
            plans,
        },
        stats,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_03_collision_and_04_action_recovery() {
        let old = project(&LEGACY.map(|m| vec![m as u16])).unwrap();
        let a = audit(|s, i| old[address(s, i) as usize]);
        assert_eq!(a.pairs, 15360);
        assert_eq!(a.pair_collisions, 8704);
        assert_eq!(a.triple_collisions, 1024);
        assert_eq!(a.distinct_histogram, [0, 256, 256, 256, 256, 0, 0]);
        for masks in [vec![], vec![1088, 2112, 32768, 576, 16384]] {
            let new = routes(&masks).unwrap();
            let b = audit(|s, i| new[s * ACTIONS + i]);
            assert_eq!(b.pairs, 15360);
            assert_eq!(b.pair_collisions, 0);
            assert_eq!(b.distinct_histogram, [0, 0, 0, 0, 0, 0, 1024]);
        }
    }

    #[test]
    fn even_unseen_contexts_back_off_to_the_correct_action() {
        let rows: Vec<_> = (0..ACTIONS).map(|a| (address(0, a), a == 5)).collect();
        let bank = Bank::fit(&rows, 2).unwrap();
        assert!(bank.masks.is_empty());
        assert_eq!(bank.score(1023, 5, true), 0.75);
        assert_eq!(bank.score(1023, 2, true), 0.25);
        assert_eq!(top(|a| bank.score(1023, a, true)), [5, 0]);
        assert!(Bank::fit(&rows[1..], 2).is_err());
    }

    #[test]
    fn action_conditioned_product_is_learned_and_permutation_invariant() {
        let mut rows: Vec<_> = (0..64)
            .flat_map(|i| (0..ACTIONS).map(move |a| (address(i % 4, a), (i % 4 == 3) == (a == 2))))
            .collect();
        let m = Bank::fit(&rows, 2).unwrap();
        assert_eq!(m.masks[0], 3 << ACTIONS);
        assert!(m.masks.len() <= WIDTH);
        assert!(m.masks.iter().all(|m| m & 63 == 0));
        assert_eq!(top(|a| m.score(3, a, true))[0], 2);
        assert_eq!(top(|a| m.score(2, a, true))[0], 0);
        rows.reverse();
        assert_eq!(Bank::fit(&rows, 2).unwrap().masks, m.masks);
        assert!(Bank::fit(&rows, 1)
            .unwrap()
            .masks
            .iter()
            .all(|m| m.count_ones() == 1));
    }

    #[test]
    fn conclusion_ablation_ignores_all_binders() {
        let a = "(x y : ℕ) (h : x = y) : x < y";
        let b = "(x y : ℤ) (h : x < y) : x < y";
        assert_ne!(context(a, &[0; 256]), context(b, &[0; 256]));
        assert_eq!(conclusion(a), conclusion(b));
        let mut plans = vec![[[0, 1]; ARMS.len()]; FEATURES];
        plans[conclusion(a)][GOAL] = [2, 3];
        let policy = Policy {
            relevance: vec![0; 256],
            plans,
        };
        for s in [a, b] {
            assert_eq!(policy.choices(s).unwrap()[GOAL], [2, 3]);
        }
    }

    #[test]
    fn reject_invalid_signatures_contexts_and_unapproved_data() {
        for x in 0..65536 {
            assert_eq!(action(x).is_ok(), (x & 63u64).count_ones() == 1);
        }
        assert!(action(65537).is_err());
        assert!(routes(&[64; WIDTH + 1]).is_err());
        assert!(routes(&[65]).is_err());
        assert!(routes(&[0x10000]).is_err());
        assert!(fit(b"{}").is_err());
        assert!(Policy {
            relevance: vec![0; 256],
            plans: vec![[[0, 0]; ARMS.len()]; 1024]
        }
        .choices(": True")
        .is_err());
    }
}
