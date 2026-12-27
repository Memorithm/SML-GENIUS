use super::{number::N, units::Unit};
use crate::episodic::{
    quantity,
    text::{self, Token},
};

#[derive(Clone, Debug)]
pub(super) struct Hit {
    /// Original byte range of the magnitude in the scanned fragment.
    pub range: std::ops::Range<usize>,
    pub n: N,
    pub unit: Option<Unit>,
    pub noun: String,
    pub ratio: bool,
    pub percent: bool,
    pub sid: Option<usize>,
    pub before: String,
    pub after: String,
    pub spelled: bool,
    pub multiplier: bool,
}

fn under_hundred(t: &[Token]) -> Option<(i64, usize)> {
    let w = |k: usize| t.get(k).map(|w| w.lower.as_str()).unwrap_or("");
    let mut n = quantity::small(w(0))?;
    let mut i = 1;
    if n == 4 && matches!(w(i), "vingt" | "vingts") {
        n = 80;
        i += 1;
    }
    if n >= 20 && n % 10 == 0 {
        let j = i + usize::from(w(i) == "et");
        let max = if matches!(n, 60 | 80) && matches!(w(0), "quatre" | "soixante") {
            16
        } else {
            9
        };
        if let Some(v) = quantity::small(w(j)).filter(|&v| v > 0 && v <= max) {
            n += v;
            i = j + 1;
        }
    }
    if n % 20 == 10 && w(i - 1) == "dix" {
        if let Some(v) = quantity::small(w(i)).filter(|v| (7..=9).contains(v)) {
            n += v;
            i += 1
        }
    }
    Some((n, i))
}
fn cardinal(t: &[Token]) -> Option<(i64, usize)> {
    let w = |k: usize| t.get(k).map(|w| w.lower.as_str()).unwrap_or("");
    let mut total = 0;
    let mut i = 0;
    for scale in [1_000_000, 1000, 1] {
        let start = i;
        let (mut n, count) = under_hundred(&t[i..]).unwrap_or((0, 0));
        i += count;
        if matches!(w(i), "hundred" | "cent" | "cents")
            && n < 10
            && !(w(i) == "cents" && i == start)
        {
            n = n.max(1) * 100;
            i += 1;
            let j = i + usize::from(w(i) == "and");
            if let Some((v, d)) = under_hundred(&t[j..]) {
                n += v;
                i = j + d;
            }
        }
        let accept = match scale {
            1_000_000 => matches!(w(i), "million" | "millions"),
            1000 => matches!(w(i), "thousand" | "mille"),
            _ => true,
        };
        if !accept {
            i = start;
            continue;
        }
        if scale > 1 {
            n = n.max(1);
            i += 1;
        }
        total += n * scale;
    }
    (i > 0).then_some((total, i))
}
fn denominator(s: &str) -> Option<i64> {
    Some(match s {
        "half" | "halves" | "demi" | "demie" | "moitié" => 2,
        "third" | "thirds" | "tiers" => 3,
        "quarter" | "quarters" | "fourth" | "fourths" | "quart" | "quarts" => 4,
        "fifth" | "fifths" | "cinquième" | "cinquièmes" => 5,
        "sixth" | "sixths" | "sixièmes" => 6,
        "eighth" | "eighths" | "huitièmes" => 8,
        "tenth" | "tenths" | "dixième" | "dixièmes" => 10,
        _ => return None,
    })
}
fn magnitude(t: &[Token], i: usize, s: &str, fr: bool) -> Option<(N, usize, bool)> {
    let tok = &t[i];
    let w = |k: usize| t.get(k).map(|w| w.lower.as_str()).unwrap_or("");
    if tok.lower.starts_with(|c: char| c.is_ascii_digit()) {
        let mut j = text::digit_group_end(t, i, s);
        if j > i + 1 && w(i).len() > 3 {
            return None;
        }
        let mut ratio = false;
        if j < t.len() && matches!(s[t[j - 1].hi..t[j].lo].trim(), "/" | "⁄" | "∕") {
            j += 1;
            ratio = true;
        }
        let literal = s[tok.lo..t[j - 1].hi].replace(['⁄', '∕'], "/");
        let mut v = N::parse(&literal, fr)?;
        if let Some(scale) = match w(j) {
            "thousand" | "mille" => Some(1000),
            "million" | "millions" => Some(1_000_000),
            "dozen" | "dozens" | "douzaine" | "douzaines" => Some(12),
            _ => None,
        } {
            v = v.mul(N::int(scale))?;
            j += 1
        }
        return Some((v, j, ratio));
    }
    if let Some(d) = denominator(w(i)) {
        if matches!(
            w(i),
            "third" | "fourth" | "fifth" | "sixth" | "eighth" | "tenth"
        ) && !matches!(w(i + 1), "of" | "the")
        {
            return None;
        }
        return Some((N::new(1, d.into())?, i + 1, true));
    }
    if matches!(w(i), "double" | "twice" | "triple" | "dozen" | "douzaine") {
        let n = match w(i) {
            "triple" => 3,
            "dozen" | "douzaine" => 12,
            _ => 2,
        };
        return Some((N::int(n), i + 1, false));
    }
    let (a, d) = cardinal(&t[i..])?;
    let j = i + d;
    if let Some(b) = denominator(w(j)) {
        return Some((N::new(a.into(), b.into())?, j + 1, true));
    }
    if matches!(w(j), "dozen" | "dozens" | "douzaines" | "douzaine") {
        return Some((N::int(a * 12), j + 1, false));
    }
    Some((N::int(a), j, false))
}

pub(super) fn scan(s: &str, sid: Option<usize>, fr: bool, out: &mut Vec<Hit>) -> Option<()> {
    let t = text::tokenize(s);
    let mut i = 0;
    while i < t.len() {
        let token = &t[i];
        let spelled = !token.lower.starts_with(|c: char| c.is_ascii_digit());
        let Some((mut n, mut j, mut ratio)) = magnitude(&t, i, s, fr) else {
            if !spelled {
                return None;
            }
            i += 1;
            continue;
        };
        let range = token.lo..t[j - 1].hi;
        let next = |k: usize| t.get(k).map(|w| w.lower.as_str()).unwrap_or("");
        // Do not turn indefinite articles or pronouns into implicit operands.
        if spelled
            && j == i + 1
            && matches!(next(i), "one" | "un" | "une")
            && (matches!(next(j), "of" | "des" | "de" | "")
                || (next(i) != "one" && Unit::from(next(j)).is_none()))
        {
            i = j;
            continue;
        }
        if spelled
            && matches!(next(i), "cent" | "cents")
            && i > 0
            && t[i - 1].lower.chars().any(|c| c.is_ascii_digit())
        {
            i = j;
            continue;
        }
        let left = s[..token.lo].trim_end();
        let right = s[t[j - 1].hi..].trim_start();
        let sign = left.trim_end_matches(['$', '€', '£']).trim_end();
        if !spelled
            && (sign.ends_with(['–', '—', '/', '⁄', '∕'])
                || s[..token.lo].ends_with(['.', ','])
                || right
                    .strip_prefix(['–', '—', '−', '-', '/', '⁄', '∕'])
                    .is_some_and(|x| x.trim_start().starts_with(|c: char| c.is_ascii_digit())))
        {
            return None;
        }
        if sign.ends_with(['-', '−']) && !spelled {
            n = n.neg()
        }
        let percent = right.starts_with('%')
            || matches!(next(j), "percent" | "pourcent")
            || (next(j) == "per" && next(j + 1) == "cent")
            || (next(j) == "pour" && next(j + 1) == "cent");
        if percent {
            n = n.div(N::int(100))?;
            ratio = true;
            if matches!(next(j), "percent" | "pourcent") {
                j += 1
            } else if matches!(next(j), "per" | "pour") && next(j + 1) == "cent" {
                j += 2
            }
        }
        let money = left
            .chars()
            .last()
            .filter(|c| matches!(c, '$' | '€' | '£'))
            .or_else(|| {
                right
                    .chars()
                    .next()
                    .filter(|c| matches!(c, '$' | '€' | '£' | '¢'))
            })
            .and_then(|c| Unit::from(&c.to_string()));
        let mut unit = if next(j) == "cent" && fr {
            None
        } else {
            Unit::from(next(j))
        };
        if let Some(c) = money {
            if unit.is_some_and(|u| u.money() && u.kind != c.kind) {
                return None;
            }
            unit = Some(c);
        }
        if percent {
            unit = None;
        }
        let start = i.saturating_sub(6);
        let join = |slice: &[Token]| {
            slice
                .iter()
                .map(|t| t.lower.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        out.push(Hit {
            range,
            n,
            unit,
            ratio,
            percent,
            sid,
            spelled,
            multiplier: matches!(next(i), "twice" | "double" | "triple")
                || matches!(next(j), "times" | "fois"),
            noun: t.get(j).map(|x| x.lemma.clone()).unwrap_or_default(),
            before: join(&t[start..i]),
            after: join(&t[j..(j + 6).min(t.len())]),
        });
        if out.len() > 48 {
            return None;
        }
        i = j;
    }
    Some(())
}
