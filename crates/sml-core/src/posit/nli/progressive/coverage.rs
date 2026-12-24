//! Label-free planning for the two prospective G25 examinations.
//! Coverage is a routing diagnostic, never evidence of semantic competence.
use super::{Arm, Bank, Inference};
use crate::tutor::{
    agentic_learning::case_id,
    domain::Domain,
    g25::UNITS,
    hash::{Canonical, Digest},
    posit_nli::restore,
};
use std::collections::BTreeSet;

const MAX_ROWS: usize = 100_000;
const MAX_PAIR_BYTES: usize = 16 * 1024;
const MAX_POOL_BYTES: usize = 128 * 1024 * 1024;
const TARGET: usize = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Identity {
    pub case: Digest,
    pub family: Digest,
    pub language: Domain,
}
#[derive(Clone, Copy, Debug)]
pub struct SourceRow<'a> {
    pub premise: &'a str,
    pub hypothesis: &'a str,
    pub identity: Identity,
}

/// Bind selected case/family/language membership, independent of order and
/// labels. The examiner additionally pins the actual labeled panel bytes.
pub fn selection_pin(
    bank: Digest,
    anchor: Digest,
    exclusions: Digest,
    panel: usize,
    identities: &[Identity],
) -> Digest {
    let mut ids = identities.to_vec();
    ids.sort_unstable();
    let mut c = Canonical::new("SML_G25_COVERAGE_SELECTION_V1");
    c.digest(&bank)
        .digest(&anchor)
        .digest(&exclusions)
        .u64(panel as u64)
        .u64(ids.len() as u64);
    for id in ids {
        c.digest(&id.case)
            .digest(&id.family)
            .str(id.language.name());
    }
    c.finish()
}

#[derive(Debug, Eq, PartialEq)]
pub struct PanelPlan {
    pub selected: Vec<Identity>,
    /// Number of distinct correctly routed source families, saturated at two.
    pub families: Vec<u8>,
    pub wrong_language: usize,
    pub unrouted: usize,
    pub rows: usize,
}
impl PanelPlan {
    pub fn covered(&self) -> usize {
        self.families.iter().filter(|&&c| c == TARGET as u8).count()
    }
}

fn language_index(language: Domain) -> Result<usize, &'static str> {
    match language {
        Domain::English => Ok(0),
        Domain::French => Ok(1),
        _ => Err("unsupported language"),
    }
}

fn validate(
    pools: [&[SourceRow<'_>]; 2],
    excluded_cases: &BTreeSet<Digest>,
    excluded_families: &BTreeSet<Digest>,
) -> Result<(), &'static str> {
    if excluded_cases.is_empty() || excluded_families.is_empty() {
        return Err("historical exposure inventory missing");
    }
    let mut cases = excluded_cases.clone();
    let mut families = excluded_families.clone();
    for pool in pools {
        if !(1..=MAX_ROWS).contains(&pool.len()) {
            return Err("invalid pool size");
        }
        let mut current = BTreeSet::new();
        let mut langs = [false; 2];
        let mut total = 0usize;
        for row in pool {
            let id = row.identity;
            let bytes = row
                .premise
                .len()
                .checked_add(row.hypothesis.len())
                .ok_or("pair size")?;
            total = total.checked_add(bytes).ok_or("pool bytes")?;
            if row.premise.trim().is_empty()
                || row.hypothesis.trim().is_empty()
                || bytes > MAX_PAIR_BYTES
                || total > MAX_POOL_BYTES
                || id.case != case_id(row.premise, row.hypothesis)
                || id.family == Digest::ZERO
                || !cases.insert(id.case)
                || families.contains(&id.family)
            {
                return Err("overlapping or invalid source pool");
            }
            langs[language_index(id.language)?] = true;
            current.insert(id.family);
        }
        if !langs.iter().all(|v| *v) {
            return Err("missing language");
        }
        families.extend(current);
    }
    Ok(())
}

// A deterministic monotone cover: include a row only when it contributes a
// previously absent family to an unsaturated expert, or represents the first
// row of its language. No forced route, label, prediction class or loss is
// consumed. No optimal-cardinality claim. At most 2*limit+2 selected rows.
fn select_with(
    rows: &[SourceRow<'_>],
    limit: usize,
    route: impl Fn(&SourceRow<'_>) -> Result<(u32, Vec<u32>), &'static str>,
    cancelled: &impl Fn() -> bool,
) -> Result<PanelPlan, &'static str> {
    let mut order: Vec<_> = rows.iter().collect();
    order.sort_unstable_by_key(|r| r.identity);
    let mut families = vec![[None; TARGET]; limit];
    let mut selected = Vec::new();
    let mut language_seen = [false; 2];
    let mut wrong_language = 0;
    let mut unrouted = 0;
    for row in order {
        if cancelled() {
            return Err("coverage cancelled");
        }
        let language = language_index(row.identity.language)?;
        let (page, units) = route(row)?;
        let mut seen = BTreeSet::new();
        if page > 1
            || units.len() > 4
            || units
                .iter()
                .any(|&id| id as usize >= limit || id % 2 != page || !seen.insert(id))
        {
            return Err("invalid native route");
        }
        unrouted += usize::from(units.is_empty());
        wrong_language += usize::from(page as usize != language);
        let mut keep = !language_seen[language];
        if page as usize == language {
            for id in units {
                let slot = &mut families[id as usize];
                if !slot.contains(&Some(row.identity.family)) {
                    if let Some(empty) = slot.iter_mut().find(|f| f.is_none()) {
                        *empty = Some(row.identity.family);
                        keep = true;
                    }
                }
            }
        }
        if keep {
            selected.push(row.identity);
            language_seen[language] = true;
        }
    }
    Ok(PanelPlan {
        selected,
        families: families
            .iter()
            .map(|f| f.iter().flatten().count() as u8)
            .collect(),
        wrong_language,
        unrouted,
        rows: rows.len(),
    })
}

pub(super) fn select_panel(
    model: &Inference,
    bank: &Bank,
    limit: usize,
    rows: &[SourceRow<'_>],
    cancelled: &impl Fn() -> bool,
) -> Result<PanelPlan, &'static str> {
    select_with(
        rows,
        limit,
        |row| {
            let d = model.predict_progressive(
                row.premise,
                row.hypothesis,
                bank,
                limit,
                Arm::Observe,
            )?;
            Ok((d.page, d.units.into_iter().map(|id| id.0).collect()))
        },
        cancelled,
    )
}

pub struct Admission<'a> {
    pub bank_pin: Digest,
    pub anchor_pin: Digest,
    pub pools: [&'a [SourceRow<'a>]; 2],
    pub excluded_cases: &'a BTreeSet<Digest>,
    pub excluded_families: &'a BTreeSet<Digest>,
}

/// Only source-side coverage is evaluated. Bank restore establishes chain
/// identity; the expensive dense audit and actual label-based examination
/// remain mandatory in the separate qualification command.
pub fn plan(
    bank: &Bank,
    anchor: &[u8],
    admission: Admission<'_>,
    cancelled: impl Fn() -> bool,
) -> Result<[PanelPlan; 2], &'static str> {
    validate(
        admission.pools,
        admission.excluded_cases,
        admission.excluded_families,
    )?;
    if cancelled()
        || bank.count() != UNITS as usize
        || bank.pin != admission.bank_pin
        || Digest::of(anchor) != admission.anchor_pin
    {
        return Err("unbound coverage bank or anchor");
    }
    let model = restore(anchor, admission.anchor_pin)?;
    let [a, b] = admission.pools;
    Ok([
        select_panel(&model, bank, bank.count(), a, &cancelled)?,
        select_panel(&model, bank, bank.count(), b, &cancelled)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row<'a>(p: &'a str, h: &'a str, f: &str, language: Domain) -> SourceRow<'a> {
        SourceRow {
            premise: p,
            hypothesis: h,
            identity: Identity {
                case: case_id(p, h),
                family: Digest::of(f.as_bytes()),
                language,
            },
        }
    }
    #[test]
    fn repeated_family_wrong_language_and_empty_routes_do_not_fill_deficits() {
        let rows = [
            row("a", "x", "one", Domain::English),
            row("b", "x", "one", Domain::English),
            row("c", "x", "two", Domain::English),
            row("d", "x", "three", Domain::French),
            row("e", "x", "four", Domain::French),
        ];
        let route = |r: &SourceRow<'_>| {
            Ok(match r.premise {
                "d" => (0, vec![2]),
                "e" => (1, vec![]),
                _ => (0, vec![0]),
            })
        };
        let p = select_with(&rows, 4, route, &|| false).unwrap();
        assert_eq!(p.families, [2, 0, 0, 0]);
        assert_eq!(p.wrong_language, 1);
        assert_eq!(p.unrouted, 1);
        assert_eq!(p.covered(), 1);
        let mut reversed = rows;
        reversed.reverse();
        assert_eq!(p, select_with(&reversed, 4, route, &|| false).unwrap());
        assert!(select_with(&rows, 4, |_| Ok((0, vec![0, 0])), &|| false).is_err());
        assert!(select_with(&rows, 4, |_| Ok((0, vec![1])), &|| false).is_err());
        assert!(select_with(&rows, 4, route, &|| true).is_err());
    }
    #[test]
    fn rejects_historical_and_cross_pool_families_and_rebound_identity() {
        let a = [
            row("a", "x", "a", Domain::English),
            row("b", "x", "b", Domain::French),
        ];
        let b = [
            row("c", "x", "c", Domain::English),
            row("d", "x", "d", Domain::French),
        ];
        let cases = BTreeSet::from([Digest::of(b"history-case")]);
        let families = BTreeSet::from([Digest::of(b"history-family")]);
        assert!(validate([&a, &b], &cases, &families).is_ok());
        let mut bad = b;
        bad[0].identity.family = a[0].identity.family;
        assert!(validate([&a, &bad], &cases, &families).is_err());
        bad = b;
        bad[0].identity.family = *families.first().unwrap();
        assert!(validate([&a, &bad], &cases, &families).is_err());
        bad = b;
        bad[0].identity.case = a[0].identity.case;
        assert!(validate([&a, &bad], &cases, &families).is_err());
        assert!(validate([&a, &b], &BTreeSet::new(), &families).is_err());
        let pin = |ids: &[Identity], panel| {
            selection_pin(
                Digest::of(b"bank"),
                Digest::of(b"anchor"),
                Digest::of(b"exclusions"),
                panel,
                ids,
            )
        };
        let ids = [a[0].identity, a[1].identity];
        assert_eq!(pin(&ids, 0), pin(&[ids[1], ids[0]], 0));
        assert_ne!(pin(&ids, 0), pin(&ids, 1));
        assert_ne!(pin(&ids, 0), pin(&ids[..1], 0));
    }
    #[test]
    fn full_population_cover_is_bounded_and_never_invents_missing_units() {
        let strings: Vec<_> = (0..50_000).map(|i| i.to_string()).collect();
        let rows: Vec<_> = strings
            .iter()
            .enumerate()
            .map(|(i, p)| {
                row(
                    p,
                    "h",
                    p,
                    if i % 2 == 0 {
                        Domain::English
                    } else {
                        Domain::French
                    },
                )
            })
            .collect();
        let r = select_with(
            &rows,
            25_000,
            |r| {
                let n = r.premise.parse::<u32>().unwrap() % 25_000;
                Ok((n % 2, vec![n]))
            },
            &|| false,
        )
        .unwrap();
        assert_eq!(r.covered(), 25_000);
        assert_eq!(r.selected.len(), 50_000);
        let r = select_with(
            &rows[..25_000],
            25_000,
            |r| {
                let n = r.premise.parse::<u32>().unwrap();
                Ok((n % 2, vec![n]))
            },
            &|| false,
        )
        .unwrap();
        assert_eq!(r.covered(), 0);
        assert!(r.families.iter().all(|&c| c == 1));
    }
}
