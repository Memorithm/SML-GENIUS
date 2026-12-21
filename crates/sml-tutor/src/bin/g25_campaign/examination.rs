//! All 289 prediction files are frozen before examination. Same routes, same
//! amount of work and raw shadow parity are mandatory before any HANS mapping.
use super::super::{path as old, review::parsed};
use super::{generation, panels, path, pinned, read, Digest, Result, PREVIOUS, TRIALS};
use sml_core::tutor::posit_nli::{progressive::Retention, Review};
use std::collections::BTreeMap;

const HISTORICAL: &str = "e7d413c24b635a21fd446f798dc16346a3f049d2def5157cc7c0e85bc5aeb4d5";
fn checkpoint(stem: &str, arm: &str) -> Result<Vec<u8>> {
    read(
        if PREVIOUS.contains(&arm) {
            old(stem, arm)
        } else {
            path(stem, arm)
        },
        12 << 20,
    )
}
fn ids(bytes: &[u8], page: u8) -> Result<Vec<u16>> {
    let mut list = Vec::new();
    let mut empty = false;
    for pair in bytes.chunks_exact(2) {
        let x = u16::from_le_bytes([pair[0], pair[1]]);
        if x == u16::MAX {
            empty = true;
            continue;
        }
        if empty || x >= 25000 || x % 2 != u16::from(page) || list.contains(&x) {
            return Err("invalid unit".into());
        }
        list.push(x);
    }
    list.sort_unstable();
    Ok(list)
}
fn validate(row: &[u8], mode: &str) -> Result<bool> {
    let class = row[0];
    let direct = row[2];
    if class > 2 || row[1] > 1 || !(direct <= 2 || direct == 255) {
        return Err("invalid output".into());
    }
    let original = ids(&row[5..13], row[1])?;
    let learned = ids(&row[13..21], row[1])?;
    if original.len() != learned.len() {
        return Err("unequal budget".into());
    }
    let strict = u8::from(direct != 255 && !learned.is_empty());
    let expected = match mode {
        "shadow" => [0, 0],
        "selection" => [1, 0],
        "relations" => [0, 1],
        "conservative" => [strict, strict],
        "joint" | "blind-joint" | "swap-joint" => [1, 1],
        _ => return Err("invalid variant".into()),
    };
    if row[3..5] != expected || expected[1] == 1 && direct != 255 && class != direct {
        return Err("unmatched application".into());
    }
    Ok(original != learned)
}
type Decisions = BTreeMap<&'static str, Vec<u8>>;
fn measure(stem: &str, labels: &[u8], pred: &Decisions, from: &str, to: &str) -> Result<Review> {
    let r = Review::examine(labels, &pred[from], &pred[to])?;
    let totals = r
        .matrix
        .iter()
        .fold([0u64; 3], |a, b| std::array::from_fn(|i| a[i] + b[i]));
    println!("panel={stem} from={from} to={to} n={} correct={} gains={} losses={} changes={} retained={} predicted={totals:?}",
        labels.len(),r.correct,r.gains,r.losses,r.changed,r.check_retention().is_ok());
    Ok(r)
}
fn grouped(labels: &[u8], a: &[u8], b: &[u8], mode: &str) -> Result<()> {
    if labels.len() != 100000 || a.len() != labels.len() || b.len() != a.len() {
        return Err("invalid contrast panel".into());
    }
    let (mut old, mut now, mut gains, mut losses, mut squares, mut varied, mut both) =
        (0, 0, 0, 0, 0, 0, 0);
    for i in (0..labels.len()).step_by(2) {
        let hits = |v: &[u8]| i32::from(v[i] == labels[i]) + i32::from(v[i + 1] == labels[i + 1]);
        let (x, y) = (hits(a), hits(b));
        old += i32::from(x == 2);
        now += i32::from(y == 2);
        gains += i32::from(x != 2 && y == 2);
        losses += i32::from(x == 2 && y != 2);
        squares += (x - y).pow(2);
        if labels[i] != labels[i + 1] {
            varied += 1;
            both += i32::from(y == 2);
        }
    }
    println!("groups=50000 from=full to={mode} prior_both={old} both={now} gains={gains} losses={losses} distinct_labels={varied} both_distinct={both} delta_squares={squares}");
    Ok(())
}
pub(super) fn check(pin: Digest) -> Result<()> {
    let mut hashes = BTreeMap::new();
    let mut history = Vec::new();
    for stem in panels() {
        for arm in PREVIOUS.into_iter().chain(TRIALS) {
            let sha = Digest::of(&checkpoint(stem, arm)?);
            if stem != "paired" && PREVIOUS.contains(&arm) {
                history.extend(sha.0);
            }
            hashes.insert((stem, arm), sha);
        }
    }
    if Digest::of(&history).to_hex() != HISTORICAL {
        return Err("historical prediction drift".into());
    }
    println!("historical=160 parity=exact digest={HISTORICAL}");
    let mut regressions = [0; 4];
    let mut forgotten = [0; 4];
    for stem in panels() {
        let input = pinned(&format!("{stem}.input"))?;
        let source = Digest::of(input.as_bytes());
        let n = input.lines().count();
        let mut pred = Decisions::new();
        let mut raw_full = Vec::new();
        let mut shadow = Vec::new();
        for arm in PREVIOUS.into_iter().chain(TRIALS) {
            let raw = checkpoint(stem, arm)?;
            if Digest::of(&raw) != hashes[&(stem, arm)] {
                return Err("changed receipt".into());
            }
            if PREVIOUS.contains(&arm) {
                let (classes, _) = parsed(&raw, source, generation(), n, arm)?;
                pred.insert(arm, classes);
                if arm == "full" {
                    raw_full = raw;
                }
                continue;
            }
            if raw.len() != 96 + 21 * n
                || raw[..32] != source.0
                || raw[32..64] != generation().0
                || raw[64..96] != pin.0
            {
                return Err("unaligned policy or input".into());
            }
            let mut answers = Vec::with_capacity(n);
            for (i, row) in raw[96..].chunks_exact(21).enumerate() {
                let different = validate(row, arm)?;
                let prior = &raw_full[64 + 10 * i..74 + 10 * i];
                if !matches!(arm, "blind-joint" | "swap-joint") {
                    if row[1] != prior[1] || row[5..13] != prior[2..] {
                        return Err("historical route changed".into());
                    }
                    if arm == "shadow" {
                        if row[0] != prior[0] {
                            return Err("shadow changed prediction".into());
                        }
                    } else {
                        let reference = &shadow[96 + 21 * i..117 + 21 * i];
                        if row[1..3] != reference[1..3] || row[5..] != reference[5..] {
                            return Err("unmatched routes".into());
                        }
                        if (arm == "selection" && !different
                            || arm == "conservative" && row[4] == 0)
                            && row[0] != prior[0]
                        {
                            return Err("unexpected change".into());
                        }
                    }
                }
                answers.push(row[0]);
            }
            pred.insert(arm, answers);
            if arm == "shadow" {
                shadow = raw;
            }
        }
        let labels = pinned(&format!("{stem}.gold"))?
            .lines()
            .map(|l| l.parse::<u8>())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if stem.starts_with("hans-") {
            for values in pred.values_mut() {
                values.iter_mut().for_each(|c| *c = (*c).min(1));
            }
        }
        let mut protected = Retention::new(&labels)?;
        for arm in PREVIOUS {
            protected.protect(&pred[arm])?;
        }
        for arm in ["off", "pilot", "full", "blind-joint", "swap-joint"] {
            measure(stem, &labels, &pred, "full", arm)?;
        }
        for (i, arm) in ["selection", "relations", "joint", "conservative"]
            .into_iter()
            .enumerate()
        {
            let review = measure(stem, &labels, &pred, "full", arm)?;
            regressions[i] += review.losses;
            let lost = protected.violations(&pred[arm])?;
            forgotten[i] += lost;
            println!("history={stem} mode={arm} protected={} losses={lost} full_losses={} admitted=false",protected.protected(),protected.violations(&pred["full"])?);
            for base in ["off", "pilot"] {
                measure(stem, &labels, &pred, base, arm)?;
            }
            if stem == "paired" {
                grouped(&labels, &pred["full"], &pred[arm], arm)?;
            }
        }
        for arm in ["selection", "relations"] {
            measure(stem, &labels, &pred, arm, "joint")?;
        }
    }
    println!("losses_vs_full={regressions:?} losses_vs_union={forgotten:?} order=selection,relations,joint,conservative qualified=0 promotion=none");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_reroute_mismatch_and_unjustified_direct_output() {
        let mut r = [
            1, 0, 1, 1, 1, 2, 0, 4, 0, 255, 255, 255, 255, 4, 0, 6, 0, 255, 255, 255, 255,
        ];
        assert!(validate(&r, "conservative").unwrap());
        for (i, v) in [(0, 2), (1, 1), (2, 255), (3, 0), (4, 0), (15, 4), (17, 0)] {
            let mut damaged = r;
            damaged[i] = v;
            assert!(validate(&damaged, "conservative").is_err());
        }
        r[15] = 2;
        assert!(!validate(&r, "joint").unwrap());
    }
}
