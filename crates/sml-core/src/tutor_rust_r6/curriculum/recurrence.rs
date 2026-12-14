//! R7r. Learn bounded post-test loops, then reuse them in a second lesson.
//! This offline memory never writes to the admitted R7g banks.
use super::{observation_coordinates, verified_tables, Result, TASKS};

const DOMAIN: usize = 1 << 16;
const CAPACITY: usize = 4;
const MAGIC: &[u8; 4] = b"R7r1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Rule {
    body: u8,
    cap: u8,
    stop: u8,
}

// One application, or 2..4 with no stop or either polarity of ten tests.
fn rules() -> impl Iterator<Item = Rule> {
    (1..=4).flat_map(|cap| {
        (0..TASKS as u8).flat_map(move |body| {
            (0..=if cap == 1 { 0 } else { 20 }).map(move |stop| Rule { body, cap, stop })
        })
    })
}

impl Rule {
    fn stops(self, x: u8, b: u8) -> bool {
        if self.stop == 0 {
            return false;
        }
        let predicate = match (self.stop - 1) / 2 {
            0 => x < b,
            1 => x == b,
            bit => x & (1 << (bit - 2)) != 0,
        };
        predicate == (self.stop % 2 == 1)
    }

    fn apply(self, tables: &[Vec<u8>], mut x: u8, b: u8) -> u8 {
        for _ in 0..self.cap {
            x = tables[usize::from(self.body)][index(x, b)];
            if self.stops(x, b) {
                break;
            }
        }
        x
    }

    fn bytes(self) -> [u8; 3] {
        [self.body, self.cap, self.stop]
    }
}

fn index(x: u8, b: u8) -> usize {
    usize::from(u16::from_be_bytes([x, b]))
}

#[derive(Clone, Copy)]
struct Program {
    rule: Rule,
    then: Option<usize>,
}

impl Program {
    fn at(self, tables: &[Vec<u8>], p: usize) -> u8 {
        let [a, b] = (p as u16).to_be_bytes();
        let x = self.rule.apply(tables, a, b);
        self.then.map_or(x, |i| tables[i][index(x, b)])
    }
}

/// A program made available only after exact comparison with a reference.
pub struct Skill<'a> {
    tables: &'a [Vec<u8>],
    program: Program,
}

impl Skill<'_> {
    pub fn predict(&self, a: u8, b: u8) -> u8 {
        self.program.at(self.tables, index(a, b))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub candidates: usize,
    /// Distinct selection coordinates. The final exam is counted separately.
    pub labels: usize,
    pub selection_predictions: usize,
    /// Includes any additional checks for semantic duplicates during learning.
    pub exam_comparisons: usize,
}

pub struct Report<'a> {
    pub skill: Option<Skill<'a>>,
    pub counts: Counts,
}

fn check(reference: &[u8]) -> Result<()> {
    if reference.len() != DOMAIN {
        return Err("R7r requires exactly 65536 reference bytes".into());
    }
    Ok(())
}

fn examine(tables: &[Vec<u8>], p: Program, reference: &[u8], counts: &mut Counts) -> bool {
    reference.iter().enumerate().all(|(i, &y)| {
        counts.exam_comparisons += 1;
        p.at(tables, i) == y
    })
}

fn search<'a>(
    tables: &'a [Vec<u8>],
    mut pool: Vec<Program>,
    reference: &[u8],
) -> Result<Report<'a>> {
    check(reference)?;
    let mut counts = Counts {
        candidates: pool.len(),
        ..Counts::default()
    };
    for p in observation_coordinates() {
        if pool.len() <= 1 {
            break;
        }
        counts.labels += 1;
        counts.selection_predictions += pool.len();
        pool.retain(|candidate| candidate.at(tables, p) == reference[p]);
    }
    // Multiple programs can agree on all 32 probes. Test survivors in
    // canonical order without feeding exam results back as training labels.
    let skill = pool
        .into_iter()
        .find(|&p| examine(tables, p, reference, &mut counts))
        .map(|program| Skill { tables, program });
    Ok(Report { skill, counts })
}

/// Stores at most four verified rules in insertion order. Snapshots contain
/// instructions only. The caller supplies independent references on reload.
pub struct LoopMemory {
    tables: Vec<Vec<u8>>,
    saved: Vec<Rule>,
}

impl LoopMemory {
    pub fn new(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<Self> {
        let mut tables = verified_tables(r2, r3, r6, banks)?;
        tables.truncate(TASKS);
        Ok(Self {
            tables,
            saved: vec![],
        })
    }

    /// Retain the first exact rule. Relearning it is idempotent.
    pub fn learn(&mut self, reference: &[u8]) -> Result<Report<'_>> {
        let pool = rules().map(|rule| Program { rule, then: None }).collect();
        let mut report = search(&self.tables, pool, reference)?;
        if let Some(skill) = &report.skill {
            let rule = skill.program.rule;
            // A reloaded rule may use a different encoding for the same
            // function. Never spend a second slot on an exact alias.
            if !self.saved.contains(&rule)
                && !self.saved.iter().any(|&saved| {
                    examine(
                        &self.tables,
                        Program {
                            rule: saved,
                            then: None,
                        },
                        reference,
                        &mut report.counts,
                    )
                })
            {
                if self.saved.len() == CAPACITY {
                    return Err("R7r memory full".into());
                }
                self.saved.push(rule);
            }
        }
        Ok(report)
    }

    pub fn recall(&self, slot: usize) -> Option<Skill<'_>> {
        let rule = *self.saved.get(slot)?;
        Some(Skill {
            tables: &self.tables,
            program: Program { rule, then: None },
        })
    }

    /// Compose one saved loop with one R6 operation. The result is ephemeral.
    pub fn transfer_saved_only(&self, reference: &[u8]) -> Result<Report<'_>> {
        self.compose(self.saved.iter().copied(), reference)
    }

    /// Try remembered rules first. A miss explores the remaining grammar
    /// without retrying any saved program or modifying the memory.
    pub fn transfer(&self, reference: &[u8]) -> Result<Report<'_>> {
        let first = self.transfer_saved_only(reference)?;
        if first.skill.is_some() {
            return Ok(first);
        }
        let mut rest = self.compose(rules().filter(|r| !self.saved.contains(r)), reference)?;
        rest.counts.candidates += first.counts.candidates;
        // Both searches use prefixes of the same coordinate schedule.
        rest.counts.labels = rest.counts.labels.max(first.counts.labels);
        rest.counts.selection_predictions += first.counts.selection_predictions;
        rest.counts.exam_comparisons += first.counts.exam_comparisons;
        Ok(rest)
    }

    /// Same task without access to saved rules. Search every loop and suffix.
    pub fn transfer_from_scratch(&self, reference: &[u8]) -> Result<Report<'_>> {
        self.compose(rules(), reference)
    }

    fn compose(&self, loops: impl Iterator<Item = Rule>, reference: &[u8]) -> Result<Report<'_>> {
        let pool = loops
            .flat_map(|rule| {
                (0..TASKS).map(move |i| Program {
                    rule,
                    then: Some(i),
                })
            })
            .collect();
        search(&self.tables, pool, reference)
    }

    pub fn snapshot(&self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(self.saved.iter().flat_map(|r| r.bytes()));
        bytes
    }

    /// Reject malformed records and re-examine every program before changing
    /// memory. Only a fresh instance can accept a snapshot.
    pub fn reload(&mut self, bytes: &[u8], references: &[&[u8]]) -> Result<()> {
        if !self.saved.is_empty()
            || references.len() > CAPACITY
            || bytes.len() != MAGIC.len() + 3 * references.len()
            || !bytes.starts_with(MAGIC)
        {
            return Err("invalid R7r snapshot or nonempty destination".into());
        }
        let mut verified = Vec::new();
        for (code, &reference) in bytes[MAGIC.len()..].chunks_exact(3).zip(references) {
            check(reference)?;
            let rule = rules()
                .find(|r| r.bytes() == code)
                .ok_or("invalid R7r instruction")?;
            let p = Program { rule, then: None };
            if references[..verified.len()].contains(&reference)
                || !examine(&self.tables, p, reference, &mut Counts::default())
            {
                return Err("duplicate or unverified R7r rule".into());
            }
            verified.push(rule);
        }
        self.saved = verified;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
