// Conditional model of exact boundaries around one witnessed answer token.
// Candidates never cross sentence delimiters, source IDs or UTF-8 boundaries.
use super::span::{hash, norm, Query, Sample, MAX};
pub const DIM: usize = 1 << 18;
pub struct Editor {
    pub policy: [Cut; 2],
    pub weights: Vec<f32>,
}
#[derive(Default, Clone, Copy)]
pub struct Cut {
    pub min_gain: f32,
    pub support: f32,
    pub floor: f32,
}
pub struct Choice<'a> {
    pub text: &'a str,
    pub features: [usize; 44],
}
pub struct Decision<'a> {
    pub text: &'a str,
    pub gain: f32,
}
#[derive(Clone, Copy, Default)]
struct Unit {
    code: u32,
    kind: u32,
    mark: u32,
    end: u32,
    start: u32,
}
fn class(s: &str) -> u32 {
    let low = s.to_lowercase();
    match low.as_str() {
        "l" | "un" | "une" | "le" | "la" | "les" | "des" => 1,
        "de" | "du" | "d" | "au" | "aux" => 2,
        "à" | "sur" | "pour" | "en" | "par" | "dans" | "vers" | "avec" | "sous" | "entre"
        | "après" | "avant" => 3,
        "et" | "ou" | "qui" | "que" | "dont" | "où" | "car" | "mais" | "comme" => 4,
        "est" | "sont" | "était" | "ont" | "sera" | "a" | "avait" | "se" => 5,
        "janvier" | "février" | "mars" | "avril" | "mai" | "juin" | "juillet" | "août"
        | "septembre" | "octobre" | "novembre" | "décembre" => 6,
        "mille" | "million" | "millions" | "milliard" | "milliards" | "ans" | "jours" | "mois"
        | "km" | "euros" | "heures" | "mètres" => 7,
        _ if s.starts_with(char::is_numeric) => 8,
        _ if s.starts_with(char::is_uppercase) => 9,
        _ if low.ends_with("er") || low.ends_with("ir") || low.ends_with("re") => 10,
        _ => 11,
    }
}
fn sep(s: &str) -> u32 {
    if s.contains([',', ';', ':', '!', '?', '/']) {
        1
    } else if s.contains(['(', ')', '«', '»', '"']) {
        2
    } else if s.contains(['-', '’', '\'']) {
        3
    } else if s.contains('.') {
        4
    } else {
        0
    }
}
fn key(i: usize, k: u32) -> usize {
    let v = k.wrapping_mul(0x9e3779b9) ^ (i as u32 + 1).wrapping_mul(0x85ebca6b);
    (v ^ (v >> 16)) as usize % DIM
}
pub fn options<'a>(question: &str, s: &'a str, anchor: usize) -> Vec<Choice<'a>> {
    let q = Query::new(question);
    let sequence = Sample::new(&q, s);
    let tokens = &sequence.seq;
    let Some(at) = tokens.iter().position(|t| t.lo <= anchor && t.hi > anchor) else {
        return vec![];
    };
    let words = norm(question);
    let query: Vec<_> = words.split_whitespace().collect();
    let first = query.first().map_or(0, |t| hash(t));
    let kind = if query
        .iter()
        .any(|w| matches!(*w, "combien" | "nombre" | "durée" | "pourcentage"))
    {
        1
    } else if query
        .iter()
        .any(|w| matches!(*w, "quand" | "date" | "année" | "jour" | "mois" | "siècle"))
    {
        2
    } else if query
        .iter()
        .any(|w| matches!(*w, "où" | "ville" | "pays" | "lieu"))
    {
        3
    } else if query
        .iter()
        .any(|w| matches!(*w, "qui" | "personne" | "nom"))
    {
        4
    } else {
        5
    };
    let mut units = vec![Unit::default(); tokens.len() + 4];
    for (i, t) in tokens.iter().enumerate() {
        let raw = &s[t.lo..t.hi];
        let word = raw.to_lowercase();
        let before = if i == 0 { 0 } else { tokens[i - 1].hi };
        let after = tokens.get(i + 1).map_or(s.len(), |t| t.lo);
        units[i + 2] = Unit {
            code: hash(&word),
            kind: class(raw),
            mark: u32::from(query.contains(&word.as_str())),
            start: sep(&s[before..t.lo]),
            end: sep(&s[t.hi..after]),
        };
    }
    let mut choices = vec![];
    for i in at.saturating_sub(MAX - 1)..=at {
        let a = units[i + 2];
        let l = units[i + 1];
        let ll = units[i];
        let mut flags = 0;
        let mut copies = 0;
        let mut joins = 0;
        for j in i..tokens.len().min(i + MAX) {
            let t = &tokens[j];
            let b = units[j + 2];
            if j > i {
                let gap = &s[tokens[j - 1].hi..t.lo];
                if gap.contains(['!', '?', ';', '\n', '[', ']', '。'])
                    || gap.contains('.') && !(b.kind == 8 && units[j + 1].kind == 8)
                {
                    break;
                }
                joins += u32::from(b.start == 1 || b.start == 2);
            }
            flags |= 1 << b.kind;
            copies += b.mark;
            if j < at {
                continue;
            }
            let text = &s[tokens[i].lo..t.hi];
            if text.len() > 128 {
                break;
            }
            let r = units[j + 3];
            let rr = units[j + 4];
            let length = (j - i + 1) as u32;
            let edge = 16 * a.kind + b.kind;
            let left = 16 * l.kind + a.kind;
            let right = 16 * b.kind + r.kind;
            let shape = left * 256 + right;
            let cover = (copies.min(3) << 4) + 4 * a.mark + 2 * b.mark + r.mark;
            let values = [
                a.code,
                b.code,
                l.code,
                r.code,
                ll.kind * 256 + left,
                right * 16 + rr.kind,
                left,
                right,
                edge,
                shape,
                length,
                kind * 16 + length,
                flags,
                flags * 16 + length,
                left * 16 + length,
                right * 16 + length,
                edge * 16 + length,
                kind * 256 + edge,
                l.code ^ first,
                r.code ^ first,
                a.code ^ first,
                b.code ^ first,
                first ^ edge,
                first ^ length,
                a.start * 8 + b.end,
                a.start * 256 + left,
                b.end * 256 + right,
                joins,
                cover,
                copies * 16 + length,
                l.mark * 16 + a.mark * 8 + b.mark * 4 + r.mark,
                kind * 256 + left,
                kind * 256 + right,
                kind * 4096 + length * 256 + edge,
                units[at + 2].kind * 256 + edge,
                units[at + 2].kind * 16 + length,
                l.code ^ a.kind.rotate_left(18),
                r.code ^ b.kind.rotate_left(18),
                a.kind * 256 + units[i + 3].kind * 16 + l.kind,
                b.kind * 256 + units[j + 1].kind * 16 + r.kind,
                (flags << 4) + kind,
                joins * 16 + length,
                shape ^ first,
                l.code ^ r.code.rotate_left(11),
            ];
            choices.push(Choice {
                text,
                features: std::array::from_fn(|k| key(k, values[k])),
            })
        }
    }
    choices
}
impl Choice<'_> {
    pub fn score(&self, w: &[f32]) -> f32 {
        self.features.iter().map(|&i| w[i]).sum()
    }
}
impl Editor {
    pub fn read(data: &[u8]) -> Option<Self> {
        if data.len() != 8 + 4 * (6 + DIM) || !data.starts_with(b"SML15E01") {
            return None;
        }
        let mut it = data[8..]
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()));
        let mut policy = [Cut::default(); 2];
        for cut in &mut policy {
            let (min_gain, support, floor) = (it.next()?, it.next()?, it.next()?);
            if !(0.0..=10.).contains(&min_gain)
                || !(0.0..=12.).contains(&support)
                || !(-8.0..=0.).contains(&floor)
            {
                return None;
            }
            *cut = Cut {
                min_gain,
                support,
                floor,
            };
        }
        let weights: Vec<_> = it.collect();
        if weights.iter().any(|v| !v.is_finite() || v.abs() > 16.) {
            return None;
        }
        Some(Self { weights, policy })
    }
    pub fn rank<'a>(&self, q: &str, s: &'a str, seed: &str) -> Option<Decision<'a>> {
        if seed.is_empty() || s.len() > 1024 || seed.len() > 128 {
            return None;
        }
        let mut locations = s.match_indices(seed);
        let offset = locations.next()?.0;
        if locations.next().is_some() {
            return None;
        }
        let seq = Sample::new(&Query::new(q), seed);
        let t = seq
            .seq
            .iter()
            .find(|t| class(&seed[t.lo..t.hi]) >= 6)
            .or(seq.seq.first())?;
        let choices = options(q, s, offset + t.lo);
        let original = choices
            .iter()
            .find(|c| c.text == seed)?
            .score(&self.weights);
        let (score, text) = choices
            .iter()
            .map(|c| (c.score(&self.weights), c.text))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Decision {
            text,
            gain: score - original,
        })
    }
}
// The extra admission route needs topic overlap and compatible names and quantities.
pub fn backed(f: &[u8; 48]) -> bool {
    f[9] == 0
        && (f[8] == 0 || f[7] > 0)
        && (f[0] >= 2 || f[7] > 0 || f[10] > 0)
        && (f[5] >= 14 || f[12] > 0 || f[7] > 0)
}
pub fn route(relevance: f32, rank: f32) -> f32 {
    rank + 0.6 * relevance.min(7.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_are_literal_and_local() {
        let s = "Non. Le 14 février 2025 à Genève. Rien.";
        let list = options("Quand ?", s, s.find("février").unwrap());
        assert!(list.iter().any(|c| c.text == "14 février 2025"));
        assert!(list.iter().all(|c| c.text.contains("février")
            && !c.text.contains("Non")
            && !c.text.contains("Rien")
            && s.contains(c.text)));
        assert!(options("Qui ?", s, usize::MAX).is_empty());
    }
    #[test]
    fn reject_ambiguous_offsets_and_corruption() {
        let mut b = b"SML15E01".to_vec();
        b.resize(8 + 4 * (6 + DIM), 0);
        let m = Editor::read(&b).unwrap();
        assert!(m.rank("Où ?", "Nice et Nice", "Nice").is_none());
        assert!(m.rank("Qui ?", "Léa", "Paul").is_none());
        b[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Editor::read(&b).is_none());
        b.pop();
        assert!(Editor::read(&b).is_none());
    }
}
