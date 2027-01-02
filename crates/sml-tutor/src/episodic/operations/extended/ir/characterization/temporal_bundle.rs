//! Source-grounded temporal occurrence bundles and exact distinct-parent matching.
//! Matching is an evidence support diagnostic, not semantic admission.
use super::temporal_source::{temporal_spans, unsupported_numeric_suffix};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Id {
    /// Source-part identity, not a semantic speaker or role.
    pub speaker: u8,
    pub turn: u32,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[repr(u8)]
pub enum Kind {
    Hour12 = 1,
    Hour24 = 2,
    ClockMinute = 3,
    Meridiem = 4,
    UnresolvedHour = 5,
    DurationHour = 6,
    DurationMinute = 7,
    DurationSecond = 8,
    DurationDay = 9,
    DurationWeek = 10,
    DurationMonth = 11,
    DurationYear = 12,
    Ordinal = 13,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Projection {
    pub kind: Kind,
    pub value: String,
    pub operation: &'static str,
    pub operands: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Bundle {
    pub id: Id,
    pub projections: Vec<Projection>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Requirement {
    pub kind: Kind,
    pub value: Option<String>,
}
pub type Operand = Vec<Requirement>;
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum Match {
    None,
    Unique(Vec<Id>),
    Ambiguous(Vec<Vec<Id>>),
    Overlap,
    Invalid,
    Budget,
}
fn kind(s: &str) -> Option<Kind> {
    Some(match s {
        "hour12" => Kind::Hour12,
        "hour24" => Kind::Hour24,
        "minute" => Kind::ClockMinute,
        "clock_hour_unresolved_meridiem" => Kind::UnresolvedHour,
        "duration_hour" => Kind::DurationHour,
        "duration_minute" => Kind::DurationMinute,
        "duration_second" => Kind::DurationSecond,
        "duration_day" => Kind::DurationDay,
        "duration_week" => Kind::DurationWeek,
        "duration_month" => Kind::DurationMonth,
        "duration_year" => Kind::DurationYear,
        "ordinal" => Kind::Ordinal,
        _ => return None,
    })
}
fn add(
    groups: &mut BTreeMap<Id, BTreeSet<Projection>>,
    id: Id,
    k: Kind,
    v: String,
    op: &'static str,
    args: Vec<String>,
) {
    groups.entry(id).or_default().insert(Projection {
        kind: k,
        value: v,
        operation: op,
        operands: args,
    });
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn at(s: &[char], i: usize) -> char {
    s.get(i).copied().unwrap_or('\0')
}
fn number_end(s: &[char], i: usize) -> Option<usize> {
    if i > 0 && (word(s[i - 1]) || ".:+-".contains(s[i - 1]) || unsupported_numeric_suffix(s, i)) {
        return None;
    }
    let mut j = i;
    while at(s, j).is_ascii_digit() {
        j += 1
    }
    if j == i {
        return None;
    }
    if at(s, j) == '.' {
        j += 1;
        let begin = j;
        while at(s, j).is_ascii_digit() {
            j += 1
        }
        if j == begin {
            return None;
        }
    }
    if word(at(s, j)) || ".:".contains(at(s, j)) {
        return None;
    }
    Some(j)
}
/// Exact nonnegative finite decimal in a canonical ordinary spelling.
fn canon(raw: &str) -> Option<String> {
    let mut split = raw.split('.');
    let a = split.next()?;
    let b = split.next().unwrap_or("");
    if split.next().is_some()
        || a.is_empty()
        || !a.bytes().all(|c| c.is_ascii_digit())
        || !b.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let a = a.trim_start_matches('0');
    let b = b.trim_end_matches('0');
    let a = if a.is_empty() { "0" } else { a };
    Some(if b.is_empty() {
        a.into()
    } else {
        format!("{a}.{b}")
    })
}
/// Exact multiplication by a bounded unit ratio, no fixed mantissa width.
fn times(raw: &str, k: u32) -> Option<String> {
    let raw = canon(raw)?;
    let mut parts = raw.split('.');
    let a = parts.next()?;
    let b = parts.next().unwrap_or("");
    let scale = b.len();
    let mut carry = 0u32;
    let mut out = Vec::new();
    for c in a.bytes().chain(b.bytes()).rev() {
        let v = u32::from(c - b'0') * k + carry;
        out.push(b'0' + (v % 10) as u8);
        carry = v / 10;
    }
    while carry > 0 {
        out.push(b'0' + (carry % 10) as u8);
        carry /= 10;
    }
    while out.len() <= scale {
        out.push(b'0');
    }
    out.reverse();
    let mut s = String::from_utf8(out).ok()?;
    if scale > 0 {
        s.insert(s.len() - scale, '.');
    }
    canon(&s)
}
fn duration_kind(w: &str) -> Option<Kind> {
    Some(match w {
        "hours" | "hour" => Kind::DurationHour,
        "minutes" | "minute" => Kind::DurationMinute,
        "seconds" | "second" => Kind::DurationSecond,
        "days" | "day" => Kind::DurationDay,
        "weeks" | "week" => Kind::DurationWeek,
        "months" | "month" => Kind::DurationMonth,
        "years" | "year" => Kind::DurationYear,
        _ => return None,
    })
}
pub(super) fn bundles(speaker: u8, turn: u32, text: &str) -> Option<Vec<Bundle>> {
    if speaker > 2 {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    let mut groups = BTreeMap::new();
    for w in temporal_spans(text) {
        let id = Id {
            speaker,
            turn,
            start: *offsets.get(w.start)?,
            end: *offsets.get(w.end)?,
        };
        if id.start >= id.end || text.get(id.start..id.end).is_none() {
            return None;
        }
        let k = kind(w.kind)?;
        let value = canon(&w.value)?;
        let args = w.operands;
        add(&mut groups, id, k, value, w.op, args.clone());
        // Meridiem is an explicit operand of the same timestamp, not another span.
        if w.op == "CLOCK_EXPLICIT_MERIDIEM" {
            let m = args.get(2)?.as_str();
            if !matches!(m, "0" | "1") {
                return None;
            }
            add(
                &mut groups,
                id,
                Kind::Meridiem,
                m.into(),
                "EXPLICIT_MERIDIEM",
                args,
            );
        } else if w.op == "CIVIL_CLOCK_BOUNDARY" {
            let m = match args.first()?.as_str() {
                "noon" => "1",
                "midnight" => "0",
                _ => return None,
            };
            add(
                &mut groups,
                id,
                Kind::Meridiem,
                m.into(),
                "CIVIL_CLOCK_MERIDIEM",
                args,
            );
        } else if w.op == "CLOCK_COLON" && k == Kind::UnresolvedHour {
            let h = args.first()?.parse::<u32>().ok()?;
            if h == 0 || h > 12 {
                add(
                    &mut groups,
                    id,
                    Kind::Hour24,
                    h.to_string(),
                    "EXPLICIT_24_HOUR_COLON",
                    args,
                );
            }
        }
    }
    // Exact attached numeral + explicit duration unit (not a minute-of-hour).
    for i in 0..chars.len() {
        let Some(j) = number_end(&chars, i) else {
            continue;
        };
        let mut k = j;
        while at(&chars, k).is_whitespace() {
            k += 1
        }
        if k == j {
            continue;
        }
        let a = k;
        while at(&chars, k).is_ascii_alphabetic() {
            k += 1
        }
        if a == k || word(at(&chars, k)) {
            continue;
        }
        let unit = chars[a..k].iter().collect::<String>().to_ascii_lowercase();
        let Some(kind) = duration_kind(&unit) else {
            continue;
        };
        let raw = chars[i..j].iter().collect::<String>();
        let v = canon(&raw)?;
        let id = Id {
            speaker,
            turn,
            start: offsets[i],
            end: offsets[k],
        };
        add(
            &mut groups,
            id,
            kind,
            v.clone(),
            "EXPLICIT_ATTACHED_DURATION",
            vec![v.clone(), unit.clone()],
        );
        if kind == Kind::DurationHour {
            add(
                &mut groups,
                id,
                Kind::DurationMinute,
                times(&v, 60)?,
                "HOURS_TO_MINUTES",
                vec![v, "60".into()],
            );
        }
    }
    Some(
        groups
            .into_iter()
            .map(|(id, p)| Bundle {
                id,
                projections: p.into_iter().collect(),
            })
            .collect(),
    )
}
fn compatible(g: &Operand, b: &Bundle) -> bool {
    if g.is_empty() {
        return false;
    }
    // Multiple operation witnesses may certify the same projection. An
    // incompatible value for the same kind is an unresolved alternative.
    // Never combine two values of one field in one logical operand.
    for r in g {
        let v: BTreeSet<_> = b
            .projections
            .iter()
            .filter(|p| p.kind == r.kind)
            .map(|p| &p.value)
            .collect();
        if v.len() != 1
            || r.value
                .as_ref()
                .is_some_and(|x| v.first().is_none_or(|p| *p != x))
        {
            return false;
        }
    }
    true
}
fn touch(a: Id, b: Id) -> bool {
    a.speaker == b.speaker && a.turn == b.turn && a.start < b.end && b.start < a.end
}
fn augment(
    g: &[Vec<usize>],
    root: usize,
    seen: &mut [bool],
    owner: &mut [Option<usize>],
    fixed: Option<usize>,
    work: &mut u128,
    limit: u128,
) -> Result<bool, Match> {
    let mut pending = vec![root];
    let mut came_from = vec![None; g.len()];
    let mut visited = vec![false; g.len()];
    visited[root] = true;
    while let Some(r) = pending.pop() {
        for &b in &g[r] {
            *work = work.checked_add(1).ok_or(Match::Budget)?;
            if *work > limit {
                return Err(Match::Budget);
            }
            if seen[b] || fixed == Some(b) {
                continue;
            }
            seen[b] = true;
            if let Some(old) = owner[b] {
                if !visited[old] {
                    visited[old] = true;
                    came_from[old] = Some((r, b));
                    pending.push(old);
                }
            } else {
                owner[b] = Some(r);
                let mut child = r;
                while let Some((parent, occupied)) = came_from[child] {
                    owner[occupied] = Some(parent);
                    child = parent;
                }
                return Ok(true);
            }
        }
    }
    Ok(false)
}
fn perfect(
    g: &[Vec<usize>],
    n: usize,
    force: Option<(usize, usize)>,
    work: &mut u128,
    limit: u128,
) -> Result<bool, Match> {
    let mut owner = vec![None; n];
    if let Some((r, b)) = force {
        if !g[r].contains(&b) {
            return Ok(false);
        }
        owner[b] = Some(r);
    }
    for r in 0..g.len() {
        if force.is_some_and(|(x, _)| x == r) {
            continue;
        }
        if !augment(
            g,
            r,
            &mut vec![false; n],
            &mut owner,
            force.map(|x| x.1),
            work,
            limit,
        )? {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn match_operands(operands: &[Operand], bundles: &[Bundle], work_budget: u128) -> Match {
    if operands.iter().any(|o| {
        o.is_empty()
            || o.iter().map(|r| r.kind).collect::<BTreeSet<_>>().len() != o.len()
            || o.iter().any(|r| {
                r.value
                    .as_ref()
                    .is_some_and(|v| canon(v).as_ref() != Some(v))
            })
    }) {
        return Match::Invalid;
    }
    let mut unique = BTreeSet::new();
    if bundles
        .iter()
        .any(|b| b.id.start >= b.id.end || !unique.insert(b.id) || b.projections.is_empty())
    {
        return Match::Invalid;
    }
    // Structural pigeonhole refusal: distinct logical operands cannot share
    // a source parent. No arbitrary search-depth or candidate-count cutoff.
    if operands.len() > bundles.len() {
        return Match::None;
    }
    // Duplicate typed requests inside one operand must represent an explicit
    // alternate projection only if the caller grouped them; contradictory
    // exact values are impossible and never satisfied by multiple source spans.
    let g: Vec<Vec<_>> = operands
        .iter()
        .map(|o| {
            bundles
                .iter()
                .enumerate()
                .filter(|(_, b)| compatible(o, b))
                .map(|(i, _)| i)
                .collect()
        })
        .collect();
    if g.iter().any(Vec::is_empty) {
        return Match::None;
    }
    let mut work = 0u128;
    match perfect(&g, bundles.len(), None, &mut work, work_budget) {
        Ok(true) => {}
        Ok(false) => return Match::None,
        Err(e) => return e,
    }
    let mut choices = Vec::new();
    for (r, edges) in g.iter().enumerate() {
        let mut v = Vec::new();
        for &b in edges {
            match perfect(&g, bundles.len(), Some((r, b)), &mut work, work_budget) {
                Ok(true) => v.push(bundles[b].id),
                Ok(false) => {}
                Err(e) => return e,
            }
        }
        choices.push(v);
    }
    // Conservative overlap refusal: distinct source parents that overlap cannot
    // silently be used as independent evidence. True same-parent projections
    // were handled above as one operand. No arbitrary selection.
    for i in 0..choices.len() {
        for j in i + 1..choices.len() {
            for &a in &choices[i] {
                for &b in &choices[j] {
                    if a != b && touch(a, b) {
                        return Match::Overlap;
                    }
                }
            }
        }
    }
    if choices.iter().all(|v| v.len() == 1) {
        Match::Unique(choices.into_iter().map(|v| v[0]).collect())
    } else {
        Match::Ambiguous(choices)
    }
}
/// Exact polynomial upper bound for complete matching + per-edge viability;
/// independent of ad hoc depth or candidate limits, checked for overflow.
pub(super) fn full_budget(n: usize, b: usize) -> Option<u128> {
    let n = n as u128;
    let e = n.checked_mul(b as u128)?;
    n.checked_mul(e)?.checked_mul(e.checked_add(1)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn req(k: Kind, v: &str) -> Requirement {
        Requirement {
            kind: k,
            value: Some(v.into()),
        }
    }
    fn clock(h: &str, m: &str, pm: &str) -> Operand {
        vec![
            req(Kind::Hour12, h),
            req(Kind::ClockMinute, m),
            req(Kind::Meridiem, pm),
        ]
    }
    fn run(t: &str, ops: &[Operand]) -> Match {
        let b = bundles(0, 0, t).unwrap();
        match_operands(ops, &b, full_budget(ops.len(), b.len()).unwrap())
    }
    #[test]
    fn exact_iterative_matching_against_exhaustive_oracle() {
        // Every 3×3 incidence graph, plus every forced edge in it.
        for mask in 0..512u16 {
            let g: Vec<Vec<usize>> = (0..3)
                .map(|r| (0..3).filter(|b| mask & (1 << (r * 3 + b)) != 0).collect())
                .collect();
            let permutations = [
                [0, 1, 2],
                [0, 2, 1],
                [1, 0, 2],
                [1, 2, 0],
                [2, 0, 1],
                [2, 1, 0],
            ];
            let admissible: Vec<_> = permutations
                .into_iter()
                .filter(|p| (0..3).all(|r| g[r].contains(&p[r])))
                .collect();
            let mut work = 0;
            let limit = full_budget(3, 3).unwrap();
            assert_eq!(
                perfect(&g, 3, None, &mut work, limit).unwrap(),
                !admissible.is_empty()
            );
            for r in 0..3 {
                for b in 0..3 {
                    assert_eq!(
                        perfect(&g, 3, Some((r, b)), &mut work, limit).unwrap(),
                        admissible.iter().any(|p| p[r] == b)
                    );
                }
            }
        }
    }
    #[test]
    fn exact_decimal_and_impossible_cardinality() {
        // Reject noncanonical caller values, rather than silent normalization.
        let b = bundles(0, 0, "3:30pm").unwrap();
        assert_eq!(
            match_operands(&[vec![req(Kind::Hour12, "03")]], &b, 100),
            Match::Invalid
        );
        assert_eq!(
            match_operands(&[clock("3", "30", "1"), clock("3", "30", "1")], &b, 100),
            Match::None
        );
    }
    #[test]
    fn coherent_clock_and_distinct_duration() {
        let t = "Start at 3:30pm and finish at 4:45pm; allow 30 minutes for setup.";
        let g = vec![
            clock("3", "30", "1"),
            clock("4", "45", "1"),
            vec![req(Kind::DurationMinute, "30")],
        ];
        let Match::Unique(ids) = run(t, &g) else {
            panic!("expected unique")
        };
        assert_eq!(&t[ids[0].start..ids[0].end], "3:30pm");
        assert_eq!(&t[ids[1].start..ids[1].end], "4:45pm");
        assert_eq!(&t[ids[2].start..ids[2].end], "30 minutes");
        assert_eq!(run(t, &[clock("3", "45", "1")]), Match::None);
        assert_eq!(
            run("at 3:30pm", &[vec![req(Kind::DurationMinute, "30")]]),
            Match::None
        );
    }
    #[test]
    fn ambiguous_unmarked() {
        let o = vec![
            Requirement {
                kind: Kind::UnresolvedHour,
                value: None,
            },
            Requirement {
                kind: Kind::ClockMinute,
                value: None,
            },
        ];
        assert!(matches!(
            run("Meet at 3:30 or 4:45", &[o]),
            Match::Ambiguous(_)
        ));
        assert_eq!(run("Meet at 3:30", &[clock("3", "30", "1")]), Match::None);
    }
    #[test]
    fn equal_minute_not_equal_occurrence() {
        let o = vec![req(Kind::ClockMinute, "30")];
        assert!(matches!(
            run("Start at 3:30pm; no, move it to 4:30pm", &[o]),
            Match::Ambiguous(_)
        ));
    }
    #[test]
    fn relative_unknown_meridiem() {
        assert_eq!(
            run("quarter to one", &[clock("12", "45", "1")]),
            Match::None
        );
        assert!(matches!(
            run(
                "quarter to one",
                &[vec![req(Kind::Hour12, "12"), req(Kind::ClockMinute, "45")]]
            ),
            Match::Unique(_)
        ));
    }
    #[test]
    fn no_reuse_two_operands() {
        assert_eq!(
            run("3:30pm", &[clock("3", "30", "1"), clock("3", "30", "1")]),
            Match::None
        );
    }
    #[test]
    fn noon_midnight_and_24h() {
        assert!(matches!(
            run(
                "noon and midnight",
                &[clock("12", "0", "1"), clock("12", "0", "0")]
            ),
            Match::Unique(_)
        ));
        assert!(matches!(
            run(
                "at 16:30",
                &[vec![req(Kind::Hour24, "16"), req(Kind::ClockMinute, "30")]]
            ),
            Match::Unique(_)
        ));
    }
    #[test]
    fn exact_duration_without_rounding() {
        assert_eq!(
            times("123456789012345678901234567890.5", 60).unwrap(),
            "7407407340740740734074074073430"
        );
        assert!(matches!(
            run("1.5 hours", &[vec![req(Kind::DurationMinute, "90")]]),
            Match::Unique(_)
        ));
        assert_eq!(
            run("3:30 minutes", &[vec![req(Kind::DurationMinute, "30")]]),
            Match::None
        );
    }
    #[test]
    fn budget_and_empty() {
        let b = bundles(0, 0, "3:30pm").unwrap();
        assert_eq!(
            match_operands(&[clock("3", "30", "1")], &b, 0),
            Match::Budget
        );
        assert_eq!(match_operands(&[], &b, 0), Match::Unique(vec![]));
    }
    #[test]
    fn duplicate_field_and_conflicting_bundle_refused() {
        let mut b = bundles(0, 0, "3:30pm").unwrap();
        assert_eq!(
            match_operands(
                &[vec![req(Kind::Hour12, "3"), req(Kind::Hour12, "3")]],
                &b,
                100
            ),
            Match::Invalid
        );
        b[0].projections.push(Projection {
            kind: Kind::Hour12,
            value: "4".into(),
            operation: "CONFLICT_TEST",
            operands: vec![],
        });
        assert_eq!(
            match_operands(&[clock("3", "30", "1")], &b, 100),
            Match::None
        );
    }
}
