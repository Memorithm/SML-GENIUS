//! Words for a moment that a statement does not date to the day.
use super::{
    calendar::{self, Grain},
    text::Token,
};

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MOIS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
/// The month `step` months away from a day: "January 2023".
fn month(day: i32, step: i32, french: bool) -> String {
    let (y, m, _) = calendar::civil(day);
    let k = y * 12 + m as i32 - 1 + step;
    let name = if french { MOIS } else { MONTHS }[k.rem_euclid(12) as usize];
    format!("{name} {}", k.div_euclid(12))
}
fn full(day: i32, french: bool) -> String {
    let (y, m, d) = calendar::civil(day);
    match french {
        true => format!("{d} {} {y}", MOIS[m as usize - 1]),
        false => format!("{} {d}, {y}", MONTHS[m as usize - 1]),
    }
}
/// "This month", "last week", "l'été prochain", told on the day `now`.
fn relative(before: &str, word: &str, after: &str, now: i32, french: bool) -> Option<String> {
    let step = match (before, after) {
        ("this" | "ce" | "cette" | "cet", _) => 0,
        ("last" | "past", _) | (_, "dernier" | "dernière" | "passé" | "passée") => -1,
        ("next", _) | (_, "prochain" | "prochaine") => 1,
        _ => return None,
    };
    let (y, m, _) = calendar::civil(now);
    let around = |words: [&str; 3], day: i32| {
        let day = full(if step == 0 { day } else { now }, french);
        Some(format!("{}{day}", words[(step + 1) as usize]))
    };
    // Middle of each season.
    let at = match word {
        "month" | "mois" => return Some(month(now, step, french)),
        "year" | "an" | "année" => return Some((y + step).to_string()),
        "week" => {
            let words = ["the week before ", "the week of ", "the week after "];
            return around(words, now);
        }
        "semaine" => {
            let words = [
                "la semaine avant le ",
                "la semaine du ",
                "la semaine après le ",
            ];
            return around(words, now);
        }
        "weekend" => {
            let saturday = now + (5 - calendar::weekday(now)).max(0);
            let words = [
                [
                    "the weekend before ",
                    "the weekend of ",
                    "the weekend after ",
                ],
                [
                    "le weekend avant le ",
                    "le weekend du ",
                    "le weekend après le ",
                ],
            ];
            return around(words[usize::from(french)], saturday);
        }
        "winter" | "hiver" => 1,
        "spring" | "printemps" => 4,
        "summer" | "été" => 7,
        "fall" | "autumn" | "automne" => 10,
        _ => return None,
    };
    // The last summer is that of this year once it is over.
    let year = match step {
        -1 if m > at + 1 => y,
        1 if m + 1 < at => y,
        _ => y + step,
    };
    Some(format!("{word} {year}"))
}
/// Moment told by a statement written on the day `now` and read as `day`, when
/// its words name no day: an answer must not be more precise than its source.
pub fn told(t: &[Token], text: &str, now: i32, day: i32, french: bool) -> Option<String> {
    let mut all = calendar::mentions(t, text, now);
    all.retain(|m| !m.present);
    if all.iter().any(|m| m.day == day && m.grain == Grain::Day) {
        return None;
    }
    let w = |i: Option<usize>| i.and_then(|i| t.get(i)).map_or("", |t| t.lower.as_str());
    let near = |i: usize| relative(w(i.checked_sub(1)), w(Some(i)), w(Some(i + 1)), now, french);
    if let Some(found) = (0..t.len()).find_map(near) {
        return Some(found);
    }
    let m = all.iter().find(|m| m.day == day)?;
    let few = |t: &Token| matches!(t.lower.as_str(), "few" | "couple" | "quelques");
    match m.grain {
        _ if t[m.lo..m.hi].iter().any(few) => None,
        Grain::Month => Some(month(day, 0, french)),
        Grain::Year => Some(calendar::civil(day).0.to_string()),
        Grain::Day | Grain::Week => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{super::text::tokenize, *};
    #[test]
    fn a_moment_is_no_more_precise_than_its_words() {
        let now = calendar::valid(2023, 6, 9).unwrap(); // Friday
        let read = |s: &str, french| {
            let t = tokenize(s);
            let found = calendar::mentions(&t, s, now);
            let day = found.first().map_or(now, |m| m.day);
            told(&t, s, now, day, french)
        };
        for (s, french, moment) in [
            ("I lost my job this month", false, "June 2023"),
            ("We go camping next month", false, "July 2023"),
            (
                "I joined a gym last week",
                false,
                "the week before June 9, 2023",
            ),
            (
                "We hike this weekend",
                false,
                "the weekend of June 10, 2023",
            ),
            ("Our trip last summer was great", false, "summer 2022"),
            ("The trip is next summer", false, "summer 2024"),
            ("I started in April", false, "April 2023"),
            ("I started two years ago", false, "2021"),
            ("J'ai adopté un chat le mois dernier", true, "mai 2023"),
            (
                "Je suis parti la semaine dernière",
                true,
                "la semaine avant le 9 juin 2023",
            ),
        ] {
            assert_eq!(read(s, french).as_deref(), Some(moment), "{s}");
        }
        for s in ["I sold it yesterday", "I sold it", "I left a few years ago"] {
            assert_eq!(read(s, false), None, "{s}");
        }
    }
}
