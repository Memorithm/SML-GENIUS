//! R7n. Exact transfer to control-flow families after the search is complete.
//! R7o compares observation-only selection after explicitly extending the grammar.
//! The stricter subsets and both extensions are post hoc diagnostics.
use super::{
    assess_active, assess_selection, matched_search, observation_coordinates, prior_oracle as op,
    quadruple_targets, MatchedBudgetPanel, Result, SelectionCounts, OBSERVATION_BUDGETS,
    R3_CALL_BUDGET_MAX, TASKS,
};
use std::collections::BTreeSet;

type Tables = BTreeSet<Vec<u8>>;
type Curve = [usize; R3_CALL_BUDGET_MAX];

/// Counts of distinct output tables at cumulative budgets 1 through 6.
#[derive(Debug, Eq, PartialEq)]
pub struct Coverage {
    pub targets: usize,
    pub baseline: Curve,
    pub enriched: Curve,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Family {
    pub name: &'static str,
    pub distinct_before_exclusions: usize,
    pub all: Coverage,
    pub strict: Coverage,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ControlReport {
    pub matched: Vec<MatchedBudgetPanel>,
    pub families: [Family; 4],
    pub selection: Vec<SelectionPanel>,
}

/// Each arm uses exactly the same pool and budgets on the strict targets.
/// A unique nomination is graded on the entire input domain.
#[derive(Debug, Eq, PartialEq)]
pub struct SelectionPanel {
    pub arm: &'static str,
    pub candidates: usize,
    pub observations: usize,
    /// In the same order as ControlReport::families.
    pub fixed: [SelectionCounts; 4],
    pub active: [SelectionCounts; 4],
}

fn domain(mut f: impl FnMut(u8, u8) -> u8) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|pair| {
            let [a, b] = pair.to_be_bytes();
            f(a, b)
        })
        .collect()
}

fn early_stop(i: usize, a: u8, b: u8) -> (u8, usize) {
    let mut x = a;
    for step in 1..=3 {
        x = op(i, x, b);
        if x < b || step == 3 {
            return (x, step);
        }
    }
    unreachable!()
}

#[derive(Default)]
struct Targets {
    all: Tables,
    simple: Tables,
}

impl Targets {
    // An extensional alias of a simple program remains simple.
    fn insert(&mut self, table: Vec<u8>, simple: bool) {
        if simple {
            self.simple.insert(table.clone());
        }
        self.all.insert(table);
    }
}

fn families() -> [Targets; 4] {
    let [mut operand, mut state, mut stop, mut nested]: [Targets; 4] = Default::default();
    for i in 0..TASKS {
        let mut lengths = [false; 3];
        let table = domain(|a, b| {
            let (x, n) = early_stop(i, a, b);
            lengths[n - 1] = true;
            x
        });
        stop.insert(table, !lengths.into_iter().all(|seen| seen));
        for j in 0..TASKS {
            for k in 0..TASKS {
                if j == k {
                    continue;
                }
                let branch = |x, b, test: u8| op(if test & 1 == 0 { j } else { k }, x, b);
                // (0,2) exactly reuses the archived second-operand branch.
                operand.insert(domain(|a, b| branch(op(i, a, b), b, b)), (j, k) == (0, 2));
                let mut parity = [false; 2];
                let table = domain(|a, b| {
                    let x = op(i, a, b);
                    parity[usize::from(x & 1)] = true;
                    branch(x, b, x)
                });
                state.insert(table, !parity[0] || !parity[1]);
                nested.insert(
                    domain(|a, b| {
                        let which = if b & 1 != 0 {
                            k
                        } else if a < b {
                            i
                        } else {
                            j
                        };
                        op(which, a, b)
                    }),
                    i == j,
                );
            }
        }
    }
    [operand, state, stop, nested]
}

fn curve(layers: &[Tables], targets: &Tables) -> Curve {
    let mut hits = 0;
    std::array::from_fn(|i| {
        hits += layers[i + 1].intersection(targets).count();
        hits
    })
}

// R7o, an explicit grammar extension. Look up the first result and then
// either child in the native tables. Neither the oracle nor task IDs enter
// binding. Charge the prefix plus the worst outgoing path, as in R7m.
fn bindings(tables: &[Vec<u8>], costs: &[usize], test_state: bool) -> Tables {
    let mut out = Tables::new();
    for (i, first) in tables[..TASKS].iter().enumerate() {
        for j in 0..TASKS {
            for k in 0..TASKS {
                if j == k || costs[i] + costs[j].max(costs[k]) > R3_CALL_BUDGET_MAX {
                    continue;
                }
                let row = first
                    .iter()
                    .enumerate()
                    .map(|(p, &x)| {
                        let b = p % 256;
                        let test = if test_state { usize::from(x) } else { b };
                        let child = if test & 1 == 0 { j } else { k };
                        tables[child][usize::from(x) * 256 + b]
                    })
                    .collect();
                out.insert(row);
            }
        }
    }
    out
}

/// Score the fixed R7m search on four control-flow families. Exclude all
/// singles, original triples and quadruples, then require pairwise disjointness.
/// Strict subsets also remove direct branch reuse, constant parity, missing
/// loop lengths or identical inner arms, respectively.
pub fn control_transfer(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<ControlReport> {
    let search = matched_search(r2, r3, r6, banks)?;
    // Build the three hypothesis sets exclusively from the verified banks
    // before generating control targets or any observations.
    let mut hypotheses: Tables = search.enriched.iter().flatten().cloned().collect();
    let operand = bindings(&search.tables, &search.costs, false);
    let state = bindings(&search.tables, &search.costs, true);
    let mut prior = quadruple_targets(&search.tables, &search.triples);
    prior.extend(search.triples);
    prior.extend(search.tables);
    let mut groups = families();
    let distinct = groups.each_ref().map(|g| g.all.len());
    for g in &mut groups {
        g.all.retain(|t| !prior.contains(t));
    }
    for (i, g) in groups.iter().enumerate() {
        if groups[..i]
            .iter()
            .any(|other| !other.all.is_disjoint(&g.all))
        {
            return Err("control families overlap".into());
        }
    }
    let score = |targets: &Tables| Coverage {
        targets: targets.len(),
        baseline: curve(&search.baseline, targets),
        enriched: curve(&search.enriched, targets),
    };
    let strict: [Tables; 4] = groups
        .each_ref()
        .map(|g| g.all.difference(&g.simple).cloned().collect());
    let families = std::array::from_fn(|i| {
        let group = &groups[i];
        Family {
            name: ["operand", "state", "early_stop", "nested"][i],
            distinct_before_exclusions: distinct[i],
            all: score(&group.all),
            strict: score(&strict[i]),
        }
    });
    let mut selection = Vec::new();
    let coords = observation_coordinates();
    for (arm, additions) in [
        ("frozen", Tables::new()),
        ("operand", operand),
        ("operand_state", state),
    ] {
        hypotheses.extend(additions);
        let active = strict
            .each_ref()
            .map(|targets| assess_active(&hypotheses, targets, &coords));
        for (n, observations) in OBSERVATION_BUDGETS.into_iter().enumerate() {
            let fixed = strict
                .each_ref()
                .map(|targets| assess_selection(&hypotheses, targets, &coords[..observations]));
            selection.push(SelectionPanel {
                arm,
                candidates: hypotheses.len(),
                observations,
                fixed,
                active: active.map(|panels| panels[n]),
            });
        }
    }
    Ok(ControlReport {
        matched: search.panels,
        families,
        selection,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_respects_worst_case_cost_and_uses_the_selected_predicate() {
        let tables = vec![
            domain(|a, _| a),
            domain(|_, b| b),
            vec![9; 65536],
            vec![7; 65536],
        ];
        assert!(bindings(&tables, &[4; 4], false).is_empty());
        // With a cap of six, none of the three expensive branches can be used.
        assert!(bindings(&tables, &[1, 6, 6, 6], true).is_empty());
        let operand = bindings(&tables, &[3; 4], false);
        let state = bindings(&tables, &[3; 4], true);
        let choose = domain(|a, _| if a & 1 == 0 { 9 } else { 7 });
        assert!(state.contains(&choose));
        assert!(!operand.contains(&choose));
    }

    #[test]
    fn stopping_uses_the_updated_state_and_is_bounded() {
        for i in 0..TASKS {
            let mut lengths = [false; 3];
            for pair in 0..=u16::MAX {
                let [a, b] = pair.to_be_bytes();
                let (actual, n) = early_stop(i, a, b);
                let x = op(i, a, b);
                let y = op(i, x, b);
                let expected = if x < b {
                    (x, 1)
                } else if y < b {
                    (y, 2)
                } else {
                    (op(i, y, b), 3)
                };
                assert_eq!((actual, n), expected);
                lengths[n - 1] = true;
            }
            assert_eq!(lengths, [true; 3]);
        }
    }
}

#[cfg(test)]
mod stratified;
