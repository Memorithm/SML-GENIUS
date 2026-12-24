//! Optional context for a mention and for a pair of argument occurrences.
//! A capitalized token is a cue, never a proof of ownership. No label,
//! computed result, example id, list of benchmark names or split is used.
use super::{cross, integer, mark, text, word, Arg, Program, Token, WIDTH};
use std::collections::BTreeMap;

pub(super) const EXTRA: usize = 1 << 14;

#[derive(Default)]
pub(super) struct Link {
    sentence: u64,
    local: u64,
    name: Option<u32>,
    unit: Option<u32>,
    year: bool,
    position: usize,
}

pub(super) struct Question<'a>(BTreeMap<&'a str, u64>);
fn term(t: &Token) -> bool {
    !text::stop(&t.lemma) && t.lower.chars().any(char::is_alphabetic)
}
impl<'a> Question<'a> {
    pub(super) fn new(q: &'a [Token]) -> Self {
        let mut keys = BTreeMap::new();
        for t in q.iter().filter(|t| term(t)) {
            if keys.len() == 64 {
                break;
            }
            let bit = 1_u64 << keys.len();
            keys.entry(t.lemma.as_str()).or_insert(bit);
        }
        Self(keys)
    }
    fn bit(&self, t: &Token) -> u64 {
        self.0.get(t.lemma.as_str()).copied().unwrap_or(0)
    }
    pub(super) fn describe(&self, t: &[Token], i: usize, n: u32, f: &mut Vec<u32>) -> Link {
        let mut out = Link {
            year: (1000..=2100).contains(&n),
            position: i,
            ..Link::default()
        };
        let mut left = 0;
        let mut right = 0;
        let mut names = 0;
        let mut others = 0;
        for (j, w) in t.iter().enumerate() {
            let bit = self.bit(w);
            out.sentence |= bit;
            if integer(&w.lower).is_some() && j != i {
                others += 1;
            }
            if bit == 0 {
                continue;
            }
            if w.capital {
                names += 1;
            }
            if i.abs_diff(j) <= 6 {
                out.local |= bit;
                if j < i {
                    left |= bit;
                } else {
                    right |= bit;
                }
            }
        }
        // Keep only the nearest name before the number and the first lexical
        // token just after it. Neither is assigned a hard semantic type.
        let name = t[..i].iter().rev().take(12).find(|w| w.capital && term(w));
        let unit = t[i + 1..]
            .iter()
            .take(3)
            .take_while(|w| integer(&w.lower).is_none())
            .find(|w| term(w));
        out.name = name.map(|w| word(&w.lemma));
        out.unit = unit.map(|w| word(&w.lemma));
        let asked = |w: Option<&Token>| w.map_or(0, |t| 1 + usize::from(self.bit(t) != 0));
        let match_unit = asked(unit);
        let match_name = asked(name);
        let count = |x: u64| x.count_ones().min(7) as usize;
        let sentence = count(out.sentence);
        let local = count(out.local);
        for (k, v) in [
            sentence,
            local,
            count(left),
            count(right),
            names.min(3),
            others.min(5),
            match_name,
            match_unit,
            match_name * 3 + match_unit,
            8 * match_unit + local,
            8 * usize::from(out.year) + sentence,
            8 * sentence + local,
            self.0.len().saturating_sub(sentence).min(7),
        ]
        .into_iter()
        .enumerate()
        {
            mark(f, 200 + k as u32, v);
        }
        out
    }
}
fn common(a: Option<u32>, b: Option<u32>) -> usize {
    match (a, b) {
        (Some(x), Some(y)) => 1 + usize::from(x == y),
        _ => 0,
    }
}
// Extra space is disjoint from both V1 projections. All bin numbers are
// bounded. The two arguments keep document order, independent of value.
pub(super) fn indices(p: Program, args: &[Arg]) -> impl Iterator<Item = usize> {
    let (a, b) = (&args[p.a], &args[p.b]);
    let (x, y) = (&a.link, &b.link);
    let same = a.statement == b.statement;
    let unit = common(x.unit, y.unit);
    let name = common(x.name, y.name);
    let count = |v: u64| v.count_ones().min(7) as usize;
    let years = usize::from(x.year) + usize::from(y.year);
    let total = count(x.local | y.local);
    [
        unit,
        name,
        years,
        name * 3 + unit,
        usize::from(same),
        a.statement.abs_diff(b.statement).min(4),
        if same {
            x.position.abs_diff(y.position).min(12)
        } else {
            13
        },
        p.b.abs_diff(p.a).min(6),
        total,
        count(x.local & y.local),
        count(x.sentence | y.sentence),
        count(x.sentence & y.sentence),
        count(x.local ^ y.local),
        count(x.local).min(count(y.local)),
        unit * 8 + total,
        name * 8 + total,
        years * 8 + total,
        usize::from(same) * 8 + total,
        usize::from(a.value == b.value),
    ]
    .into_iter()
    .enumerate()
    .map(move |(k, v)| {
        let feature = cross(0xb170 + p.op as u32, cross(k as u32, v as u32));
        WIDTH + ((feature.wrapping_mul(2654435761).rotate_left(13) as usize) % EXTRA)
    })
}
