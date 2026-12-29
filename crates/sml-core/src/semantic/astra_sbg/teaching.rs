//! Offline Tutor contract only. This module has no trainer, learner weights,
//! reader labels, solver, answer path or promotion switch.
use super::review::{Finding, Spent};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skill {
    Identity,
    Roles,
    Direction,
    Time,
    Scope,
    Coreference,
    Units,
    Conservation,
    Relevance,
    Indeterminacy,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Bind,
    Rebind,
    Split,
    Project,
    Reunite,
    RequestAlternative,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    pub skill: Skill,
    /// Opaque reference to a missing distinction provided by the reader.
    pub distinction: u64,
    pub remaining: Spent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partition {
    Train,
    Independent,
    Retention,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    pub id: u64,
    pub family: u64,
    pub source: u64,
    pub partition: Partition,
    pub skill: Skill,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Duplicate,
    Leakage,
    Unauthorized,
    Unmatched,
    Missing,
    InvalidBudget,
}
/// Split once by family and source, using an externally authorized TRAIN
/// inventory. Evaluation labels cannot enter the offline interface.
pub struct Inventory(BTreeMap<u64, Case>, u64);
impl Inventory {
    pub fn checked(
        version: u64,
        cases: &[Case],
        authorized: &BTreeSet<u64>,
    ) -> Result<Self, Error> {
        let mut rows = BTreeMap::new();
        let mut families = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for &case in cases {
            if rows.insert(case.id, case).is_some() {
                return Err(Error::Duplicate);
            }
            if authorized.contains(&case.id) != (case.partition == Partition::Train) {
                return Err(Error::Unauthorized);
            }
            for (table, key) in [(&mut families, case.family), (&mut sources, case.source)] {
                if table
                    .insert(key, case.partition)
                    .is_some_and(|s| s != case.partition)
                {
                    return Err(Error::Leakage);
                }
            }
        }
        if !authorized.iter().all(|id| rows.contains_key(id)) {
            return Err(Error::Missing);
        }
        if version == 0 {
            return Err(Error::Missing);
        }
        Ok(Self(rows, version))
    }
    pub fn lesson(
        &self,
        id: u64,
        need: Need,
        action: Action,
        exam: u64,
        finding: Finding,
        credit: Credit,
    ) -> Result<Lesson, Error> {
        let case = self.0.get(&id).ok_or(Error::Missing)?;
        if case.partition != Partition::Train
            || case.skill != need.skill
            || exam == 0
            || exam == case.source
            || credit.case != id
            || credit.source != case.source
            || credit.verifier != exam
            || credit.inventory != self.1
            || credit.distinction != need.distinction
            || credit.budget != need.remaining
            || credit.action != action
        {
            return Err(Error::Unauthorized);
        }
        Ok(Lesson {
            case: *case,
            need,
            action,
            exam,
            finding,
            credit,
        })
    }
    /// Request a strict paired retest. No population count can substitute
    /// for the independent and retained case lists.
    pub fn audit(&self, rows: &[Retest]) -> Result<BTreeMap<Skill, Counts>, Error> {
        let mut seen = BTreeSet::new();
        let mut report = BTreeMap::<Skill, Counts>::new();
        for row in rows {
            if !seen.insert(row.case) {
                return Err(Error::Duplicate);
            }
            let c = self.0.get(&row.case).ok_or(Error::Missing)?;
            if c.partition == Partition::Train {
                return Err(Error::Leakage);
            }
            let counts = report.entry(c.skill).or_default();
            if c.partition == Partition::Independent {
                counts.independent += 1;
                counts.passed_after_reload += usize::from(row.reloaded);
            } else {
                counts.retention += 1;
                counts.retained += usize::from(row.baseline && row.reloaded);
                counts.previously_passed += usize::from(row.baseline);
            }
            counts.lost += usize::from(row.baseline && !row.reloaded);
            counts.reload_changes += usize::from(row.candidate != row.reloaded);
            counts.new_collisions += usize::from(row.separated_before && !row.separated_after);
        }
        if rows.is_empty()
            || self
                .0
                .values()
                .any(|c| c.partition != Partition::Train && !seen.contains(&c.id))
        {
            return Err(Error::Missing);
        }
        Ok(report)
    }
}

pub struct Lesson {
    case: Case,
    need: Need,
    action: Action,
    exam: u64,
    finding: Finding,
    credit: Credit,
}
impl Lesson {
    pub fn evidence(&self) -> (Case, Need, Action, u64, Finding, Credit) {
        (
            self.case,
            self.need,
            self.action,
            self.exam,
            self.finding,
            self.credit,
        )
    }
}
pub trait OfflineTutor {
    type Policy: FrozenPolicy;
    fn learn(self, train: &[Lesson]) -> Self::Policy;
}
pub trait FrozenPolicy {
    fn propose(&self, need: Need) -> Option<Action>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arm {
    pub action: Action,
    pub distinction: u64,
    pub features: [u64; 2],
    pub enabled: [bool; 2],
    pub case: u64,
    pub source: u64,
    pub verifier: u64,
    pub inventory: u64,
    pub budget: Spent,
    pub passed: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credit {
    action: Action,
    distinction: u64,
    budget: Spent,
    features: [u64; 2],
    case: u64,
    source: u64,
    verifier: u64,
    inventory: u64,
    a_without_b: i8,
    b_without_a: i8,
    a_given_b: i8,
    b_given_a: i8,
    interaction: i8,
}
impl Credit {
    pub fn features(self) -> [u64; 2] {
        self.features
    }
    pub fn individual(self) -> [i8; 2] {
        [self.a_without_b, self.b_without_a]
    }
    pub fn conditional(self) -> [i8; 2] {
        [self.a_given_b, self.b_given_a]
    }
    pub fn interaction(self) -> i8 {
        self.interaction
    }
}
/// Fixed cell order [00, 10, 01, 11], from a single paired exam. A positive joint effect
/// is insufficient to credit either mutation in isolation.
pub fn factorial(arms: [Arm; 4]) -> Result<Credit, Error> {
    let baseline = arms[0];
    let b = baseline.budget;
    if b.cycles == 0
        || b.candidates == 0
        || b.candidates > 12
        || b.expressions > 2048
        || b.tree_ops > 3
    {
        return Err(Error::InvalidBudget);
    }
    if baseline.features[0] == baseline.features[1]
        || arms.map(|arm| arm.enabled)
            != [[false, false], [true, false], [false, true], [true, true]]
        || arms.iter().any(|a| {
            Arm {
                enabled: baseline.enabled,
                passed: baseline.passed,
                ..*a
            } != baseline
        })
    {
        return Err(Error::Unmatched);
    }
    let [none, a, b, both] = arms.map(|arm| i8::from(arm.passed));
    Ok(Credit {
        action: baseline.action,
        distinction: baseline.distinction,
        budget: baseline.budget,
        features: baseline.features,
        case: baseline.case,
        source: baseline.source,
        verifier: baseline.verifier,
        inventory: baseline.inventory,
        a_without_b: a - none,
        b_without_a: b - none,
        a_given_b: both - b,
        b_given_a: both - a,
        interaction: both - a - b + none,
    })
}

pub struct Retest {
    pub case: u64,
    pub baseline: bool,
    pub candidate: bool,
    pub reloaded: bool,
    pub separated_before: bool,
    pub separated_after: bool,
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub independent: usize,
    pub passed_after_reload: usize,
    pub retention: usize,
    pub previously_passed: usize,
    pub retained: usize,
    pub lost: usize,
    pub reload_changes: usize,
    pub new_collisions: usize,
}
impl Counts {
    pub fn veto(&self) -> bool {
        self.independent == 0
            || self.retention == 0
            || self.previously_passed == 0
            || self.passed_after_reload != self.independent
            || self.lost + self.reload_changes + self.new_collisions > 0
    }
}
#[cfg(test)]
mod tests;
