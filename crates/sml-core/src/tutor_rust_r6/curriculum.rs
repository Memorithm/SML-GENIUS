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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tutor_rust_r2, tutor_rust_r3};

    #[test]
    fn new_objectives_extend_r6_memory_and_pass_exhaustive_exams() {
        let r2 = tutor_rust_r2::induce(&tutor_rust_r2::fixture()).unwrap();
        let r3 = tutor_rust_r3::induce(&r2, &tutor_rust_r3::fixture()).unwrap();
        let r6 = super::super::induce(&r2, &r3, &super::super::fixture()).unwrap();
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
        }
    }
}
