// Two independent operands, one bounded proof. A date on a message is only
// an anchor for an explicit relative expression, never an event by itself.
use super::compose::{day, show, value};
use super::learn::{
    links, score, terms, unsafe_line, Model, Witness, DATE, DAYS, DIFF, FIRST, LAST, SUM,
};
use super::*;

pub(super) fn rescue(
    m: &Model,
    x: &Index,
    q: &str,
    ps: &[Proposal<'_>],
    idf: &span::Specificity,
) -> Option<(String, usize)> {
    let query = norm(q);
    if has(
        &query,
        &[
            "last",
            "first",
            "most",
            "recent",
            "latest",
            "remaining",
            "left",
            "current",
            "currently",
            "now",
            "since",
            "plus",
            "dernier",
            "premier",
            "reste",
            "actuellement",
            "depuis",
            "often",
            "fréquence",
        ],
    ) {
        return None;
    }
    let qa = Query::new(q);
    let mut ranked = Vec::new();
    for p in ps.iter().take(16) {
        let key = norm(p.text);
        let tagged = body(&x.docs[&p.id].text).1;
        if tagged != Some(true)
            && (tagged.is_some()
                || !has(
                    &norm(p.s),
                    &["i", "my", "we", "je", "j", "ma", "mon", "mes"],
                ))
        {
            continue;
        }
        if p.m < 2
            || p.text.contains(['[', ']', '?', '!'])
            || unsafe_line(p.s)
            || format!(" {query} ").contains(&format!(" {key} "))
            || !guarded(q, p.text)
            || !a12::compatible(q, p.s, p.text)
        {
            continue;
        }
        let (_, coverage) = idf.alignment(&qa, p.s);
        if coverage < 0.44 {
            continue;
        }
        let competitor = ps.iter().find(|r| norm(r.text) != key);
        let gap = competitor.map_or(8., |r| p.score - r.score);
        let w = Witness {
            phrase: p.s,
            text: p.text,
            p: p.p,
            logit: p.score,
            gap,
        };
        let confidence = score(&m.verify, &w.features(&qa, idf));
        let threshold = if qa.final_topic(p.s) && gap >= 0.65 {
            m.cutoff
        } else {
            m.personal.max(m.cutoff)
        };
        if confidence >= threshold {
            ranked.push((p, key, confidence))
        }
    }
    ranked.sort_by(|x, y| y.2.total_cmp(&x.2));
    let (p, key, confidence) = ranked.first()?;
    if ranked
        .iter()
        .skip(1)
        .any(|(_, t, v)| key != t && confidence - v < 0.8)
    {
        return None;
    }
    // Corroboration must be independent of chunk overlap. Reject a
    // comparably specific, credible competing fact even below the cut.
    if ps
        .iter()
        .any(|r| r.m >= p.m && r.p >= p.p * 0.75 && norm(r.text) != *key)
    {
        return None;
    }
    Some((format!("{} [#{}]", p.text, p.id), p.s.len()))
}
pub(super) fn month(t: &str) -> Option<usize> {
    [
        "january janvier jan",
        "february février feb",
        "march mars mar",
        "april avril apr",
        "may mai",
        "june juin jun",
        "july juillet jul",
        "august août aug",
        "september septembre sep",
        "october octobre oct",
        "november novembre nov",
        "december décembre dec",
    ]
    .iter()
    .position(|v| v.split_whitespace().any(|a| a == t))
    .map(|i| i + 1)
}
pub(super) fn number(w: &str) -> Option<i64> {
    Some(match w {
        "a" | "an" | "un" | "une" | "one" => 1,
        "two" | "deux" => 2,
        "three" | "trois" => 3,
        "four" | "quatre" => 4,
        "five" | "cinq" => 5,
        "six" => 6,
        "seven" | "sept" => 7,
        "eight" | "huit" => 8,
        "nine" | "neuf" => 9,
        "ten" | "dix" => 10,
        _ => w.parse().ok()?,
    })
}
pub(super) fn event(s: &str, anchor: Option<i64>) -> Option<i64> {
    let mut dates = Vec::new();
    for token in s.split_whitespace() {
        let t = token.trim_matches([',', '.', ':', '(', ')']);
        if t.len() == 10 && matches!(t.as_bytes()[4], b'-' | b'/') {
            dates.push(day(&t.replace('/', "-"))?)
        }
    }
    let low = norm(s);
    let w = low.split_whitespace().collect::<Vec<_>>();
    for (i, &word) in w.iter().enumerate() {
        if let Some(mm) = month(word) {
            let parse = |v: &&str| {
                v.trim_end_matches(
                    ["st", "nd", "rd", "th", "er"]
                        .iter()
                        .find(|x| v.ends_with(**x))
                        .copied()
                        .unwrap_or(" "),
                )
                .parse::<usize>()
                .ok()
            };
            let (dd, yyyy) = if let Some(d) = w.get(i + 1).and_then(parse).filter(|n| *n <= 31) {
                (d, w.get(i + 2).and_then(parse)?)
            } else {
                (
                    w.get(i.checked_sub(1)?).and_then(parse)?,
                    w.get(i + 1).and_then(parse)?,
                )
            };
            if yyyy < 1000 {
                return None;
            }
            dates.push(day(&format!("{yyyy:04}-{mm:02}-{dd:02}"))?);
        }
        let off = match word {
            "yesterday" | "hier" => 1,
            "today" => 0,
            "aujourd" if w.get(i + 1) == Some(&"hui") => 0,
            "days" | "day" | "weeks" | "week" | "jours" | "jour" | "semaines" | "semaine"
                if i > 0
                    && (w.get(i + 1) == Some(&"ago")
                        || i >= 4 && w[i - 4..i - 1] == ["il", "y", "a"]) =>
            {
                let n = number(w[i - 1])?;
                if !(0..=36500).contains(&n) {
                    return None;
                }
                if word.starts_with("week") || word.starts_with("semaine") {
                    n * 7
                } else {
                    n
                }
            }
            _ => continue,
        };
        dates.push(anchor?.checked_sub(off).filter(|d| *d > 0)?);
    }
    if dates.len() != 1 {
        return None;
    }
    dates.pop()
}
pub(super) fn iso(d: i64) -> Option<String> {
    let mut lo = 1;
    let mut hi = 10000;
    while lo + 1 < hi {
        let y = (lo + hi) / 2;
        if day(&format!("{y:04}-01-01"))? <= d {
            lo = y
        } else {
            hi = y
        }
    }
    for k in (1..=12).rev() {
        let month = format!("{lo:04}-{k:02}");
        let first = day(&format!("{month}-01"))?;
        if d >= first {
            let s = format!("{}-{:02}", month, d - first + 1);
            return (day(&s) == Some(d)).then_some(s);
        }
    }
    None
}
pub(super) fn amount(s: &str) -> Option<(i64, String)> {
    let parts = s
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', '!', '(', ')']))
        .collect::<Vec<_>>();
    let mut found = None;
    for (i, t) in parts.iter().enumerate() {
        // An alphanumeric name (e.g. Studio42) is not a second amount.
        // Leave leading currency codes and signed values to the strict parser.
        if !t.chars().any(|c| c.is_ascii_digit())
            || (t.starts_with(char::is_alphabetic)
                && t.chars().all(char::is_alphanumeric)
                && !t.to_ascii_uppercase().starts_with("USD")
                && !t.to_ascii_uppercase().starts_with("EUR"))
        {
            continue;
        }
        if t.contains(['−', '/', '-']) || t.starts_with('+') {
            return None;
        }
        let candidate = if t.starts_with(['$', '€', '£']) || t.ends_with(['$', '€', '£']) {
            value(t)?
        } else {
            value(&format!("{} {}", t, parts.get(i + 1)?))?
        };
        let (n, u) = candidate;
        let result = match u.as_str() {
            "h" => (n.checked_mul(60)?, "min".to_owned()),
            "minutes" | "minute" | "min" => (n, "min".to_owned()),
            "km" | "kilometers" | "kilomètres" => (n, "km".to_owned()),
            "€" | "$" | "£" => (n, u),
            _ => return None,
        };
        if n < 0 || found.replace(result).is_some() {
            return None;
        }
    }
    found
}
struct Fact {
    id: u64,
    n: i64,
    unit: String,
    used: usize,
}
struct Search<'a> {
    model: &'a Model,
    x: &'a Index,
    docs: BTreeSet<u64>,
    timed: bool,
    tagged: bool,
}
impl Search<'_> {
    fn find(&self, key: &[String], other: &[String]) -> Result<Option<Fact>> {
        let mut answer: Option<Fact> = None;
        for &id in &self.docs {
            let original = &self.x.docs[&id].text;
            let (text, user) = body(original);
            if user == Some(false) || (self.tagged && user.is_none()) {
                continue;
            }
            let anchor = if user == Some(true) {
                original.get(..10).and_then(|d| day(&d.replace('/', "-")))
            } else {
                None
            };
            for s in selector::phrases(text) {
                let tokens = terms(s);
                if !key.iter().all(|w| tokens.contains(w)) {
                    continue;
                }
                if unsafe_line(s) {
                    return Err("withdrawn or uncertain event".into());
                }
                let v = if self.timed {
                    event(s, anchor).map(|d| (d, String::new()))
                } else {
                    amount(s)
                };
                let Some((n, unit)) = v else {
                    if s.chars().any(|c| c.is_ascii_digit())
                        || has(&norm(s), &["hier", "yesterday", "today", "ago"])
                    {
                        return Err("ambiguous quantity or date".into());
                    }
                    continue;
                };
                let input = links(key, other, &tokens, false, true);
                if score(&self.model.link, &input) <= 0. {
                    continue;
                }
                if let Some(f) = &answer {
                    if f.n != n || f.unit != unit {
                        return Err("conflicting facts".into());
                    }
                } else {
                    answer = Some(Fact {
                        id,
                        n,
                        unit,
                        used: s.len() + original.len() - text.len(),
                    })
                }
            }
        }
        Ok(answer)
    }
}
fn labels(q: &str, op: usize) -> Option<(&str, &str)> {
    let q = q.trim_end_matches(['?', '.', ' ']);
    let pair = |t: &str| {
        t.contains(" and ")
            || t.contains(" et ")
            || t.contains(" or ")
            || t.contains(" ou ")
            || t.contains(',')
    };
    let split = |s: &str| -> Option<usize> { s.find(" or ").or_else(|| s.find(" ou ")) };
    let (a, b) = match op {
        FIRST | LAST => {
            let (a, b) = q.split_at(split(q)?);
            let a = a
                .rsplit_once([':', ','])
                .map(|(_, x)| x.trim())
                .or_else(|| {
                    [
                        " first ",
                        " earlier ",
                        " later ",
                        " last ",
                        " recently ",
                        " recent ",
                        " premier ",
                        " dernier ",
                        " avant ",
                        " après ",
                        " récent ",
                    ]
                    .iter()
                    .find_map(|k| a.split_once(k).map(|(_, v)| v))
                })?;
            (a, &b[4..])
        }
        DAYS | DIFF | SUM => {
            if op == DAYS {
                for sep in [" after ", " before "] {
                    if let Some((_, tail)) = q.split_once(sep) {
                        let (a, b) = tail.split_once(" did ")?;
                        if !pair(a) && !pair(b) && !a.is_empty() && !b.is_empty() {
                            return Some((a, b));
                        }
                        return None;
                    }
                }
            }
            let rest = [
                " between ",
                " entre ",
                " for ",
                " pour ",
                " on ",
                " of ",
                " séparent ",
                " du ",
                " de ",
                " from ",
            ]
            .iter()
            .find_map(|k| q.split_once(k).map(|(_, v)| v))
            .or_else(|| q.strip_prefix("add "))
            .or_else(|| q.strip_prefix("additionne "))?;
            [" and ", " et ", " to "]
                .iter()
                .find_map(|k| rest.split_once(k))?
        }
        DATE => {
            let v = [
                "on what date did ",
                "what was the date of ",
                "what date was ",
                "when did ",
                "when was ",
                "quand a eu lieu ",
                "à quelle date a eu lieu ",
                "quelle est la date de ",
                "quand était ",
                "quand ai-je ",
            ]
            .iter()
            .find_map(|k| q.strip_prefix(k))?;
            (
                v.strip_suffix(" happen")
                    .or_else(|| v.strip_suffix(" occur"))
                    .unwrap_or(v),
                "",
            )
        }
        _ => return None,
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() || (op != DATE && b.is_empty()) || pair(a) || pair(b) {
        return None;
    }
    Some((a, b))
}
// Calendar units are exact. Never infer the event from a bare message date,
// round a partial week, or equate a month to a fixed number of days.
pub(super) fn elapsed(a: i64, b: i64, query: &str, fr: bool) -> Option<String> {
    let d = a.abs_diff(b);
    let (n, en, french) = if has(query, &["week", "weeks", "semaine", "semaines"]) {
        if !d.is_multiple_of(7) {
            return None;
        }
        (d / 7, "week", "semaine")
    } else if has(
        query,
        &["month", "months", "mois", "years", "year", "ans", "années"],
    ) {
        let parse = |v: i64| -> Option<(u64, u64, u64)> {
            let s = iso(v)?;
            Some((
                s[..4].parse().ok()?,
                s[5..7].parse().ok()?,
                s[8..].parse().ok()?,
            ))
        };
        let (y, m, t) = parse(a)?;
        let (z, u, v) = parse(b)?;
        if t != v {
            return None;
        }
        if has(query, &["years", "year", "ans", "années"]) {
            if m != u {
                return None;
            }
            (y.abs_diff(z), "year", "an")
        } else {
            ((y * 12 + m).abs_diff(z * 12 + u), "month", "mois")
        }
    } else {
        (d, "day", "jour")
    };
    let unit = if fr { french } else { en };
    let plural = if n == 1 || unit == "mois" { "" } else { "s" };
    Some(format!("{n} {unit}{plural}"))
}
fn render(
    op: usize,
    left: &Fact,
    right: &Fact,
    names: (&str, &str),
    fr: bool,
    explain: bool,
    query: &str,
) -> Option<String> {
    if left.id == right.id || left.unit != right.unit {
        return None;
    }
    let a = left.n;
    let b = right.n;
    let raw = match op {
        DAYS => elapsed(a, b, query, fr)?,
        FIRST | LAST if a != b => if (a < b) == (op == FIRST) {
            names.0
        } else {
            names.1
        }
        .to_owned(),
        SUM | DIFF => {
            let n = if op == SUM {
                a.checked_add(b)?
            } else {
                (a - b).abs()
            };
            show(n, &left.unit, fr)
        }
        _ => return None,
    };
    if explain {
        let fmt = |i| {
            if left.unit.is_empty() {
                iso(i)
            } else {
                Some(show(i, &left.unit, fr))
            }
        };
        let (one, two) = (fmt(a)?, fmt(b)?);
        let heading = match (fr, op) {
            (true, DAYS) => "L’intervalle est de",
            (false, DAYS) => "The interval is",
            (true, FIRST) => "Premier événement",
            (false, FIRST) => "First event",
            (true, LAST) => "Dernier événement",
            (false, LAST) => "Last event",
            (true, SUM) => "Le total est de",
            (false, SUM) => "The total is",
            (true, _) => "L’écart est de",
            (false, _) => "The difference is",
        };
        let details = if fr {
            "Données utilisées"
        } else {
            "Records used"
        };
        Some(format!(
            "{heading} {raw}. {details} — {} ({one}) [#{}] · {} ({two}) [#{}]",
            names.0, left.id, names.1, right.id
        ))
    } else {
        Some(format!("{raw} [#{}] [#{}]", left.id, right.id))
    }
}
pub(super) fn run(
    model: &Model,
    x: &Index,
    q: &str,
    ids: &[u64],
    cap: usize,
    fr: bool,
) -> Option<(String, usize)> {
    if q.len() > 600 || q.matches('?').count() > 1 {
        return None;
    }
    let lower = q.to_lowercase();
    let text = lower
        .strip_prefix("explique ")
        .or_else(|| lower.strip_prefix("explain "))
        .unwrap_or(&lower);
    let explain = text != lower;
    let canonical = words(text)
        .map(|w| match w.as_str() {
            "weeks" | "months" | "years" => "days".into(),
            "semaines" | "mois" | "années" | "ans" => "jours".into(),
            "before" => "after".into(),
            _ => w,
        })
        .collect::<Vec<_>>()
        .join(" ");
    let op = model.operation(&canonical);
    let (a, b) = labels(text, op)?;
    let names = |v: &str| {
        let start = lower.find(v)?;
        q.get(start..start + v.len())
            .filter(|s| s.to_lowercase() == v)
    };
    let surface = (names(a).unwrap_or(a), names(b).unwrap_or(b));
    let query = norm(text);
    let expects = match op {
        DAYS => has(
            &query,
            &[
                "days", "jours", "weeks", "semaines", "months", "mois", "années", "ans", "years",
            ],
        ),
        SUM => {
            has(
                &query,
                &[
                    "sum",
                    "total",
                    "totale",
                    "combined",
                    "add",
                    "somme",
                    "additionne",
                ],
            ) || query.contains("en tout")
        }
        DIFF => has(&query, &["écart", "différence", "difference"]),
        FIRST => has(&query, &["first", "earlier", "premier", "avant"]),
        LAST => has(
            &query,
            &[
                "last", "later", "dernier", "recent", "recently", "récent", "après",
            ],
        ),
        DATE => true,
        _ => false,
    };
    if !expects
        || has(
            &query,
            &[
                "except",
                "excluding",
                "without",
                "hors",
                "sans",
                "sauf",
                "if",
                "si",
                "average",
                "moyenne",
            ],
        )
    {
        return None;
    }
    let left = terms(a);
    let right = terms(b);
    if left.is_empty()
        || left.len() > 10
        || right.len() > 10
        || op != DATE
            && (right.is_empty()
                || left.iter().all(|w| right.contains(w))
                || right.iter().all(|w| left.contains(w)))
    {
        return None;
    }
    let mut docs = ids.iter().copied().take(32).collect::<BTreeSet<_>>();
    docs.extend(x.docs.keys().rev().take(64));
    for name in [a, b] {
        for term in words(name).filter(|w| w.len() >= 3).take(12) {
            if let Some(matches) = x.lists.get(&term) {
                docs.extend(matches.keys().rev().take(24))
            }
        }
    }
    let tagged = docs.iter().any(|id| body(&x.docs[id].text).1.is_some());
    // A standalone document may legitimately answer "when" with just a
    // year or a period. Reserve exact date resolution for personal memory.
    if op == DATE
        && !tagged
        && !has(
            &query,
            &[
                "my", "i", "me", "mon", "ma", "mes", "je", "j", "mine", "our", "we", "nous",
                "notre", "nos",
            ],
        )
    {
        return None;
    }
    let timed = matches!(op, DAYS | DATE | FIRST | LAST);
    let lookup = Search {
        model,
        x,
        docs,
        timed,
        tagged,
    };
    let no = || Some((missing_text(fr).into(), 0));
    let l = lookup.find(&left, &right);
    if op == DATE {
        let f = match l {
            Err(_) => return no(),
            Ok(v) => v?,
        };
        if f.used > cap {
            return no();
        }
        return Some((format!("{} [#{}]", iso(f.n)?, f.id), f.used));
    }
    let r = lookup.find(&right, &left);
    let (l, r) = match (l, r) {
        (Ok(Some(l)), Ok(Some(r))) => (l, r),
        (Ok(None), Ok(None)) => return None,
        _ => return no(),
    };
    if l.used + r.used > cap {
        return no();
    }
    if !timed
        && ((has(&query, &["minutes", "duration", "durée", "hours", "heures"]) && l.unit != "min")
            || (has(&query, &["km", "kilomètres", "kilometers"]) && l.unit != "km")
            || (has(text, &["cost", "prix", "spend", "coût"])
                && !matches!(l.unit.as_str(), "€" | "$" | "£")))
    {
        return no();
    }
    if op == DAYS
        && ((text.contains(" after ") && r.n <= l.n) || (text.contains(" before ") && r.n >= l.n))
    {
        return no();
    }
    let Some(result) = render(op, &l, &r, surface, fr, explain, &query) else {
        return no();
    };
    Some((result, l.used + r.used))
}

#[cfg(test)]
mod tests {
    use super::super::learn::{DIM, L, N, V};
    use super::*;
    fn fixture(op: usize) -> Model {
        let mut m = Model {
            plan: vec![[0.; N]; DIM],
            verify: [0.; V],
            cutoff: 0.,
            personal: 0.,
            link: [0.; L],
        };
        m.plan[0][op] = 3.;
        m.link[1] = 1.;
        m.link[5] = -2.;
        m
    }
    fn ask(op: usize, notes: &[&str], q: &str, limit: usize) -> Option<(String, usize)> {
        let mut idx = Index::default();
        for n in notes {
            idx.restore(frame(n, "OK", false)).unwrap()
        }
        run(&fixture(op), &idx, q, &[], limit, language(q))
    }
    #[test]
    fn exact_calendar_units_and_direction() {
        let start = day("2020-02-29").unwrap();
        assert_eq!(
            elapsed(start, start + 21, "semaines", true).as_deref(),
            Some("3 semaines")
        );
        assert_eq!(elapsed(start, start + 22, "weeks", false), None);
        assert_eq!(
            elapsed(start, day("2020-03-29").unwrap(), "mois", true).as_deref(),
            Some("1 mois")
        );
        assert_eq!(
            elapsed(start, day("2021-02-28").unwrap(), "years", false),
            None
        );
        let facts = [
            "I bought supplies on 2024-01-03.",
            "I sent supplies on 2024-01-05.",
        ];
        assert_eq!(
            ask(
                DAYS,
                &facts,
                "How many days after buying supplies did I send supplies?",
                1024
            )
            .unwrap()
            .0,
            "2 days [#0] [#1]"
        );
        assert_eq!(
            ask(
                DAYS,
                &facts,
                "How many days before buying supplies did I send supplies?",
                1024
            )
            .unwrap()
            .1,
            0
        );
    }
    #[test]
    fn untagged_history_stays_with_the_document_reader() {
        let q = "When was the festival?";
        assert!(ask(DATE, &["The festival occurred in 1974."], q, 1024).is_none());
        assert!(ask(DATE, &["The festival occurred on 1974-04-15."], q, 1024).is_none());
        let fact = "2024/03/01 (Fri) 11:15 user The festival took place yesterday.";
        assert_eq!(ask(DATE, &[fact], q, 1024).unwrap().0, "2024-02-29 [#0]");
    }
    #[test]
    fn event_needs_its_own_date() {
        let d = day("2024-03-01");
        assert_eq!(event("My train arrived.", d), None);
        assert_eq!(event("I boarded yesterday.", None), None);
        assert_eq!(
            event("J’ai signé hier.", d).and_then(iso).as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(event("I arrived two weeks ago.", d), day("2024-02-16"));
        assert_eq!(
            event("I arrived on March 2nd 2024.", None),
            day("2024-03-02")
        );
        assert_eq!(event("Arrivée le 29 février 2023.", d), None);
        assert_eq!(event("I arrived on 2025-03-19 yesterday.", d), None);
    }
    #[test]
    fn unique_origins_and_shared_cap() {
        let q = "How many days between arrival and departure?";
        let notes = [
            "My arrival was on 2024-12-30.",
            "My departure was on 2025-01-03.",
        ];
        let (reply, used) = ask(DAYS, &notes, q, 1024).unwrap();
        assert_eq!(reply, "4 days [#0] [#1]");
        assert_eq!(used, notes[0].len() + notes[1].len());
        assert_eq!(ask(DAYS, &notes, q, used - 1).unwrap().1, 0);
        assert_eq!(ask(DAYS, &[&notes.join(" ")], q, 1024).unwrap().1, 0);
        assert_eq!(ask(DAYS, &notes[..1], q, 1024).unwrap().1, 0);
    }
    #[test]
    fn anchored_french_proof_and_reversal() {
        let a = "2024/03/06 (Wed) 08:15 user J'ai acheté le carnet il y a deux jours.";
        let b = "2024/03/01 (Fri) 08:15 user J'ai reçu la carte hier.";
        let q = "Combien de jours entre l’achat du carnet et la réception de la carte ?";
        assert_eq!(ask(DAYS, &[a, b], q, 1024).unwrap().0, "4 jours [#0] [#1]");
        assert_eq!(ask(DAYS, &[b, a], q, 1024).unwrap().0, "4 jours [#1] [#0]");
        assert!(ask(DAYS, &[a, b], &format!("Explique {q}"), 1024)
            .unwrap()
            .0
            .contains("2024-02-29"));
    }
    #[test]
    fn conflict_and_assistant_are_not_new_user_facts() {
        let q = "What is the total cost of pottery and films?";
        let a = "2024/06/05 (Wed) 08:15 user Pottery cost $10.";
        let b = "2024/06/05 (Wed) 09:12 user Films cost $9.";
        let c = "2024/06/05 (Wed) 09:12 assistant Films cost $30.";
        assert_eq!(ask(SUM, &[a, b, c], q, 1024).unwrap().0, "19 $ [#0] [#1]");
        assert_eq!(ask(SUM, &[a, c], q, 1024).unwrap().1, 0);
        assert_eq!(
            ask(SUM, &[a, b, &c.replace("assistant", "user")], q, 1024)
                .unwrap()
                .1,
            0
        );
        assert_eq!(
            ask(SUM, &[a, b, &b.replace("cost", "did not cost")], q, 1024)
                .unwrap()
                .1,
            0
        );
    }
    #[test]
    fn numbered_names_are_not_amounts() {
        let q = "What is the difference between shuttle12 and parking42?";
        let notes = ["Shuttle12 costs 50 USD.", "Parking42 costs 20 USD."];
        assert_eq!(ask(DIFF, &notes, q, 512).unwrap().0, "30 $ [#0] [#1]");
        assert_eq!(amount("La salle7 coûte 24,50 €."), Some((2450, "€".into())));
        assert_eq!(amount("Studio42 costs 35 USD or 20 USD."), None);
    }
    #[test]
    fn equal_dates_and_incompatible_units() {
        let notes = ["Course on 2024-01-11.", "Flight on 2024-01-11."];
        assert_eq!(
            ask(FIRST, &notes, "Which came first, course or flight?", 1024)
                .unwrap()
                .1,
            0
        );
        let q = "What is the difference between meals and rooms?";
        assert_eq!(
            ask(DIFF, &["Meals cost 12 €.", "Rooms cost $24."], q, 1024)
                .unwrap()
                .1,
            0
        );
        assert_eq!(amount("A flight costs 20 or 30 euros."), None);
        assert_eq!(
            amount("Un trajet de 1,5 heure."),
            Some((9000, "min".into()))
        );
        assert_eq!(amount("A flight costs $-10."), None);
    }
    #[test]
    fn reject_malformed_model_and_unknown_operation() {
        assert!(Model::read(b"SML16M01").is_none());
        let mut buf = vec![0; 8 + 4 * (DIM * N + V + 2 + L)];
        buf[..8].copy_from_slice(b"SML16M01");
        assert_eq!(Model::read(&buf).unwrap().operation("What happened?"), 0);
        buf[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Model::read(&buf).is_none());
        assert!(labels("total of a and b and c", SUM).is_none());
        assert!(labels("when did my project end", SUM).is_none());
    }
}
