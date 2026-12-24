//! A11 composes dated facts first, then uses a grounded span decoder.
//! The buffer is independent of the frozen exact-suffix predictor.
use super::*;
#[path = "a12.rs"]
mod a12;
#[path = "a13.rs"]
pub(super) mod a13;
#[path = "compose.rs"]
mod compose;
#[path = "reader.rs"]
mod reader;
#[path = "selector.rs"]
mod selector;
pub(crate) use a12::request;
pub(super) use compose::day as recording_day;
use reader::Pointer;
const PIN: &str = "4a3d9d02025b7c6e7873fd1677215528a97d05b1c3fd0761fbbed7b79773acbf";
const UNKNOWN: &str = "Je ne sais pas.";
pub(crate) struct Generator {
    pointer: Pointer,
    selector: Option<selector::Selector>,
    pub(super) decoder: Option<a13::Decoder>,
    pub(crate) limit: usize,
}
#[derive(PartialEq)]
enum Kind {
    Missing,
    Computed,
    Span,
    Excerpts,
    Composite,
}
pub(crate) struct Answer {
    kind: Kind,
    pub(crate) text: String,
    pub(crate) used: usize,
    pub(crate) evidence: Vec<u64>,
}
fn french(q: &str) -> bool {
    q.chars().any(|c| "àâçèéêîôùœ".contains(c))
        || words(q).any(|s| {
            matches!(
                s.as_str(),
                "le" | "la"
                    | "les"
                    | "mon"
                    | "ma"
                    | "mes"
                    | "du"
                    | "des"
                    | "quel"
                    | "quelle"
                    | "quels"
                    | "quelles"
                    | "combien"
                    | "qui"
                    | "quand"
                    | "et"
                    | "est"
                    | "dans"
                    | "pour"
                    | "reste"
                    | "entre"
                    | "somme"
                    | "solde"
                    | "ville"
            )
        })
}
fn atoms(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in a9::keywords(q) {
        if w.len() < 2
            || matches!(
                w.as_str(),
                "this"
                    | "which"
                    | "could"
                    | "much"
                    | "first"
                    | "last"
                    | "now"
                    | "time"
                    | "currently"
                    | "current"
                    | "latest"
                    | "again"
                    | "there"
                    | "get"
                    | "got"
                    | "been"
                    | "some"
                    | "remind"
                    | "said"
                    | "told"
                    | "earlier"
                    | "previous"
                    | "please"
                    | "before"
                    | "after"
                    | "new"
                    | "quoi"
                    | "quand"
                    | "combien"
                    | "actuel"
                    | "actuelle"
                    | "était"
                    | "premier"
                    | "dernier"
                    | "plus"
                    | "aux"
                    | "on"
                    | "who"
                    | "does"
                    | "name"
                    | "nom"
                    | "long"
                    | "ago"
            )
        {
            continue;
        }
        if !out.contains(&w) {
            out.push(w)
        }
        if out.len() == 48 {
            break;
        }
    }
    out
}
fn mask(t: &[String], s: &str) -> u64 {
    let words = words(s).collect::<BTreeSet<_>>();
    let mut bits = 0;
    for (i, w) in t.iter().enumerate() {
        if words.contains(w) || a9::variants(w).iter().any(|v| words.contains(v)) {
            bits |= 1 << i
        }
    }
    bits
}
struct Line<'a> {
    id: u64,
    text: &'a str,
    bits: u64,
    score: i32,
}
fn lines<'a>(x: &'a Index, ids: &[u64], t: &[String], q: &str) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let personal = words(q).any(|w| matches!(w.as_str(), "i" | "my" | "mon" | "ma" | "mes" | "je"));
    let mut used = BTreeSet::new();
    for (rank, &id) in ids.iter().enumerate() {
        let raw = &x.docs[&id].text;
        let mut user = false;
        let mut assistant = false;
        let mut body = raw.as_str();
        if raw.as_bytes().get(4) == Some(&b'/') && raw.as_bytes().get(7) == Some(&b'/') {
            let mut parts = raw.splitn(5, ' ');
            match parts.nth(3) {
                Some("user") => user = true,
                Some("assistant") => assistant = true,
                _ => {}
            }
            if user || assistant {
                body = parts.next().unwrap_or(raw);
            }
        }
        for s in body.split_inclusive(['.', '!', '?', '。']).map(str::trim) {
            if s.len() < 9 || s.ends_with('?') || !used.insert(s) {
                continue;
            }
            let bits = mask(t, s);
            if bits == 0 {
                continue;
            }
            let hits = bits.count_ones() as i32;
            let score = hits * 20 - (rank as i32) * 2
                + if personal && user {
                    16
                } else if personal && assistant {
                    -12
                } else {
                    0
                };
            lines.push(Line {
                id,
                text: s,
                bits,
                score,
            });
        }
    }
    lines.sort_by_key(|r| std::cmp::Reverse(r.score));
    lines
}
fn pack<'a>(mut available: Vec<Line<'a>>, budget: usize) -> Vec<Line<'a>> {
    let mut result = Vec::new();
    let (mut active, mut left) = (0u64, budget);
    while result.len() < 5 {
        let Some((i, _)) = available
            .iter()
            .enumerate()
            .filter(|(_, r)| r.text.len() < left)
            .max_by_key(|(i, r)| {
                let gain = (r.bits & !active).count_ones() as i32;
                (r.score + 12 * gain, std::cmp::Reverse(*i))
            })
        else {
            break;
        };
        let r = available.remove(i);
        left -= r.text.len() + 1;
        active |= r.bits;
        result.push(r);
    }
    result
}
// Do not use a place or date elsewhere in a sentence as an unsupported
// personal name. Require a naming cue, or the name adjacent to the relation.
fn admissible(q: &str, sentence: &str, span: &str) -> bool {
    let Some((before, after)) = sentence.split_once(span) else {
        return false;
    };
    if matches!(
        words(span).last().as_deref(),
        Some(
            "last"
                | "next"
                | "since"
                | "from"
                | "until"
                | "during"
                | "pendant"
                | "depuis"
                | "vers"
                | "dans"
                | "chez"
                | "under"
        )
    ) && !after.trim().is_empty()
    {
        return false;
    }
    if !words(q).any(|w| matches!(w.as_str(), "name" | "prénom" | "surname" | "nom")) {
        return true;
    }
    let prev = words(before).last();
    if matches!(
        prev.as_deref(),
        Some("in" | "at" | "from" | "near" | "on" | "à" | "en" | "au" | "vers" | "depuis" | "dans")
    ) {
        return false;
    }
    let cues = [
        "name", "called", "named", "surname", "nom", "prénom", "appelle", "nommé", "nommée",
    ];
    words(sentence).any(|w| cues.contains(&w.as_str()))
        || prev.is_some_and(|p| {
            words(q).any(|w| w == p)
                && !matches!(
                    p.as_str(),
                    "my" | "is" | "a" | "the" | "de" | "le" | "la" | "mon" | "ma" | "est"
                )
        })
}
fn missing() -> Answer {
    Answer {
        kind: Kind::Missing,
        text: UNKNOWN.into(),
        used: 0,
        evidence: vec![],
    }
}
fn prompt(q: &str) -> Vec<&str> {
    let fragments = q
        .split_inclusive('?')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if (2..=4).contains(&fragments.len()) && fragments.iter().all(|s| s.ends_with('?')) {
        fragments
    } else {
        vec![q]
    }
}
impl Generator {
    pub(crate) fn load(
        p: &Path,
        n: usize,
        selector: Option<&Path>,
        decoder: Option<(&Path, Mode)>,
    ) -> Result<Self> {
        if !matches!(n, 256 | 512 | 1024) || digest(p, 3145736)? != PIN {
            return Err("invalid A11 window or pointer".into());
        }
        Ok(Self {
            pointer: Pointer::load(p)?,
            selector: selector.map(a12::load).transpose()?,
            decoder: decoder.map(|(p, mode)| a13::load(p, mode)).transpose()?,
            limit: n,
        })
    }
    fn single(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
    ) -> Answer {
        if let Some(answer) = compose::generate(x, h, q, ids, cap) {
            return answer;
        }
        let t = atoms(q);
        if t.is_empty() {
            return missing();
        }
        let available = lines(x, ids, &t, q);
        let picked = pack(available, cap);
        let Some(first) = picked.first() else {
            return missing();
        };
        let cover = picked.iter().fold(0u64, |m, r| m | r.bits).count_ones() as usize;
        let required = (t.len() * 2).div_ceil(3);
        if cover < required || (first.bits.count_ones() as usize) < t.len().min(2) {
            return missing();
        }
        let mut buf = String::new();
        let mut offsets = vec![];
        for r in &picked {
            let begin = buf.len();
            buf.push_str(r.text);
            offsets.push((begin, buf.len(), r.id));
            buf.push(' ');
        }
        let used = buf.len();
        let fr = french(q);
        let direct = words(q).any(|w| {
            matches!(
                w.as_str(),
                "what"
                    | "who"
                    | "when"
                    | "where"
                    | "which"
                    | "many"
                    | "much"
                    | "quel"
                    | "quelle"
                    | "qui"
                    | "combien"
                    | "quand"
                    | "où"
            )
        });
        if direct {
            if let Some(p) = self.pointer.predict(q, &buf) {
                if let Some(&(lo, hi, id)) = offsets
                    .iter()
                    .find(|&&(start, end, _)| p.lo >= start && p.hi <= end)
                {
                    let span = &buf[p.lo..p.hi];
                    let bad = words(span).all(|w| {
                        t.contains(&w)
                            || matches!(
                                w.as_str(),
                                "and"
                                    | "the"
                                    | "it"
                                    | "my"
                                    | "this"
                                    | "that"
                                    | "they"
                                    | "his"
                                    | "your"
                                    | "was"
                                    | "les"
                                    | "dans"
                                    | "une"
                                    | "des"
                                    | "mon"
                                    | "son"
                                    | "est"
                            )
                    });
                    if !bad
                        && admissible(q, &buf[lo..hi], span)
                        && p.margin >= 3.0
                        && span.len() <= 96
                        && span.len() >= 2
                        && (id == first.id
                            || picked
                                .iter()
                                .any(|r| r.id == id && r.score >= first.score - 7))
                    {
                        return Answer {
                            kind: Kind::Span,
                            text: format!("{span} [#{id}]"),
                            used,
                            evidence: vec![id],
                        };
                    }
                }
            }
        }
        let mut sentences = vec![];
        let mut evidence = vec![];
        let mut covered = 0;
        for r in picked.iter().take(3) {
            if r.bits & !covered == 0 {
                continue;
            }
            covered |= r.bits;
            evidence.push(r.id);
            sentences.push(format!("{} [#{}]", r.text, r.id));
        }
        if sentences.is_empty() {
            return missing();
        }
        let intro = if fr {
            "Éléments retrouvés"
        } else {
            "Retrieved evidence"
        };
        Answer {
            kind: Kind::Excerpts,
            text: format!("{intro} — {}", sentences.join(" • ")),
            used,
            evidence,
        }
    }
    // An extracted answer must agree, including its source, at each smaller
    // budget. The windows are read in sequence, never concatenated.
    fn checked(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
    ) -> Answer {
        let a = self.single(x, h, q, ids, cap);
        match a.kind {
            Kind::Computed | Kind::Missing => a,
            Kind::Span if cap >= 512 => {
                for small in [256, 512].into_iter().filter(|n| *n < cap) {
                    let b = self.single(x, h, q, ids, small);
                    if b.kind != Kind::Span || b.text != a.text || a.evidence != b.evidence {
                        return missing();
                    }
                }
                a
            }
            _ => missing(),
        }
    }
    pub(crate) fn protected(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
    ) -> Answer {
        self.plan(x, h, q, ids, cap, true)
    }
    pub(crate) fn answer(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
    ) -> Answer {
        self.plan(x, h, q, ids, cap, false)
    }
    fn plan(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
        protected: bool,
    ) -> Answer {
        let read = if protected {
            Self::checked
        } else {
            Self::single
        };
        let parts = prompt(q);
        if parts.len() == 1 {
            return read(self, x, h, q, ids, cap);
        }
        let mut text = vec![];
        let mut evidence = vec![];
        let mut used = 0;
        for (i, s) in parts.iter().enumerate() {
            let a = read(self, x, h, s, ids, cap / parts.len());
            used += a.used;
            evidence.extend(a.evidence);
            text.push(format!("{}. {}", i + 1, a.text));
        }
        if text.iter().all(|s| s.ends_with(UNKNOWN)) {
            return missing();
        }
        Answer {
            kind: Kind::Composite,
            text: text.join(" "),
            used,
            evidence,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_utf8() {
        let mut x = Index::default();
        let text = format!("La lettre est {}.", "é".repeat(145));
        x.restore(frame(&text, "OK", false)).unwrap();
        let a = atoms("Quelle lettre ?");
        assert!(pack(lines(&x, &[0], &a, ""), 256).is_empty());
        assert_eq!(pack(lines(&x, &[0], &a, ""), 512)[0].text, text);
    }
    #[test]
    fn spans_need_support() {
        let q = "What is my aunt's first name?";
        assert!(!admissible(q, "My aunt lives in Rome.", "Rome"));
        assert!(admissible(q, "My aunt is named Iris.", "Iris"));
        assert!(!admissible(
            "Who got it?",
            "I gave it to Max last May.",
            "Max last"
        ));
    }
    #[test]
    fn boolean_union() {
        let t = atoms("What is the orange bicycle price?");
        let m = mask(&t, "orange price");
        assert_eq!(m.count_ones(), 2);
        assert_eq!((m | mask(&t, "orange bicycle")).count_ones(), 3);
    }
}
