//! Typed quantities with their unit, their source range and the noun they
//! count. Exact arithmetic in hundredths. No implicit conversion of currency.
use super::text::{self, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    Count,
    Dollar,
    Euro,
    Pound,
    Percent,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
    Mile,
    Kilometre,
    /// Pounds. Kilograms are never converted nor added to them.
    Weight,
    Page,
    /// Minutes after midnight.
    Clock,
    /// Age of a person, in years.
    Age,
    Kilogram,
}
impl Unit {
    pub fn money(self) -> bool {
        matches!(self, Self::Dollar | Self::Euro | Self::Pound)
    }
    pub fn duration(self) -> bool {
        matches!(
            self,
            Self::Second
                | Self::Minute
                | Self::Hour
                | Self::Day
                | Self::Week
                | Self::Month
                | Self::Year
        )
    }
    /// Hundredths of a second for exact units only. Months are not days.
    pub fn exact(self) -> Option<i64> {
        Some(match self {
            Self::Second => 1,
            Self::Minute => 60,
            Self::Hour => 3600,
            Self::Day => 86400,
            Self::Week => 604800,
            _ => return None,
        })
    }
}
pub fn unit(w: &str) -> Option<Unit> {
    Some(match w {
        "dollar" | "dollars" | "bucks" | "usd" => Unit::Dollar,
        "euro" | "euros" | "eur" => Unit::Euro,
        "percent" | "pourcent" => Unit::Percent,
        "second" | "seconds" | "seconde" | "secondes" => Unit::Second,
        "minute" | "minutes" | "min" | "mins" => Unit::Minute,
        "hour" | "hours" | "hrs" | "heure" | "heures" => Unit::Hour,
        "day" | "days" | "jour" | "jours" => Unit::Day,
        "week" | "weeks" | "semaine" | "semaines" => Unit::Week,
        "month" | "months" | "mois" => Unit::Month,
        "year" | "years" | "an" | "ans" | "année" | "années" => Unit::Year,
        "mile" | "miles" => Unit::Mile,
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" | "kilomètre"
        | "kilomètres" => Unit::Kilometre,
        "lb" | "lbs" | "pound" | "pounds" => Unit::Weight,
        "kg" | "kgs" | "kilo" | "kilos" | "kilogram" | "kilograms" | "kilogramme"
        | "kilogrammes" => Unit::Kilogram,
        "page" | "pages" => Unit::Page,
        _ => return None,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quantity {
    pub hundredths: i64,
    pub unit: Unit,
    /// Lemmas of the few words after the number, in reading order.
    pub noun: Vec<String>,
    /// `three weeks ago` is a position, not a duration.
    pub past: bool,
    /// `4 years and 3 months`, stored in months.
    pub compound: bool,
    pub lo: usize,
    pub hi: usize,
}

pub(super) fn small(w: &str) -> Option<i64> {
    Some(match w {
        "zero" | "zéro" => 0,
        "one" | "un" | "une" => 1,
        "two" | "deux" | "twice" => 2,
        "three" | "trois" => 3,
        "four" | "quatre" => 4,
        "five" | "cinq" => 5,
        "six" => 6,
        "seven" | "sept" => 7,
        "eight" | "huit" => 8,
        "nine" | "neuf" => 9,
        "ten" | "dix" => 10,
        "eleven" | "onze" => 11,
        "twelve" | "douze" => 12,
        "thirteen" | "treize" => 13,
        "fourteen" | "quatorze" => 14,
        "fifteen" | "quinze" => 15,
        "sixteen" | "seize" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" | "vingt" => 20,
        "thirty" | "trente" => 30,
        "forty" | "quarante" => 40,
        "fifty" | "cinquante" => 50,
        "sixty" | "soixante" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}
/// A number written in letters. It never names what is requested.
pub fn word(w: &str) -> bool {
    small(w).is_some_and(|n| n > 0)
}
/// One consistent grouping separator, optionally followed by a distinct
/// decimal separator with one or two digits. Three digits denote grouping.
pub fn decimal(w: &str) -> Option<i64> {
    if !w.as_bytes().first()?.is_ascii_digit() || w.contains(':') {
        return None;
    }
    let (w, scale) = match w.strip_suffix('k') {
        Some(v) => (v, 1000),
        None => (w, 1),
    };
    // A separator followed by exactly three digits groups thousands.
    let mut whole = String::new();
    let mut cents = 0;
    let parts: Vec<&str> = w.split([',', '.']).collect();
    let mut separators = w.chars().filter(|c| matches!(c, ',' | '.'));
    let mut grouping = None;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if i == 0 {
            whole.push_str(p);
            continue;
        }
        let sep = separators.next()?;
        if p.len() == 3 {
            if parts[0].len() > 3 || grouping.is_some_and(|g| g != sep) {
                return None;
            }
            grouping = Some(sep);
            whole.push_str(p);
        } else if i + 1 == parts.len() && p.len() <= 2 && grouping != Some(sep) {
            cents = p.parse::<i64>().ok()? * if p.len() == 1 { 10 } else { 1 };
        } else {
            return None;
        }
    }
    whole
        .parse::<i64>()
        .ok()
        .filter(|n| *n < 1_000_000_000_000)
        .map(|n| (n * 100 + cents) * scale)
}
/// A whole number at token `i` and the following position.
pub fn cardinal(t: &[Token], i: usize) -> Option<(i64, usize)> {
    let (n, k) = number(t, i, true)?;
    (n % 100 == 0).then_some((n / 100, k))
}
fn number(t: &[Token], i: usize, article: bool) -> Option<(i64, usize)> {
    let w = |k: usize| t.get(k).map_or("", |v| v.lower.as_str());
    if article && matches!(w(i), "a" | "an") {
        return Some((100, i + 1));
    }
    let (mut n, mut k) = match small(w(i)) {
        Some(v) => (v * 100, i + 1),
        None => (decimal(w(i))?, i + 1),
    };
    if (2000..=9000).contains(&n) && small(w(i)).is_some() {
        if let Some(d) = small(w(k)).filter(|d| (1..10).contains(d)) {
            n += d * 100;
            k += 1;
        }
    }
    scaled(t, i, n, k)
}

fn scaled(t: &[Token], i: usize, mut n: i64, mut k: usize) -> Option<(i64, usize)> {
    let w = |k: usize| t.get(k).map_or("", |v| v.lower.as_str());
    match w(k) {
        "hundred" | "cent" | "cents" if small(w(i)).is_some() => (n, k) = (n * 100, k + 1),
        "thousand" | "mille" => (n, k) = (n.checked_mul(1000)?, k + 1),
        "million" | "millions" => (n, k) = (n.checked_mul(1_000_000)?, k + 1),
        _ => {}
    }
    // Leave room for both optional half units without truncation.
    (n <= i64::MAX - 100).then_some((n, k))
}

/// Every quantity of a sentence. Durations written in several parts, such as
/// "an hour and a half" or "2 years and 5 months", stay a single observation.
pub fn quantities(t: &[Token], s: &str) -> Vec<Quantity> {
    let w = |k: usize| t.get(k).map_or("", |v| v.lower.as_str());
    let before = |i: usize| s[..t[i].lo].chars().next_back();
    let after = |i: usize| s[t[i].hi..].trim_start().chars().next();
    let mut out: Vec<Quantity> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let make = |hundredths, unit, lo, hi: usize| Quantity {
            hundredths,
            unit,
            // The described noun phrase ends at the first punctuation mark.
            noun: (hi..t.len().min(hi + 5))
                .take_while(|&k| {
                    let gap = s[t[k - 1].hi..t[k].lo].trim();
                    gap.is_empty() || matches!(gap, "-" | "'" | "\u{2019}")
                })
                .map(|k| t[k].lemma.clone())
                .collect(),
            past: matches!(w(hi), "ago" | "earlier")
                || (lo >= 3 && (w(lo - 3), w(lo - 2), w(lo - 1)) == ("il", "y", "a")),
            compound: false,
            lo,
            hi,
        };
        let end = text::digit_group_end(t, i, s);
        if w(i).starts_with(|c: char| c.is_ascii_digit())
            && text::numeric_fragment(s, t[i].lo, t[end - 1].hi)
        {
            i = end;
            continue;
        }
        if let Some(c) = clock(t, i, s) {
            let hi = c.1;
            out.push(make(c.0 * 100, Unit::Clock, i, hi));
            i = hi;
            continue;
        }
        let currency = match before(i) {
            Some('$') => Some(Unit::Dollar),
            Some('€') => Some(Unit::Euro),
            Some('£') => Some(Unit::Pound),
            _ => None,
        };
        let value = if end > i + 1 {
            let digits: String = t[i..end].iter().map(|v| v.lower.as_str()).collect();
            decimal(&digits).and_then(|n| scaled(t, i, n, end))
        } else {
            number(t, i, unit(w(i + 1)).is_some_and(Unit::duration))
        };
        let Some((n, k)) = value else {
            i = end;
            continue;
        };
        if let Some(u) = currency {
            out.push(make(n, u, i, k));
            i = k;
            continue;
        }
        match after(k - 1) {
            Some('€') => {
                out.push(make(n, Unit::Euro, i, k));
                i = k;
                continue;
            }
            Some('$') if s[t[k - 1].hi..].starts_with([' ', '$']) && k == i + 1 => {
                // "$40 $50" keeps each sign with the number that follows it.
                let rest = s[t[k - 1].hi..].trim_start();
                if !rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
                    out.push(make(n, Unit::Dollar, i, k));
                    i = k;
                    continue;
                }
            }
            Some('%') => {
                out.push(make(n, Unit::Percent, i, k));
                i = k;
                continue;
            }
            _ => {}
        }
        // "two and a half weeks", "3.5 weeks", "a week and a half".
        let (mut n, mut k) = (n, k);
        if w(k) == "and" && w(k + 1) == "a" && w(k + 2) == "half" {
            n += 50;
            k += 3;
        }
        // "5 more hours", "3 additional weeks".
        let further = matches!(w(k), "more" | "additional" | "extra" | "further" | "other");
        if further && unit(w(k + 1)).is_some_and(Unit::duration) {
            k += 1;
        }
        if let Some(u) = unit(w(k)) {
            let mut end = k + 1;
            if w(end) == "and" && w(end + 1) == "a" && w(end + 2) == "half" {
                n += 50;
                end += 3;
            } else if matches!((w(end), w(end + 1)), ("et", "demi" | "demie")) {
                n += 50;
                end += 2;
            }
            if u == Unit::Year {
                if let Some(age) = aged(t, i, end) {
                    out.push(make(n, Unit::Age, i, age));
                    i = age;
                    continue;
                }
                let k = end + usize::from(matches!(w(end), "and" | "et"));
                if let Some((m, z)) =
                    number(t, k, true).filter(|v| unit(w(v.1)) == Some(Unit::Month))
                {
                    let Some(months) = n.checked_mul(12).and_then(|y| y.checked_add(m)) else {
                        i = z + 1;
                        continue;
                    };
                    let mut q = make(months, Unit::Month, i, z + 1);
                    q.compound = true;
                    out.push(q);
                    i = z + 1;
                    continue;
                }
            }
            out.push(make(n, u, i, end));
            i = end;
            continue;
        }
        if (300..=11000).contains(&n) && n % 100 == 0 && aged(t, i, k).is_some() {
            out.push(make(n, Unit::Age, i, k));
            i = k;
            continue;
        }
        if i > 0 && w(i - 1) == "page" && k == i + 1 {
            out.push(make(n, Unit::Page, i, k));
            i = k;
            continue;
        }
        // An ordinary year or an ordinal is not a count.
        let year = (190_000..220_000).contains(&n) && w(i).len() == 4;
        if !year && !matches!(w(i), "a" | "an" | "one" | "un" | "une") {
            out.push(make(n, Unit::Count, i, k));
        }
        i = k;
    }
    out
}
/// End of an age expression whose number is at `i` and stops before `end`.
fn aged(t: &[Token], i: usize, end: usize) -> Option<usize> {
    let w = |k: usize| t.get(k).map_or("", |v| v.lower.as_str());
    let p = |k: usize| i.checked_sub(k).map_or("", w);
    if w(end) == "old" {
        return Some(end + 1);
    }
    let direct = matches!(p(1), "turned" | "turning" | "aged")
        || matches!((p(2), p(1)), ("age", "of") | ("âge", "de"));
    // `I'm 32,` states an age. `I'm 3 weeks in` does not.
    let be = matches!((p(2), p(1)), ("i", "m" | "am") | ("he" | "she", "s" | "is"))
        || (matches!(p(1), "just" | "now" | "currently" | "only")
            && matches!(p(2), "m" | "am" | "s" | "is"));
    let french = matches!(p(1), "ai" | "a" | "avais" | "avait") && w(end - 1) == "ans";
    let last = matches!(
        w(end),
        "" | "so" | "and" | "now" | "but" | "this" | "in" | "et"
    );
    (direct || french || (be && last && end == i + 1)).then_some(end)
}
fn clock(t: &[Token], i: usize, s: &str) -> Option<(i64, usize)> {
    let w = |k: usize| t.get(k).map_or("", |v| v.lower.as_str());
    let raw = w(i);
    let glued = raw
        .strip_suffix("am")
        .map(|v| (v, Some(0)))
        .or_else(|| raw.strip_suffix("pm").map(|v| (v, Some(12))));
    let (digits, half) = glued.unwrap_or((raw, None));
    let (h, m) = match digits.split_once([':', 'h']) {
        Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        Some((h, "")) if digits.ends_with('h') => (h.parse::<i64>().ok()?, 0),
        Some(_) => return None,
        None => (digits.parse::<i64>().ok()?, 0),
    };
    let mut end = i + 1;
    let half = half.or_else(|| match (w(end), w(end + 1)) {
        ("am", _) => {
            end += 1;
            Some(0)
        }
        ("pm", _) => {
            end += 1;
            Some(12)
        }
        ("a", "m") if s[t[end].hi..].starts_with('.') => {
            end += 2;
            Some(0)
        }
        ("p", "m") => {
            end += 2;
            Some(12)
        }
        // "à 10h25", "at 09:00": the day has twenty-four hours.
        _ => None,
    });
    let Some(half) = half else {
        let daily = digits.contains([':', 'h']) && (0..24).contains(&h) && (0..60).contains(&m);
        return daily.then(|| (h * 60 + m, end));
    };
    ((1..=12).contains(&h) && (0..60).contains(&m)).then(|| ((h % 12 + half) * 60 + m, end))
}

/// Hundredths without superfluous zeros.
pub fn plain(n: i64) -> String {
    let magnitude = n.unsigned_abs();
    let (a, b) = (magnitude / 100, magnitude % 100);
    let sign = if n < 0 { "-" } else { "" };
    if b == 0 {
        format!("{sign}{a}")
    } else if b % 10 == 0 {
        format!("{sign}{a}.{}", b / 10)
    } else {
        format!("{sign}{a}.{b:02}")
    }
}
fn grouped(n: i64) -> String {
    let s = plain(n);
    let (a, b) = s
        .split_once('.')
        .map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    let a = a.strip_prefix('-').map_or(a, |digits| {
        out.push('-');
        digits
    });
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match b {
        Some(b) => format!("{out}.{b:0<2}"),
        None => out,
    }
}
pub fn render(n: i64, u: Unit, fr: bool) -> String {
    let many = n != 100;
    let word = |en: &str, french: &str| {
        let v = plain(n);
        if fr {
            let plural = n >= 200 && !french.ends_with('s');
            format!(
                "{} {french}{}",
                v.replace('.', ","),
                if plural { "s" } else { "" }
            )
        } else {
            format!("{v} {en}{}", if many { "s" } else { "" })
        }
    };
    match u {
        // The amount comes first, as in every A2x reader.
        Unit::Dollar => format!("{} $", grouped(n)),
        Unit::Pound => format!("{} £", grouped(n)),
        Unit::Euro => format!("{} €", plain(n).replace('.', ",")),
        Unit::Percent => format!("{}%", plain(n)),
        Unit::Second => word("second", "seconde"),
        Unit::Minute => word("minute", "minute"),
        Unit::Hour => word("hour", "heure"),
        Unit::Day => word("day", "jour"),
        Unit::Week => word("week", "semaine"),
        Unit::Month => word("month", "mois"),
        Unit::Year => word("year", "an"),
        Unit::Mile => word("mile", "mile"),
        Unit::Kilometre => word("kilometer", "kilomètre"),
        Unit::Weight => word("pound", "livre"),
        Unit::Kilogram if fr => format!("{} kg", plain(n).replace('.', ",")),
        Unit::Kilogram => format!("{} kg", plain(n)),
        Unit::Page | Unit::Count => plain(n),
        Unit::Age => word("year", "an"),
        Unit::Clock => {
            let m = n / 100;
            let (h, half) = (m / 60, if m >= 720 { "PM" } else { "AM" });
            format!(
                "{}:{:02} {half}",
                if h % 12 == 0 { 12 } else { h % 12 },
                m % 60
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::tokenize;
    use super::*;
    fn first(s: &str) -> (i64, Unit) {
        let t = tokenize(s);
        let q = quantities(&t, s);
        (q[0].hundredths, q[0].unit)
    }
    #[test]
    fn typed_values() {
        for (s, n, u) in [
            ("It cost me $1,200.", 120000, Unit::Dollar),
            ("J’ai payé 12,50 €", 1250, Unit::Euro),
            ("10% off", 1000, Unit::Percent),
            ("in a week and a half", 150, Unit::Week),
            ("two and a half weeks", 250, Unit::Week),
            ("a 5-day camping trip", 500, Unit::Day),
            ("I got up at 7:30 am", 45000, Unit::Clock),
            ("until 2 AM", 12000, Unit::Clock),
            ("seventeen poems", 1700, Unit::Count),
            ("twenty five stamps", 2500, Unit::Count),
            ("two hundred guests", 20000, Unit::Count),
            ("$400k mortgage", 40000000, Unit::Dollar),
            ("about 4 years and 3 months now", 5100, Unit::Month),
            ("As a 32-year-old analyst", 3200, Unit::Age),
            ("I'm 32, so I'm in my 30s", 3200, Unit::Age),
            ("completed at the age of 25", 2500, Unit::Age),
            ("J’ai 41 ans", 4100, Unit::Age),
            ("I'm now on page 220", 22000, Unit::Page),
            ("The crate weighs 50 kg", 5000, Unit::Kilogram),
            ("The crate weighs 50 pounds", 5000, Unit::Weight),
        ] {
            assert_eq!(first(s), (n, u), "{s}");
        }
        let s = "I moved in 2019.";
        assert!(quantities(&tokenize(s), s).is_empty());
    }
    #[test]
    fn preserve_grouped_values_and_reject_malformed_or_unsupported_magnitudes() {
        for raw in ["1 234,56", "1 234,56", "1.234,56", "1,234.56", "1234.56"] {
            let s = format!("paid {raw} €");
            let t = tokenize(&s);
            let quantities = quantities(&t, &s);
            assert_eq!(quantities.len(), 1);
            let q = &quantities[0];
            assert_eq!((q.hundredths, q.unit), (123456, Unit::Euro));
            assert_eq!(&s[t[q.lo].lo..t[q.hi - 1].hi], raw);
        }
        for raw in [
            "999999999999 million hours",
            "9223372036854775807 hours",
            "80000000000 million years and 6 months",
            "− 12 hours",
            "-$12",
            "3/4 hour",
            "1,234,50 hours",
            "1.234.56 hours",
            "1234,567 hours",
        ] {
            assert!(quantities(&tokenize(raw), raw).is_empty(), "{raw}");
        }
        assert_eq!(plain(-25), "-0.25");
        assert_eq!(plain(i64::MIN), "-92233720368547758.08");
        assert_eq!(render(-12300, Unit::Dollar, false), "-123 $");
    }

    #[test]
    fn rendering_is_exact() {
        assert_eq!(render(500, Unit::Day, false), "5 days");
        assert_eq!(render(100, Unit::Week, true), "1 semaine");
        assert_eq!(render(250000, Unit::Dollar, false), "2,500 $");
        assert_eq!(render(75, Unit::Dollar, false), "0.75 $");
        assert_eq!(render(350, Unit::Week, false), "3.5 weeks");
        assert_eq!(render(45000, Unit::Clock, false), "7:30 AM");
        assert_eq!(render(1250, Unit::Kilogram, true), "12,5 kg");
        assert_eq!(render(5000, Unit::Weight, false), "50 pounds");
    }
}
