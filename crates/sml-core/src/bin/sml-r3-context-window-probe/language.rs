//! Authored bilingual fixed-relation contrast, plus unseen inverted questions.
//! Scores a binary first answer byte, not full language or independent NLI.
use super::{rng, Result, EPOCHS, RATE};
use sml_core::{
    elastic_ngram_paged_sha::{hex, sha256, Sha256},
    r3_context_contrastive::{ContrastiveResidual, MAX_FEATURES},
    r3_context_residual::MsbPrior,
};
use std::collections::BTreeSet;

const DIST: [usize; 4] = [64, 128, 256, 512];
struct Item {
    lang: usize,
    distance: usize,
    a: Vec<u8>,
    b: Vec<u8>,
    yes: u8,
    no: u8,
}
fn notes(mut remaining: usize, seed: &mut u64, lang: usize, train: bool) -> String {
    let words = match (lang, train) {
        (0, true) => [
            "registre ",
            "mesure ",
            "dossier ",
            "rapport ",
            "journal ",
            "atelier ",
        ],
        (0, false) => [
            "archive ",
            "document ",
            "inspection ",
            "fiche ",
            "essai ",
            "service ",
        ],
        (1, true) => [
            "record ", "report ", "reading ", "notes ", "system ", "log ",
        ],
        _ => [
            "archive ",
            "document ",
            "inspection ",
            "sheet ",
            "review ",
            "entry ",
        ],
    };
    let mut out = String::new();
    while remaining > 0 {
        let w = words[(rng(seed) as usize) % words.len()];
        if w.len() > remaining {
            out.extend(std::iter::repeat_n(' ', remaining));
            break;
        }
        out.push_str(w);
        remaining -= w.len();
    }
    out
}
fn roster(mut seed: u64, count: usize, train: bool, inverted: bool) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for index in 0..count {
        for lang in 0..2 {
            for distance in DIST {
                let names = match (lang, train) {
                    (0, true) => ["vanne", "pompe", "porte", "cloche", "trappe", "caisse"],
                    (0, false) => [
                        "soupape", "écluse", "fenêtre", "culasse", "chambre", "boîte",
                    ],
                    (1, true) => ["valve", "gate", "door", "lid", "hatch", "port"],
                    _ => ["shutter", "flap", "panel", "seal", "lock", "cover"],
                };
                let name = names[(rng(&mut seed) as usize) % names.len()];
                let prefix = if lang == 0 {
                    format!("Équipement {name}, fiche {index}: état ")
                } else {
                    format!("Unit {name}, record {index}: state ")
                };
                let (state_a, state_b, q, yes, no) = match (lang, inverted) {
                    (0, false) => (
                        "ouverte",
                        "fermée",
                        " Est-elle ouverte ? Réponse : ",
                        b'O',
                        b'N',
                    ),
                    (0, true) => (
                        "ouverte",
                        "fermée",
                        " Est-elle fermée ? Réponse : ",
                        b'N',
                        b'O',
                    ),
                    (1, false) => ("open", "shut", " Is it open? Answer: ", b'Y', b'N'),
                    _ => ("open", "shut", " Is it shut? Answer: ", b'N', b'Y'),
                };
                if state_a.len() != state_b.len() {
                    return Err("unequal paired state bytes".into());
                }
                let fixed = state_a.len() + 2 + q.len();
                if fixed > distance {
                    return Err("language geometry exceeds window".into());
                }
                let filler = notes(distance - fixed, &mut seed, lang, train);
                let a = format!("{prefix}{state_a}. {filler}{q}").into_bytes();
                let b = format!("{prefix}{state_b}. {filler}{q}").into_bytes();
                if a.len() != b.len()
                    || a[a.len() - 2..] != b[b.len() - 2..]
                    || a.len() - prefix.len() != distance
                {
                    return Err("language contrast geometry".into());
                }
                items.push(Item {
                    lang,
                    distance,
                    a,
                    b,
                    yes,
                    no,
                });
            }
        }
    }
    Ok(items)
}
pub(super) fn run(prior: &mut impl MsbPrior, width: usize) -> Result<()> {
    let train = roster(0x4652454e54524149, 32, true, false)?;
    let dev = roster(0x4652454e44455632, 16, false, false)?;
    // Exactly the same novel filler and names as affirmative DEV, question
    // inverted; these are a distinct evaluation, not independent samples.
    let inverse = roster(0x4652454e44455632, 16, false, true)?;
    let mut seen = BTreeSet::new();
    let mut train_hash = Sha256::default();
    let mut dev_hash = Sha256::default();
    for item in &train {
        for h in [&item.a, &item.b] {
            if !seen.insert(sha256(h)) {
                return Err("duplicate language train".into());
            }
            train_hash.update(h);
        }
    }
    for item in dev.iter().chain(&inverse) {
        for h in [&item.a, &item.b] {
            if !seen.insert(sha256(h)) {
                return Err("duplicate language heldout".into());
            }
            dev_hash.update(h);
        }
    }
    let mut model = ContrastiveResidual::new(width, MAX_FEATURES)?;
    for _ in 0..EPOCHS {
        for item in &train {
            model.train_pair(prior, &item.a, item.yes, &item.b, item.no, RATE)?;
        }
    }
    let frozen = model.weight_digest();
    println!("CONTEXT_LANGUAGE_ROSTER width={width} train_pairs={} affirmative_dev={} inverse_dev={} train_sha256={} dev_sha256={} features={} active_lag_head_pairs={} model_digest={frozen}",
        train.len(),dev.len(),inverse.len(),hex(&train_hash.finish()),hex(&dev_hash.finish()),model.feature_count(),model.active_lag_head_pairs());
    for (mode, rows) in [("affirmative", &dev), ("unseen_inverse", &inverse)] {
        let mut totals = [[[0usize; 3]; 4]; 2]; // paired count, both correct, correct individual
        for item in rows {
            let i = DIST
                .iter()
                .position(|&x| x == item.distance)
                .ok_or("distance")?;
            let a = model.log2_probability(prior, &item.a, item.yes)?;
            let aw = model.log2_probability(prior, &item.a, item.no)?;
            let b = model.log2_probability(prior, &item.b, item.no)?;
            let bw = model.log2_probability(prior, &item.b, item.yes)?;
            let x = a > aw || (a == aw && item.yes < item.no);
            let y = b > bw || (b == bw && item.no < item.yes);
            let d = &mut totals[item.lang][i];
            d[0] += 1;
            d[1] += usize::from(x && y);
            d[2] += usize::from(x) + usize::from(y);
        }
        for (lang, groups) in totals.iter().enumerate() {
            for (i, v) in groups.iter().enumerate() {
                println!("CONTEXT_LANGUAGE_PAIR width={width} mode={mode} lang={} distance={} unique_pairs={} both_correct={} rows_correct={} rows={}",
                if lang==0{"fr"}else{"en"},DIST[i],v[0],v[1],v[2],2*v[0]);
            }
        }
    }
    if model.weight_digest() != frozen {
        return Err("language diagnostic mutated residual".into());
    }
    Ok(())
}

/// Separate TRAIN intervention. The old one-axis experiment remains intact.
/// Learn the second axis from TRAIN only, then freeze before either DEV loop.
pub(super) fn binding(prior: &mut impl MsbPrior, centered: bool) -> Result<()> {
    use sml_core::{r3_binding::Field, r3_binding_frames::Frame};
    let learn = roster(0x4652454e54524149, 32, true, false)?;
    let flip = roster(0x4652454e54524149, 32, true, true)?;
    let test = roster(0x4652454e44455632, 16, false, false)?;
    let inverted = roster(0x4652454e44455632, 16, false, true)?;
    let mut seen = BTreeSet::new();
    for x in learn.iter().chain(&flip).chain(&test).chain(&inverted) {
        for h in [&x.a, &x.b] {
            if !seen.insert(sha256(h)) {
                return Err("duplicate R3 binding input".into());
            }
        }
    }
    for lang in 0..2 {
        let i = learn
            .iter()
            .position(|v| v.lang == lang)
            .ok_or("missing TRAIN language")?;
        let (a, b) = (&learn[i], &flip[i]);
        let inputs = |x: &Item, y: &Item| [x.a.clone(), y.a.clone(), x.b.clone(), y.b.clone()];
        let pos = a.yes;
        let neg = a.no;
        let bytes = inputs(a, b);
        let mut frame = Frame::learn(
            [
                std::str::from_utf8(&bytes[0])?,
                std::str::from_utf8(&bytes[1])?,
                std::str::from_utf8(&bytes[2])?,
                std::str::from_utf8(&bytes[3])?,
            ],
            [a.yes, b.yes, a.no, b.no].map(|v| v == pos),
            Field::Sentence,
        )?;
        if centered {
            frame.center_on_train(prior, [pos, neg])?;
        }
        let (
            mut n,
            mut direct,
            mut inverse,
            mut complete,
            mut abstained,
            mut prior_correct,
            mut correct,
        ) = (0, 0, 0, 0, 0, 0, 0);
        for (x, y) in test.iter().zip(&inverted).filter(|(x, _)| x.lang == lang) {
            let targets = [x.yes, y.yes, x.no, y.no].map(|v| v == pos);
            let mut ok = [false; 4];
            for (j, h) in inputs(x, y).iter().enumerate() {
                if let Some((score, _)) =
                    frame.predict(prior, std::str::from_utf8(h)?, [pos, neg])?
                {
                    prior_correct += usize::from(
                        score.prior_bits.abs() > 1e-10 && (score.prior_bits > 0.) == targets[j],
                    );
                    ok[j] = score.decision == Some(targets[j]);
                    abstained += usize::from(score.decision.is_none());
                } else {
                    abstained += 1;
                }
                correct += usize::from(ok[j]);
            }
            n += 1;
            direct += usize::from(ok[0] && ok[2]);
            inverse += usize::from(ok[1] && ok[3]);
            complete += usize::from(ok.iter().all(|v| *v));
        }
        let lang = if lang == 0 { "fr" } else { "en" };
        println!("R3_BINDING_DEV lang={lang} train_quartets=1 quartets={n} direct={direct} inverse={inverse} complete={complete} prior_correct={prior_correct} correct={correct} abstained={abstained}");
    }
    Ok(())
}
