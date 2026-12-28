//! Pool, split and equal-share obligations. A pool names both members or
//! uses "they"/"their" after one relation with exactly two participants.
use super::{
    language,
    measure::{count, item, words},
    Equation, Kind, Role,
};
use std::collections::BTreeSet;

fn split(q: &str, p: &str) -> Option<Equation> {
    let w = words(p.trim().strip_suffix('.')?);
    let (lhs, rhs, d, kind, noun) = match w.as_slice() {
        [a, "has", d, "more", noun @ .., "than", b] => {
            (*a, *b, *d, Kind::DifferenceSplit, item(noun)?)
        }
        [a, "has", d, "fewer" | "less", noun @ .., "than", b] => {
            (*b, *a, *d, Kind::DifferenceSplit, item(noun)?)
        }
        [a, "has", d, "times", "as", "many", noun @ .., "as", b] if count(d) => {
            (*a, *b, *d, Kind::RatioSplit, item(noun)?)
        }
        [a, "has", d @ ("twice" | "triple"), "as", "many", noun @ .., "as", b] => {
            (*a, *b, *d, Kind::RatioSplit, item(noun)?)
        }
        _ => return None,
    };
    if lhs == rhs || !language::proper(lhs) || !language::proper(rhs) {
        return None;
    }
    let q0 = q.trim().strip_suffix('?')?;
    let (pool, query) = if let Some((cond, ask)) = q0
        .strip_prefix("If ")
        .and_then(|r| r.split_once(", how many "))
    {
        (cond, ask)
    } else {
        let (ask, cond) = q0.strip_prefix("How many ")?.split_once(" if ")?;
        (cond, ask)
    };
    let query = words(query);
    let [what @ .., "does", target, "have"] = query.as_slice() else {
        return None;
    };
    if ![lhs, rhs].contains(target) || item(what)? != noun {
        return None;
    }
    let pool = words(pool);
    let (t, unit, marker) = match pool.as_slice() {
        ["the", "number", "of", "their", unit @ .., m @ ("combined" | "together"), "is", t] => {
            (*t, unit, *m)
        }
        ["they", "have", t, unit @ .., "in", m @ "total"] => (*t, unit, *m),
        ["they", "have", t, unit @ .., m @ ("combined" | "together" | "altogether" | "total")] => {
            (*t, unit, *m)
        }
        [a, "and", b, "have", t, unit @ .., m @ ("combined" | "together" | "altogether" | "total")]
            if a != b && [lhs, rhs].contains(a) && [lhs, rhs].contains(b) =>
        {
            (*t, unit, *m)
        }
        _ => return None,
    };
    if item(unit)? != noun {
        return None;
    }
    let mut eq = Equation::new(kind, target, &noun, &[lhs, rhs]);
    eq.push(q, p, t, "total", &noun)?;
    eq.push(
        q,
        p,
        d,
        if kind == Kind::RatioSplit {
            "multiplier"
        } else {
            "gap"
        },
        if kind == Kind::RatioSplit {
            "ratio"
        } else {
            &noun
        },
    )?;
    eq.mark(q, p, marker, Role::Pool)?;
    Some(eq)
}

// Parse a complete list of individually owned stocks. This list is also
// used by the shared-price reader. The count of distinct people is derived.
pub(super) fn stocks(p: &str) -> Option<(Vec<&str>, Vec<&str>, String)> {
    let mut people = vec![];
    let mut amounts = vec![];
    let mut units = BTreeSet::new();
    let mut tense = BTreeSet::new();
    let s = p.trim().strip_suffix('.')?;
    for line in s.split(['.', ',']).flat_map(|x| x.trim().split(" and ")) {
        let row = line.trim();
        let w = words(row.strip_prefix("and ").unwrap_or(row));
        let [person, verb @ ("has" | "had" | "owns" | "owned"), n, tail @ ..] = w.as_slice() else {
            return None;
        };
        if !language::proper(person) || people.contains(person) || !count(n) {
            return None;
        }
        tense.insert(language::normalized_verb(verb)?);
        let unit = match tail {
            [measure, "of", label @ ..]
                if matches!(
                    *measure,
                    "pounds" | "kilos" | "grams" | "bags" | "boxes" | "pairs" | "liters"
                ) =>
            {
                format!("{} of {}", measure, item(label)?)
            }
            _ => item(tail)?,
        };
        units.insert(unit);
        people.push(*person);
        amounts.push(*n);
    }
    if !(2..=10).contains(&people.len()) || units.len() != 1 || tense.len() != 1 {
        return None;
    }
    Some((people, amounts, units.pop_first()?))
}

fn sharing(q: &str, p: &str) -> Option<Equation> {
    let ask = q.trim().strip_suffix('?')?;
    let (body, instruction, question) = if let Some((cond, query)) = ask
        .strip_prefix("If they ")
        .and_then(|s| s.split_once(", how "))
    {
        (p, cond, query)
    } else {
        let (body, rest) = p.trim().strip_suffix('.')?.rsplit_once(". ")?;
        (
            &p.trim()[..body.len() + 1],
            rest.strip_prefix("They ")?,
            ask.strip_prefix("How ")?,
        )
    };
    let (people, amounts, noun) = stocks(body)?;
    let w = words(instruction);
    let (given, m) = match w.as_slice() {
        ["share" | "divide", "the", what @ .., m @ ("equally" | "evenly")] => (what, *m),
        ["decided", "to", "combine", "their", what @ .., "together", "and", "share", "them", m @ ("equally" | "evenly")] => {
            (what, *m)
        }
        _ => return None,
    };
    let label = item(given)?;
    let w = words(question);
    let target = match w.as_slice() {
        ["many", what @ .., "will", "each", "one", "of", "them", "have" | "get"]
        | ["many", what @ .., "will", "each", "person", "have" | "get"] => item(what)?,
        ["much", "will", "each", "person", "have" | "get"]
            if noun.split_once(" of ")?.1 == label =>
        {
            noun.clone()
        }
        _ => return None,
    };
    if target != noun || (label != noun && noun.split_once(" of ")?.1 != label) {
        return None;
    }
    let mut eq = Equation::new(Kind::EqualShare, "each", &noun, &people);
    for n in amounts {
        eq.push(q, p, n, "stock", &noun)?
    }
    eq.mark(q, p, m, Role::Equal)?;
    Some(eq)
}
pub(super) fn read(q: &str, p: &str) -> Option<Equation> {
    split(q, p).or_else(|| sharing(q, p))
}
