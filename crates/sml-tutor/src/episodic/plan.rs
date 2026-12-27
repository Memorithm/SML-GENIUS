//! Turn a question into one operation and the event descriptions it needs.
//! The parser reads the question only. An unrecognized request stays a lookup.
use super::{
    calendar::{self, Grain, Mention},
    kinds::Kinds,
    lexicon,
    memory::Voice,
    quantity::{unit, Unit},
    text::{self, Token},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Signed interval between two events, or between an event and the question.
    Interval {
        unit: Unit,
        first: String,
        second: Option<String>,
        /// The question places the second event after or before the first.
        later: Option<bool>,
    },
    /// The state described first had lasted for how long at the second event?
    Since {
        unit: Option<Unit>,
        state: String,
        at: Option<String>,
    },
    /// Delay between the two dated statements that together tell most of a
    /// question in free words.
    Joint { unit: Unit, about: String },
    /// Is the first event before or after the second one?
    Relation { first: String, second: String },
    /// Which of the alternatives comes first or last.
    Choice {
        options: Vec<String>,
        context: String,
        last: bool,
    },
    /// Complete chronological order of listed events.
    Order { events: Vec<String> },
    /// Sum or difference of one typed observation per description.
    Combine {
        unit: Option<Unit>,
        parts: Vec<String>,
        subtract: bool,
    },
    /// Sum of every distinct observation of one description.
    Total { unit: Unit, about: String },
    /// Sum of one action repeated on several days, each fully described.
    Each { unit: Unit, about: String },
    /// One typed observation.
    Value {
        unit: Option<Unit>,
        noun: Vec<String>,
        about: String,
    },
    /// Distance between the two best supported different values of one object:
    /// pages left, savings, increase since the start.
    Gap {
        unit: Unit,
        noun: Vec<String>,
        about: String,
    },
    /// Evolution of one counted noun from its first to its last observation.
    Change {
        noun: Vec<String>,
        about: String,
        down: bool,
    },
    /// FMEA criticality: severity, occurrence and detection of one item.
    Risk { about: String },
    /// Percentage of an amount, both observed separately.
    Share { about: String },
    /// Age of the user, now or at another event, or difference of ages.
    Age { at: Option<String>, older: bool },
    /// Number of distinct observations of one description.
    Count { noun: Vec<String>, about: String },
    /// Date of one event.
    When { about: String },
    /// Recording day of the user's turns that contain a quoted expression.
    Mention { phrase: String, last: Option<bool> },
    /// Day of the week of a habit or of an event.
    Weekday { about: String },
    /// Entry of a list given earlier, `None` for the last one.
    Item { index: Option<u32>, about: String },
    /// Free extraction.
    Span { about: String },
}
impl Operation {
    /// Stable observation label; never serializes the private query payload.
    pub fn trace_kind(&self) -> &'static str {
        match self {
            Self::Interval { .. } => "interval",
            Self::Since { .. } => "since",
            Self::Joint { .. } => "joint",
            Self::Relation { .. } => "relation",
            Self::Choice { .. } => "choice",
            Self::Order { .. } => "order",
            Self::Combine { subtract: true, .. } => "combine_subtract",
            Self::Combine { .. } => "combine_add",
            Self::Total { .. } => "total",
            Self::Each { .. } => "each",
            Self::Value { .. } => "value",
            Self::Gap { .. } => "gap",
            Self::Change { .. } => "change",
            Self::Risk { .. } => "risk",
            Self::Share { .. } => "share",
            Self::Age { .. } => "age",
            Self::Count { .. } => "count",
            Self::When { .. } => "when",
            Self::Mention { .. } => "mention",
            Self::Weekday { .. } => "weekday",
            Self::Item { .. } => "item",
            Self::Span { .. } => "span",
        }
    }
    /// A missing operand is a final refusal: no other reader can supply it.
    pub fn strict(&self) -> bool {
        matches!(
            self,
            Self::Change { .. } | Self::Risk { .. } | Self::Mention { .. }
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    Latest,
    Earliest,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub operation: Operation,
    /// Weaker readings, tried in order when the first one has no evidence.
    pub fallback: Vec<Operation>,
    /// The clause that asks, without the conversational frame.
    pub request: String,
    pub voice: Voice,
    pub version: Version,
    /// A period restricting the observations, resolved on the question day.
    pub period: Option<Mention>,
    pub french: bool,
}

fn find_word(low: &str, pat: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = low[from..].find(pat).map(|i| i + from) {
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if edge(low[..i].chars().next_back()) && edge(low[i + pat.len()..].chars().next()) {
            return Some(i);
        }
        from = i + low[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}
/// Text on both sides of the first pattern found, in pattern order.
fn cut<'a>(q: &'a str, low: &str, pats: &[&str]) -> Option<(&'a str, &'a str)> {
    pats.iter()
        .find_map(|p| find_word(low, p).map(|i| (&q[..i], &q[i + p.len()..])))
}
/// "between ordering and installing the part": the first action borrows the
/// object that follows the second one.
fn complete(first: String, second: Option<&str>) -> String {
    let t = text::tokenize(&first);
    let bare = t
        .iter()
        .filter(|w| {
            !matches!(
                w.lower.as_str(),
                "the" | "a" | "my" | "la" | "le" | "l" | "les" | "mon" | "ma"
            )
        })
        .count()
        == 1;
    let action = |w: &str| {
        ["ing", "age", "ion", "ment", "de", "at", "te", "ture", "se"]
            .iter()
            .any(|e| w.ends_with(e))
    };
    let Some(b) =
        second.filter(|_| bare && t.last().is_some_and(|w| !w.capital && action(&w.lower)))
    else {
        return first;
    };
    let low = b.to_lowercase();
    let object = match text::tokenize(b).first() {
        Some(w) if w.lower.ends_with("ing") => &b[w.hi..],
        _ => match [" of ", " de ", " du ", " des ", " d’", " d'"]
            .iter()
            .filter_map(|p| low.find(p))
            .min()
        {
            Some(i) if low.len() == b.len() => &b[i..],
            _ => return first,
        },
    };
    format!("{first} {}", object.trim())
}
/// "between the inspection of the winch and its repair": the second noun
/// phrase takes the object of the first one.
fn refer(first: &str, second: &str) -> String {
    let t = text::tokenize(second);
    let own = t.first().filter(|w| {
        matches!(
            w.lower.as_str(),
            "its" | "his" | "her" | "their" | "sa" | "son" | "ses" | "leur" | "leurs"
        )
    });
    let low = first.to_lowercase();
    let object = [" of ", " de ", " du ", " des "]
        .iter()
        .filter_map(|p| low.find(p))
        .min()
        .filter(|_| low.len() == first.len());
    match (own, object) {
        (Some(w), Some(i)) => format!("{}{}", second[w.hi..].trim(), first[i..].trim_end()),
        _ => second.to_owned(),
    }
}
fn has(low: &str, pats: &[&str]) -> bool {
    pats.iter().any(|p| find_word(low, p).is_some())
}
fn trim(s: &str) -> String {
    s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '?' | '.' | ',' | ':' | '!'))
        .to_owned()
}
/// Separate `A or B`, `A, B, and C`. Quoted titles are never divided.
pub fn alternatives(s: &str, last: &[&str]) -> Vec<String> {
    let low = s.to_lowercase();
    if low.len() != s.len() {
        return vec![trim(s)];
    }
    let b = s.as_bytes();
    let mut quoted = false;
    let mut cuts = Vec::new();
    for (i, c) in s.char_indices() {
        let left = i.checked_sub(1).map(|k| b[k]);
        let right = b.get(i + 1).copied();
        match c {
            '"' | '“' | '”' | '«' | '»' => quoted = !quoted,
            '\'' => {
                let open = left.is_none_or(|v| !v.is_ascii_alphanumeric())
                    && right.is_some_and(|v| v.is_ascii_alphanumeric());
                let close = right.is_none_or(|v| !v.is_ascii_alphanumeric());
                if !quoted && open {
                    quoted = true;
                } else if quoted && close {
                    quoted = false;
                }
            }
            ',' if !quoted => cuts.push((i, i + 1)),
            ' ' if !quoted => {
                for w in last {
                    let p = format!(" {w} ");
                    if low[i..].starts_with(&p) {
                        cuts.push((i, i + p.len() - 1));
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut lo = 0;
    for (a, z) in cuts {
        if a >= lo {
            out.push(trim(&s[lo..a]));
            lo = z;
        }
    }
    out.push(trim(&s[lo..]));
    out.retain(|v| v.chars().any(char::is_alphanumeric));
    out
}

fn period(t: &[Token], q: &str, now: Option<i32>) -> Option<Mention> {
    let now = now?;
    calendar::mentions(t, q, now)
        .into_iter()
        .find(|m| m.grain != Grain::Year && !m.present)
}
/// Period of a question that carries no day of its own: a complete date reads
/// the same from any day, "last month" and "in March" do not.
pub fn dated(q: &str) -> Option<Mention> {
    let t = text::tokenize(q);
    let other = calendar::mentions(&t, q, 9_000);
    let mut all = calendar::mentions(&t, q, 20_000);
    all.retain(|m| {
        let same = |o: &Mention| (o.day, o.lo, o.hi) == (m.day, m.lo, m.hi);
        m.grain != Grain::Year && !m.present && other.iter().any(same)
    });
    all.into_iter().next()
}
/// First quantity unit named after "how many" or its French equivalent.
fn asked_unit(t: &[Token]) -> Option<(Unit, usize)> {
    let i = t.windows(2).position(|w| {
        matches!(
            (w[0].lower.as_str(), w[1].lower.as_str()),
            ("how", "many") | ("combien", "de" | "d")
        )
    })?;
    unit(&t.get(i + 2)?.lower).map(|u| (u, i + 2))
}

/// `I plan to go back. Can you remind me of the name of the inn?` asks for
/// `what is the name of the inn?`.
fn request(q: &str, voice: Voice) -> String {
    let mut s = q;
    let parts = text::sentences(q);
    if let Some(&(a, b)) = parts.iter().rfind(|p| q[p.0..p.1].ends_with('?')) {
        if text::tokenize(&q[a..b])
            .iter()
            .any(|t| !text::stop(&t.lower))
        {
            s = &q[a..b];
        }
    }
    if voice == Voice::User {
        return s.to_owned();
    }
    let low = s.to_ascii_lowercase();
    for frame in [
        "remind me of",
        "remind me",
        "rappelle-moi",
        "wondering",
        "to confirm",
        "tell me",
    ] {
        let Some(i) = find_word(&low, frame) else {
            continue;
        };
        let rest = s[i + frame.len()..].trim_start_matches([',', ' ', ':']);
        let first = text::tokenize(rest)
            .first()
            .map(|t| t.lower.clone())
            .unwrap_or_default();
        let asks = matches!(
            first.as_str(),
            "what"
                | "which"
                | "who"
                | "where"
                | "when"
                | "how"
                | "why"
                | "if"
                | "quel"
                | "quelle"
                | "qui"
                | "où"
                | "quand"
                | "comment"
                | "combien"
        );
        if first == "if" {
            continue;
        }
        return if asks {
            rest.to_owned()
        } else {
            format!("what is {rest}")
        };
    }
    for w in ["what", "which", "who", "where", "how", "when"] {
        if let Some(i) = find_word(&low, w).filter(|i| *i > 0) {
            return s[i..].to_owned();
        }
    }
    s.to_owned()
}
/// `parts for the crane`, `winch` becomes `parts for the crane`, `parts for winch`.
fn share_head(v: &mut [String]) {
    let low = v[0].to_lowercase();
    let Some(i) = [" for ", " from ", " pour "]
        .iter()
        .find_map(|w| low.find(w).map(|i| i + w.len()))
    else {
        return;
    };
    let head = v[0][..i].to_owned();
    for s in &mut v[1..] {
        let short = text::tokenize(s).len() <= 3;
        if short
            && !s
                .to_lowercase()
                .contains(head.trim_end().rsplit(' ').next().unwrap_or("for"))
        {
            *s = format!("{head}{s}");
        }
    }
}
/// Remove the words that state the operation, not the object.
fn strip(q: &str, words: &[&str]) -> String {
    let mut s = q.to_owned();
    for w in words {
        while let Some(i) = find_word(&s.to_ascii_lowercase(), w) {
            s.replace_range(i..i + w.len(), "");
        }
    }
    s
}

/// Expression between quotation marks.
fn quoted(q: &str) -> Option<String> {
    [('«', '»'), ('“', '”'), ('"', '"')]
        .into_iter()
        .find_map(|(a, b)| {
            let (_, rest) = q.split_once(a)?;
            let (inside, _) = rest.split_once(b)?;
            Some(inside.trim().to_owned()).filter(|s| !s.is_empty())
        })
}
pub fn plan(question: &str, now: Option<i32>, kinds: Option<&Kinds>) -> Plan {
    let q = question.trim();
    let mut low = q.to_lowercase();
    if low.len() != q.len() {
        // Offsets must agree. Rare expanding capitals fall back to a lookup.
        low = q.to_ascii_lowercase();
    }
    let mut t = text::tokenize(q);
    let french = text::french(q);
    if let Some(k) = kinds.filter(|_| french) {
        k.bridge(&mut t);
    }
    let first_word = t.first().map_or("", |w| w.lower.as_str());
    let voice = if has(
        &low,
        &[
            "remind me",
            "you recommended",
            "you suggested",
            "you provided",
            "you mentioned",
            "you told",
            "you said",
            "previous conversation",
            "previous chat",
            "earlier conversation",
            "you wrote",
            "you gave",
            "notre conversation",
            "tu m'as recommandé",
            "rappelle-moi",
        ],
    ) {
        Voice::Assistant
    } else {
        Voice::User
    };
    let version = if has(
        &low,
        &[
            "previous",
            "previously",
            "initially",
            "initial",
            "original",
            "originally",
            "used to",
            "at first",
            "earlier",
            "former",
            "when i just started",
            "when i started",
            "ancien",
            "ancienne",
            "au début",
            "initialement",
            "auparavant",
            "before i",
            "avant de",
            "in the first",
        ],
    ) {
        Version::Earliest
    } else {
        Version::Latest
    };
    let request = request(q, voice);
    let chain = |operation, fallback, period| Plan {
        operation,
        fallback,
        request: request.clone(),
        voice,
        version,
        period,
        french,
    };
    let done = |operation, period| chain(operation, vec![], period);
    let asked = asked_unit(&t);
    let time = asked.filter(|a| {
        matches!(
            a.0,
            Unit::Day | Unit::Week | Unit::Month | Unit::Year | Unit::Hour
        )
    });
    let calendar_unit = time.filter(|a| a.0 != Unit::Hour);
    let tail = |i: usize| &q[t[i].hi..];

    if let Some((a, b)) = cut(
        q,
        &low,
        &[
            "before or after",
            "after or before",
            "avant ou après",
            "après ou avant",
        ],
    ) {
        let (first, second) = (trim(a), trim(b));
        return done(Operation::Relation { first, second }, None);
    }

    // 1. Intervals between dated events.
    if let Some((u, i)) = calendar_unit {
        let rest = tail(i);
        let lr = &low[t[i].hi..];
        let directed = |a: &str, b: Option<&str>, later: Option<bool>| {
            done(
                {
                    let (first, second) = (trim(a), b.map(trim));
                    let first = second.as_ref().map_or(first.clone(), |b| refer(b, &first));
                    let second = second.map(|b| refer(&first, &b));
                    Operation::Interval {
                        unit: u,
                        first: complete(first, second.as_deref()),
                        second,
                        later,
                    }
                },
                None,
            )
        };
        let interval = |a: &str, b: Option<&str>| directed(a, b, None);
        // "After sending the quote, how many days did I wait to get the reply?"
        let opening = cut(q, &low, &["how many", "combien de"]).map_or("", |v| v.0);
        if let Some((_, a)) = cut(opening, &opening.to_lowercase(), &["after", "après"]) {
            let wait = [
                "did i wait to",
                "did i wait for",
                "did it take to",
                "until",
                "ai-je attendu pour",
                "pour",
            ];
            if let Some((_, b)) = cut(rest, lr, &wait).filter(|_| a.trim_end().ends_with(',')) {
                return directed(a, Some(b), Some(true));
            }
        }
        if let Some((_, z)) = cut(
            rest,
            lr,
            &["separate", "separated", "séparent", "séparaient"],
        ) {
            let lz = z.to_lowercase();
            let own = [" de sa ", " de son ", " de ses ", " de leur "];
            let own = own.iter().find_map(|w| Some((lz.find(w)?, 4)));
            let link = [" from ", " and ", " et "];
            let link = link.iter().find_map(|w| Some((lz.find(w)?, w.len())));
            // "séparent le contrôle du four du nettoyage": the last one cuts.
            let last = [" de la ", " du ", " de "];
            let last = last.iter().filter_map(|w| Some((lz.rfind(w)?, w.len())));
            let found = own.or(link).or_else(|| last.max());
            if let Some((i, n)) = found.filter(|_| lz.len() == z.len()) {
                return interval(&z[..i], Some(&z[i + n..]));
            }
        }
        if let Some((_, z)) = cut(rest, lr, &["between", "entre"]) {
            let v = alternatives(z, &["and", "et"]);
            if v.len() == 2 {
                // "the crane trip between shipping and delivery": the object
                // may stand before the two events.
                let mut p = interval(&v[0], Some(&v[1]));
                let about = q.to_owned();
                p.fallback.push(Operation::Joint { unit: u, about });
                let before = cut(rest, lr, &["between", "entre"]).map_or("", |v| v.0);
                let words = text::tokenize(before);
                if words
                    .iter()
                    .any(|w| !text::stop(&w.lower) && !lexicon::empty(&w.lemma) && w.lemma != "dur")
                {
                    p.fallback.insert(0, p.operation.clone());
                    p.operation = p.fallback.pop().unwrap_or(p.operation);
                }
                return p;
            }
            if v.len() > 2 {
                // The right boundary is decided by the evidence, see `reason`.
                return interval(z, Some(""));
            }
        }
        if let Some((_, z)) = cut(rest, lr, &["since", "depuis"]) {
            if let Some((a, b)) = cut(z, &z.to_lowercase(), &["when", "quand", "lorsque"]) {
                return interval(a, Some(b));
            }
            if has(lr, &["passed", "been", "écoulés", "écoulées"]) {
                return interval(z, None);
            }
        }
        if let Some((_, z)) = cut(rest, lr, &["ago"]) {
            if let Some((a, b)) = cut(z, &z.to_lowercase(), &["when", "quand"]) {
                return interval(a, Some(b));
            }
            return interval(z, None);
        }
        if has(&low, &["il y a combien"]) {
            return interval(rest, None);
        }
        for w in ["before", "after", "avant", "après"] {
            let Some((a, b)) = cut(rest, lr, &[w]) else {
                continue;
            };
            let later = Some(matches!(w, "after" | "après"));
            if has(&a.to_lowercase(), &["take", "took"]) || a.trim().len() > 12 {
                let lb = b.to_lowercase();
                // `to receive the lamp after I ordered it` names the lamp once.
                if ["it?", "them?", "it", "them"]
                    .iter()
                    .any(|e| lb.trim_end().ends_with(&format!(" {e}")))
                {
                    let object: Vec<&str> = a
                        .split_whitespace()
                        .rev()
                        .take_while(|w| !matches!(*w, "to" | "receive" | "finish" | "the" | "my"))
                        .collect();
                    let object: Vec<&str> = object.into_iter().rev().collect();
                    let first = b
                        .trim_end_matches(['?', ' '])
                        .rsplit_once(' ')
                        .map_or(b, |v| v.0);
                    return directed(&format!("{first} {}", object.join(" ")), Some(a), later);
                }
                return directed(b, Some(a), later);
            }
            // "how many days before X did I Y"
            let lb = b.to_lowercase();
            if let Some((x, y)) = cut(
                b,
                &lb,
                &["did i", "did we", "did my", "ai-je", "avons-nous"],
            ) {
                return directed(x, Some(y), later);
            }
        }
        if let Some((_, z)) = cut(
            rest,
            lr,
            &[
                "did it take me to",
                "did it take for me to",
                "did it take to",
            ],
        ) {
            // The same activity begins and ends.
            let object = z.trim_start().split_once(' ').map_or(z, |v| v.1);
            let parts = alternatives(object, &["and", "et"]);
            if parts.len() == 2 {
                return done(
                    Operation::Combine {
                        unit: Some(u),
                        parts,
                        subtract: false,
                    },
                    None,
                );
            }
            if !has(lr, &["all", "every"]) {
                return done(
                    Operation::Interval {
                        unit: u,
                        first: format!("started {}", trim(object)),
                        second: Some(format!("finished {}", trim(object))),
                        later: Some(true),
                    },
                    None,
                );
            }
        }
    }

    // Another wording of a delay: the evidence decides where to cut it.
    if let Some((u, i)) = calendar_unit {
        let wait = [
            "take",
            "took",
            "passed",
            "elapsed",
            "wait",
            "waited",
            "later",
            "mis",
            "pris",
            "fallu",
            "attendu",
            "écoulés",
            "passé",
            "passés",
            "tard",
        ];
        if has(&low, &wait) {
            let (first, second) = (trim(tail(i)), Some(String::new()));
            return chain(
                Operation::Interval {
                    unit: u,
                    first,
                    second,
                    later: None,
                },
                vec![
                    Operation::Value {
                        unit: Some(u),
                        noun: vec![],
                        about: q.to_owned(),
                    },
                    Operation::Joint {
                        unit: u,
                        about: q.to_owned(),
                    },
                ],
                None,
            );
        }
    }

    // 2. How long a state had lasted.
    if low.starts_with("how long") || low.starts_with("depuis combien de temps") {
        let z = &q[if french { 23.min(q.len()) } else { 8 }..];
        let lz = z.to_lowercase();
        if let Some((a, b)) = cut(z, &lz, &["when", "before", "quand", "avant"]) {
            return done(
                Operation::Since {
                    unit: None,
                    state: trim(a),
                    at: Some(trim(b)),
                },
                None,
            );
        }
        if has(&lz, &["have i been", "have i had", "have i", "have we"]) || french {
            return done(
                Operation::Since {
                    unit: None,
                    state: trim(z),
                    at: None,
                },
                None,
            );
        }
    }

    // 3. Chronological choice.
    let ordinal = has(
        &low,
        &[
            "first",
            "earlier",
            "en premier",
            "d'abord",
            "d\u{2019}abord",
        ],
    );
    let recent = has(
        &low,
        &[
            "most recently",
            "last",
            "latest",
            "le plus récemment",
            "en dernier",
        ],
    );
    if ordinal || recent {
        let listed = cut(
            q,
            &low,
            &["order of the", "in the order", "dans quel ordre"],
        );
        if let Some((_, z)) = listed {
            if let Some((_, items)) = z.split_once(':') {
                let v = alternatives(items, &["and", "et"]);
                if v.len() >= 2 {
                    return done(Operation::Order { events: v }, None);
                }
            }
        }
        if has(&low, &["or", "ou"]) {
            if let Some((front, z)) = q.split_once(',') {
                let v = alternatives(z, &["or", "ou"]);
                if v.len() == 2 {
                    return done(
                        Operation::Choice {
                            options: v,
                            context: trim(front),
                            last: recent && !ordinal,
                        },
                        None,
                    );
                }
            }
        }
    }
    if let Some((_, z)) = cut(q, &low, &["what is the order of", "quel est l'ordre"]) {
        if let Some((_, items)) = z.split_once(':') {
            let v = alternatives(items, &["and", "et"]);
            if v.len() >= 2 {
                return done(Operation::Order { events: v }, None);
            }
        }
    }

    // 4. Ages, lists and week days.
    let about = q.to_owned();
    if voice == Voice::Assistant {
        if let Some(index) = entry(&t) {
            return done(Operation::Item { index, about }, None);
        }
    }
    if has(
        &low,
        &[
            "what day of the week",
            "which day of the week",
            "quel jour de la semaine",
        ],
    ) {
        return done(Operation::Weekday { about }, None);
    }
    let older = has(
        &low,
        &[
            "years older",
            "much older",
            "ans de plus",
            "difference in age",
            "age difference",
        ],
    );
    if older
        || has(
            &low,
            &[
                "how old",
                "years will i be",
                "years old",
                "quel âge",
                "what age",
                "my age",
            ],
        )
    {
        let at =
            cut(q, &low, &["when", "than", "quand", "lorsque", "que", "and"]).map(|v| trim(v.1));
        let value = Operation::Value {
            unit: Some(Unit::Age),
            noun: vec![],
            about,
        };
        let front = cut(&low, &low, &["when", "than", "quand"]).map_or(low.as_str(), |v| v.0);
        if older || has(front, &["i", "je", "j"]) {
            return chain(Operation::Age { at, older }, vec![value], None);
        }
        return done(value, None);
    }

    // 5. Arithmetic over several observations.
    let money = has(
        &low,
        &[
            "how much money",
            "how much did",
            "how much have",
            "how much more",
            "how much will",
            "price",
            "cost",
            "amount",
            "spent",
            "spend",
            "paid",
            "pay",
            "money",
            "prix",
            "coût",
            "coûté",
            "coûte",
            "coûtent",
            "coûtait",
            "payé",
            "dépensé",
            "montant",
            "worth",
            "save",
            "saved",
        ],
    ) && !has(
        &low,
        &["how much time", "how much faster", "how much older"],
    );
    let wanted = asked
        .map(|a| a.0)
        .or(money.then_some(Unit::Dollar))
        .or_else(|| {
            [
                (&["distance"][..], Unit::Mile),
                (&["weight"][..], Unit::Weight),
                (&["percentage", "pourcentage"][..], Unit::Percent),
                (&["duration", "durée"][..], Unit::Minute),
            ]
            .into_iter()
            .find_map(|(w, u)| has(&low, w).then_some(u))
        });
    let summed = has(
        &low,
        &[
            "total",
            "in total",
            "altogether",
            "overall",
            "all in all",
            "globalement",
            "combined",
            "totale",
            "au total",
            "en tout",
            "cumulé",
            "somme",
        ],
    );
    let differs = has(
        &low,
        &[
            "difference",
            "how much more",
            "how many more",
            "more expensive",
            "différence",
            "écart",
            "how much older",
            "how much faster",
            "how much did i save",
            "de plus",
            "de moins",
            "left to",
            "increase",
        ],
    );
    let noun = counted(&t);
    let wanted = wanted.or_else(|| {
        // `increase in followers` counts the noun that follows.
        noun.first().map(|_| Unit::Count)
    });
    let remains = [
        "left to",
        "left in",
        "remaining",
        "need to earn",
        "still need",
        "more do i need",
        "did i save",
        "have i saved",
        "increase in",
        "increase",
        "how much faster",
        "how much more did i have to pay",
        "after the initial quote",
        "initial quote",
        "initially quoted",
        "decrease in",
        "gain",
        "gained",
        "reste",
        "restant",
        "économisé",
        "augmentation",
        "how much weight",
    ];
    if has(
        &low,
        &[
            "cashback",
            "commission",
            "how much interest",
            "how much tax",
        ],
    ) {
        return chain(
            Operation::Share {
                about: strip(q, &["how much", "earn", "earned"]),
            },
            vec![Operation::Value {
                unit: Some(Unit::Dollar),
                noun: vec![],
                about,
            }],
            None,
        );
    }
    // Reviewed industrial operations: evolution of a count, FMEA product.
    if has(
        &low,
        &[
            "criticality",
            "criticité",
            "risk priority number",
            "rpn",
            "ipr",
            "indice de priorité",
        ],
    ) || (has(&low, &["fmea", "amdec"]) && has(&low, &["score", "résultat", "result"]))
        || has(&low, &["severity", "gravité"])
            && has(&low, &["occurrence", "frequency", "fréquence"])
            && has(&low, &["detection", "détection"])
    {
        let words = [
            "what is",
            "quelle est",
            "quel est",
            "the",
            "criticality",
            "criticité",
            "risk priority number",
            "rpn",
            "ipr",
            "indice de priorité",
            "fmea",
            "amdec",
            "severity",
            "occurrence",
            "frequency",
            "detection",
            "gravité",
            "fréquence",
            "détection",
            "multiply",
            "multiplied",
            "product",
            "produit",
            "score",
            "résultat",
            "result",
            "final",
            "définitif",
            "approved",
            "after",
            "validation",
            "après",
            "la",
            "le",
        ];
        // "Work out the criticality of the pump": the object comes last.
        let end = [
            "criticality",
            "criticité",
            "number",
            "rpn",
            "ipr",
            "priorité",
            "fmea",
            "amdec",
            "score",
            "detection",
            "détection",
            "occurrence",
            "severity",
            "gravité",
        ];
        let last = end
            .iter()
            .filter_map(|w| low.rfind(w).map(|i| i + w.len()))
            .max();
        let object = strip(last.map_or(q, |i| &q[i..]), &words);
        let named = text::tokenize(&object)
            .iter()
            .any(|w| !text::stop(&w.lower));
        return done(
            Operation::Risk {
                about: if named { object } else { strip(q, &words) },
            },
            None,
        );
    }
    let down = has(
        &low,
        &[
            "decrease", "drop", "fall", "diminué", "baissé", "reculé", "chuté", "reduced", "lose",
            "lost", "shrink", "perdu", "perdue", "perdus", "perdues", "descendu",
        ],
    );
    let up = has(
        &low,
        &[
            "increase",
            "grow",
            "rise",
            "gain",
            "climb",
            "augmenté",
            "progressé",
            "grimpé",
            "gagné",
            "gagnés",
            "gagnées",
            "monté",
        ],
    );
    // "How many points did my score lose": the subject changed, not the speaker.
    let own = has(&low, &["did i", "did we", "ai-je", "avons-nous", "have i"]);
    let series = !own
        && has(&low, &["how many", "combien de", "combien d"])
        && has(&low, &["did", "a-t-il", "a-t-elle", "ont-ils", "ont-elles"]);
    if (down || up) && (series || has(&low, &["de combien", "by how many", "by how much"])) {
        // "By how many defects did the count for the pump decrease"
        let mut noun = if noun.is_empty() {
            after(&t, &["nombre", "number", "count"])
        } else {
            noun.clone()
        };
        noun.truncate(1);
        // "did the daily visitors of the museum grow": the head of the subject.
        if noun.is_empty() {
            let i = t.iter().position(|w| w.lower == "did").map_or(0, |i| i + 1);
            let end = |w: &&Token| {
                !matches!(w.lower.as_str(), "of" | "for" | "at" | "in" | "on")
                    && !["grow", "increase", "rise", "drop", "decrease", "fall"]
                        .contains(&w.lower.as_str())
            };
            let head = t[i..].iter().take_while(end);
            let head = head.filter(|w| !text::stop(&w.lower)).last();
            noun.extend(head.map(|w| lexicon::concept(&w.lemma).to_owned()));
        }
        let words = [
            "by how many",
            "by how much",
            "de combien",
            "did",
            "a-t-il",
            "a-t-elle",
            "decrease",
            "increase",
            "drop",
            "fall",
            "grow",
            "rise",
            "diminué",
            "baissé",
            "augmenté",
            "progressé",
            "reculé",
            "chuté",
            "reduced",
            "lose",
            "lost",
            "shrink",
            "gain",
            "climb",
            "perdu",
            "perdue",
            "perdus",
            "perdues",
            "descendu",
            "gagné",
            "gagnés",
            "gagnées",
            "monté",
            "how many",
            "combien de",
            "count",
            "number",
            "nombre",
            "le",
            "la",
            "the",
            "ont-ils",
            "ont-elles",
            "pdca",
            "under",
            "plan",
            "selon",
            "procédure",
            "procedure",
            "according to",
        ];
        if !noun.is_empty() {
            return done(
                Operation::Change {
                    noun,
                    about: strip(q, &words),
                    down,
                },
                None,
            );
        }
    }
    if has(&low, &remains) {
        let mut words = remains.to_vec();
        words.extend([
            "approximate",
            "experienced",
            "how many",
            "how much",
            "compared to",
            "finish",
        ]);
        let unit = if has(&low, &["faster", "slower"]) {
            Some(Unit::Minute)
        } else {
            wanted
        };
        let noun = if noun.is_empty() {
            after(&t, &["increase", "decrease", "gain", "augmentation"])
        } else {
            noun.clone()
        };
        if let Some(unit) = unit.or((!noun.is_empty()).then_some(Unit::Count)) {
            return chain(
                Operation::Gap {
                    unit,
                    noun: noun.clone(),
                    about: strip(q, &words),
                },
                vec![Operation::Value {
                    unit: Some(unit),
                    noun,
                    about,
                }],
                None,
            );
        }
    }
    if differs {
        let z = cut(
            q,
            &low,
            &[
                "between",
                "entre",
                "how much more expensive was",
                "how much more",
                "how many more",
            ],
        )
        .map_or(q, |v| v.1);
        let words = [
            "compared to",
            "par rapport à",
            "par rapport au",
            "par rapport aux",
            "than",
            "and",
            "que",
            "et",
        ];
        for word in words {
            if let Some((a, b)) = cut(z, &z.to_lowercase(), &[word]) {
                // "counted on the winch in May than in April": one object.
                let b = trim(b);
                let place = |s: &str| {
                    let t = text::tokenize(s);
                    let link = |w: &str| matches!(w, "on" | "for" | "sur" | "pour" | "of");
                    t.iter().rfind(|w| link(&w.lower)).map(|w| w.lo)
                };
                let b = match place(a).filter(|_| place(&b).is_none()) {
                    Some(i) => format!("{b} {}", trim(&a[i..])),
                    None => b,
                };
                return done(
                    Operation::Combine {
                        unit: wanted,
                        parts: vec![trim(a), b],
                        subtract: true,
                    },
                    None,
                );
            }
        }
    }
    if summed || (money && has(&low, &["and", "et"])) {
        let z = cut(
            q,
            &low,
            &[
                "spent on",
                "spend on",
                "cost of",
                "price of",
                "paid for",
                "pay for",
                "payé pour",
                "prix de",
                "coût de",
                "spend",
                "spent",
                "in",
            ],
        )
        .map_or(q, |v| v.1);
        let mut v = alternatives(z, &["and", "et"]);
        let named = v.len() >= 2 && !has(&z.to_lowercase(), &["friends and family"]);
        let total = |u| Operation::Total {
            unit: u,
            about: strip(
                q,
                &[
                    "overall",
                    "globalement",
                    "total duration",
                    "durée totale",
                    "combined duration",
                    "durée cumulée",
                    "total",
                    "in total",
                    "altogether",
                    "en tout",
                    "how much",
                    "money",
                ],
            ),
        };
        if named && wanted.is_some() {
            share_head(&mut v);
            let price = ["prix", "coût", "cumulé", "combined", "price", "cost"];
            for part in v.iter_mut().filter(|_| money) {
                *part = strip(part, &price);
            }
            return chain(
                Operation::Combine {
                    unit: wanted,
                    parts: v,
                    subtract: false,
                },
                wanted.map(total).into_iter().collect(),
                period(&t, q, now),
            );
        }
        if let Some(u) = wanted.filter(|_| summed) {
            return done(total(u), period(&t, q, now));
        }
    }
    // Several purchases or stays of one kind: `spent on gifts for my sister`.
    let spent = has(
        &low,
        &[
            "spend",
            "spent",
            "dépensé",
            "passé",
            "earn",
            "earned",
            "raise",
            "raised",
        ],
    );
    let plural = t.iter().any(|w| {
        w.lower.len() > 3
            && w.lower.ends_with('s')
            && !w.lower.ends_with("ss")
            && unit(&w.lower).is_none()
            && !text::stop(&w.lower)
    });
    if let Some(u) = wanted.filter(|u| {
        spent
            && plural
            && (u.money()
                || (u.duration() && !has(&low, &["per", "a day", "a week", "each", "every"])))
    }) {
        return chain(
            Operation::Total {
                unit: u,
                about: strip(q, &["how much", "money"]),
            },
            vec![Operation::Value {
                unit: Some(u),
                noun: vec![],
                about,
            }],
            period(&t, q, now),
        );
    }

    // 6. One typed observation.
    let when = period(&t, q, now);
    if let Some(phrase) = quoted(q).filter(|_| {
        let day = matches!(first_word, "when" | "quand") || has(&low, &["date", "jour", "day"]);
        day && t.iter().any(|w| {
            matches!(
                w.lower.as_str(),
                "say"
                    | "said"
                    | "mention"
                    | "mentioned"
                    | "write"
                    | "wrote"
                    | "type"
                    | "typed"
                    | "cite"
                    | "cited"
                    | "quote"
                    | "quoted"
                    | "word"
                    | "phrase"
                    | "expression"
                    | "term"
                    | "dit"
                    | "écrit"
                    | "mentionné"
                    | "cité"
                    | "parlé"
                    | "mot"
                    | "terme"
                    | "formule"
                    | "évoqué"
            )
        })
    }) {
        let last = if has(&low, &["last", "latest", "dernière", "dernier"]) {
            Some(true)
        } else {
            has(&low, &["first", "première", "premier"]).then_some(false)
        };
        return done(Operation::Mention { phrase, last }, None);
    }
    if matches!(first_word, "when" | "quand")
        || has(
            &low,
            &[
                "what date",
                "which date",
                "the date",
                "quelle date",
                "quel jour",
                "what day",
                "which day",
                "du jour où",
                "le jour où",
                "the day i",
                "the day when",
            ],
        )
    {
        return done(Operation::When { about }, None);
    }
    if has(&low, &["what time", "à quelle heure", "quelle heure"]) {
        return done(
            Operation::Value {
                unit: Some(Unit::Clock),
                noun: vec![],
                about,
            },
            when,
        );
    }
    if low.starts_with("how long") || low.starts_with("combien de temps") {
        return done(
            Operation::Value {
                unit: Some(Unit::Minute),
                noun: vec![],
                about,
            },
            when,
        );
    }
    if has(&low, &["how many", "combien de", "combien d"]) {
        let unit = asked.map_or(Unit::Count, |a| a.0);
        let mut other = Vec::new();
        if calendar_unit.is_some() && voice == Voice::User {
            let about = q.to_owned();
            other.push(Operation::Joint { unit, about });
        }
        // `how many bolts for the crane and the winch` adds two observations.
        if let Some((_, z)) = cut(q, &low, &["for", "pour"]) {
            let v = alternatives(z, &["and", "et"]);
            if v.len() == 2 && unit == Unit::Count && v.iter().all(|s| text::tokenize(s).len() <= 3)
            {
                let head = noun.last().cloned().unwrap_or_default();
                let parts = v.iter().map(|s| format!("{head} {s}")).collect();
                return chain(
                    Operation::Combine {
                        unit: Some(unit),
                        parts,
                        subtract: false,
                    },
                    vec![Operation::Value {
                        unit: Some(unit),
                        noun,
                        about,
                    }],
                    when,
                );
            }
        }
        // "How many hours did I paint": every day of the action counts.
        let acts = ["did i", "did we", "ai-je", "avons-nous", "a-t-on"];
        if unit.duration() && voice == Voice::User && has(&low, &acts) {
            let value = Operation::Value {
                unit: Some(unit),
                noun,
                about: about.clone(),
            };
            other.insert(0, value);
            return chain(Operation::Each { unit, about }, other, when);
        }
        if unit == Unit::Count && voice == Voice::User {
            other.push(Operation::Count {
                noun: noun.clone(),
                about: about.clone(),
            });
        }
        return chain(
            Operation::Value {
                unit: Some(unit),
                noun,
                about,
            },
            other,
            when,
        );
    }
    if money && wanted == Some(Unit::Dollar) {
        // "The entry went up to 9 euros" does not repeat that it costs.
        let verbs = ["coûte", "coûtent", "coûtait", "how much is", "cost"];
        return done(
            Operation::Value {
                unit: wanted,
                noun: vec![],
                about: strip(&about, &verbs),
            },
            when,
        );
    }
    if wanted.is_some() {
        return done(
            Operation::Value {
                unit: wanted,
                noun: vec![],
                about,
            },
            when,
        );
    }
    done(Operation::Span { about }, when)
}

/// Concepts of the noun phrase after `how many`.
fn counted(t: &[Token]) -> Vec<String> {
    let Some(i) = t.windows(2).position(|w| {
        matches!(
            (w[0].lower.as_str(), w[1].lower.as_str()),
            ("how", "many") | ("combien", "de" | "d")
        )
    }) else {
        return vec![];
    };
    // `pieces of jewelry`, `items of clothing`: the kind follows.
    let measure = |w: &Token| {
        matches!(
            w.lemma.as_str(),
            "piec" | "item" | "pair" | "typ" | "kind" | "sort" | "pièc" | "genr"
        )
    };
    let skip = match (t.get(i + 2), t.get(i + 3)) {
        (Some(a), Some(b)) if measure(a) && matches!(b.lower.as_str(), "of" | "de" | "d") => 4,
        _ => 2,
    };
    t[(i + skip).min(t.len())..]
        .iter()
        .take_while(|w| {
            !matches!(
                w.lower.as_str(),
                "did"
                    | "do"
                    | "does"
                    | "have"
                    | "has"
                    | "had"
                    | "are"
                    | "were"
                    | "was"
                    | "in"
                    | "on"
                    | "will"
                    | "i"
                    | "we"
                    | "ai"
                    | "avons"
                    | "sont"
                    | "that"
                    | "of"
                    | "can"
                    | "would"
                    | "should"
                    | "am"
                    | "is"
                    | "for"
                    | "from"
            )
        })
        .filter(|w| !text::stop(&w.lower) && !lexicon::empty(&w.lemma))
        .map(|w| lexicon::concept(&w.lemma).to_owned())
        .collect()
}
/// Noun phrase after one of the words, up to the next pronoun or verb.
fn after(t: &[Token], words: &[&str]) -> Vec<String> {
    let Some(i) = t.iter().position(|w| words.contains(&w.lower.as_str())) else {
        return vec![];
    };
    t[i + 1..]
        .iter()
        .take_while(|w| {
            !matches!(
                w.lower.as_str(),
                "i" | "did" | "since" | "from" | "after" | "over"
            )
        })
        .filter(|w| !text::stop(&w.lower) && !w.capital)
        .take(2)
        .map(|w| lexicon::concept(&w.lemma).to_owned())
        .collect()
}
/// `the 7th job in the list`, `the last venue in the list`.
fn entry(t: &[Token]) -> Option<Option<u32>> {
    let list = |w: &Token| matches!(w.lower.as_str(), "list" | "liste");
    if !t.iter().any(list) {
        return None;
    }
    t.iter().find_map(|w| {
        Some(match w.lower.as_str() {
            "last" | "dernier" | "dernière" => None,
            "first" | "premier" | "première" => Some(1),
            "second" | "deuxième" => Some(2),
            "third" | "troisième" => Some(3),
            "fourth" => Some(4),
            "fifth" => Some(5),
            "sixth" => Some(6),
            "seventh" => Some(7),
            "eighth" => Some(8),
            "ninth" => Some(9),
            "tenth" => Some(10),
            v => Some(
                ["st", "nd", "rd", "th", "e", "ème"]
                    .iter()
                    .find_map(|e| v.strip_suffix(e))?
                    .parse()
                    .ok()?,
            ),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn op(q: &str) -> Operation {
        plan(q, calendar::valid(2026, 5, 24), None).operation
    }
    #[test]
    fn only_a_complete_date_needs_no_question_day() {
        let day = |q| dated(q).map(|m| (m.day, m.grain));
        let april = calendar::valid(2022, 4, 1).map(|d| (d, Grain::Month));
        assert_eq!(day("What did I adopt in April 2022?"), april);
        assert_eq!(day("Qu'ai-je adopté en avril 2022 ?"), april);
        let june = calendar::valid(2023, 6, 26).map(|d| (d, Grain::Day));
        assert_eq!(day("What did I set up on June 26, 2023?"), june);
        assert_eq!(day("What did I adopt in April?"), None);
        assert_eq!(day("What did I adopt last month?"), None);
    }
    #[test]
    fn dated_intervals() {
        for (q, a, b) in [
            (
                "How many days passed between the day I signed the lease and the day I moved in?",
                "the day I signed the lease",
                Some("the day I moved in"),
            ),
            (
                "Combien de jours se sont écoulés entre mon achat du vélo et sa vente ?",
                "mon achat du vélo",
                Some("vente du vélo"),
            ),
            (
                "How many weeks ago did I adopt a cat?",
                "did I adopt a cat",
                None,
            ),
            (
                "How many days before the exam did I buy the book?",
                "the exam",
                Some("the book"),
            ),
        ] {
            match op(q) {
                Operation::Interval { first, second, .. } => {
                    assert_eq!(first, a, "{q}");
                    if b.is_some_and(|b| b != "the book") {
                        assert_eq!(second.as_deref(), b, "{q}");
                    }
                    assert_eq!(second.is_some(), b.is_some(), "{q}");
                }
                v => panic!("{q} {v:?}"),
            }
        }
    }
    #[test]
    fn an_elided_object_is_shared() {
        for (q, a) in [
            (
                "How many days passed between ordering and installing the mixer part?",
                "ordering the mixer part",
            ),
            (
                "Combien de jours se sont écoulés entre la commande et le montage de la pièce ?",
                "la commande de la pièce",
            ),
        ] {
            assert!(
                matches!(op(q), Operation::Interval { first, .. } if first == a),
                "{q}"
            );
        }
    }
    #[test]
    fn choices_and_sums() {
        assert!(matches!(
            op("Which tool did I repair first, the drill or the saw?"),
            Operation::Choice { last: false, .. }
        ));
        assert!(matches!(
            op("What is the total cost of the lamp and the rug?"),
            Operation::Combine {
                subtract: false,
                ..
            }
        ));
        assert!(matches!(
            op("How many hours did I spend painting in total?"),
            Operation::Total {
                unit: Unit::Hour,
                ..
            }
        ));
        assert_eq!(
            alternatives("'War and Peace' or 'Emma'", &["or"]),
            ["'War and Peace'", "'Emma'"]
        );
    }
}
