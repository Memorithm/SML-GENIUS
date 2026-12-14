//! R8b. Identify a candidate from the latest retained bindings without
//! a task key. The tree is derived in memory and observes no teacher
//! during construction. A nomination still requires an independent exam.
use super::*;

pub mod novelty;

const WINDOW: usize = 64;
const SCAN: usize = 4096;

#[derive(Clone, Copy)]
pub enum Strategy {
    FirstDisagreement,
    Balanced,
}

pub enum Identification<'a> {
    /// Agreement with all answers so far cannot establish a novel task.
    Proposed(&'a Playback<'a>),
    Outside,
    Unresolved,
}

enum Node<'a> {
    Empty,
    Unresolved,
    Unique(Playback<'a>),
    Split(u16, Vec<(u8, Node<'a>)>),
}

/// An immutable index. Rebuild after further study. Equal binding
/// codes are merged even if several keys use them.
pub struct Recognizer<'a> {
    root: Node<'a>,
    bindings: usize,
    evaluations: usize,
}

impl Notebook<'_> {
    pub fn recognizer(&self, strategy: Strategy) -> Recognizer<'_> {
        self.compile(strategy, self.history.values().filter_map(|v| v.last()))
    }

    /// Include superseded revisions when deciding if a function has ever
    /// been archived. Keys and revision numbers are absent from the tree.
    pub fn archive_recognizer(&self, strategy: Strategy) -> Recognizer<'_> {
        self.compile(strategy, self.history.values().flatten())
    }

    fn compile<'s>(
        &'s self,
        strategy: Strategy,
        bindings: impl Iterator<Item = &'s Binding>,
    ) -> Recognizer<'s> {
        let codes: std::collections::BTreeSet<_> = bindings.map(|b| b.0).collect();
        let bindings = codes.len();
        let candidates = codes
            .into_iter()
            .map(|c| {
                self.playback(Binding(c))
                    .expect("validated notebook binding")
            })
            .collect();
        let mut evaluations = 0;
        let root = Node::build(candidates, strategy, LIMIT, &mut evaluations);
        Recognizer {
            root,
            bindings,
            evaluations,
        }
    }
}

impl<'a> Node<'a> {
    fn build(
        mut pool: Vec<Playback<'a>>,
        strategy: Strategy,
        depth: usize,
        work: &mut usize,
    ) -> Self {
        match pool.len() {
            0 => return Self::Empty,
            1 => return Self::Unique(pool.pop().unwrap()),
            _ if depth == 0 => return Self::Unresolved,
            _ => {}
        }
        let mut best = None;
        let mut score = pool.len() * pool.len();
        // Each coordinate can return at most TASKS operation values.
        // An even partition is a lower bound even when tables coincide.
        let q = pool.len() / TASKS;
        let r = pool.len() % TASKS;
        let optimum = TASKS * q * q + r * (2 * q + 1);
        // Search the first window for the smallest sum of squared bucket
        // sizes. When the window is unanimous, take the next disagreement.
        // Limiting scans can only cause abstention.
        for n in 0..SCAN {
            let p = (n as u16).wrapping_mul(40503).wrapping_add(0x1234);
            let [a, b] = p.to_be_bytes();
            if TRAIN.contains(&(a, b)) || DEV.contains(&(a, b)) {
                continue;
            }
            let mut buckets = [0usize; 256];
            let mut cost = 0;
            for play in &pool {
                *work += 1;
                let bin = &mut buckets[usize::from(play.predict(a, b))];
                cost += 2 * *bin + 1;
                *bin += 1;
                // Adding another prediction only raises the cost.
                if cost >= score {
                    break;
                }
            }
            if cost < score {
                best = Some(p);
                score = cost;
            }
            if best.is_some()
                && (matches!(strategy, Strategy::FirstDisagreement)
                    || score == optimum
                    || n + 1 >= WINDOW)
            {
                break;
            }
        }
        let Some(p) = best else {
            return Self::Unresolved;
        };
        let [a, b] = p.to_be_bytes();
        let mut branches = BTreeMap::<u8, Vec<_>>::new();
        *work += pool.len();
        for play in pool {
            branches.entry(play.predict(a, b)).or_default().push(play);
        }
        Self::Split(
            p,
            branches
                .into_iter()
                .map(|(y, group)| (y, Self::build(group, strategy, depth - 1, work)))
                .collect(),
        )
    }
}

impl Recognizer<'_> {
    pub fn binding_count(&self) -> usize {
        self.bindings
    }

    /// Calls to stored predictors while compiling the tree.
    pub fn build_predictions(&self) -> usize {
        self.evaluations
    }

    /// Validate one nomination against an independent complete reference.
    /// Counts cover this query only. Tree construction is reported separately.
    pub fn recognize(&self, reference: &[u8], budget: usize) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R8b needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let choice = self.nominate(budget, |a, b| {
            counts.labels += 1;
            counts.coordinates_inspected += 1;
            reference[usize::from(u16::from_be_bytes([a, b]))]
        });
        let outcome = match choice {
            Identification::Outside => Outcome::Outside,
            Identification::Unresolved => Outcome::Unresolved,
            Identification::Proposed(play) => {
                Skill { ..play.0 }.examine(reference, None, &mut counts)
            }
        };
        Ok(Report { counts, outcome })
    }

    /// Ask at most min(budget,64) distinct questions. No reference table,
    /// teacher feedback from an exam or insertion into the notebook.
    pub fn nominate(&self, budget: usize, mut ask: impl FnMut(u8, u8) -> u8) -> Identification<'_> {
        let mut remaining = budget.min(LIMIT);
        let mut node = &self.root;
        loop {
            match node {
                Node::Empty => return Identification::Outside,
                Node::Unresolved => return Identification::Unresolved,
                Node::Unique(play) => return Identification::Proposed(play),
                Node::Split(p, branches) => {
                    if remaining == 0 {
                        return Identification::Unresolved;
                    }
                    remaining -= 1;
                    let [a, b] = p.to_be_bytes();
                    let answer = ask(a, b);
                    let Some((_, child)) = branches.iter().find(|(y, _)| *y == answer) else {
                        return Identification::Outside;
                    };
                    node = child;
                }
            }
        }
    }
}
