//! DEV-only replay. An attempt consumes one of the same six frozen Lean cells
//! for every arm. Unknown outcomes never count as proofs.
use serde::Deserialize;
use serde_json::{json, Value};
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use sml_tutor::langlands::{
    routing::TAILS,
    routing04::{Policy, ARMS},
};
use std::collections::{BTreeMap, BTreeSet};

const DEV: &str = "49ffa8045474d445729fcce0d6717e16b90245143e731e27d5e8ae207fabb22c";
const FRESH: &str = "df95ee0a5dddab2bc57ebc1a1881df0b3437ab06f5585c511f70c1c981e60a8e";
const CANDIDATE: usize = ARMS.len() - 1;

#[derive(Deserialize)]
struct Task {
    id: String,
    split: String,
    sha256: String,
    statement: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Verified,
    Failed,
    Timeout,
    OracleError,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    statement_sha256: String,
    solved: [bool; 6],
    status: [Status; 6],
}

impl Row {
    fn validate(&self, task: &Task) -> Result<(), String> {
        if self.id != task.id
            || task.split != "valid"
            || self.statement_sha256 != task.sha256
            || task.sha256 != hex(&sha256(task.statement.as_bytes()))
            || self.solved != self.status.map(|s| matches!(s, Status::Verified))
        {
            return Err("unbound or inconsistent DEV row".into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Matrix {
    split: String,
    tasks: String,
    grammar: [String; 6],
    rows: Vec<Row>,
}

fn read(tasks: &[u8], matrix: &[u8]) -> Result<(Vec<Task>, Matrix), String> {
    let digest = hex(&sha256(tasks));
    let n = match digest.as_str() {
        DEV => 244,
        FRESH => 24,
        _ => return Err("unknown DEV roster".into()),
    };
    let tasks = std::str::from_utf8(tasks)
        .map_err(|e| e.to_string())?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Task>, _>>()
        .map_err(|e| e.to_string())?;
    let m: Matrix = serde_json::from_slice(matrix).map_err(|e| e.to_string())?;
    if m.split != "valid"
        || m.tasks != digest
        || m.grammar != TAILS
        || m.rows.len() != n
        || tasks.len() != n
        || tasks.iter().map(|t| &t.id).collect::<BTreeSet<_>>().len() != n
    {
        return Err("unexpected DEV provenance, grammar or denominator".into());
    }
    for (task, row) in tasks.iter().zip(&m.rows) {
        row.validate(task)?;
    }
    Ok((tasks, m))
}

#[derive(Default)]
struct Arm {
    hits: Vec<bool>,
    attempts: usize,
    unresolved: usize,
    calls: [usize; 6],
}

impl Arm {
    fn observe(&mut self, row: &Row, choices: &[u8]) {
        let mut unknown = false;
        for &id in choices {
            let i = usize::from(id);
            self.attempts += 1;
            self.calls[i] += 1;
            match row.status[i] {
                Status::Verified => {
                    self.hits.push(true);
                    return;
                }
                Status::Failed => {}
                Status::Timeout | Status::OracleError => unknown = true,
            }
        }
        self.hits.push(false);
        self.unresolved += usize::from(unknown);
    }

    fn count(&self) -> usize {
        self.hits.iter().filter(|&&b| b).count()
    }
}

pub(super) fn coverage(tasks: &[u8], matrix: &[u8]) -> Result<Value, String> {
    let (_, m) = read(tasks, matrix)?;
    let mut oracle = Arm::default();
    for row in &m.rows {
        oracle.observe(row, &[0, 1, 2, 3, 4, 5]);
    }
    let singles = std::array::from_fn::<_, 6, _>(|i| m.rows.iter().filter(|r| r.solved[i]).count());
    let mut pairs = BTreeMap::new();
    for (i, a) in TAILS.iter().enumerate() {
        for (j, b) in TAILS.iter().enumerate().skip(i + 1) {
            pairs.insert(
                format!("{a}+{b}"),
                m.rows.iter().filter(|r| r.solved[i] || r.solved[j]).count(),
            );
        }
    }
    Ok(json!({
        "tasks": m.tasks, "matrix": hex(&sha256(matrix)), "n": m.rows.len(),
        "verified_union": oracle.count(), "upper_if_unresolved": oracle.count()+oracle.unresolved,
        "grammar": TAILS, "singles": singles, "pairs": pairs,
        "hindsight_only": {"best_single": singles.iter().max(), "best_pair": pairs.values().max()}
    }))
}

// Gains and losses are always from the candidate's point of view.
fn paired(candidate: &[bool], other: &[bool]) -> (usize, usize) {
    candidate
        .iter()
        .zip(other)
        .fold((0, 0), |(g, l), (&c, &b)| {
            (g + usize::from(c && !b), l + usize::from(b && !c))
        })
}

fn summarize(arms: &[Arm; ARMS.len()]) -> Value {
    let candidate = &arms[CANDIDATE];
    let best = arms[..CANDIDATE].iter().map(Arm::count).max().unwrap();
    let mut leaders = Vec::new();
    let mut union = vec![false; candidate.hits.len()];
    let mut strict = true;
    let mut reports = BTreeMap::new();
    for (i, arm) in arms.iter().enumerate() {
        let (gains, losses) = paired(&candidate.hits, &arm.hits);
        if i != CANDIDATE {
            for (hit, &solved) in union.iter_mut().zip(&arm.hits) {
                *hit |= solved;
            }
            if arm.count() == best {
                leaders.push(ARMS[i]);
                strict &= gains > 0 && losses == 0;
            }
        }
        reports.insert(
            ARMS[i],
            json!({
                "verified": arm.count(), "attempts": arm.attempts, "calls": arm.calls,
                "unresolved": arm.unresolved, "candidate_gains": gains, "candidate_losses": losses
            }),
        );
    }
    let (gains, losses) = paired(&candidate.hits, &union);
    json!({
        "arms": reports, "best_controls": leaders, "strict_vs_all_best_verified": strict,
        "strict_with_complete_verdicts": strict && arms.iter().all(|a| a.unresolved==0),
        "vs_control_union": {"candidate_gains": gains, "candidate_losses": losses}
    })
}

fn anchored(first: u8) -> [u8; 2] {
    [4, if first == 4 { 1 } else { first }]
}

pub(super) fn compare(tasks: &[u8], matrix: &[u8], policy: &Policy) -> Result<Value, String> {
    let (roster, m) = read(tasks, matrix)?;
    let mut one = ARMS.map(|_| Arm::default());
    let mut anchor = ARMS.map(|_| Arm::default());
    let mut free = ARMS.map(|_| Arm::default());
    for (task, row) in roster.iter().zip(&m.rows) {
        let body = task
            .statement
            .strip_prefix("theorem ")
            .and_then(|s| s.strip_prefix(&task.id))
            .ok_or("bad theorem header")?;
        for (i, pair) in policy.choices(body)?.into_iter().enumerate() {
            if pair[0] == pair[1] || pair.iter().any(|&a| usize::from(a) >= TAILS.len()) {
                return Err("invalid top two".into());
            }
            one[i].observe(row, &pair[..1]);
            anchor[i].observe(row, &anchored(pair[0]));
            free[i].observe(row, &pair);
        }
    }
    Ok(json!({
        "tasks": m.tasks, "matrix": hex(&sha256(matrix)), "n": roster.len(),
        "candidate": ARMS[CANDIDATE], "grammar": TAILS,
        "pass_at_1": summarize(&one), "anchored_at_2": summarize(&anchor),
        "free_at_2": summarize(&free)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Status::{Failed, OracleError, Timeout, Verified};

    fn row() -> Row {
        Row {
            id: "local".into(),
            statement_sha256: hex(&sha256(b"statement")),
            solved: [false, true, false, false, true, false],
            status: [Failed, Verified, Timeout, Failed, Verified, OracleError],
        }
    }

    #[test]
    fn only_a_verified_cell_counts_and_lookup_stops_after_success() {
        let mut arm = Arm::default();
        arm.observe(&row(), &[2, 5]);
        arm.observe(&row(), &[2, 1]);
        arm.observe(&row(), &anchored(1));
        assert_eq!(arm.hits, [false, true, true]);
        assert_eq!((arm.attempts, arm.unresolved), (5, 1));
        assert_eq!(anchored(4), [4, 1]);
        assert_eq!(anchored(0), [4, 0]);
    }

    #[test]
    fn positive_net_without_retention_against_each_tied_control_is_rejected() {
        let mut arms = ARMS.map(|_| Arm {
            hits: vec![true, false, false],
            ..Arm::default()
        });
        arms[CANDIDATE].hits = vec![true, true, false];
        assert_eq!(summarize(&arms)["strict_vs_all_best_verified"], true);
        assert_eq!(summarize(&arms)["strict_with_complete_verdicts"], true);
        arms[1].unresolved = 1;
        assert_eq!(summarize(&arms)["strict_with_complete_verdicts"], false);
        arms[1].hits = vec![false, false, true];
        assert_eq!(paired(&arms[CANDIDATE].hits, &arms[1].hits), (2, 1));
        assert_eq!(summarize(&arms)["strict_vs_all_best_verified"], false);
    }

    #[test]
    fn reject_foreign_rosters_and_inconsistent_proof_flags() {
        assert!(coverage(b"untrusted", b"{}").is_err());
        let mut r = row();
        let mut task = Task {
            id: r.id.clone(),
            split: "valid".into(),
            sha256: r.statement_sha256.clone(),
            statement: "statement".into(),
        };
        r.validate(&task).unwrap();
        r.solved[5] = true;
        assert!(r.validate(&task).is_err());
        task.statement.push(' ');
        assert!(row().validate(&task).is_err());
    }
}
