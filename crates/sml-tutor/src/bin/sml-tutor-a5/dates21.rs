//! Ground a single event in one clause. A missing year needs a past
//! occurrence anchored by a recording date. Never impute the message day.
use super::*;

fn ordinal(s: &str) -> Option<usize> {
    let digits = s.trim_end_matches(|c: char| c.is_alphabetic());
    if digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = digits.parse().ok()?;
    let suffix = &s[digits.len()..];
    let expected = match n {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    };
    (suffix.is_empty() || suffix == expected || (n == 1 && suffix == "er")).then_some(n)
}

fn named(month: usize, d: usize, year: Option<i64>, at: Option<i64>) -> Option<i64> {
    let y = match year {
        Some(y) => y,
        None => reason16::iso(at?)?.get(..4)?.parse().ok()?,
    };
    if !(1000..=9999).contains(&y) {
        return None;
    }
    let make = |y: i64| calendar(&format!("{y:04}-{month:02}-{d:02}"));
    if year.is_some() {
        return make(y);
    }
    // A yearless leap day may be absent from the recording year.
    // Consider exactly two years and never rewrite an explicit year.
    let cutoff = at?;
    make(y).filter(|&v| v <= cutoff).or_else(|| make(y - 1))
}
fn weekday(s: &str) -> Option<i64> {
    [
        "monday lundi",
        "tuesday mardi",
        "wednesday mercredi",
        "thursday jeudi",
        "friday vendredi",
        "saturday samedi",
        "sunday dimanche",
    ]
    .iter()
    .position(|a| a.split_whitespace().any(|b| s == b))
    .map(|d| d as i64)
}

fn offset(at: Option<i64>, k: &str, unit: &str) -> Option<i64> {
    let n = reason16::number(k)?;
    if !(0..=36500).contains(&n) || k.starts_with(['-', '+']) {
        return None;
    }
    let factor = match unit {
        "day" | "days" | "jour" | "jours" => 1,
        "week" | "weeks" | "semaine" | "semaines" => 7,
        _ => return None,
    };
    at?.checked_sub(factor * n).filter(|v| *v > 0)
}

pub(super) fn date(text: &str, at: Option<i64>) -> Option<i64> {
    let text = folded(text);
    let w = text
        .split_whitespace()
        .map(|t| t.trim_matches(['.', ',', ';', ':', '!', '(', ')', '"']))
        .collect::<Vec<_>>();
    let v = |p| w.get(p).copied().unwrap_or("");
    let mut found = None;
    let mut i = 0;
    while i < w.len() {
        let a = v(i);
        let b = v(i + 1);
        let c = v(i + 2);
        let prev = if i > 0 { v(i - 1) } else { "" };
        let (d, advance) = if a.matches(['-', '/']).count() == 2
            && a.bytes().any(|b| b.is_ascii_digit())
        {
            (calendar(a)?, 1)
        } else if matches!(
            a,
            "yesterday" | "hier" | "today" | "aujourd'hui" | "avant-hier"
        ) {
            let n = match a {
                "yesterday" | "hier" => 1,
                "avant-hier" => 2,
                _ => 0,
            };
            (at?.checked_sub(n).filter(|x| *x > 0)?, 1)
        } else if a == "the" && b == "day" && c == "before" && v(i + 3) == "yesterday" {
            (at?.checked_sub(2).filter(|x| *x > 0)?, 4)
        } else if c == "ago" && matches!(b, "day" | "days" | "week" | "weeks") {
            (offset(at, a, b)?, 3)
        } else if a == "il" && b == "y" && c == "a" {
            (offset(at, v(i + 3), v(i + 4))?, 5)
        } else if let Some(target) = weekday(a) {
            if prev != "last" && b != "dernier" {
                i += 1;
                continue;
            }
            let delta = (at? - 1 - target).rem_euclid(7);
            (
                at?.checked_sub(if delta == 0 { 7 } else { delta })
                    .filter(|x| *x > 0)?,
                1,
            )
        } else if let Some(m) = reason16::month(a) {
            let next = ordinal(b);
            let earlier = ordinal(prev);
            let (day, after) = match (earlier, next) {
                (Some(d), None) => (d, i + 1),
                (None, Some(d)) => (d, i + 2),
                _ => {
                    i += 1;
                    continue;
                }
            };
            let y = v(after);
            let explicit = y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit());
            let year = if explicit {
                Some(y.parse().ok()?)
            } else {
                None
            };
            (named(m, day, year, at)?, after - i + usize::from(explicit))
        } else {
            if matches!(
                a,
                "ago"
                    | "tomorrow"
                    | "demain"
                    | "recently"
                    | "récemment"
                    | "roughly"
                    | "approximately"
                    | "environ"
                    | "around"
                    | "next"
                    | "bientôt"
            ) || (a == "last" && matches!(b, "week" | "month" | "year" | "weekend" | "night"))
            {
                return None;
            }
            i += 1;
            continue;
        };
        if found.replace(d).is_some() || at.is_some_and(|t| d > t) {
            return None;
        }
        i += advance;
    }
    found
}
