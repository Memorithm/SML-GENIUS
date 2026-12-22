// Fit a logistic reranker from pointer hypotheses. No updates from DEV or TEST.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/reader.rs"]
mod reader;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/selector.rs"]
mod selector;
use reader::Pointer;
use selector::*;
use std::{fs, io::Write, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn norm(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
struct Row {
    f: Features,
    exact: bool,
    support: bool,
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [weight, source, out] = args.as_slice() else {
        return Err("pointer.bin TRAIN_DEV.tsv new_selector.bin".into());
    };
    let pointer = Pointer::load(Path::new(weight))?;
    let mut samples = Vec::new();
    let mut dev = Vec::new();
    let mut n = [0usize; 2];
    let mut seen = std::collections::BTreeSet::new();
    let corpus = fs::read_to_string(source)?;
    for line in corpus.lines() {
        let v = line.split('\t').collect::<Vec<_>>();
        let [lang, fold, q, doc, a] = v.as_slice() else {
            return Err("TSV width".into());
        };
        if !matches!(*fold, "T" | "D")
            || !matches!(*lang, "fr" | "en")
            || !seen.insert(norm(q))
            || doc.len() > 16000
        {
            return Err("invalid fold, language or duplicate".into());
        }
        let fr = usize::from(*lang == "fr");
        let gold = norm(a);
        let mut group = vec![];
        for s in phrases(doc) {
            let Some(p) = propose(&pointer, q, s) else {
                continue;
            };
            let exact = norm(p.span) == gold;
            if *fold == "T" {
                samples.push((p.features, exact, fr));
            } else {
                group.push(Row {
                    f: p.features,
                    exact,
                    support: format!(" {} ", norm(s)).contains(&format!(" {gold} ")),
                });
            }
        }
        if *fold == "D" {
            dev.push((fr, group));
        } else {
            n[fr] += 1
        }
    }
    if n.contains(&0) || samples.is_empty() {
        return Err("empty TRAIN cohort".into());
    }
    println!(
        "train EN+FR {:?}, hypotheses {}, positives {}",
        n,
        samples.len(),
        samples.iter().filter(|r| r.1).count()
    );
    let mut model = Selector {
        weights: [0.; DIM],
        cutoff: [0.; 2],
    };
    let mut sumsq = [1.; DIM];
    for epoch in 0..14 {
        for i in 0..samples.len() {
            let j = if epoch % 2 == 0 {
                i
            } else {
                samples.len() - i - 1
            };
            let (f, exact, fr) = &samples[j];
            let e = (1. / (1. + (-model.score(f)).exp()) - f64::from(u8::from(*exact)))
                * if *fr == 1 { 3. } else { 1. };
            for ((w, g), x) in model.weights.iter_mut().zip(&mut sumsq).zip(f) {
                let grad = e * x + 0.00005 * *w;
                *g += grad * grad;
                *w -= 0.12 * grad / g.sqrt();
            }
        }
    }
    // Select thresholds on same-article distractors. Maximize exact - 0.6*wrong,
    // with at most 5% emissions on rows after removing every supporting sentence.
    for l in 0..2 {
        let groups = dev
            .iter()
            .filter(|(lang, _)| *lang == l)
            .map(|(_, r)| {
                let best = r
                    .iter()
                    .max_by(|a, b| model.score(&a.f).total_cmp(&model.score(&b.f)));
                let neg = r
                    .iter()
                    .filter(|x| !x.support)
                    .map(|x| model.score(&x.f))
                    .fold(f64::NEG_INFINITY, f64::max);
                (best.map(|x| (model.score(&x.f), x.exact)), neg)
            })
            .collect::<Vec<_>>();
        if groups.is_empty() {
            return Err("empty DEV cohort".into());
        }
        let mut best = None;
        for step in -80..=100 {
            let t = f64::from(step) / 20.;
            let (mut ok, mut err, mut neg) = (0i64, 0i64, 0usize);
            for (top, fake) in &groups {
                if let Some((score, hit)) = top {
                    if *score >= t {
                        if *hit {
                            ok += 1
                        } else {
                            err += 1
                        }
                    }
                }
                if *fake >= t {
                    neg += 1
                }
            }
            if neg * 20 <= groups.len() {
                best = best.max(Some((5 * ok - 3 * err, ok, step, err, neg)))
            }
        }
        let (_, ok, step, err, neg) = best.ok_or("no admissible threshold")?;
        model.cutoff[l] = f64::from(step) / 20.;
        println!(
            "dev lang {l} n {} cutoff {} exact {ok} other {err} distractor {neg}",
            groups.len(),
            model.cutoff[l]
        );
    }
    let mut bytes = b"SML12S01".to_vec();
    for x in model.weights.into_iter().chain(model.cutoff) {
        bytes.extend(x.to_le_bytes());
    }
    Selector::decode(&bytes).ok_or("round-trip")?;
    fs::File::create_new(out)?.write_all(&bytes)?;
    Ok(())
}
