//! Bounded objectives built by composing certified R6a programs.
use super::{compile_sources, memory, oracle as prior_oracle, restore, Expr, Program, Result};
use super::{Temp, DEV, TASKS, TEACHER_OPERATIONS, TRAIN};
use std::fs;

pub const TRAIN_MARKER: &str = "SML_TUTOR_R7G_TRAIN_V1";
const BANK_MARKER: &str = "SML_TUTOR_R7G_BANK_V1";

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

fn two_call_closure(tables: &[Vec<u8>]) -> std::collections::BTreeSet<Vec<u8>> {
    let mut closure: std::collections::BTreeSet<_> = tables.iter().cloned().collect();
    for first in tables {
        for second in tables {
            closure.insert(compose_tables(first, second));
        }
    }
    closure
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
    use std::collections::BTreeSet;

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

    // Build both hypothesis spaces before evaluating the target family.
    let baseline = two_call_closure(&tables[..TASKS]);
    let enriched = two_call_closure(&tables);
    if !baseline.is_subset(&enriched) {
        return Err("enriched closure lost baseline skills".into());
    }
    let singles: BTreeSet<_> = tables.into_iter().collect();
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
    Ok(TransferReport {
        targets: targets.len(),
        baseline_reachable: baseline.len(),
        enriched_reachable: enriched.len(),
        baseline_hits: targets.intersection(&baseline).count(),
        enriched_hits: targets.intersection(&enriched).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tutor_rust_r2, tutor_rust_r3};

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
        assert!(composition_transfer(&r2, &r3, &r6, [banks[1], banks[0], banks[2]]).is_err());
        assert!(composition_transfer(&r2, &r3, &r6, [banks[0], banks[1], "invalid"]).is_err());
    }
}
