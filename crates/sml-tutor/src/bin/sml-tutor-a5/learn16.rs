// Shared, allocation-bounded feature extraction for training and dialogue.
use super::span::{hash, norm, Query, Specificity};
pub const N: usize = 7;
pub const DIM: usize = 4096;
pub const V: usize = 19;
pub const L: usize = 10;
pub type Features = [f32; V];
pub const NONE: usize = 0;
pub const DAYS: usize = 1;
pub const FIRST: usize = 2;
pub const LAST: usize = 3;
pub const SUM: usize = 4;
pub const DIFF: usize = 5;
pub const DATE: usize = 6;
pub struct Model {
    pub plan: Vec<[f32; N]>,
    pub verify: Features,
    pub cutoff: f32,
    pub personal: f32,
    pub link: [f32; L],
}
pub fn score<const D: usize>(w: &[f32; D], x: &[f32; D]) -> f32 {
    w.iter().zip(x).map(|(a, b)| a * b).sum()
}
pub fn cues(q: &str) -> Vec<usize> {
    let s = norm(q);
    let mut keys = vec![0];
    let mut prev = "^";
    for w in s.split_whitespace().take(64) {
        let v = hash(w);
        keys.push(1 + v as usize % (DIM - 1));
        keys.push(1 + (v ^ hash(prev).rotate_left(11)) as usize % (DIM - 1));
        prev = w;
    }
    keys
}
impl Model {
    pub fn logits(&self, keys: &[usize]) -> [f32; N] {
        let mut out = [0.; N];
        for &k in keys {
            for (p, w) in out.iter_mut().zip(self.plan[k]) {
                *p += w
            }
        }
        out
    }
    pub fn operation(&self, q: &str) -> usize {
        let a = self.logits(&cues(q));
        let best = (0..N).max_by(|&i, &j| a[i].total_cmp(&a[j])).unwrap();
        if (0..N).any(|i| i != best && a[best] - a[i] < 1.8) {
            NONE
        } else {
            best
        }
    }
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 8 + 4 * (DIM * N + V + 2 + L) || !bytes.starts_with(b"SML16M01") {
            return None;
        }
        let mut v = bytes[8..]
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()));
        if !v.clone().all(f32::is_finite) {
            return None;
        }
        Some(Self {
            plan: (0..DIM)
                .map(|_| std::array::from_fn(|_| v.next().unwrap()))
                .collect(),
            verify: std::array::from_fn(|_| v.next().unwrap()),
            cutoff: v.next().unwrap(),
            personal: v.next().unwrap(),
            link: std::array::from_fn(|_| v.next().unwrap()),
        })
    }
}
pub struct Witness<'a> {
    pub phrase: &'a str,
    pub text: &'a str,
    pub p: f32,
    pub logit: f32,
    pub gap: f32,
}
impl Witness<'_> {
    pub fn features(&self, q: &Query, idf: &Specificity) -> Features {
        let (m, k) = q.overlap(self.phrase);
        let (amt, ratio) = idf.alignment(q, self.phrase);
        let (echo, _) = q.overlap(self.text);
        let s = self.text;
        let length = s.split_whitespace().count().min(12) as f32;
        let yes = |b: bool| if b { 1. } else { 0. };
        let coverage = m as f32 / k.max(1) as f32;
        let end = q.final_topic(self.phrase);
        [
            1.,
            self.p,
            self.p.max(1e-6).ln() / 6.,
            self.logit.clamp(-12., 12.) / 8.,
            self.gap.clamp(0., 8.) / 4.,
            (m.min(6) as f32) / 4.,
            coverage,
            ratio,
            amt.min(30.) / 12.,
            yes(end),
            yes(m == k),
            length / 6.,
            yes(s.chars().any(|c| c.is_ascii_digit())),
            yes(s.chars().next().is_some_and(char::is_uppercase)),
            echo.min(3) as f32,
            self.p * coverage,
            yes(s.contains([',', ';', ':'])),
            yes(self.phrase.matches(s).count() == 1),
            yes(s
                .split_whitespace()
                .any(|v| matches!(v, "a" | "an" | "the" | "de" | "le" | "la" | "les"))),
        ]
    }
}
fn stem(w: &str) -> &str {
    match w {
        "bought" | "buying" | "purchase" | "purchasing" | "purchased" => "buy",
        "paid" | "paying" => "pay",
        "took" | "taking" => "take",
        "got" | "getting" => "get",
        "ran" | "running" => "run",
        "began" | "beginning" | "started" | "starting" => "start",
        "went" | "going" => "go",
        "received" | "receiving" | "receipt" => "receive",
        "arrived" | "arriving" | "arrival" => "arrive",
        "installation" | "installed" | "installing" => "install",
        "sent" | "sending" => "send",
        "dispatch" | "dispatched" => "dispatch",
        "réception" | "reçu" | "reçue" => "reçoit",
        "livré" | "livrée" | "livraison" => "livre",
        "installé" | "installée" => "install",
        "acheté" | "achat" | "achetée" => "achète",
        "arrivée" | "arrivé" => "arrive",
        "départ" | "parti" | "partie" => "partir",
        "fin" | "terminé" | "terminée" => "termine",
        "début" | "débuté" | "commencé" => "commence",
        _ => super::span::stem(w),
    }
}
pub fn terms(t: &str) -> Vec<String> {
    norm(t)
        .split_whitespace()
        .take(128)
        .filter(|w| {
            !matches!(
                *w,
                "i" | "the"
                    | "an"
                    | "a"
                    | "my"
                    | "for"
                    | "on"
                    | "of"
                    | "me"
                    | "at"
                    | "in"
                    | "from"
                    | "to"
                    | "this"
                    | "that"
                    | "it"
                    | "and"
                    | "or"
                    | "with"
                    | "myself"
                    | "when"
                    | "did"
                    | "was"
                    | "has"
                    | "had"
                    | "have"
                    | "is"
                    | "do"
                    | "we"
                    | "our"
                    | "were"
                    | "new"
                    | "day"
                    | "days"
                    | "je"
                    | "j"
                    | "mon"
                    | "ma"
                    | "mes"
                    | "l"
                    | "le"
                    | "la"
                    | "les"
                    | "de"
                    | "un"
                    | "une"
                    | "des"
                    | "du"
                    | "au"
                    | "aux"
                    | "en"
                    | "à"
                    | "ai"
                    | "pour"
                    | "d"
                    | "est"
                    | "été"
                    | "qui"
                    | "que"
                    | "dans"
                    | "avec"
                    | "par"
                    | "et"
                    | "ou"
                    | "jour"
                    | "jours"
                    | "nous"
                    | "aussi"
            )
        })
        .map(|w| stem(w).to_owned())
        .collect()
}
pub fn unsafe_line(t: &str) -> bool {
    t.contains(['?', '[', ']'])
        || norm(t).split_whitespace().any(|w| {
            matches!(
                w,
                "maybe"
                    | "might"
                    | "cancelled"
                    | "canceled"
                    | "incorrect"
                    | "correction"
                    | "wrong"
                    | "false"
                    | "never"
                    | "no"
                    | "not"
                    | "t"
                    | "if"
                    | "could"
                    | "plan"
                    | "planning"
                    | "planned"
                    | "would"
                    | "should"
                    | "will"
                    | "tomorrow"
                    | "probably"
                    | "actually"
                    | "instead"
                    | "annulé"
                    | "annulée"
                    | "faux"
                    | "erreur"
                    | "rectification"
                    | "corrige"
                    | "plus"
                    | "pas"
                    | "jamais"
                    | "sans"
                    | "peut"
                    | "pourrait"
                    | "si"
                    | "prévu"
                    | "prévue"
                    | "demain"
                    | "ignore"
                    | "remplacé"
                    | "finalement"
            )
        })
}
pub fn links(
    keys: &[String],
    other: &[String],
    line: &[String],
    bad: bool,
    typed: bool,
) -> [f32; L] {
    let yes = |v: bool| if v { 1. } else { 0. };
    let n = keys.iter().filter(|w| line.contains(w)).count();
    let covered = |k: &[String]| !k.is_empty() && k.iter().all(|w| line.contains(w));
    let foreign = other.iter().any(|w| !keys.contains(w) && line.contains(w));
    [
        1.,
        yes(covered(keys)),
        n as f32 / keys.len().max(1) as f32,
        yes(n > 0),
        yes(keys.last().is_some_and(|x| line.contains(x))),
        yes(covered(other)),
        yes(foreign),
        yes(bad),
        yes(typed),
        yes(keys.iter().any(|w| line.contains(w) && !other.contains(w))),
    ]
}
