//! Offline supervised consolidation. Evaluation rows are never replayed.
//! Only emits a candidate after a paired no-loss review, never changes main.
use super::{Digest, Result};
use sml_core::{
    posit::{coupled::Mode, nli::Inference},
    tutor::posit_nli::{restore, Review},
};

pub struct Case<'a> {
    pub language: usize,
    pub premise: &'a str,
    pub hypothesis: &'a str,
    pub label: u8,
}
pub struct Trial {
    pub mistakes: usize,
    pub review: Review,
    pub candidate: Option<Vec<u8>>,
}
pub fn rehearse(active: &Inference, train: &[Case<'_>], controls: &[Case<'_>]) -> Result<Trial> {
    let mut learner = active.tutor();
    let mut mistakes = 0;
    let mut seen = std::collections::BTreeSet::new();
    let infer = |model: &Inference, x: &Case<'_>| {
        model
            .predict(x.premise, x.hypothesis, Some(Mode::Apply))
            .map(|r| r.class)
    };
    for x in train {
        seen.insert((x.premise, x.hypothesis));
        let fail = infer(active, x)? != x.label;
        mistakes += usize::from(fail);
        for _ in 0..=usize::from(fail) {
            learner.teach(x.language, x.premise, x.hypothesis, x.label.into())?;
        }
    }
    let bytes = learner.freeze()?;
    let candidate = restore(&bytes, Digest::of(&bytes))?;
    let (mut gold, mut before, mut after) = (vec![], vec![], vec![]);
    for x in controls {
        if seen.contains(&(x.premise, x.hypothesis)) {
            return Err("training overlap");
        }
        gold.push(x.label);
        before.push(infer(active, x)?);
        after.push(infer(&candidate, x)?);
    }
    let review = Review::examine(&gold, &before, &after)?;
    let retain = review.check_retention().is_ok() && review.gains > 0;
    Ok(Trial {
        mistakes,
        review,
        candidate: retain.then_some(bytes),
    })
}
