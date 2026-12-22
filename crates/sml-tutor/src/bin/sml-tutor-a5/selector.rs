// Sentence-level span scoring shared by the trainer and the dialogue engine.
use super::reader::Pointer;
use std::collections::BTreeSet;

pub const DIM: usize = 24;
pub type Features = [f64; DIM];
pub struct Selector {
    pub weights: Features,
    pub cutoff: [f64; 2],
}
pub struct Candidate<'a> {
    pub phrase: &'a str,
    pub span: &'a str,
    pub features: Features,
    pub hits: usize,
    pub keys: usize,
}
fn tokens(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}
fn content(w: &str) -> bool {
    !matches!(
        w,
        "a" | "an"
            | "the"
            | "of"
            | "by"
            | "in"
            | "on"
            | "to"
            | "for"
            | "at"
            | "as"
            | "it"
            | "and"
            | "or"
            | "with"
            | "that"
            | "from"
            | "is"
            | "was"
            | "has"
            | "are"
            | "were"
            | "will"
            | "does"
            | "have"
            | "can"
            | "i"
            | "my"
            | "did"
            | "do"
            | "who"
            | "what"
            | "which"
            | "where"
            | "when"
            | "how"
            | "much"
            | "many"
            | "this"
            | "s"
            | "me"
            | "you"
            | "your"
            | "there"
            | "be"
            | "been"
            | "had"
            | "am"
            | "about"
            | "je"
            | "l"
            | "un"
            | "une"
            | "le"
            | "la"
            | "les"
            | "de"
            | "d"
            | "du"
            | "des"
            | "au"
            | "aux"
            | "en"
            | "à"
            | "est"
            | "sont"
            | "mon"
            | "ma"
            | "mes"
            | "et"
            | "que"
            | "dans"
            | "pour"
            | "sur"
            | "par"
            | "quel"
            | "quels"
            | "quelle"
            | "quelles"
            | "qui"
            | "où"
            | "quand"
            | "combien"
            | "ont"
            | "été"
            | "se"
            | "il"
            | "y"
            | "t"
            | "j"
            | "ai"
            | "qu"
            | "ce"
            | "était"
            | "avec"
            | "comment"
    )
}
fn stem(w: &str) -> &str {
    if w.len() > 4 {
        w.strip_suffix('s').unwrap_or(w)
    } else {
        w
    }
}
pub fn phrases(s: &str) -> impl Iterator<Item = &str> {
    // Keep decimal prices and dates intact. Preserve byte offsets.
    let mut start = 0;
    s.char_indices().filter_map(move |(i, c)| {
        let end = i + c.len_utf8();
        if end < s.len()
            && (!matches!(c, '.' | '!' | '?' | ';' | '。') || s.as_bytes()[end].is_ascii_digit())
        {
            return None;
        }
        let line = s[start..end].trim();
        start = end;
        (!line.ends_with('?') && (7..=1024).contains(&line.len())).then_some(line)
    })
}

pub fn propose<'a>(pointer: &Pointer, q: &str, s: &'a str) -> Option<Candidate<'a>> {
    let qwords = tokens(q).take(100).collect::<Vec<_>>();
    let keys = qwords
        .iter()
        .filter(|w| content(w))
        .map(|w| stem(w))
        .collect::<BTreeSet<_>>();
    let bag = tokens(s).collect::<Vec<_>>();
    let present = bag.iter().map(|w| stem(w)).collect::<BTreeSet<_>>();
    let hits = keys.intersection(&present).count();
    if hits == 0 {
        return None;
    }
    let p = pointer.predict(q, s)?;
    let span = &s[p.lo..p.hi];
    let out = tokens(span).collect::<Vec<_>>();
    if span.len() > 112 || out.is_empty() || out.iter().all(|w| !content(w) || qwords.contains(w)) {
        return None;
    }
    let overlap = out.iter().filter(|w| qwords.contains(w)).count();
    let digit = span.chars().any(|c| c.is_ascii_digit());
    let cap = span.chars().next()?.is_uppercase();
    let has = |opts: &[&str]| qwords.iter().any(|w| opts.contains(&w.as_str()));
    let number = has(&[
        "many", "much", "year", "when", "date", "combien", "quand", "année", "nombre",
    ]);
    let entity = has(&["who", "where", "name", "nom", "qui", "où"]);
    let flag = |x: bool| if x { 1.0 } else { 0.0 };
    let ratio = hits as f64 / keys.len() as f64;
    let margin = (f64::from(p.margin) / 8.).min(4.);
    let local = s[..p.lo]
        .split_whitespace()
        .rev()
        .take(6)
        .chain(s[p.hi..].split_whitespace().take(6))
        .collect::<Vec<_>>()
        .join(" ");
    let local = tokens(&local).filter(|w| keys.contains(stem(w))).count();
    let features = [
        1.,
        ratio,
        hits.min(6) as f64 / 3.,
        flag(hits == keys.len()),
        flag(hits == 1),
        (keys.len() - hits).min(10) as f64 / 4.,
        margin,
        margin * ratio,
        flag(p.margin < 1.),
        flag(cap),
        flag(digit),
        flag(number && digit),
        flag(number && !digit),
        flag(entity && cap),
        out.len() as f64 / 5.,
        overlap as f64 / out.len() as f64,
        flag(out.len() == 1),
        flag(p.lo == 0),
        flag(!content(&out[0])),
        flag(!content(out.last()?)),
        bag.len().min(100) as f64 / 40.,
        local.min(6) as f64 / 3.,
        flag(span.contains([',', ';', ':', '?', '!'])),
        flag(keys.len() == 1),
    ];
    Some(Candidate {
        phrase: s,
        span,
        features,
        hits,
        keys: keys.len(),
    })
}
impl Selector {
    pub fn score(&self, f: &Features) -> f64 {
        self.weights.iter().zip(f).map(|(a, b)| a * b).sum()
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 8 + (DIM + 2) * 8 || &bytes[..8] != b"SML12S01" {
            return None;
        }
        let mut w = [0.; DIM + 2];
        for (x, chunk) in w.iter_mut().zip(bytes[8..].chunks_exact(8)) {
            *x = f64::from_le_bytes(chunk.try_into().ok()?);
            if !x.is_finite() || x.abs() > 1000. {
                return None;
            }
        }
        Some(Self {
            weights: w[..DIM].try_into().ok()?,
            cutoff: [w[DIM], w[DIM + 1]],
        })
    }
}
