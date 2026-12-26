//! Infer a field and question from aligned TRAIN contrasts. No offsets,
//! answer labels or role tags accompany a DEV history.
use crate::{
    r3_binding::{locate, Contrast, Field, Relation, Score, MAX_DOCUMENT},
    r3_context_residual::{MsbPrior, Result},
};

#[derive(Debug)]
pub struct Frame {
    anchor: String,
    left: String,
    right: String,
    codec: Field,
    model: Relation,
}

// Competing words must be the only change. Align Unicode characters, not
// raw byte offsets that may split an accent shared by the two strings.
fn word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_')
}
fn change<'a>(a: &'a str, b: &'a str) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
    let n = a
        .chars()
        .zip(b.chars())
        .take_while(|(c, d)| c == d)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let at = a[..n].trim_end_matches(word).len();
    let value = |s: &str| {
        s[at..]
            .find(|c| !word(c))
            .map(|l| at + l)
            .unwrap_or(s.len())
    };
    let (p, q) = (value(a), value(b));
    (at < p && at < q && a[p..] == b[q..] && a[at..p] != b[at..q])
        .then(|| (&a[..at], &a[at..p], &b[at..q], &a[p..]))
}

impl Frame {
    /// A row-major 2 x 2 Cartesian product, with the fact varying by
    /// row and question by column. One complete lesson per frame.
    pub fn learn(examples: [&str; 4], labels: [bool; 4], codec: Field) -> Result<Self> {
        if examples.iter().any(|e| e.len() > MAX_DOCUMENT) {
            return Err("R3 frame size".into());
        }
        let [a, b, c, d] = examples;
        let (pre, x, y, _) = change(a, c).ok_or("R3 training fact")?;
        let (before, u, v, post) = change(a, b).ok_or("R3 training question")?;
        let (pre2, x2, y2, _) = change(b, d).ok_or("R3 crossed facts")?;
        let (_, u2, v2, post2) = change(c, d).ok_or("R3 crossed questions")?;
        if (pre, x, y) != (pre2, x2, y2)
            || (u, v, post) != (u2, v2, post2)
            || before.len() <= pre.len() + x.len()
            || post.len() < 2
            || post.len() > 128
            || (codec == Field::AsciiColumn && (x.len() != 1 || y.len() != 1))
        {
            return Err("unmatched R3 frame".into());
        }
        let anchor = pre
            .rsplit(['.', ':', '|', '\n'])
            .next()
            .unwrap_or("")
            .trim_start();
        let stem = before.trim_end();
        let start = stem
            .rfind(char::is_whitespace)
            .map_or(0, |i| i + stem[i..].chars().next().unwrap().len_utf8());
        let left = &before[start..];
        if left.is_empty() || left.len() > 128 || anchor.len() > 128 {
            return Err("unbounded frame".into());
        }
        let model = Relation::fit(&[Contrast {
            facts: [x, y],
            queries: [u, v],
            targets: labels,
        }])?;
        let frame = Self {
            anchor: anchor.to_owned(),
            left: left.to_owned(),
            right: post.to_owned(),
            codec,
            model,
        };
        for (i, s) in examples.into_iter().enumerate() {
            let (f, q, _) = frame.extract(s).ok_or("ambiguous training frame")?;
            if f != [x, y][i / 2] || q != [u, v][i % 2] {
                return Err("unmatched training role".into());
            }
        }
        Ok(frame)
    }
    fn extract<'a>(&self, s: &'a str) -> Option<(&'a str, &'a str, usize)> {
        let q = s.strip_suffix(&self.right)?;
        let before = q.trim_end_matches(word);
        let value = &q[before.len()..];
        let doc = before.strip_suffix(&self.left)?;
        if value.is_empty() || value.len() > 64 || doc.chars().next_back().is_some_and(word) {
            return None;
        }
        let hit = locate(doc, &self.anchor, self.codec)?;
        Some((hit.value, value, hit.radius))
    }
    /// Bind the answer alphabet to the suffix learned in TRAIN. This
    /// operation has no access to the prefix, value or question of a DEV row.
    pub fn center_on_train(&mut self, p: &mut impl MsbPrior, answers: [u8; 2]) -> Result<()> {
        let tail = self.right.as_bytes()[self.right.len() - 2..].try_into()?;
        self.model.center_on_delimiter(p, tail, answers)
    }
    pub fn predict(
        &self,
        p: &mut impl MsbPrior,
        s: &str,
        answers: [u8; 2],
    ) -> Result<Option<(Score, usize)>> {
        if !(2..=MAX_DOCUMENT).contains(&s.len()) {
            return Ok(None);
        }
        let Some((f, q, r)) = self.extract(s) else {
            return Ok(None);
        };
        let tail = s.as_bytes()[s.len() - 2..].try_into()?;
        Ok(Some((self.model.score(p, tail, answers, f, q)?, r)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::r3_context_residual::UniformMsbPrior;
    #[test]
    fn centered_frame_handles_a_skewed_parent_but_requires_unique_evidence() {
        struct Skew;
        impl MsbPrior for Skew {
            fn p1(&mut self, _: u8, _: u8, _: usize) -> Result<f64> {
                Ok(0.999)
            }
        }
        let mut f = Frame::learn(
            [
                "Valve on. Is it on? A: ",
                "Valve on. Is it off? A: ",
                "Valve off. Is it on? A: ",
                "Valve off. Is it off? A: ",
            ],
            [true, false, false, true],
            Field::Sentence,
        )
        .unwrap();
        f.center_on_train(&mut Skew, *b"YN").unwrap();
        for (s, y) in [
            ("Valve red. Is it red? A: ", Some(true)),
            ("Valve red. Is it green? A: ", Some(false)),
            ("Valve red. Valve green. Is it red? A: ", None),
            ("Pump red. Is it red? A: ", None),
            ("Valve red. Is it red? Q: ", None),
        ] {
            assert_eq!(
                f.predict(&mut Skew, s, *b"YN")
                    .unwrap()
                    .and_then(|v| v.0.decision),
                y
            );
        }
    }
    #[test]
    fn new_position_new_values_reordered_noise_no_duplicate() {
        let train = [
            "Id 0. Valve open. text Is it open? A: ",
            "Id 0. Valve open. text Is it shut? A: ",
            "Id 0. Valve shut. text Is it open? A: ",
            "Id 0. Valve shut. text Is it shut? A: ",
        ];
        let t = Frame::learn(train, [true, false, false, true], Field::Sentence).unwrap();
        let read = |s: &str| {
            t.predict(&mut UniformMsbPrior, s, *b"YN")
                .unwrap()
                .and_then(|(z, _)| z.decision)
        };
        assert_eq!(
            read(&format!(
                "Id 3. Valve cold. {} Is it cold? A: ",
                "open hot".repeat(730)
            )),
            Some(true)
        );
        assert_eq!(read("Valve cold. Is it hot? A: "), Some(false));
        assert_eq!(read("Valve cold. Valve hot. Is it hot? A: "), None);
        assert_eq!(read("Sensor hot. Is it hot? A: "), None);
        assert!(Frame::learn(
            [train[0], train[1], train[2], train[0]],
            [true, false, false, true],
            Field::Sentence
        )
        .is_err());
    }
}
