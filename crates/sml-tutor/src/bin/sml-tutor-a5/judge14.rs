// The trainer and the dialogue process use the same featurization.
// Two independent probabilities: topical support and exact answer boundaries.
use super::span::{self, norm, Query, Sample, Specificity, Weights};
use std::collections::BTreeSet;
pub const N: usize = 48;
pub const SUPPORT: usize = 16;
pub type Features = [u8; N];
#[derive(Clone, Copy, Default)]
pub struct Node {
    pub feature: u8,
    pub cut: u8,
    pub step: f32,
}
pub const DEPTH: usize = 4;
pub const SIZE: usize = (2 << DEPTH) - 1;
pub type Tree = [Node; SIZE];
#[derive(Default)]
pub struct Forest(pub Vec<Tree>);
impl Forest {
    pub fn logit(&self, x: &Features) -> f32 {
        self.0
            .iter()
            .map(|tree| {
                let mut k = 0;
                loop {
                    let n = tree[k];
                    if n.feature == 255 {
                        break n.step;
                    }
                    k = 2 * k + 1 + usize::from(x[n.feature as usize] > n.cut);
                }
            })
            .sum()
    }
}
pub struct Judge {
    pub doc: Forest,
    pub rank: Forest,
    pub support: f32,
    pub confidence: f32,
}
impl Judge {
    pub fn read(data: &[u8]) -> Option<Self> {
        let mut bytes = data.strip_prefix(b"SML14R01")?.iter().copied();
        fn read_f32(b: &mut impl Iterator<Item = u8>) -> Option<f32> {
            let v = f32::from_le_bytes([b.next()?, b.next()?, b.next()?, b.next()?]);
            v.is_finite().then_some(v)
        }
        let support = read_f32(&mut bytes)?;
        let confidence = read_f32(&mut bytes)?;
        let mut forest = |limit| {
            let mut trees = Vec::new();
            let count = bytes.next()?;
            if !(1..=128).contains(&count) {
                return None;
            }
            for _ in 0..count {
                let mut t = [Node::default(); SIZE];
                for (i, n) in t.iter_mut().enumerate() {
                    n.feature = bytes.next()?;
                    n.cut = bytes.next()?;
                    n.step = read_f32(&mut bytes)?;
                    if n.step.abs() > 4.
                        || n.feature != 255 && (i >= SIZE / 2 || n.feature as usize >= limit)
                    {
                        return None;
                    }
                }
                trees.push(t);
            }
            Some(Forest(trees))
        };
        let doc = forest(SUPPORT)?;
        let rank = forest(N)?;
        bytes.next().is_none().then_some(Self {
            doc,
            rank,
            support,
            confidence,
        })
    }
}
pub struct Context<'a> {
    pub q: Query,
    words: Vec<String>,
    names: Vec<String>,
    numbers: Vec<String>,
    idf: &'a Specificity,
    pub model: &'a Weights,
    kind: u8,
}
fn count(n: usize) -> u8 {
    n.min(63) as u8
}
fn quant(v: f32) -> u8 {
    (v * 63.).round().clamp(0., 63.) as u8
}
fn numeric(x: &str) -> bool {
    x.chars().any(|c| c.is_ascii_digit())
}
fn capital(x: &str) -> bool {
    x.chars().next().is_some_and(char::is_uppercase)
}
fn contains(s: &[String], options: &[&str]) -> bool {
    s.iter().any(|t| options.contains(&t.as_str()))
}
fn tokenized(s: &str) -> Vec<String> {
    norm(s).split_whitespace().map(str::to_owned).collect()
}
fn month(x: &str) -> bool {
    matches!(
        x,
        "janvier"
            | "février"
            | "mars"
            | "avril"
            | "mai"
            | "juin"
            | "juillet"
            | "août"
            | "septembre"
            | "octobre"
            | "novembre"
            | "décembre"
    )
}
pub struct Candidate<'a> {
    pub x: Features,
    pub text: &'a str,
    pub support: &'a str,
}
impl<'a> Context<'a> {
    pub fn new(s: &str, model: &'a Weights, idf: &'a Specificity) -> Self {
        let words = tokenized(s);
        let names = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .skip(1)
            .filter(|w| capital(w) && w.chars().count() > 1)
            .map(str::to_lowercase)
            .collect();
        let numbers = words.iter().filter(|w| numeric(w)).cloned().collect();
        let kind = if contains(
            &words,
            &["quand", "date", "année", "jour", "mois", "siècle", "époque"],
        ) {
            1
        } else if contains(
            &words,
            &[
                "combien",
                "nombre",
                "pourcentage",
                "prix",
                "montant",
                "âge",
                "durée",
            ],
        ) {
            2
        } else if contains(&words, &["qui", "nom", "personne", "auteur"]) {
            3
        } else if contains(&words, &["où", "ville", "pays", "lieu", "région"]) {
            4
        } else if contains(&words, &["pourquoi", "comment", "raison", "cause"]) {
            5
        } else {
            0
        };
        Self {
            q: Query::new(s),
            words,
            names,
            numbers,
            idf,
            model,
            kind,
        }
    }
    // A name or quantity missing from the proposed evidence is a reason
    // to decline a new answer. Never use another passage to fill this gap.
    pub fn anchored(&self, evidence: &str, prior: bool) -> bool {
        let d = self.document(evidence);
        if d[9] > 0 || (d[8] > 0 && d[7] == 0) {
            return false;
        }
        if prior {
            return true;
        }
        d[8] == 0
            && (d[5] >= 32 || (d[0] >= 3 && d[5] >= 24))
            && (d[0] >= 2 || d[7] > 0 || d[10] > 0)
    }
    pub fn document(&self, doc: &str) -> Features {
        let mut x = [0; N];
        let (m, k) = self.q.overlap(doc);
        let (mass, coverage) = self.idf.alignment(&self.q, doc);
        let w = tokenized(doc);
        let n = self.names.iter().filter(|t| w.contains(t)).count();
        let z = self.numbers.iter().filter(|t| w.contains(t)).count();
        let phrases = self
            .words
            .windows(2)
            .filter(|v| w.windows(2).any(|p| p == *v))
            .count();
        let tri = self
            .words
            .windows(3)
            .filter(|v| w.windows(3).any(|p| p == *v))
            .count();
        let mut seen = BTreeSet::new();
        let mut best = 0f32;
        for t in &self.words {
            if t.len() >= 4 && seen.insert(t) && w.contains(t) {
                best = best.max(self.idf.idf[span::hash(span::stem(t)) as usize % span::VOCAB])
            }
        }
        x[..SUPPORT].copy_from_slice(&[
            count(m),
            count(k),
            count(k - m),
            quant(m as f32 / k.max(1) as f32),
            quant(mass / 32.),
            quant(coverage),
            quant(best / 8.),
            count(n),
            count(self.names.len() - n),
            count(self.numbers.len() - z),
            count(z),
            count(phrases),
            count(tri),
            count(w.len() / 5),
            count(self.words.len()),
            self.kind,
        ]);
        x
    }
    pub fn proposals<'b>(&self, doc: &'b str, cap: usize) -> Vec<Candidate<'b>> {
        let mut out = Vec::new();
        let dx = self.document(doc);
        if dx[0] == 0 {
            return out;
        }
        let mut start = 0;
        for (p, c) in doc.char_indices() {
            let end = p + c.len_utf8();
            if end != doc.len()
                && (!matches!(c, '.' | '!' | '?' | ';' | '。')
                    || doc.as_bytes()[end].is_ascii_digit())
            {
                continue;
            }
            let s = doc[start..end].trim();
            start = end;
            if s.ends_with('?') || s.len() > cap || s.len() < 7 {
                continue;
            }
            let (m, _) = self.q.overlap(s);
            if m == 0 {
                continue;
            }
            let (mass, ratio) = self.idf.alignment(&self.q, s);
            let e = span::evidence(&self.q, s);
            let ev = span::logit(&self.model.verify, &e);
            let seq = Sample::new(&self.q, s);
            let w = tokenized(s);
            let mut dist = seq.distribution(&self.model.span);
            if dist.is_empty() {
                continue;
            }
            let top = dist.len().min(5);
            dist.select_nth_unstable_by(top - 1, |a, b| b.2.total_cmp(&a.2));
            dist.truncate(top);
            dist.sort_by(|a, b| b.2.total_cmp(&a.2));
            let mx = dist[0].2;
            let gap = mx - dist.get(1).map_or(0., |p| p.2);
            for (r, &(i, j, prob)) in dist.iter().enumerate() {
                let text = &s[seq.seq[i].lo..seq.seq[j].hi];
                if text.len() > 128 || text.is_empty() {
                    continue;
                }
                let aw = &w[i..=j];
                let digit = aw.iter().any(|v| numeric(v));
                let caps = seq.seq[i..=j]
                    .iter()
                    .filter(|t| capital(&s[t.lo..t.hi]))
                    .count();
                let overlap = aw.iter().filter(|v| self.words.contains(v)).count();
                let copy = self.words.windows(aw.len()).any(|z| z == aw);
                let mut near = 0;
                let mut unit = false;
                for (idx, v) in w.iter().enumerate() {
                    if (idx < i || idx > j) && v.len() > 2 && self.words.contains(v) {
                        near += usize::from(idx.abs_diff(i).min(idx.abs_diff(j)) <= 4);
                        unit |= idx == j + 1
                    }
                }
                let time = aw.iter().any(|v| month(v) || numeric(v) && v.len() == 4);
                let pre = if i > 0 { &w[i - 1] } else { "" };
                let after = w.get(j + 1).map_or("", String::as_str);
                let article = |t: &str| {
                    matches!(
                        t,
                        "le" | "la" | "l" | "un" | "une" | "les" | "des" | "du" | "au" | "aux"
                    )
                };
                let loose = |t: &str| {
                    matches!(
                        t,
                        "dans"
                            | "pour"
                            | "à"
                            | "de"
                            | "d"
                            | "en"
                            | "par"
                            | "et"
                            | "que"
                            | "qui"
                            | "est"
                            | "sur"
                            | "il"
                            | "a"
                    )
                };
                let consistent = match self.kind {
                    1 => time || digit,
                    2 => digit,
                    3 | 4 => caps > 0,
                    5 => aw.len() > 2,
                    _ => false,
                };
                let mut x = dx;
                x[SUPPORT..].copy_from_slice(&[
                    count(m),
                    quant(ratio),
                    quant(mass / 32.),
                    quant((ev + 6.) / 15.),
                    quant(e[10]),
                    quant(e[12]),
                    count(w.len() / 3),
                    count(r),
                    quant(prob),
                    quant(mx),
                    quant(gap),
                    quant(prob / mx),
                    count(aw.len()),
                    count(caps),
                    u8::from(digit),
                    u8::from(time),
                    u8::from(consistent),
                    count(overlap),
                    u8::from(copy),
                    count(near),
                    u8::from(unit),
                    u8::from(article(pre)),
                    u8::from(article(&aw[0])),
                    u8::from(loose(&aw[0])),
                    u8::from(loose(&aw[aw.len() - 1])),
                    u8::from(loose(after)),
                    count(i.min(6)),
                    count((w.len() - j - 1).min(6)),
                    u8::from(capital(text)),
                    u8::from(aw.iter().any(|a| month(a))),
                    quant((prob.max(0.00001).ln() + 10.) / 10.),
                    count(text.len() / 2),
                ]);
                out.push(Candidate {
                    x,
                    text,
                    support: if doc.len() <= cap { doc } else { s },
                });
            }
        }
        out
    }
}
pub struct Best<'a> {
    pub id: u64,
    pub text: &'a str,
    pub support: &'a str,
    pub rank: f32,
    pub relevance: f32,
}
impl Judge {
    pub fn best<'a>(
        &self,
        docs: impl IntoIterator<Item = (u64, &'a str)>,
        ctx: &Context<'_>,
        cap: usize,
    ) -> Option<Best<'a>> {
        let mut best = None;
        for (id, doc) in docs {
            for c in ctx.proposals(doc, cap) {
                let relevance = self.doc.logit(&c.x);
                let rank = self.rank.logit(&c.x) + 0.3 * relevance.min(0.);
                if best.as_ref().is_none_or(|b: &Best<'_>| rank > b.rank) {
                    best = Some(Best {
                        id,
                        text: c.text,
                        support: c.support,
                        rank,
                        relevance,
                    });
                }
            }
        }
        best
    }
}
impl Judge {
    pub fn admit(&self, b: &Best<'_>, prior: bool, agreement: bool) -> bool {
        if b.relevance < 0. {
            return false;
        }
        if prior && agreement {
            return true;
        }
        let supported = b.relevance >= self.support && (agreement || prior);
        b.rank
            >= self.confidence
                - if supported {
                    std::f32::consts::LN_2
                } else {
                    0.
                }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bytes() -> Vec<u8> {
        let mut b = b"SML14R01".to_vec();
        b.extend(2f32.to_le_bytes());
        b.extend((-2f32).to_le_bytes());
        let leaf = [255u8, 0, 0, 0, 0, 0];
        let tree = [vec![1], leaf.repeat(SIZE)].concat();
        b.extend(tree.repeat(2));
        b
    }
    #[test]
    fn rejects_torn_overlong_or_unsafe_trees() {
        let mut data = bytes();
        assert!(Judge::read(&data).is_some());
        for end in 0..data.len() {
            assert!(Judge::read(&data[..end]).is_none());
        }
        data.push(0);
        assert!(Judge::read(&data).is_none());
        let mut data = bytes();
        data[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Judge::read(&data).is_none());
        let mut data = bytes();
        data[17] = SUPPORT as u8;
        assert!(Judge::read(&data).is_none());
        let mut data = bytes();
        data[17 + 6 * (SIZE - 1)] = 0;
        assert!(Judge::read(&data).is_none());
    }
    #[test]
    fn unsupported_agreement_cannot_authorize_answer() {
        let j = Judge::read(&bytes()).unwrap();
        let mut best = Best {
            id: 0,
            text: "Céline",
            support: "Céline dirige le projet.",
            rank: 4.,
            relevance: -0.01,
        };
        assert!(!j.admit(&best, true, true));
        best.relevance = 3.;
        best.rank = -2.3;
        assert!(!j.admit(&best, false, false));
        assert!(j.admit(&best, false, true));
        best.rank = -4.;
        assert!(!j.admit(&best, false, true));
    }
    #[test]
    fn bounded_slices_are_literal_and_use_utf8_offsets() {
        let m = Weights {
            span: vec![0.; 3 * span::DIM],
            verify: [0.; span::SUPPORT],
            cutoff: 0.,
        };
        let idf = Specificity {
            idf: vec![1.; span::VOCAB],
            cutoff: 2.,
        };
        let q = Context::new("Quelle équipe pilote la mission ?", &m, &idf);
        let doc = "L’équipe de Chloé pilote la mission. La mission dure six mois.";
        assert!(q.proposals(doc, 4).is_empty());
        assert!(q.proposals("Ceci est une autre phrase.", 1024).is_empty());
        let answers = q.proposals(doc, 48);
        assert!(!answers.is_empty());
        for a in answers {
            assert!(doc.contains(a.support) && a.support.contains(a.text) && a.support.len() <= 48);
        }
    }
    #[test]
    fn separate_passages_cannot_cover_a_missing_entity_or_year() {
        let m = Weights {
            span: vec![],
            verify: [0.; span::SUPPORT],
            cutoff: 0.,
        };
        let idf = Specificity {
            idf: vec![4.; span::VOCAB],
            cutoff: 2.,
        };
        let q = Context::new("Qui dirige la rédaction de Calais en 2025 ?", &m, &idf);
        let hit = "En 2025, Iris dirige la rédaction de Calais.";
        assert!(q.anchored(hit, false));
        assert!(!q.anchored("Emile dirige la rédaction de Caen en 2025.", true));
        assert!(!q.anchored("À Calais, Inès dirige la rédaction en 2026.", false));
    }
}
