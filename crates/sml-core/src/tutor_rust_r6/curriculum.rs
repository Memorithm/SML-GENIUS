//! Bounded objectives built by composing certified R6a programs.
use super::{compile_sources, memory, oracle as prior_oracle, restore, Expr, Program, Result};
use super::{Temp, DEV, TASKS, TEACHER_OPERATIONS, TRAIN};
use std::collections::BTreeSet;
use std::fs;

pub mod affine;
pub mod control;
pub mod recurrence;

pub const TRAIN_MARKER: &str = "SML_TUTOR_R7G_TRAIN_V1";
const BANK_MARKER: &str = "SML_TUTOR_R7G_BANK_V1";

pub mod synthesis;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Goal {
    BranchOnSecondOperand,
    ComposeControl,
    RepeatControl,
}

impl Goal {
    pub const ALL: [Self; 3] = [
        Self::BranchOnSecondOperand,
        Self::ComposeControl,
        Self::RepeatControl,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::BranchOnSecondOperand => "branch-on-second-operand",
            Self::ComposeControl => "compose-control",
            Self::RepeatControl => "repeat-control",
        }
    }

    fn expected(self, a: u8, b: u8) -> u8 {
        match self {
            Self::BranchOnSecondOperand => prior_oracle(if b & 1 == 0 { 0 } else { 2 }, a, b),
            Self::ComposeControl => prior_oracle(3, prior_oracle(1, a, b), b),
            Self::RepeatControl => prior_oracle(0, prior_oracle(0, a, b), b),
        }
    }

    /// The teacher receives the operation and only the admitted TRAIN coordinates.
    pub fn teacher_request(self) -> String {
        let operation = match self {
            Self::BranchOnSecondOperand => format!(
                "if b & 1 == 0 {{ {} }} else {{ {} }}",
                TEACHER_OPERATIONS[0], TEACHER_OPERATIONS[2]
            ),
            Self::ComposeControl => format!(
                "{{ let a = {{ {} }}; {} }}",
                TEACHER_OPERATIONS[1], TEACHER_OPERATIONS[3]
            ),
            Self::RepeatControl => format!(
                "{{ let f = |a:u8,b:u8| {{ {} }}; f(f(a,b),b) }}",
                TEACHER_OPERATIONS[0]
            ),
        };
        let mut raw = format!("task|0|{operation}\n");
        for (a, b) in TRAIN {
            raw.push_str(&format!("query|0|{a}|{b}\n"));
        }
        raw
    }

    pub fn check_teacher_label(self, a: u8, b: u8, label: u8) -> Result<bool> {
        if !TRAIN.contains(&(a, b)) {
            return Err("curriculum query outside admitted TRAIN coordinates".into());
        }
        Ok(self.expected(a, b) == label)
    }

    pub fn admit_teacher_train(self, raw: &str) -> Result<()> {
        self.examples(raw).map(|_| ())
    }

    fn examples(self, raw: &str) -> Result<Vec<(u8, u8, u8)>> {
        if raw.len() > 8192 || !raw.ends_with('\n') {
            return Err("invalid curriculum corpus size or termination".into());
        }
        let mut lines = raw.lines();
        if lines.next() != Some(TRAIN_MARKER) || lines.next() != Some(self.id()) {
            return Err("wrong curriculum corpus identity".into());
        }
        let mut examples = Vec::new();
        for (a, b) in TRAIN {
            let line = lines.next().ok_or("missing curriculum TRAIN coordinate")?;
            let label = line
                .rsplit_once('|')
                .ok_or("missing curriculum label")?
                .1
                .parse()?;
            if line != format!("0|{a}|{b}|{label}") || !self.check_teacher_label(a, b, label)? {
                return Err("invalid curriculum TRAIN row".into());
            }
            examples.push((a, b, label));
        }
        if lines.next().is_some() {
            return Err("extra curriculum TRAIN rows".into());
        }
        Ok(examples)
    }
}

#[derive(Clone, Copy)]
enum Candidate {
    Branch(usize, usize),
    Compose(usize, usize),
    Repeat(usize, u8),
}

impl Candidate {
    fn encoded(self) -> String {
        match self {
            Self::Branch(i, j) => format!("branch {i} {j}"),
            Self::Compose(i, j) => format!("compose {i} {j}"),
            Self::Repeat(i, n) => format!("repeat {i} {n}"),
        }
    }

    fn eval(self, prior: &[Program], saved: &[Expr], a: u8, b: u8) -> u8 {
        let apply = |i: usize, x| prior[i].eval(saved, x, b);
        match self {
            Self::Branch(i, j) => apply(if b & 1 == 0 { i } else { j }, a),
            Self::Compose(i, j) => apply(j, apply(i, a)),
            Self::Repeat(i, n) => (0..n).fold(a, |x, _| apply(i, x)),
        }
    }

    fn source(self, prior: &[Program]) -> String {
        let define =
            |name: &str, i: usize| format!("let {name}=|a:u8,b:u8|{{ {} }};", prior[i].source());
        match self {
            Self::Branch(i, j) => format!(
                "{} {} if b & 1 == 0 {{ first(a,b) }} else {{ second(a,b) }}",
                define("first", i),
                define("second", j)
            ),
            Self::Compose(i, j) => format!(
                "{} {} second(first(a,b),b)",
                define("first", i),
                define("second", j)
            ),
            Self::Repeat(i, n) => format!(
                "{} let mut x=a; for _ in 0..{n} {{ x=first(x,b); }} x",
                define("first", i)
            ),
        }
    }
}

fn candidates() -> impl Iterator<Item = Candidate> {
    (0..TASKS).flat_map(|i| {
        (0..TASKS)
            .filter(move |&j| i != j)
            .flat_map(move |j| [Candidate::Branch(i, j), Candidate::Compose(i, j)])
            .chain((2..=3).map(move |n| Candidate::Repeat(i, n)))
    })
}

fn bank(goal: Goal, program: Candidate) -> String {
    format!("{BANK_MARKER}\n{}\n{}\n", goal.id(), program.encoded())
}

/// The stored R6a bank is re-examined before use. The admitted TRAIN values
/// must uniquely identify a candidate beyond the original R6a baseline.
pub fn induce(goal: Goal, r2: &str, r3: &str, r6: &str, train: &str) -> Result<String> {
    let labels = goal.examples(train)?;
    super::examine(r2, r3, r6)?;
    let saved = memory(r2, r3)?;
    let prior = restore(r6)?;
    if prior.iter().any(|program| {
        labels
            .iter()
            .all(|&(a, b, label)| program.eval(&saved, a, b) == label)
    }) {
        return Err("original R6a baseline did not abstain".into());
    }
    let mut matched = candidates().filter(|program| {
        labels
            .iter()
            .all(|&(a, b, label)| program.eval(&prior, &saved, a, b) == label)
    });
    let candidate = matched.next().ok_or("curriculum synthesis inconsistent")?;
    if matched.next().is_some() {
        return Err("curriculum synthesis ambiguous".into());
    }
    Ok(bank(goal, candidate))
}

/// Verify the canonical reloaded program with both the typed interpreter and
/// generated native Rust over all 65,536 inputs against a separate oracle.
pub fn examine(goal: Goal, r2: &str, r3: &str, r6: &str, raw: &str) -> Result<[u64; 4]> {
    if raw.len() > 128 {
        return Err("curriculum bank exceeds the canonical size bound".into());
    }
    super::examine(r2, r3, r6)?;
    let saved = memory(r2, r3)?;
    let prior = restore(r6)?;
    let temp = Temp::new()?;
    let path = temp.0.join("curriculum.bank");
    fs::write(&path, raw)?;
    let raw = fs::read_to_string(path)?;
    let candidate = candidates()
        .find(|candidate| raw == bank(goal, *candidate))
        .ok_or("invalid curriculum bank")?;
    let output = compile_sources(&saved, &[candidate.source(&prior)], &temp.0)?;
    let mut totals = [0; 4];
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            let index = usize::from(a) * 256 + usize::from(b);
            let cohort = if TRAIN.contains(&(a, b)) {
                0
            } else if DEV.contains(&(a, b)) {
                1
            } else {
                2 + index % 2
            };
            let expected = goal.expected(a, b);
            if candidate.eval(&prior, &saved, a, b) != expected || output[index] != expected {
                return Err(format!("curriculum exhaustive mismatch a={a}, b={b}").into());
            }
            totals[cohort] += 1;
        }
    }
    Ok(totals)
}

/// Exhaustive, teacher-free expressivity audit at a budget of at most two
/// calls to stored skills. A stored skill is atomic for this budget, not for
/// primitive-operation cost. Coverage is not a task-selection accuracy metric.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferReport {
    pub targets: usize,
    pub baseline_reachable: usize,
    pub enriched_reachable: usize,
    pub baseline_hits: usize,
    pub enriched_hits: usize,
}

fn compose_tables(first: &[u8], second: &[u8]) -> Vec<u8> {
    first
        .iter()
        .enumerate()
        .map(|(index, &x)| second[usize::from(x) * 256 + index % 256])
        .collect()
}

fn two_call_closure(tables: &[Vec<u8>]) -> BTreeSet<Vec<u8>> {
    let mut closure: BTreeSet<_> = tables.iter().cloned().collect();
    for first in tables {
        for second in tables {
            closure.insert(compose_tables(first, second));
        }
    }
    closure
}

// Restore and independently verify canonical skills before either audit.
fn verified_tables(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<Vec<Vec<u8>>> {
    let saved = memory(r2, r3)?;
    let prior = restore(r6)?;
    let learned: Vec<_> = Goal::ALL
        .into_iter()
        .zip(banks)
        .map(|(goal, raw)| {
            if raw.len() > 128 {
                return Err("curriculum bank exceeds the canonical size bound");
            }
            candidates()
                .find(|candidate| raw == bank(goal, *candidate))
                .ok_or("invalid curriculum bank")
        })
        .collect::<std::result::Result<_, _>>()?;
    let sources: Vec<_> = prior
        .iter()
        .map(|program| program.source())
        .chain(learned.iter().map(|candidate| candidate.source(&prior)))
        .collect();
    let temp = Temp::new()?;
    let native = compile_sources(&saved, &sources, &temp.0)?;
    let mut tables: Vec<_> = (0..sources.len())
        .map(|_| Vec::with_capacity(65_536))
        .collect();
    for (index, row) in native.chunks_exact(sources.len()).enumerate() {
        let a = (index / 256) as u8;
        let b = (index % 256) as u8;
        for (task, (&actual, table)) in row.iter().zip(&mut tables).enumerate() {
            let (interpreted, expected) = if task < TASKS {
                (prior[task].eval(&saved, a, b), prior_oracle(task, a, b))
            } else {
                let i = task - TASKS;
                (
                    learned[i].eval(&prior, &saved, a, b),
                    Goal::ALL[i].expected(a, b),
                )
            };
            if actual != expected || interpreted != expected {
                return Err(format!("transfer parent mismatch task={task}, a={a}, b={b}").into());
            }
            table.push(actual);
        }
    }

    Ok(tables)
}

fn transfer_targets(tables: &[Vec<u8>]) -> BTreeSet<Vec<u8>> {
    let singles: BTreeSet<_> = tables.iter().cloned().collect();
    let mut targets = BTreeSet::new();
    for first in 0..TASKS {
        for second in 0..TASKS {
            for third in 0..TASKS {
                let mut target = Vec::with_capacity(65_536);
                for a in 0..=u8::MAX {
                    for b in 0..=u8::MAX {
                        let x = prior_oracle(first, a, b);
                        let y = prior_oracle(second, x, b);
                        target.push(prior_oracle(third, y, b));
                    }
                }
                if !singles.contains(&target) {
                    targets.insert(target);
                }
            }
        }
    }
    targets
}

/// Restore all seven canonical skills, verify their compiled and interpreted
/// output against independent reference semantics, then enumerate each arm
/// without consulting the target functions. Targets are all ordered triples
/// of original R6 operations, deduplicated by exact full-domain output and
/// excluding any single skill in either arm. No fitting or teacher labels.
pub fn composition_transfer(
    r2: &str,
    r3: &str,
    r6: &str,
    banks: [&str; 3],
) -> Result<TransferReport> {
    let tables = verified_tables(r2, r3, r6, banks)?;
    let baseline = two_call_closure(&tables[..TASKS]);
    let enriched = two_call_closure(&tables);
    if !baseline.is_subset(&enriched) {
        return Err("enriched closure lost baseline skills".into());
    }
    let targets = transfer_targets(&tables);
    Ok(TransferReport {
        targets: targets.len(),
        baseline_reachable: baseline.len(),
        enriched_reachable: enriched.len(),
        baseline_hits: targets.intersection(&baseline).count(),
        enriched_hits: targets.intersection(&enriched).count(),
    })
}

/// Maximum additive number of R3 macro calls, not CPU instructions or latency.
pub const R3_CALL_BUDGET_MAX: usize = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MatchedBudgetPanel {
    pub budget: usize,
    pub baseline_reachable: usize,
    pub enriched_reachable: usize,
    pub baseline_hits: usize,
    pub enriched_hits: usize,
    pub redundant_only_reachable: usize,
    pub branch_only_reachable: usize,
}

fn r3_call_costs(r6: &str, banks: [&str; 3]) -> Result<Vec<usize>> {
    let mut costs: Vec<_> = restore(r6)?
        .iter()
        .map(|program| match *program {
            Program::Branch(..) => 1,
            Program::Repeat(n, _) => usize::from(n),
            Program::Sequence(..) => 2,
        })
        .collect();
    for (goal, raw) in Goal::ALL.into_iter().zip(banks) {
        let candidate = candidates()
            .find(|candidate| raw == bank(goal, *candidate))
            .ok_or("invalid curriculum bank")?;
        let cost = match candidate {
            Candidate::Branch(i, j) => costs[i].max(costs[j]),
            Candidate::Compose(i, j) => costs[i] + costs[j],
            Candidate::Repeat(i, n) => costs[i] * usize::from(n),
        };
        costs.push(cost);
    }
    Ok(costs)
}

// Exact extensional keys: retaining only the cheapest prefix is sound
// because subsequent composition depends only on its output table.
fn cost_layers(tables: &[&Vec<u8>], costs: &[usize]) -> Vec<BTreeSet<Vec<u8>>> {
    let mut layers = vec![BTreeSet::<Vec<u8>>::new(); R3_CALL_BUDGET_MAX + 1];
    let mut seen = BTreeSet::new();
    for budget in 1..=R3_CALL_BUDGET_MAX {
        let mut next = BTreeSet::new();
        for (&table, &cost) in tables.iter().zip(costs) {
            if cost == budget {
                next.insert(table.clone());
            } else if cost < budget {
                for prefix in &layers[budget - cost] {
                    next.insert(compose_tables(prefix, table));
                }
            }
        }
        next.retain(|table| seen.insert(table.clone()));
        layers[budget] = next;
    }
    layers
}

/// Compare both memories with unrestricted composition under the same
/// additive worst-case R3 macro-call budget. Branch overhead and primitive
/// instruction costs are not measured. The target family is the known R7h
/// diagnostic, not prospective unseen-family evidence.
pub fn matched_r3_budget(
    r2: &str,
    r3: &str,
    r6: &str,
    banks: [&str; 3],
) -> Result<Vec<MatchedBudgetPanel>> {
    Ok(matched_search(r2, r3, r6, banks)?.panels)
}

// Freeze the exact cost layers before scoring any additional target family.
struct MatchedSearch {
    costs: Vec<usize>,
    tables: Vec<Vec<u8>>,
    triples: BTreeSet<Vec<u8>>,
    baseline: Vec<BTreeSet<Vec<u8>>>,
    enriched: Vec<BTreeSet<Vec<u8>>>,
    panels: Vec<MatchedBudgetPanel>,
}

fn matched_search(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<MatchedSearch> {
    let tables = verified_tables(r2, r3, r6, banks)?;
    let costs = r3_call_costs(r6, banks)?;
    let refs: Vec<_> = tables.iter().collect();
    let targets = transfer_targets(&tables);
    let baseline = cost_layers(&refs[..TASKS], &costs[..TASKS]);
    let enriched = cost_layers(&refs, &costs);
    let redundant_refs: Vec<_> = refs[..TASKS]
        .iter()
        .chain(&refs[TASKS + 1..])
        .copied()
        .collect();
    let redundant_costs: Vec<_> = costs[..TASKS]
        .iter()
        .chain(&costs[TASKS + 1..])
        .copied()
        .collect();
    let redundant = cost_layers(&redundant_refs, &redundant_costs);
    let branch = cost_layers(&refs[..TASKS + 1], &costs[..TASKS + 1]);
    let mut panels = Vec::new();
    let mut base_seen = BTreeSet::<&Vec<u8>>::new();
    let mut enriched_seen = BTreeSet::<&Vec<u8>>::new();
    let mut redundant_seen = BTreeSet::<&Vec<u8>>::new();
    let mut branch_seen = BTreeSet::<&Vec<u8>>::new();
    for budget in 1..=R3_CALL_BUDGET_MAX {
        base_seen.extend(baseline[budget].iter());
        enriched_seen.extend(enriched[budget].iter());
        redundant_seen.extend(redundant[budget].iter());
        branch_seen.extend(branch[budget].iter());
        if !base_seen.is_subset(&enriched_seen) {
            return Err("matched budget lost baseline".into());
        }
        panels.push(MatchedBudgetPanel {
            budget,
            baseline_reachable: base_seen.len(),
            enriched_reachable: enriched_seen.len(),
            baseline_hits: base_seen
                .iter()
                .filter(|table| targets.contains(table.as_slice()))
                .count(),
            enriched_hits: enriched_seen
                .iter()
                .filter(|table| targets.contains(table.as_slice()))
                .count(),
            redundant_only_reachable: redundant_seen.len(),
            branch_only_reachable: branch_seen.len(),
        });
        if base_seen != redundant_seen || enriched_seen != branch_seen {
            return Err("matched-budget ablation differs on the declared curriculum".into());
        }
    }
    Ok(MatchedSearch {
        costs,
        tables,
        triples: targets,
        baseline,
        enriched,
        panels,
    })
}

/// Counts of decisions on distinct functions, not individual input pairs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SelectionCounts {
    pub exact: usize,
    pub incorrect: usize,
    pub ambiguous: usize,
    pub no_match: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelectionPanel {
    pub observations: usize,
    pub baseline: SelectionCounts,
    pub enriched: SelectionCounts,
}

const OBSERVATION_BUDGETS: [usize; 5] = [1, 4, 8, 16, 32];

fn observation_coordinates() -> Vec<usize> {
    // A fixed permutation, independent of target outputs and both arms.
    // Avoid every earlier R6/R7g TRAIN and DEV coordinate.
    (0..65_536usize)
        .map(|i| (0x1234 + i * 40_503) & 65_535)
        .filter(|&p| {
            let pair = ((p / 256) as u8, (p % 256) as u8);
            !TRAIN.contains(&pair) && !DEV.contains(&pair)
        })
        .take(32)
        .collect()
}

enum Selection<'a> {
    Unique(&'a [u8]),
    Ambiguous,
    NoMatch,
}

// No target identity, full reference table or protected labels enter this
// selector. Distinct hypotheses are deduplicated by their own predictions.
fn select_candidate<'a>(
    hypotheses: &'a BTreeSet<Vec<u8>>,
    observations: &[(usize, u8)],
) -> Selection<'a> {
    let mut matching = hypotheses.iter().filter(|table| {
        observations
            .iter()
            .all(|&(index, value)| table[index] == value)
    });
    match matching.next() {
        None => Selection::NoMatch,
        Some(_) if matching.next().is_some() => Selection::Ambiguous,
        Some(table) => Selection::Unique(table),
    }
}

fn assess_selection(
    hypotheses: &BTreeSet<Vec<u8>>,
    targets: &BTreeSet<Vec<u8>>,
    coordinates: &[usize],
) -> SelectionCounts {
    let mut counts = SelectionCounts::default();
    for target in targets {
        let observations: Vec<_> = coordinates.iter().map(|&p| (p, target[p])).collect();
        match select_candidate(hypotheses, &observations) {
            Selection::NoMatch => counts.no_match += 1,
            Selection::Ambiguous => counts.ambiguous += 1,
            // Selection is frozen before this exhaustive independent exam.
            // Observed coordinates agree by construction; any mismatch is
            // necessarily on a remaining, unobserved coordinate.
            Selection::Unique(table) if table == target.as_slice() => counts.exact += 1,
            Selection::Unique(_) => counts.incorrect += 1,
        }
    }
    counts
}

/// Compare fixed observation budgets on R7h's synthetic transfer family.
/// The evaluator supplies finite reference observations, not external
/// teacher responses. This measures bounded identification, not zero-shot
/// reasoning or generalization to unknown task families.
pub fn composition_selection(
    r2: &str,
    r3: &str,
    r6: &str,
    banks: [&str; 3],
) -> Result<Vec<SelectionPanel>> {
    let tables = verified_tables(r2, r3, r6, banks)?;
    let baseline = two_call_closure(&tables[..TASKS]);
    let enriched = two_call_closure(&tables);
    let targets = transfer_targets(&tables);
    let coordinates = observation_coordinates();
    Ok(OBSERVATION_BUDGETS
        .into_iter()
        .map(|observations| SelectionPanel {
            observations,
            baseline: assess_selection(&baseline, &targets, &coordinates[..observations]),
            enriched: assess_selection(&enriched, &targets, &coordinates[..observations]),
        })
        .collect())
}

/// Compare active and fixed policies at identical observation budgets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActiveSelectionPanel {
    pub observations: usize,
    pub baseline_fixed: SelectionCounts,
    pub baseline_active: SelectionCounts,
    pub enriched_fixed: SelectionCounts,
    pub enriched_active: SelectionCounts,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveSelectionReport {
    pub triple_targets: usize,
    pub quadruple_targets: usize,
    pub triple: Vec<ActiveSelectionPanel>,
    pub quadruple: Vec<ActiveSelectionPanel>,
}

// A second synthetic family: all ordered R6 quadruples, excluding every
// single stored skill and all R7h triples by exact extensional identity.
fn quadruple_targets(tables: &[Vec<u8>], triples: &BTreeSet<Vec<u8>>) -> BTreeSet<Vec<u8>> {
    let singles: BTreeSet<_> = tables.iter().cloned().collect();
    let mut targets = BTreeSet::new();
    for first in 0..TASKS {
        for second in 0..TASKS {
            for third in 0..TASKS {
                for fourth in 0..TASKS {
                    let mut target = Vec::with_capacity(65_536);
                    for a in 0..=u8::MAX {
                        for b in 0..=u8::MAX {
                            let x = prior_oracle(first, a, b);
                            let y = prior_oracle(second, x, b);
                            let z = prior_oracle(third, y, b);
                            target.push(prior_oracle(fourth, z, b));
                        }
                    }
                    if !singles.contains(&target) && !triples.contains(&target) {
                        targets.insert(target);
                    }
                }
            }
        }
    }
    targets
}

// No reference observations enter the query policy. Minimize the largest
// surviving bucket, then sum of squared bucket sizes. Ties follow the
// fixed pool order. With <=1 hypothesis, keep checking unused coordinates
// instead of treating identification as proof of out-of-family validity.
fn active_query_index(viable: &[&[u8]], remaining: &[usize]) -> usize {
    if viable.len() <= 1 {
        return 0;
    }
    remaining
        .iter()
        .enumerate()
        .min_by_key(|&(position, &coordinate)| {
            let mut buckets = [0usize; 256];
            for table in viable {
                buckets[usize::from(table[coordinate])] += 1;
            }
            let largest = buckets.iter().copied().max().unwrap_or(0);
            let squares = buckets.iter().map(|&n| n * n).sum::<usize>();
            (largest, squares, position)
        })
        .map_or(0, |(position, _)| position)
}

fn assess_active(
    hypotheses: &BTreeSet<Vec<u8>>,
    targets: &BTreeSet<Vec<u8>>,
    coordinates: &[usize],
) -> [SelectionCounts; 5] {
    let mut panels = [SelectionCounts::default(); 5];
    for target in targets {
        let mut viable: Vec<_> = hypotheses.iter().map(Vec::as_slice).collect();
        let mut remaining = coordinates.to_vec();
        for n in 1..=coordinates.len() {
            let index = active_query_index(&viable, &remaining);
            let coordinate = remaining.remove(index);
            // The evaluator reveals exactly this observation after the
            // policy has chosen the coordinate. No hidden target access.
            let value = target[coordinate];
            viable.retain(|table| table[coordinate] == value);
            if let Some(i) = OBSERVATION_BUDGETS.iter().position(|&budget| budget == n) {
                let counts = &mut panels[i];
                match viable.as_slice() {
                    [] => counts.no_match += 1,
                    [table] if *table == target.as_slice() => counts.exact += 1,
                    [_] => counts.incorrect += 1,
                    _ => counts.ambiguous += 1,
                }
            }
        }
    }
    panels
}

fn compare_policies(
    baseline: &BTreeSet<Vec<u8>>,
    enriched: &BTreeSet<Vec<u8>>,
    targets: &BTreeSet<Vec<u8>>,
    coordinates: &[usize],
) -> Vec<ActiveSelectionPanel> {
    let baseline_active = assess_active(baseline, targets, coordinates);
    let enriched_active = assess_active(enriched, targets, coordinates);
    OBSERVATION_BUDGETS
        .into_iter()
        .enumerate()
        .map(|(i, observations)| ActiveSelectionPanel {
            observations,
            baseline_fixed: assess_selection(baseline, targets, &coordinates[..observations]),
            baseline_active: baseline_active[i],
            enriched_fixed: assess_selection(enriched, targets, &coordinates[..observations]),
            enriched_active: enriched_active[i],
        })
        .collect()
}

/// Bounded, read-only diagnostic, not a promotion or a confidence gate.
/// Both policies use the same coordinate pool, budgets and frozen banks.
/// Report wrong unique matches, including those outside the hypothesis
/// closure. No new external teacher calls or knowledge publication.
pub fn active_composition_selection(
    r2: &str,
    r3: &str,
    r6: &str,
    banks: [&str; 3],
) -> Result<ActiveSelectionReport> {
    let tables = verified_tables(r2, r3, r6, banks)?;
    let baseline = two_call_closure(&tables[..TASKS]);
    let enriched = two_call_closure(&tables);
    let triples = transfer_targets(&tables);
    let quadruples = quadruple_targets(&tables, &triples);
    let coordinates = observation_coordinates();
    Ok(ActiveSelectionReport {
        triple_targets: triples.len(),
        quadruple_targets: quadruples.len(),
        triple: compare_policies(&baseline, &enriched, &triples, &coordinates),
        quadruple: compare_policies(&baseline, &enriched, &quadruples, &coordinates),
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EvidenceCounts {
    pub missing: usize,
    pub ambiguous: usize,
    pub nominees: usize,
    pub wrong_nominees: usize,
    pub contradicted_8: usize,
    pub contradicted_32: usize,
    pub wrong_provisional_32: usize,
    pub exact: usize,
    pub contradicted_final: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvidencePanel {
    pub targets: usize,
    pub baseline_fixed: EvidenceCounts,
    pub baseline_active: EvidenceCounts,
    pub enriched_fixed: EvidenceCounts,
    pub enriched_active: EvidenceCounts,
}

fn verification_coordinates(selection_pool: &[usize]) -> Vec<usize> {
    (0..65_536usize)
        .map(|i| (0xabcd + i * 32_645) & 65_535)
        .filter(|&p| {
            let pair = ((p / 256) as u8, (p % 256) as u8);
            !selection_pool.contains(&p) && !TRAIN.contains(&pair) && !DEV.contains(&pair)
        })
        .take(32)
        .collect()
}

fn validate_evidence_pools(selection: &[usize], verification: &[usize]) -> Result<()> {
    if selection.len() != 32 || verification.len() != 32 {
        return Err("invalid evidence pool size".into());
    }
    let mut seen = BTreeSet::new();
    for &coordinate in selection.iter().chain(verification) {
        if coordinate >= 65_536 || !seen.insert(coordinate) {
            return Err("invalid or repeated evidence coordinate".into());
        }
        let pair = ((coordinate / 256) as u8, (coordinate % 256) as u8);
        if TRAIN.contains(&pair) || DEV.contains(&pair) {
            return Err("evidence coordinate belongs to TRAIN or DEV".into());
        }
    }
    Ok(())
}

fn evidence_counts(
    hypotheses: &BTreeSet<Vec<u8>>,
    targets: &BTreeSet<Vec<u8>>,
    selection_pool: &[usize],
    verification_pool: &[usize],
    active: bool,
) -> Result<EvidenceCounts> {
    use super::metacognition::{EvidenceSession, EvidenceState};

    validate_evidence_pools(selection_pool, verification_pool)?;
    if targets.iter().any(|target| target.len() != 65_536) {
        return Err("invalid exhaustive target domain".into());
    }
    let mut counts = EvidenceCounts::default();
    for target in targets {
        let mut session = EvidenceSession::new(65_536, hypotheses.iter().map(Vec::as_slice))?;
        let mut viable: Vec<_> = hypotheses.iter().map(Vec::as_slice).collect();
        let mut remaining = selection_pool.to_vec();
        let mut seen = vec![false; 65_536];
        for _ in 0..4 {
            let index = if active {
                active_query_index(&viable, &remaining)
            } else {
                0
            };
            let coordinate = remaining.remove(index);
            let value = target[coordinate];
            session.observe(coordinate, value)?;
            seen[coordinate] = true;
            viable.retain(|table| table[coordinate] == value);
        }
        let nominee = match (session.state(), viable.as_slice()) {
            (EvidenceState::Missing, []) => {
                counts.missing += 1;
                continue;
            }
            (EvidenceState::Ambiguous { remaining }, tables) if remaining == tables.len() => {
                counts.ambiguous += 1;
                continue;
            }
            (EvidenceState::Provisional { .. }, [table]) => *table,
            _ => return Err("evidence state disagrees with selection".into()),
        };
        session.nominate()?;
        counts.nominees += 1;
        // Offline evaluator metric only. This flag cannot select another
        // candidate or determine the verification order.
        let wrong = nominee != target.as_slice();
        counts.wrong_nominees += usize::from(wrong);
        let mut contradicted = false;
        for (i, &coordinate) in verification_pool.iter().enumerate() {
            session.verify(coordinate, target[coordinate])?;
            seen[coordinate] = true;
            if session.state() == EvidenceState::Contradicted {
                counts.contradicted_8 += usize::from(i < 8);
                counts.contradicted_32 += 1;
                counts.contradicted_final += 1;
                contradicted = true;
                break;
            }
        }
        if contradicted {
            if !wrong {
                return Err("correct nominee contradicted".into());
            }
            continue;
        }
        if !matches!(
            session.state(),
            EvidenceState::Provisional {
                selection_observations: 4,
                verification_observations: 32,
                unobserved: 65_500,
            }
        ) {
            return Err("partial evidence was not provisional".into());
        }
        counts.wrong_provisional_32 += usize::from(wrong);

        // Independent exhaustive exam, not a cheap inference-time claim.
        for (coordinate, &value) in target.iter().enumerate() {
            if !seen[coordinate] {
                session.verify(coordinate, value)?;
                if session.state() == EvidenceState::Contradicted {
                    break;
                }
            }
        }
        match (session.state(), wrong) {
            (EvidenceState::ExactOnDeclaredDomain, false) => counts.exact += 1,
            (EvidenceState::Contradicted, true) => counts.contradicted_final += 1,
            _ => return Err("exhaustive evidence verdict mismatch".into()),
        }
    }
    if counts.missing + counts.ambiguous + counts.nominees != targets.len()
        || counts.exact + counts.contradicted_final != counts.nominees
        || counts.contradicted_final != counts.wrong_nominees
        || counts.contradicted_8 > counts.contradicted_32
        || counts.contradicted_32 + counts.wrong_provisional_32 != counts.wrong_nominees
    {
        return Err("evidence accounting mismatch".into());
    }
    Ok(counts)
}

fn evidence_panel(
    baseline: &BTreeSet<Vec<u8>>,
    enriched: &BTreeSet<Vec<u8>>,
    targets: &BTreeSet<Vec<u8>>,
    selection: &[usize],
    verification: &[usize],
) -> Result<EvidencePanel> {
    Ok(EvidencePanel {
        targets: targets.len(),
        baseline_fixed: evidence_counts(baseline, targets, selection, verification, false)?,
        baseline_active: evidence_counts(baseline, targets, selection, verification, true)?,
        enriched_fixed: evidence_counts(enriched, targets, selection, verification, false)?,
        enriched_active: evidence_counts(enriched, targets, selection, verification, true)?,
    })
}

/// R7l synthetic evidence loop: compare fixed and active selection with
/// a common disjoint verification pool, then exhaustively examine the
/// remaining coordinates of every surviving immutable nominee.
pub fn composition_evidence_loop(
    r2: &str,
    r3: &str,
    r6: &str,
    banks: [&str; 3],
) -> Result<[EvidencePanel; 2]> {
    let tables = verified_tables(r2, r3, r6, banks)?;
    let baseline = two_call_closure(&tables[..TASKS]);
    let enriched = two_call_closure(&tables);
    let triples = transfer_targets(&tables);
    let quadruples = quadruple_targets(&tables, &triples);
    let selection = observation_coordinates();
    let verification = verification_coordinates(&selection);
    Ok([
        evidence_panel(&baseline, &enriched, &triples, &selection, &verification)?,
        evidence_panel(&baseline, &enriched, &quadruples, &selection, &verification)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tutor_rust_r2, tutor_rust_r3};

    #[test]
    fn selector_abstains_on_ambiguity_and_inconsistent_observations() {
        let coordinates = observation_coordinates();
        assert_eq!(coordinates.len(), 32);
        assert_eq!(coordinates.iter().collect::<BTreeSet<_>>().len(), 32);
        for &p in &coordinates {
            let pair = ((p / 256) as u8, (p % 256) as u8);
            assert!(!TRAIN.contains(&pair) && !DEV.contains(&pair));
        }
        let hypotheses = BTreeSet::from([vec![0, 1], vec![0, 2]]);
        assert_eq!(active_query_index(&[&[0, 1], &[0, 2]], &[0, 1]), 1);
        assert_eq!(active_query_index(&[&[0, 1]], &[0, 1]), 0);
        assert!(matches!(
            select_candidate(&hypotheses, &[(0, 0)]),
            Selection::Ambiguous
        ));
        assert!(matches!(
            select_candidate(&hypotheses, &[(0, 1)]),
            Selection::NoMatch
        ));
        assert!(matches!(
            select_candidate(&hypotheses, &[(1, 2)]),
            Selection::Unique(table) if table == [0, 2]
        ));
    }

    #[test]
    fn evidence_loop_rejects_a_single_hidden_final_coordinate_error() {
        let selection = observation_coordinates();
        let verification = verification_coordinates(&selection);
        let hidden = 65_535;
        assert!(!selection.contains(&hidden) && !verification.contains(&hidden));

        let correct = vec![0u8; 65_536];
        let mut alternative = correct.clone();
        alternative[selection[0]] = 1;
        let hypotheses = BTreeSet::from([correct.clone(), alternative]);
        let mut false_target = correct.clone();
        false_target[hidden] = 1;
        let targets = BTreeSet::from([correct, false_target]);
        for active in [false, true] {
            let counts =
                evidence_counts(&hypotheses, &targets, &selection, &verification, active).unwrap();
            assert_eq!(
                counts,
                EvidenceCounts {
                    nominees: 2,
                    wrong_nominees: 1,
                    wrong_provisional_32: 1,
                    exact: 1,
                    contradicted_final: 1,
                    ..EvidenceCounts::default()
                }
            );
        }

        // Reusing an observation is an error, not additional evidence.
        let mut invalid_verification = verification;
        invalid_verification[0] = selection[0];
        assert!(evidence_counts(
            &hypotheses,
            &targets,
            &selection,
            &invalid_verification,
            false
        )
        .is_err());
    }

    #[test]
    fn rejects_bad_evidence_schedules_before_any_nomination() {
        let selection = observation_coordinates();
        let verification = verification_coordinates(&selection);
        let empty = BTreeSet::new();
        assert!(evidence_counts(&empty, &empty, &selection, &verification, false).is_ok());
        assert!(evidence_counts(&empty, &empty, &selection, &verification[..31], false).is_err());
        let mut bad = verification.clone();
        bad[31] = 65_536;
        assert!(evidence_counts(&empty, &empty, &selection, &bad, false).is_err());
        bad[31] = selection[31];
        assert!(evidence_counts(&empty, &empty, &selection, &bad, false).is_err());
        bad[31] = verification[0];
        assert!(evidence_counts(&empty, &empty, &selection, &bad, false).is_err());
        let (x, y) = TRAIN[0];
        bad[31] = usize::from(x) * 256 + usize::from(y);
        assert!(evidence_counts(&empty, &empty, &selection, &bad, false).is_err());
    }

    #[test]
    fn new_objectives_extend_r6_memory_and_pass_exhaustive_exams() {
        let r2 = tutor_rust_r2::induce(&tutor_rust_r2::fixture()).unwrap();
        let r3 = tutor_rust_r3::induce(&r2, &tutor_rust_r3::fixture()).unwrap();
        let r6 = super::super::induce(&r2, &r3, &super::super::fixture()).unwrap();
        let mut banks = Vec::new();
        for goal in Goal::ALL {
            let mut train = format!("{TRAIN_MARKER}\n{}\n", goal.id());
            for (a, b) in TRAIN {
                train.push_str(&format!("0|{a}|{b}|{}\n", goal.expected(a, b)));
            }
            let learned = induce(goal, &r2, &r3, &r6, &train).unwrap();
            let totals = examine(goal, &r2, &r3, &r6, &learned).unwrap();
            assert_eq!(totals.iter().sum::<u64>(), 65_536);
            assert_eq!(totals[..2], [24, 8]);
            assert!(goal.check_teacher_label(0, 0, goal.expected(0, 0)).unwrap());
            assert!(goal
                .check_teacher_label(0, 0, goal.expected(0, 0) ^ 1)
                .is_ok_and(|ok| !ok));
            assert!(goal.check_teacher_label(0, 255, 0).is_err());
            assert!(goal
                .admit_teacher_train(&(train.clone() + "extra\n"))
                .is_err());
            assert_eq!(goal.teacher_request().lines().count(), 25);
            banks.push(learned);
        }
        let banks = [banks[0].as_str(), banks[1].as_str(), banks[2].as_str()];
        let report = composition_transfer(&r2, &r3, &r6, banks).unwrap();
        assert_eq!(
            report,
            TransferReport {
                targets: 64,
                baseline_reachable: 20,
                enriched_reachable: 53,
                baseline_hits: 0,
                enriched_hits: 15,
            }
        );
        assert_eq!(r3_call_costs(&r6, banks).unwrap(), [1, 1, 3, 2, 3, 3, 2]);
        let matched = matched_r3_budget(&r2, &r3, &r6, banks).unwrap();
        let report = control::control_transfer(&r2, &r3, &r6, banks).unwrap();
        assert_eq!(report.matched, matched);
        let none = [0; 6];
        let double = [0, 0, 2, 3, 4, 4];
        let expected_groups = [
            ("operand", 48, 48, 44, none, [0, 0, 0, 2, 3, 4]),
            ("state", 40, 40, 36, double, double),
            ("early_stop", 4, 4, 4, none, none),
            ("nested", 48, 47, 36, none, none),
        ];
        for (g, (name, raw, all, strict, base, plus)) in report.families.iter().zip(expected_groups)
        {
            assert_eq!((g.name, g.distinct_before_exclusions), (name, raw));
            assert_eq!(
                (g.all.targets, g.all.baseline, g.all.enriched),
                (all, base, plus)
            );
            assert_eq!(
                (g.strict.targets, g.strict.baseline, g.strict.enriched),
                (strict, none, none)
            );
        }
        assert_eq!(report.selection.len(), 15);
        for (panels, (arm, candidates, exact)) in report.selection.chunks_exact(5).zip([
            ("frozen", 417, [0, 0, 0, 0]),
            ("operand", 461, [44, 0, 0, 0]),
            ("operand_state", 497, [44, 36, 0, 0]),
        ]) {
            for (p, n) in panels.iter().zip(OBSERVATION_BUDGETS) {
                assert_eq!((p.arm, p.candidates, p.observations), (arm, candidates, n));
                for counts in [p.fixed, p.active] {
                    for (c, size) in counts.into_iter().zip([44, 36, 4, 36]) {
                        assert_eq!(c.exact + c.incorrect + c.ambiguous + c.no_match, size);
                    }
                }
            }
            let full = &panels[4];
            assert_eq!(full.fixed, full.active);
            assert_eq!(full.fixed.map(|c| c.exact), exact);
            assert!(full.fixed.iter().all(|c| c.incorrect + c.ambiguous == 0));
        }
        // Early unique matches outside the grammar can be wrong.
        assert_eq!(report.selection[6].fixed[1].incorrect, 36);
        assert_eq!(report.selection[12].fixed[1].ambiguous, 12);
        // Four active probes identify every representable target but also
        // select wrong programs for 11 nested conditions. Eight resolve them.
        assert_eq!(report.selection[11].active[3].incorrect, 11);
        let eight = &report.selection[12];
        assert_eq!(eight.fixed.map(|c| c.exact), [33, 24, 0, 0]);
        assert_eq!(eight.active.map(|c| c.exact), [44, 36, 0, 0]);
        assert_eq!(eight.active.map(|c| c.no_match), [0, 0, 4, 36]);
        assert!(control::control_transfer(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
        let expected = [
            (2, 2, 0),
            (7, 7, 0),
            (20, 21, 8),
            (53, 58, 20),
            (137, 156, 38),
            (351, 417, 51),
        ];
        assert_eq!(matched.len(), expected.len());
        for (i, (panel, (baseline, enriched, hits))) in matched.iter().zip(expected).enumerate() {
            assert_eq!(panel.budget, i + 1);
            assert_eq!(panel.baseline_reachable, baseline);
            assert_eq!(panel.enriched_reachable, enriched);
            assert_eq!(panel.baseline_hits, hits);
            assert_eq!(panel.enriched_hits, hits);
            assert_eq!(panel.redundant_only_reachable, baseline);
            assert_eq!(panel.branch_only_reachable, enriched);
        }
        let panels = composition_selection(&r2, &r3, &r6, banks).unwrap();
        let tuple = |c: SelectionCounts| [c.exact, c.incorrect, c.ambiguous, c.no_match];
        let expected = [
            (1, [0, 25, 21, 18], [2, 7, 40, 15]),
            (4, [0, 2, 0, 62], [11, 2, 4, 47]),
            (8, [0, 1, 0, 63], [13, 0, 2, 49]),
            (16, [0, 0, 0, 64], [15, 0, 0, 49]),
            (32, [0, 0, 0, 64], [15, 0, 0, 49]),
        ];
        assert_eq!(panels.len(), expected.len());
        for (panel, (n, baseline, enriched)) in panels.iter().zip(expected) {
            assert_eq!(panel.observations, n);
            assert_eq!(tuple(panel.baseline), baseline);
            assert_eq!(tuple(panel.enriched), enriched);
        }
        let active = active_composition_selection(&r2, &r3, &r6, banks).unwrap();
        assert_eq!((active.triple_targets, active.quadruple_targets), (64, 256));
        // Retain every false unique selection: active query choice is not
        // a reliable acceptance gate at small budgets.
        let triple_active = [
            ([0, 29, 2, 33], [5, 5, 31, 23]),
            ([0, 2, 0, 62], [15, 7, 0, 42]),
            ([0, 1, 0, 63], [15, 0, 0, 49]),
            ([0, 0, 0, 64], [15, 0, 0, 49]),
            ([0, 0, 0, 64], [15, 0, 0, 49]),
        ];
        let quadruple_expected = [
            (
                [0, 105, 80, 71],
                [0, 116, 7, 133],
                [0, 30, 165, 61],
                [1, 33, 112, 110],
            ),
            (
                [0, 10, 0, 246],
                [0, 10, 0, 246],
                [3, 13, 15, 225],
                [4, 35, 0, 217],
            ),
            (
                [0, 8, 0, 248],
                [0, 8, 0, 248],
                [4, 8, 9, 235],
                [4, 16, 0, 236],
            ),
            (
                [0, 0, 0, 256],
                [0, 0, 0, 256],
                [4, 3, 0, 249],
                [4, 2, 0, 250],
            ),
            (
                [0, 0, 0, 256],
                [0, 0, 0, 256],
                [4, 0, 0, 252],
                [4, 0, 0, 252],
            ),
        ];
        for (i, panel) in active.triple.iter().enumerate() {
            assert_eq!(panel.observations, panels[i].observations);
            assert_eq!(panel.baseline_fixed, panels[i].baseline);
            assert_eq!(panel.enriched_fixed, panels[i].enriched);
            assert_eq!(tuple(panel.baseline_active), triple_active[i].0);
            assert_eq!(tuple(panel.enriched_active), triple_active[i].1);
        }
        for (i, panel) in active.quadruple.iter().enumerate() {
            let (bf, ba, ef, ea) = quadruple_expected[i];
            assert_eq!(panel.observations, OBSERVATION_BUDGETS[i]);
            assert_eq!(tuple(panel.baseline_fixed), bf);
            assert_eq!(tuple(panel.baseline_active), ba);
            assert_eq!(tuple(panel.enriched_fixed), ef);
            assert_eq!(tuple(panel.enriched_active), ea);
        }
        assert!(composition_transfer(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
        assert!(composition_transfer(&r2, &r3, &r6, [banks[0], banks[1], "invalid"]).is_err());
        let evidence = composition_evidence_loop(&r2, &r3, &r6, banks).unwrap();
        let tuple = |c: EvidenceCounts| {
            [
                c.missing,
                c.ambiguous,
                c.nominees,
                c.wrong_nominees,
                c.contradicted_8,
                c.contradicted_32,
                c.wrong_provisional_32,
                c.exact,
                c.contradicted_final,
            ]
        };
        assert_eq!((evidence[0].targets, evidence[1].targets), (64, 256));
        let expected = [
            [
                [62, 0, 2, 2, 2, 2, 0, 0, 2],
                [62, 0, 2, 2, 2, 2, 0, 0, 2],
                [47, 4, 13, 2, 2, 2, 0, 11, 2],
                [42, 0, 22, 7, 7, 7, 0, 15, 7],
            ],
            [
                [246, 0, 10, 10, 9, 10, 0, 0, 10],
                [246, 0, 10, 10, 9, 10, 0, 0, 10],
                [225, 15, 16, 13, 12, 12, 1, 3, 13],
                [217, 0, 39, 35, 27, 34, 1, 4, 35],
            ],
        ];
        for (panel, rows) in evidence.iter().zip(expected) {
            assert_eq!(tuple(panel.baseline_fixed), rows[0]);
            assert_eq!(tuple(panel.baseline_active), rows[1]);
            assert_eq!(tuple(panel.enriched_fixed), rows[2]);
            assert_eq!(tuple(panel.enriched_active), rows[3]);
        }
        assert!(composition_transfer(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
        assert!(composition_transfer(&r2, &r3, &r6, [banks[0], banks[1], "invalid"]).is_err());
    }
}
