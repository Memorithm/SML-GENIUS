//! Opt-in literal field verification inside the pinned A26/A27 EPA reader.
//! Nothing is added to memory. One plain, unversioned D record only.
//! A unique anchored token must be covered by an actual ranked, re-read
//! page. Neither an ungrounded prior nor a partial record yields a verdict.
use super::{select, Archive, Arm, File, Instant, Native, Result, BUDGET};
use sml_core::{
    r3_binding::{locate, Contrast, Field, Relation, MAX_DOCUMENT},
    r3_context_residual::FrozenR3Prior,
};
use std::ffi::OsString;

struct Question<'a> {
    prefix: String,
    proposed: &'a str,
    french: bool,
    negative: bool,
}
fn parse(s: &str) -> Option<Question<'_>> {
    if s.len() > 512 || s.chars().any(char::is_control) {
        return None;
    }
    let (french, tail) = if let Some(t) = s.strip_prefix("Après «") {
        (true, t.strip_suffix("» ?")?)
    } else {
        (false, s.strip_prefix("After «")?.strip_suffix("»?")?)
    };
    let (label, rest) = tail.split_once("», ")?;
    let (yes, no) = if french {
        ("le mot est-il «", "le mot est-il différent de «")
    } else {
        ("is the word «", "is the word different from «")
    };
    let (negative, proposed) = if let Some(x) = rest.strip_prefix(yes) {
        (false, x)
    } else {
        (true, rest.strip_prefix(no)?)
    };
    if !(3..=127).contains(&label.len())
        || label.trim() != label
        || label.contains(['«', '»'])
        || !(1..=64).contains(&proposed.len())
        || !proposed
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return None;
    }
    Some(Question {
        prefix: format!("{label} "),
        proposed,
        french,
        negative,
    })
}

pub(super) struct Session {
    parent: FrozenR3Prior,
    rules: [Relation; 2],
    centered: bool,
    rows: u64,
    scanned: u64,
    scored: u64,
    gates: u64,
    accepted: u64,
    max_radius: usize,
    veto: u64,
    changed: u64,
}
struct Answer {
    bytes: usize,
    page: usize,
    positive: bool,
}

impl Session {
    pub(super) fn open(root: &OsString, pins: [&OsString; 3], centered: bool) -> Result<Self> {
        let [q, m, a] = pins.map(|v| v.to_str().unwrap_or(""));
        let mut parent = FrozenR3Prior::open(root.as_ref(), q, m, a)?;
        // Fixed, authored TRAIN vocabulary. Never derive labels or
        // coefficients from the journal, document set or parent Q4.
        let train = [
            ["ivory", "olive"],
            ["pine", "cedar"],
            ["été", "hiver"],
            ["ocre", "bleu"],
            ["ruby", "opal"],
            ["matin", "soir"],
            ["rail", "port"],
            ["plain", "hill"],
        ];
        let fit = |negative: bool| {
            Relation::fit(&train.map(|facts| Contrast {
                facts,
                queries: facts,
                targets: [true, false, false, true].map(|b| b ^ negative),
            }))
        };
        let mut rules = [fit(false)?, fit(true)?];
        if centered {
            for rule in &mut rules {
                for answers in [*b"ON", *b"YN"] {
                    rule.center_on_delimiter(&mut parent, *b": ", answers)?;
                }
            }
        }
        Ok(Self {
            parent,
            rules,
            centered,
            rows: 0,
            scanned: 0,
            scored: 0,
            gates: 0,
            accepted: 0,
            max_radius: 0,
            veto: 0,
            changed: 0,
        })
    }

    fn verify(
        &mut self,
        model: &mut Native,
        a: &Archive,
        file: &mut File,
        q: &Question<'_>,
    ) -> Result<Option<Answer>> {
        let Some(first) = a.pages.first() else {
            return Ok(None);
        };
        if a.pages.len() > 160
            || a.pages
                .iter()
                .any(|p| !p.cold || p.turn_start != 0 || p.meta.claim < 1 << 63)
            || !a.edges.is_empty()
        {
            return Ok(None);
        }
        let mut text = String::new();
        // Page windows overlap in Unicode characters. Reassemble by byte
        // offsets, revalidating all digests, including off-window conflicts.
        for (i, p) in a.pages.iter().enumerate() {
            let at = usize::try_from(p.offset.checked_sub(first.offset).ok_or("R3 page offset")?)?;
            let slice = a.read(i, file)?;
            self.scanned += slice.len() as u64;
            if self.scanned > 128 * 1024 * 1024 {
                return Err("R3 audit budget".into());
            }
            let prior = text.get(at..).ok_or("R3 page gap")?;
            let rest = slice.strip_prefix(prior).ok_or("R3 page overlap")?;
            if text.len() + rest.len() > MAX_DOCUMENT {
                return Ok(None);
            }
            text.push_str(rest);
        }
        let Some(hit) = locate(&text, &q.prefix, Field::Word) else {
            return Ok(None);
        };
        self.max_radius = self.max_radius.max(hit.radius);
        // Retrieve on the quoted cue alone. The hypothesized word is never
        // a search term, a source passage or a page number.
        let ranked = select(
            a,
            &mut model.image,
            q.prefix.trim_end(),
            Arm::Integrated,
            (i64::MAX, i64::MAX),
            false,
        )?;
        if ranked.conflict {
            return Ok(None);
        }
        let Some(i) = ranked.ids.into_iter().take(64).find(|&i| {
            let p = &a.pages[i];
            let at = (p.offset - first.offset) as usize;
            p.size <= BUDGET && at <= hit.span.start && hit.span.end <= at + p.size
        }) else {
            return Ok(None);
        };
        let proof = a.read(i, file)?;
        let at = (a.pages[i].offset - first.offset) as usize;
        if proof.get(hit.span.start - at..hit.span.end - at) != text.get(hit.span.clone()) {
            return Err("unbound R3 field".into());
        }
        let answers = if q.french { *b"ON" } else { *b"YN" };
        // Score the first answer byte after the same response delimiter.
        let score = self.rules[usize::from(q.negative)].score(
            &mut self.parent,
            *b": ",
            answers,
            hit.value,
            q.proposed,
        )?;
        self.scored += 1;
        self.gates += score.monomials;
        let Some(positive) = score.decision else {
            self.veto += 1;
            return Ok(None);
        };
        self.changed +=
            u64::from(score.prior_bits.abs() <= 1e-10 || (score.prior_bits > 0.) != positive);
        Ok(Some(Answer {
            page: i,
            bytes: proof.len(),
            positive,
        }))
    }

    pub(super) fn try_question(
        &mut self,
        model: &mut Native,
        a: &Archive,
        file: &mut File,
        body: &str,
        plain: bool,
    ) -> Result<bool> {
        let start = Instant::now();
        let Some(q) = parse(body) else {
            return Ok(false);
        };
        self.rows += 1;
        if self.rows > 4096 {
            return Err("R3 row budget".into());
        }
        let result = if plain {
            self.verify(model, a, file, &q)?
        } else {
            None
        };
        let (bytes, refs, op, answer) = match result {
            Some(x) => {
                self.accepted += 1;
                let label = match (q.french, x.positive) {
                    (true, true) => "Oui",
                    (true, false) => "Non",
                    (false, true) => "Yes",
                    (false, false) => "No",
                };
                (
                    x.bytes,
                    format!("0:{}:{}", a.pages[x.page].session, x.page),
                    "r3_field",
                    label,
                )
            }
            None => (
                0,
                String::new(),
                "abstain",
                if q.french {
                    "Je ne sais pas."
                } else {
                    "I don't know."
                },
            ),
        };
        println!(
            "{}\t{}\t{bytes}\t0\t{op}\t0\t{refs}\t{answer}",
            start.elapsed().as_nanos(),
            a.units
        );
        Ok(true)
    }
    pub(super) fn finish(self) -> Result<()> {
        self.parent.verify_unchanged()?;
        if self.centered {
            eprintln!("R3_FIELD_CENTERED references=4 checked={}", self.scored);
        }
        eprintln!("R3_FIELD_COMPLETE rows={} read_bytes={} scored={} anf_monomials={} accepted={} prior_veto={} changed_from_prior={} max_radius={} page_loads={} model_mutated=false",
            self.rows,self.scanned,self.scored,self.gates,self.accepted,self.veto,self.changed,self.max_radius,self.parent.page_loads());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_question_grammar_and_polarity() {
        for (s, fr, neg) in [
            ("Après «champ A», le mot est-il «bleu» ?", true, false),
            (
                "Après «champ A», le mot est-il différent de «bleu» ?",
                true,
                true,
            ),
            ("After «champ A», is the word «bleu»?", false, false),
            (
                "After «champ A», is the word different from «bleu»?",
                false,
                true,
            ),
        ] {
            let q = parse(s).unwrap();
            assert_eq!(
                (q.french, q.negative, q.prefix.as_str(), q.proposed),
                (fr, neg, "champ A ", "bleu")
            );
        }
        for s in [
            "What is the date?",
            "After «X», is the word «bleu»?",
            "After «hello», is the word «»?",
            "After «hello», is the word «bad word»?",
            "After «hello», is the word «valid»? Extra",
        ] {
            assert!(parse(s).is_none());
        }
    }
}
