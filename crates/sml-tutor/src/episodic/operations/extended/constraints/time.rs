//! A year shift belongs to an observation, not to the underlying person.
//! Solve for present ages simultaneously and substitute back at every date.
use super::*;

const LIMIT: usize = 8;
#[derive(Clone, Debug)]
struct Equation {
    terms: Vec<(usize, N, N)>, // person, coefficient, observation date relative to now
    total: N,
}
impl Equation {
    fn check(&self, ages: &[N]) -> Option<()> {
        let mut sum = N::ZERO;
        for &(i, a, t) in &self.terms {
            let at = ages.get(i)?.add(t)?;
            if at < N::ZERO {
                return None;
            }
            sum = sum.add(a.mul(at)?)?;
        }
        (sum == self.total).then_some(())
    }
}

fn unique(size: usize, eq: &[Equation]) -> Option<Vec<N>> {
    if !(1..=LIMIT).contains(&size) || eq.len() < size || eq.len() > 16 {
        return None;
    }
    let mut m = vec![vec![N::ZERO; size + 1]; eq.len()];
    for (row, e) in m.iter_mut().zip(eq) {
        row[size] = e.total;
        for &(i, a, t) in &e.terms {
            row[i] = row[i].add(a)?;
            row[size] = row[size].sub(t.mul(a)?)?;
        }
    }
    for j in 0..size {
        let pivot = (j..m.len()).find(|&r| m[r][j] != N::ZERO)?;
        m.swap(pivot, j);
        let d = m[j][j];
        for v in &mut m[j][j..] {
            *v = v.div(d)?;
        }
        let norm = m[j].clone();
        for (i, row) in m.iter_mut().enumerate() {
            if i == j {
                continue;
            }
            let k = row[j];
            for (dst, src) in row[j..].iter_mut().zip(&norm[j..]) {
                *dst = dst.sub(k.mul(*src)?)?;
            }
        }
    }
    let ages = m[..size].iter().map(|r| r[size]).collect::<Vec<_>>();
    if ages.iter().any(|a| *a < N::ZERO || !a.whole()) {
        return None;
    }
    for e in eq {
        e.check(&ages)?;
    }
    Some(ages)
}

#[derive(Clone)]
struct Word {
    s: String,
    proper: bool,
    magnitude: Option<N>,
}
fn sentence(x: &Problem, idx: Option<usize>) -> Option<Vec<Word>> {
    let (src, offset) = match idx {
        Some(i) => {
            let (a, b) = x.spans[i];
            (&x.p[a..b], a)
        }
        None => (x.q, 0),
    };
    let tokens = text::tokenize(src);
    let mut out = Vec::new();
    let mut end = 0;
    for t in tokens {
        if t.lo < end {
            continue;
        }
        let hit = x
            .hits
            .iter()
            .find(|h| h.sid == idx && h.range.start == offset + t.lo);
        if let Some(h) = hit {
            end = h.range.end - offset;
        }
        let proper = t.capital
            && hit.is_none()
            && !matches!(
                t.lower.as_str(),
                "a" | "an"
                    | "the"
                    | "together"
                    | "in"
                    | "after"
                    | "before"
                    | "if"
                    | "what"
                    | "how"
                    | "when"
                    | "currently"
                    | "now"
                    | "today"
                    | "this"
                    | "at"
                    | "exactly"
                    | "he"
                    | "she"
                    | "they"
                    | "his"
                    | "her"
                    | "their"
                    | "both"
                    | "sum"
                    | "total"
                    | "between"
                    | "presently"
                    | "years"
                    | "last"
                    | "next"
                    | "quel"
                    | "quelle"
                    | "combien"
                    | "si"
                    | "dans"
                    | "il"
                    | "elle"
                    | "son"
                    | "sa"
                    | "les"
                    | "la"
                    | "actuellement"
                    | "ensemble"
            );
        out.push(Word {
            s: t.lower,
            proper,
            magnitude: hit.map(|h| h.n),
        });
    }
    Some(out)
}
fn w(s: &[Word], i: usize) -> &str {
    s.get(i).map_or("", |t| &t.s)
}
fn any(s: &[Word], p: &[&str]) -> bool {
    s.iter().any(|t| p.contains(&t.s.as_str()))
}
fn year(s: &str) -> bool {
    matches!(s, "year" | "years" | "an" | "ans")
}
fn kin(s: &str) -> bool {
    matches!(
        s,
        "father"
            | "dad"
            | "mother"
            | "mom"
            | "brother"
            | "sister"
            | "daughter"
            | "son"
            | "frère"
            | "sœur"
            | "père"
            | "mère"
    )
}
struct People {
    list: Vec<String>,
    primary: Option<String>,
}
impl People {
    fn bind(&mut self, s: &[Word]) -> Option<Vec<(usize, usize)>> {
        let mut found = Vec::new();
        let mut i = 0;
        while i < s.len() {
            // In the French time expression "il y a", il is impersonal.
            if w(s, i) == "il" && w(s, i + 1) == "y" && w(s, i + 2) == "a" {
                i += 3;
                continue;
            }
            // Apposition ("her sister, Julia") names a single person.
            if kin(w(s, i))
                && i > 0
                && matches!(w(s, i - 1), "her" | "his" | "sa" | "son")
                && s.get(i + 1).is_some_and(|t| t.proper)
            {
                i += 1;
                continue;
            }
            let name = if s[i].proper {
                if w(s, i + 1) == "s" && kin(w(s, i + 2)) {
                    i += 2;
                    format!("{} {}", w(s, i - 2), w(s, i))
                } else {
                    w(s, i).to_owned()
                }
            } else if kin(w(s, i))
                && i > 0
                && matches!(w(s, i - 1), "his" | "her" | "their" | "sa" | "son")
            {
                format!("{} {}", self.primary.as_ref()?, w(s, i))
            } else if matches!(w(s, i), "he" | "she" | "il" | "elle" | "him")
                || (matches!(w(s, i), "his" | "her") && w(s, i + 1) == "age")
            {
                self.primary.clone()?
            } else {
                i += 1;
                continue;
            };
            let id = match self.list.iter().position(|v| v == &name) {
                Some(j) => j,
                None => {
                    if self.list.len() == LIMIT {
                        return None;
                    }
                    self.list.push(name);
                    self.list.len() - 1
                }
            };
            found.push((i, id));
            i += 1;
        }
        Some(found)
    }
}
type Magnitudes = Vec<(usize, N)>;
// Keep temporal offsets separate from both multipliers and stated ages.
fn values(s: &[Word]) -> Option<(N, Magnitudes)> {
    let mut shift = None;
    for pair in s.windows(2) {
        if year(&pair[1].s) {
            let when = match pair[0].s.as_str() {
                "last" => N::ONE.neg(),
                "next" => N::ONE,
                _ => continue,
            };
            if shift.replace(when).is_some() {
                return None;
            }
        }
    }
    let mut nums = Vec::new();
    for (i, t) in s.iter().enumerate() {
        let one = matches!(t.s.as_str(), "a" | "an") && year(w(s, i + 1));
        let Some(n) = t.magnitude.or(one.then_some(N::ONE)) else {
            continue;
        };
        let j = i + 1 + usize::from(w(s, i + 1) == "more");
        let before = &s[i.saturating_sub(3)..i];
        let time = if year(w(s, j))
            && (w(s, j + 1) == "ago"
                || any(before, &["ago"])
                || (any(before, &["il"]) && any(before, &["y"])))
        {
            Some(n.neg())
        } else if year(w(s, j))
            && (matches!(w(s, j + 1), "later" | "from" | "hence" | "time")
                || any(before, &["after", "in", "dans"]))
            && !matches!(w(s, j + 1), "old" | "older" | "younger")
        {
            Some(n)
        } else {
            None
        };
        if let Some(v) = time {
            if !n.whole() || shift.replace(v).is_some() {
                return None;
            }
        } else {
            nums.push((i, n))
        }
    }
    Some((shift.unwrap_or(N::ZERO), nums))
}
fn times(s: &[Word], i: usize, n: N) -> bool {
    n < N::ONE
        || matches!(w(s, i), "twice" | "double" | "triple" | "half" | "moitié")
        || matches!(w(s, i + 1), "times" | "fois")
}
fn sum(s: &[Word]) -> bool {
    any(
        s,
        &["sum", "total", "together", "combined", "somme", "ensemble"],
    )
}
fn diff(s: &[Word]) -> bool {
    any(s, &["younger", "older", "less", "plus", "moins", "jeune"])
        || s.iter()
            .enumerate()
            .any(|(i, w0)| w0.s == "more" && !year(w(s, i + 1)))
}
fn negative(s: &[Word]) -> bool {
    any(s, &["younger", "less", "moins", "jeune"])
}
fn statement(
    people: &mut People,
    s: &[Word],
    lhs: Option<usize>,
    eq: &mut Vec<Equation>,
) -> Option<()> {
    if s.is_empty() {
        return None;
    }
    let mut ids = people.bind(s)?;
    if let Some(i) = lhs {
        ids.insert(0, (0, i))
    }
    let separate = match ids.as_slice() {
        [(_, a), (j, b)] if a == b || any(&s[*j..], &["was", "were", "will", "était", "sera"]) => {
            Some(*j)
        }
        _ => None,
    };
    let (t, nums, rhs_time) = if let Some(j) = separate {
        let (left, nums) = values(&s[..j])?;
        let (right, extra) = values(&s[j..])?;
        if !extra.is_empty() {
            return None;
        }
        (left, nums, Some(right))
    } else {
        let (t, nums) = values(s)?;
        (t, nums, None)
    };
    let mut row = Equation {
        terms: Vec::new(),
        total: N::ZERO,
    };
    if sum(s) {
        let [(_, v)] = nums.as_slice() else {
            return None;
        };
        if ids.is_empty()
            && (any(s, &["their", "leurs"])
                || (people.list.len() == 2 && any(s, &["they", "ils", "elles"])))
        {
            ids = (0..people.list.len()).map(|i| (0, i)).collect();
        }
        if ids.len() < 2
            || rhs_time.is_some()
            || ids
                .iter()
                .enumerate()
                .any(|(i, a)| ids[..i].iter().any(|b| a.1 == b.1))
        {
            return None;
        }
        for (_, i) in ids {
            row.terms.push((i, N::ONE, t))
        }
        row.total = *v;
    } else if let [(_, i)] = ids.as_slice() {
        let age = match nums.as_slice() {
            [(pos, n)] if !times(s, *pos, *n) && !diff(s) => *n,
            [(pos, k), (_, n)] if times(s, *pos, *k) => k.mul(*n)?,
            [(pos, k), (_, d), (_, n)] if times(s, *pos, *k) && any(s, &["plus", "minus"]) => {
                let d = if any(s, &["minus"]) { d.neg() } else { *d };
                n.sub(d)?.div(*k)?
            }
            _ => return None,
        };
        row.terms.push((*i, N::ONE, t));
        row.total = age;
    } else if let [(_, a), (pos, b)] = ids.as_slice() {
        let right = rhs_time.unwrap_or(
            if any(&s[*pos..], &["now", "today", "currently", "actuellement"]) {
                N::ZERO
            } else {
                t
            },
        );
        let (k, d) = match nums.as_slice() {
            [(i, n)] if times(s, *i, *n) && !diff(s) => (*n, N::ZERO),
            [(_, n)] if diff(s) && !any(s, &["times", "fois", "twice", "double"]) => {
                (N::ONE, if negative(s) { n.neg() } else { *n })
            }
            [(_, d), (i, k)] if diff(s) && times(s, *i, *k) => {
                (*k, if negative(s) { d.neg() } else { *d })
            }
            [] if any(s, &["same", "même"]) => (N::ONE, N::ZERO),
            _ => return None,
        };
        row.terms = vec![(*a, N::ONE, t), (*b, k.neg(), right)];
        row.total = d;
    } else {
        return None;
    }
    eq.push(row);
    Some(())
}
fn facts(people: &mut People, s: &[Word], eq: &mut Vec<Equation>) -> Option<()> {
    let mut rest = s;
    let mut implied = None;
    while !rest.is_empty() {
        let i = rest
            .iter()
            .enumerate()
            .position(|(i, t)| {
                i > 0
                    && matches!(t.s.as_str(), "and" | "who" | "et" | "qui" | "but")
                    && rest[..i].iter().any(|w| w.magnitude.is_some())
                    && !sum(&rest[i + 1..])
            })
            .unwrap_or(rest.len());
        let clause = &rest[..i];
        statement(people, clause, implied, eq)?;
        if i == rest.len() {
            break;
        }
        implied = if matches!(w(rest, i), "who" | "qui") {
            Some(people.bind(clause)?.last()?.1)
        } else {
            None
        };
        rest = &rest[i + 1..];
    }
    Some(())
}
fn question(s: &[Word]) -> Option<(&[Word], &[Word])> {
    let j = s
        .iter()
        .position(|w| matches!(w.s.as_str(), "how" | "what" | "quel" | "quelle" | "combien"))?;
    if j > 0 && any(&s[..j], &["if", "si", "when"]) {
        return Some((&s[..j], &s[j..]));
    }
    if let Some(i) = s.iter().position(|t| matches!(t.s.as_str(), "if" | "si")) {
        return Some((&s[i + 1..], &s[..i]));
    }
    Some((&[], s))
}
pub(super) fn solve(x: &Problem) -> Option<Proof> {
    if !(phrase(&x.query, &["how old", "years old", "years older"])
        || has(&x.query, &["age", "ages", "âge", "âges"]))
        || !has(
            &x.body,
            &["old", "age", "older", "younger", "years", "âge", "ans"],
        )
        || has(
            &x.body,
            &[
                "percent",
                "product",
                "produit",
                "away",
                "born",
                "approximately",
                "each",
                "minimum",
                "maximum",
                "cost",
                "every",
                "month",
                "months",
                "weeks",
                "later",
            ],
        )
        || has(
            &x.query,
            &[
                "minimum",
                "born",
                "percent",
                "percentage",
                "months",
                "weeks",
            ],
        )
        || x.hits
            .iter()
            .any(|h| h.percent || h.unit.is_some_and(|u| u.kind != "calendar"))
    {
        return None;
    }
    let mut sentences = Vec::new();
    for k in 0..x.spans.len() {
        sentences.push(sentence(x, Some(k))?);
    }
    let q = sentence(x, None)?;
    let (extra, asked) = question(&q)?;
    let names = sentences
        .iter()
        .flatten()
        .chain(&q)
        .filter(|w| w.proper)
        .map(|w| &w.s)
        .collect::<std::collections::BTreeSet<_>>();
    let primary = if names.len() == 1 {
        Some((*names.first()?).clone())
    } else {
        None
    };
    let mut people = People {
        list: Vec::new(),
        primary,
    };
    let mut eq = Vec::new();
    for s in &sentences {
        facts(&mut people, s, &mut eq)?
    }
    let mut when = None;
    if w(extra, 0) == "when" {
        let anchor = people.bind(extra)?;
        let (offset, literals) = values(extra)?;
        let [(_, id)] = anchor.as_slice() else {
            return None;
        };
        let [(pos, v)] = literals.as_slice() else {
            return None;
        };
        if offset != N::ZERO || diff(extra) || times(extra, *pos, *v) {
            return None;
        }
        when = Some((*id, *v));
    } else if !extra.is_empty() {
        facts(&mut people, extra, &mut eq)?
    }
    let requested = people.bind(asked)?;
    let (t, nums) = values(asked)?;
    let ages = unique(people.list.len(), &eq)?;
    let t = if let Some((id, v)) = when {
        if t != N::ZERO {
            return None;
        }
        v.sub(ages[id])?
    } else {
        t
    };
    if requested
        .iter()
        .any(|(_, i)| ages[*i].add(t).is_none_or(|a| a < N::ZERO))
    {
        return None;
    }
    // Also solve the inverse question, where the target age is given
    // and the elapsed number of years is the unknown.
    if phrase(
        &x.query,
        &[
            "in how many years",
            "how many years from now",
            "how many years ago",
            "dans combien d ans",
        ],
    ) {
        let [(_, age)] = nums.as_slice() else {
            return None;
        };
        let [(_, i)] = requested.as_slice() else {
            return None;
        };
        if when.is_some()
            || t != N::ZERO
            || diff(asked)
            || sum(asked)
            || any(asked, &["times", "fois", "twice", "double"])
        {
            return None;
        }
        let elapsed = age.sub(ages[*i])?;
        return Proof::new(
            if any(asked, &["ago"]) {
                elapsed.neg()
            } else {
                elapsed
            },
            "years_to_age",
            format!("target-age(v{})={}", i + 1, elapsed.render()),
        );
    }
    let result =
        if nums.is_empty() && sum(asked) && (requested.is_empty() || requested.len() == ages.len())
        {
            if !requested.is_empty()
                && requested
                    .iter()
                    .map(|(_, i)| i)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != ages.len()
            {
                return None;
            }
            ages.iter().try_fold(N::ZERO, |z, v| {
                let a = v.add(t)?;
                if a < N::ZERO {
                    None
                } else {
                    z.add(a)
                }
            })?
        } else if nums.is_empty()
            && requested.len() == 2
            && any(asked, &["older", "younger", "difference", "écart"])
        {
            let delta = ages[requested[0].1].sub(ages[requested[1].1])?;
            if any(asked, &["difference", "écart"]) {
                delta.abs()
            } else if any(asked, &["younger"]) {
                delta.neg()
            } else {
                delta
            }
        } else if let [(_, i)] = requested.as_slice() {
            if !nums.is_empty() {
                return None;
            }
            ages[*i].add(t)?
        } else {
            return None;
        };
    Proof::new(
        result,
        "age_at_date",
        format!(
            "age_system(vars={},equations={},shift={})",
            ages.len(),
            eq.len(),
            t.render()
        ),
    )
}

// In an explicit two-person ranking, “of the two” denotes the size of the
// group. It is not a third age. A numeric gap alone does not give a sign.
pub(super) fn ranked_gap(x: &Problem) -> Option<Proof> {
    if x.spans.len() != 3
        || !phrase(&x.query, &["quel âge", "how old", "what age"])
        || !phrase(
            &x.body,
            &[
                "différence d âge",
                "écart d âge",
                "age difference",
                "age gap",
            ],
        )
        || has(
            &x.query,
            &[
                "sum",
                "total",
                "older",
                "younger",
                "difference",
                "différence",
                "écart",
            ],
        )
    {
        return None;
    }
    let mut people = People {
        primary: None,
        list: Vec::new(),
    };
    let mut gap = None;
    let mut rank = None;
    let mut anchor = None;
    let mut eq = Vec::new();
    for i in 0..3 {
        let s = sentence(x, Some(i))?;
        let (l, r) = x.spans[i];
        let body = words(&x.p[l..r]);
        if phrase(
            &body,
            &[
                "différence d âge",
                "écart d âge",
                "age difference",
                "age gap",
            ],
        ) {
            let (shift, vs) = values(&s)?;
            let [(pos, n)] = vs.as_slice() else {
                return None;
            };
            if shift != N::ZERO || !year(w(&s, *pos + 1)) || !n.whole() || *n <= N::ZERO {
                return None;
            }
            let ids = people.bind(&s)?;
            if ids.len() > 2 || gap.replace((*n, ids)).is_some() {
                return None;
            }
        } else if phrase(
            &body,
            &[
                "plus âgée",
                "plus âgé",
                "plus jeune",
                "the older",
                "the younger",
                "the eldest",
                "the youngest",
            ],
        ) {
            let ids = people.bind(&s)?;
            let [(_, id)] = ids.as_slice() else {
                return None;
            };
            if !phrase(&body, &["des deux", "of the two"]) || !any(&s, &["est", "is"]) {
                return None;
            }
            let (shift, vs) = values(&s)?;
            let [(pos, n)] = vs.as_slice() else {
                return None;
            };
            if shift != N::ZERO || *n != N::int(2) || *pos + 1 != s.len() {
                return None;
            }
            let older = any(&s, &["âgé", "âgée", "older", "eldest"]);
            if older == any(&s, &["jeune", "younger", "youngest"])
                || rank.replace((*id, older)).is_some()
            {
                return None;
            }
        } else {
            let ids = people.bind(&s)?;
            let [(_, id)] = ids.as_slice() else {
                return None;
            };
            if !any(&s, &["ans", "years"]) || anchor.replace(*id).is_some() {
                return None;
            }
            facts(&mut people, &s, &mut eq)?;
        }
    }
    let (n, refs) = gap?;
    let (named, is_older) = rank?;
    if people.list.len() != 2
        || eq.len() != 1
        || anchor.is_none()
        || (refs.len() == 2 && refs[0].1 == refs[1].1)
        || (refs.len() == 1
            && (refs[0].1 != named
                || !is_older
                || !phrase(&x.body, &["en faveur de", "in favor of"])))
    {
        return None;
    }
    let older = if is_older { named } else { 1 - named };
    eq.push(Equation {
        terms: vec![(older, N::ONE, N::ZERO), (1 - older, N::ONE.neg(), N::ZERO)],
        total: n,
    });
    let ages = unique(2, &eq)?;
    let q = sentence(x, None)?;
    let ids = people.bind(&q)?;
    let [(_, asked)] = ids.as_slice() else {
        return None;
    };
    let (shift, values) = values(&q)?;
    if !values.is_empty() {
        return None;
    }
    Proof::new(
        ages.get(*asked)?.add(shift)?,
        "age_at_date",
        format!(
            "age_system(vars=2,equations=2,rank=explicit,shift={})",
            shift.render()
        ),
    )
}
