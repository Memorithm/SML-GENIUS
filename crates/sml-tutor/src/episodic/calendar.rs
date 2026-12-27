//! Calendar arithmetic and resolution of dates against the day a message was
//! recorded. An unresolved expression yields no date rather than a guess.
use super::{quantity::cardinal, text::Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grain {
    Day,
    Week,
    Month,
    Year,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mention {
    /// Days since 1970-01-01, first day of the interval for a coarser grain.
    pub day: i32,
    pub grain: Grain,
    /// Token range of the expression.
    pub lo: usize,
    pub hi: usize,
    /// `today` and `just now` are the message day itself.
    pub present: bool,
}

pub fn days(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i32 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i32 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
pub fn civil(day: i32) -> (i32, u32, u32) {
    let z = day + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i32::from(m <= 2), m, d)
}
pub fn valid(y: i32, m: u32, d: u32) -> Option<i32> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1900..2200).contains(&y) {
        return None;
    }
    let n = days(y, m, d);
    (civil(n) == (y, m, d)).then_some(n)
}
/// Monday is zero.
pub fn weekday(day: i32) -> i32 {
    (day + 3).rem_euclid(7)
}
pub fn iso(day: i32) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}
/// `2023/05/30`, `2023-05-30` at the start of a recorded turn.
pub fn header(s: &str) -> Option<i32> {
    let b = s.get(..10)?.as_bytes();
    if b[4] != b[7] || !matches!(b[4], b'/' | b'-') {
        return None;
    }
    valid(
        s[..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    )
}
/// Complete calendar months between two days, rounded to the nearest one.
pub fn months(a: i32, b: i32) -> i32 {
    let (a, b) = (a.min(b), a.max(b));
    let (y1, m1, d1) = civil(a);
    let (y2, m2, d2) = civil(b);
    let n = (y2 - y1) * 12 + m2 as i32 - m1 as i32;
    let r = d2 as i32 - d1 as i32;
    n + i32::from(r > 15) - i32::from(r < -15)
}
fn shift(day: i32, months: i32) -> i32 {
    let (y, m, d) = civil(day);
    let n = y * 12 + m as i32 - 1 + months;
    let (y, m) = (n.div_euclid(12), n.rem_euclid(12) as u32 + 1);
    (0..4)
        .find_map(|k| valid(y, m, d - k))
        .unwrap_or_else(|| days(y, m, 1))
}

pub fn month(w: &str) -> Option<u32> {
    const M: [[&str; 4]; 12] = [
        ["january", "jan", "janvier", "janv"],
        ["february", "feb", "février", "fevrier"],
        ["march", "mar", "mars", "mars"],
        ["april", "apr", "avril", "avr"],
        ["may", "may", "mai", "mai"],
        ["june", "jun", "juin", "juin"],
        ["july", "jul", "juillet", "juil"],
        ["august", "aug", "août", "aout"],
        ["september", "sept", "septembre", "sep"],
        ["october", "oct", "octobre", "oct"],
        ["november", "nov", "novembre", "nov"],
        ["december", "dec", "décembre", "decembre"],
    ];
    M.iter().position(|v| v.contains(&w)).map(|i| i as u32 + 1)
}
pub fn week_day(w: &str) -> Option<i32> {
    const D: [[&str; 2]; 7] = [
        ["monday", "lundi"],
        ["tuesday", "mardi"],
        ["wednesday", "mercredi"],
        ["thursday", "jeudi"],
        ["friday", "vendredi"],
        ["saturday", "samedi"],
        ["sunday", "dimanche"],
    ];
    let w = w
        .strip_suffix('s')
        .filter(|v| v.ends_with("day"))
        .unwrap_or(w);
    D.iter().position(|v| v.contains(&w)).map(|i| i as i32)
}
/// Day of month, `15th`, `3rd`, `1er` or `15`.
fn ordinal(w: &str) -> Option<u32> {
    let n = w.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 || n > 2 || !matches!(&w[n..], "" | "st" | "nd" | "rd" | "th" | "er") {
        return None;
    }
    w[..n].parse().ok().filter(|d| (1..=31).contains(d))
}
/// A date without a year is the closest past occurrence, with a short margin
/// for something planned a few weeks ahead of the message.
fn implied(m: u32, d: u32, now: i32) -> Option<i32> {
    let y = civil(now).0;
    [y + 1, y, y - 1]
        .into_iter()
        .filter_map(|y| valid(y, m, d))
        .find(|&t| t <= now + 45)
}
/// Fourth Thursday of November.
fn thanksgiving(y: i32) -> i32 {
    let first = days(y, 11, 1);
    first + (3 - weekday(first)).rem_euclid(7) + 21
}
fn feast(a: &str, b: &str, now: i32) -> Option<(u32, u32)> {
    let moving = |shift: i32| {
        let y = civil(now).0;
        let day = [y, y - 1]
            .into_iter()
            .map(|y| thanksgiving(y) + shift)
            .find(|d| *d <= now + 45);
        day.map(|d| {
            let (_, m, d) = civil(d);
            (m, d)
        })
    };
    Some(match (a, b) {
        ("black", "friday") => moving(1)?,
        ("thanksgiving", _) => moving(0)?,
        ("valentine", _) | ("saint", "valentin") => (2, 14),
        ("christmas", "eve") => (12, 24),
        ("christmas", _) | ("noël", _) => (12, 25),
        ("halloween", _) => (10, 31),
        ("independence", "day") => (7, 4),
        ("bastille", "day") => (7, 14),
        _ => return None,
    })
}

/// All expressions of a sentence, in order. `now` is the message day.
pub fn mentions(t: &[Token], text: &str, now: i32) -> Vec<Mention> {
    let w = |i: usize| t.get(i).map_or("", |v| v.lower.as_str());
    let mut out: Vec<Mention> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let day = |day, lo, hi| Mention {
            day,
            grain: Grain::Day,
            lo,
            hi,
            present: false,
        };
        let coarse = |day, grain, lo, hi| Mention {
            day,
            grain,
            lo,
            hi,
            present: false,
        };
        let a = w(i);
        let mut hit = None;
        // Numeric forms. A slash date without a year follows the US order used
        // by English messages, a day above 12 disambiguates both languages.
        let joined = |k: usize| {
            t.get(k + 1).is_some_and(|n| {
                n.lo == t[k].hi + 1 && matches!(text.as_bytes()[t[k].hi], b'/' | b'-')
            })
        };
        if joined(i) {
            let (x, y) = (a.parse::<u32>().ok(), w(i + 1).parse::<u32>().ok());
            let sep = text.as_bytes()[t[i].hi];
            if let (Some(x), Some(y)) = (x, y) {
                if joined(i + 1) {
                    if let Ok(z) = w(i + 2).parse::<u32>() {
                        let found = if a.len() == 4 {
                            valid(x as i32, y, z)
                        } else {
                            let z = if z < 100 { 2000 + z } else { z } as i32;
                            let fr = super::text::french(text);
                            let (m, d) = if fr || x > 12 { (y, x) } else { (x, y) };
                            valid(z, m, d)
                        };
                        hit = found.map(|n| day(n, i, i + 3));
                    }
                } else if sep == b'/' && x > 0 && y > 0 {
                    let (m, d) = if x > 12 { (y, x) } else { (x, y) };
                    hit = implied(m, d, now).map(|n| day(n, i, i + 2));
                }
            }
        }
        if hit.is_none() {
            // Month and day in either order, optional year.
            let named =
                month(a).filter(|_| t[i].capital || super::text::french(text) || a.len() > 3);
            if let Some(m) = named {
                let (k, d) = match ordinal(w(i + 1)) {
                    Some(d) => (i + 2, Some(d)),
                    None if w(i + 1) == "the" => match ordinal(w(i + 2)) {
                        Some(d) => (i + 3, Some(d)),
                        None => (i + 1, None),
                    },
                    None => (i + 1, None),
                };
                let year = w(k)
                    .parse::<i32>()
                    .ok()
                    .filter(|y| (1900..2200).contains(y));
                let end = k + usize::from(year.is_some());
                let (lo, before) = if d.is_none() && i > 0 {
                    let j = if matches!(w(i - 1), "of" | "de") && i > 1 {
                        i - 2
                    } else {
                        i - 1
                    };
                    (j, ordinal(w(j)))
                } else {
                    (i, None)
                };
                if let Some(d) = d.or(before) {
                    let lo = if before.is_some() { lo } else { i };
                    hit = match year {
                        Some(y) => valid(y, m, d),
                        None => implied(m, d, now),
                    }
                    .map(|n| day(n, lo, end));
                } else if a != "may" && a != "mar" || year.is_some() || w(i.wrapping_sub(1)) == "in"
                {
                    // Early, mid and late keep a usable but coarse position.
                    let at = match w(i.wrapping_sub(1)) {
                        "early" | "début" => 3,
                        "mid" | "mi" => 15,
                        "late" | "fin" => 25,
                        _ => 1,
                    };
                    hit = match year {
                        Some(y) => valid(y, m, at),
                        None => implied(m, at, now),
                    }
                    .map(|n| coarse(n, if at == 1 { Grain::Month } else { Grain::Week }, i, end));
                }
            }
        }
        if hit.is_none() {
            let quantity = cardinal(t, i).or(match a {
                "couple" => Some((2, i + 1 + usize::from(w(i + 1) == "of"))),
                "few" | "quelques" => Some((3, i + 1)),
                _ => None,
            });
            if let Some((n, k)) = quantity.filter(|q| q.0 > 0 && q.0 < 1000) {
                let n = n as i32;
                let back = w(k + 1) == "ago"
                    || w(k + 1) == "earlier"
                    || (i >= 3 && w(i - 1) == "a" && w(i - 2) == "y" && w(i - 3) == "il")
                    || (i >= 1 && w(i - 1) == "ya");
                let end = k + 1 + usize::from(matches!(w(k + 1), "ago" | "earlier"));
                if back {
                    hit = match w(k) {
                        "day" | "days" | "jour" | "jours" => Some(day(now - n, i, end)),
                        "week" | "weeks" | "semaine" | "semaines" => {
                            Some(coarse(now - 7 * n, Grain::Week, i, end))
                        }
                        "month" | "months" | "mois" => {
                            Some(coarse(shift(now, -n), Grain::Month, i, end))
                        }
                        "year" | "years" | "an" | "ans" => {
                            Some(coarse(shift(now, -12 * n), Grain::Year, i, end))
                        }
                        "weekends" | "weekend" => {
                            let sat = now - (weekday(now) - 5).rem_euclid(7);
                            Some(coarse(sat - 7 * (n - 1), Grain::Week, i, end))
                        }
                        _ => None,
                    };
                }
            }
        }
        if hit.is_none() && (w(i + 1), w(i + 2), w(i + 3)) == ("of", "last", "month") {
            let (y, m, _) = civil(shift(now, -1));
            hit = ordinal(a)
                .and_then(|d| valid(y, m, d))
                .map(|n| day(n, i, i + 4));
        }
        if hit.is_none() {
            let previous = w(i.wrapping_sub(1));
            hit = match a {
                "today" | "tonight" | "aujourd" => Some(Mention {
                    present: true,
                    ..day(now, i, i + 1)
                }),
                "this" if matches!(w(i + 1), "morning" | "afternoon" | "evening") => {
                    Some(Mention {
                        present: true,
                        ..day(now, i, i + 2)
                    })
                }
                "ce" if matches!(w(i + 1), "matin" | "soir") => Some(Mention {
                    present: true,
                    ..day(now, i, i + 2)
                }),
                "yesterday" if previous == "before" => Some(day(now - 2, i, i + 1)),
                "yesterday" | "hier" => Some(day(now - 1, i, i + 1)),
                "last" if w(i + 1) == "night" => Some(day(now - 1, i, i + 2)),
                "last" | "past" if w(i + 1) == "week" => {
                    Some(coarse(now - 7, Grain::Week, i, i + 2))
                }
                "last" | "past" if w(i + 1) == "weekend" => {
                    let sat = now - (weekday(now) - 5).rem_euclid(7);
                    let sat = if weekday(now) >= 5 { sat - 7 } else { sat };
                    Some(coarse(sat, Grain::Week, i, i + 2))
                }
                "last" | "past" if w(i + 1) == "month" => {
                    Some(coarse(shift(now, -1), Grain::Month, i, i + 2))
                }
                "last" if w(i + 1) == "year" => {
                    Some(coarse(shift(now, -12), Grain::Year, i, i + 2))
                }
                "semaine" if matches!(w(i + 1), "dernière" | "passée") => {
                    Some(coarse(now - 7, Grain::Week, i, i + 2))
                }
                "mois" if matches!(w(i + 1), "dernier" | "passé") => {
                    Some(coarse(shift(now, -1), Grain::Month, i, i + 2))
                }
                "in" | "en" if w(i + 1).len() == 4 => w(i + 1)
                    .parse()
                    .ok()
                    .and_then(|y: i32| valid(y, 1, 1))
                    .map(|n| coarse(n, Grain::Year, i, i + 2)),
                _ => None,
            };
        }
        if hit.is_none() {
            if let Some(d) = week_day(a) {
                // Habitual plural days are not a single observation.
                let habit = a.ends_with("days") || w(i.wrapping_sub(1)) == "every";
                let next =
                    matches!(w(i.wrapping_sub(1)), "next" | "coming") || w(i + 1) == "prochain";
                if !habit && !next {
                    let back = (weekday(now) - d).rem_euclid(7);
                    hit = Some(day(now - if back == 0 { 7 } else { back }, i, i + 1));
                }
            }
        }
        if hit.is_none() {
            if let Some((m, d)) = feast(a, w(i + 1), now) {
                let end = i + 1 + usize::from(matches!(w(i + 1), "friday" | "eve" | "day"));
                hit = implied(m, d, now).map(|n| day(n, i, end));
            }
        }
        if let Some(h) = hit {
            i = h.hi.max(i + 1);
            out.push(h);
        } else {
            i += 1;
        }
    }
    // "a week before Black Friday" moves the mention that follows.
    out.retain_mut(|m| {
        let k = m.lo - usize::from(m.lo > 0 && matches!(w(m.lo - 1), "the" | "le" | "la"));
        let back = match k.checked_sub(1).map(w) {
            Some("before" | "avant") => -1,
            Some("after" | "après") => 1,
            _ => return true,
        };
        let Some(u) = k.checked_sub(2) else {
            return true;
        };
        let Some((n, _)) = u.checked_sub(1).and_then(|c| cardinal(t, c)) else {
            return true;
        };
        let length = match w(u) {
            "day" | "days" | "jour" | "jours" => 1,
            "week" | "weeks" | "semaine" | "semaines" => 7,
            _ => return true,
        };
        let shifted = i128::from(m.day) + i128::from(back * length) * i128::from(n);
        if !(i128::from(days(1900, 1, 1))..=i128::from(days(2199, 12, 31))).contains(&shifted) {
            return false;
        }
        m.day = shifted as i32;
        m.lo = u - 1;
        true
    });
    // "Friday, May 26" names one day twice.
    let mut k = 1;
    while k < out.len() {
        if out[k].lo <= out[k - 1].hi + 1
            && out[k].grain == Grain::Day
            && out[k - 1].grain == Grain::Day
        {
            let lo = out[k - 1].lo;
            out[k].lo = lo;
            out.remove(k - 1);
        } else {
            k += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::text::tokenize;
    use super::*;
    fn one(s: &str) -> Option<(String, Grain)> {
        let now = valid(2023, 5, 24).unwrap(); // Wednesday
        let t = tokenize(s);
        mentions(&t, s, now).first().map(|m| (iso(m.day), m.grain))
    }
    #[test]
    fn relative_offsets_do_not_wrap_onto_a_plausible_date() {
        assert!(one("4294967297 weeks before Friday").is_none());
        assert!(one("999999999999 days after Friday").is_none());
        assert_eq!(one("2 weeks before Friday").unwrap().0, "2023-05-05");
    }
    #[test]
    fn round_trip() {
        for d in (-20000..40000).step_by(17) {
            let (y, m, k) = civil(d);
            assert_eq!(days(y, m, k), d);
        }
        assert_eq!(weekday(valid(2023, 5, 24).unwrap()), 2);
        assert!(valid(2023, 2, 29).is_none());
    }
    #[test]
    fn expressions() {
        for (s, day) in [
            ("I bought it today", "2023-05-24"),
            ("I saw him yesterday", "2023-05-23"),
            ("three days ago I left", "2023-05-21"),
            ("Je suis parti il y a 3 jours", "2023-05-21"),
            ("the appointment last Thursday", "2023-05-18"),
            ("mardi dernier", "2023-05-23"),
            ("It arrived on February 10th", "2023-02-10"),
            ("a museum on 2/15", "2023-02-15"),
            ("le 3 mars 2022", "2022-03-03"),
            ("the 15th of April", "2023-04-15"),
            ("November 2nd", "2022-11-02"),
            ("2026-03-02", "2026-03-02"),
            ("on Valentine's Day", "2023-02-14"),
            ("le 04/02/2026", "2026-02-04"),
            ("on Black Friday", "2022-11-25"),
            ("the market a week before Black Friday", "2022-11-18"),
            ("two days after Christmas", "2022-12-27"),
            ("on the 15th of last month", "2023-04-15"),
        ] {
            assert_eq!(one(s), Some((day.into(), Grain::Day)), "{s}");
        }
        assert_eq!(
            one("two weeks ago").unwrap(),
            ("2023-05-10".into(), Grain::Week)
        );
        assert_eq!(one("in early March").unwrap().0, "2023-03-03");
        assert_eq!(one("I may go"), None);
        assert_eq!(one("every Friday"), None);
        assert_eq!(one("next Friday"), None);
    }
    #[test]
    fn month_count() {
        let d = |y, m, k| valid(y, m, k).unwrap();
        assert_eq!(months(d(2022, 10, 22), d(2023, 3, 25)), 5);
        assert_eq!(months(d(2022, 11, 17), d(2023, 5, 15)), 6);
    }
}
