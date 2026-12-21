//! Post-inference only. Every mode must already exist before labels are read.
use super::{path, pinned, read, Digest, Result, Review, ARMS, STEMS};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn parsed(
    raw: &[u8],
    input: Digest,
    bank: Digest,
    n: usize,
    mode: &str,
) -> Result<(Vec<u8>, Vec<u8>)> {
    if raw.len() != 64 + n * 10 || raw[..32] != input.0 || raw[32..64] != bank.0 {
        return Err("wrong receipt".into());
    }
    let mut pred = Vec::with_capacity(n);
    let mut routes = Vec::new();
    let limit = if matches!(mode, "off" | "pilot") {
        0
    } else {
        mode.parse::<usize>().unwrap_or(25000)
    };
    for row in raw[64..].chunks_exact(10) {
        if row[0] > 2 || row[1] > 1 {
            return Err("class or language".into());
        }
        let mut missing = false;
        let mut ids = BTreeSet::new();
        for pair in row[2..].chunks_exact(2) {
            let id = u16::from_le_bytes([pair[0], pair[1]]);
            if id == u16::MAX {
                missing = true;
                continue;
            }
            if missing || id as usize >= limit || id % 2 != u16::from(row[1]) || !ids.insert(id) {
                return Err("invalid unit".into());
            }
        }
        pred.push(row[0]);
        routes.extend_from_slice(&row[1..]);
    }
    Ok((pred, routes))
}
fn compare(
    stem: &str,
    labels: &[u8],
    pred: &BTreeMap<&str, Vec<u8>>,
    a: &str,
    b: &str,
) -> Result<usize> {
    let r = Review::examine(labels, &pred[a], &pred[b])?;
    println!("panel={stem} from={a} to={b} n={} correct={} gains={} losses={} changes={} retained={} matrix={:?}",
        labels.len(),r.correct,r.gains,r.losses,r.changed,r.check_retention().is_ok(),r.matrix);
    Ok(r.losses)
}
pub(super) fn check(pin: Digest) -> Result<()> {
    let mut hashes = BTreeMap::new();
    for stem in STEMS {
        for arm in ARMS.into_iter().chain(["mask"]) {
            hashes.insert((stem, arm), Digest::of(&read(path(stem, arm), 12 << 20)?));
        }
    }
    let mut losses = [0; 4];
    let mut individual = super::individual::Report::default();
    for stem in STEMS {
        let text = pinned(&format!("{stem}.input"))?;
        let source = Digest::of(text.as_bytes());
        let n = text.lines().count();
        let mut pred = BTreeMap::new();
        let mut lang = Vec::new();
        let mut shadow = Vec::new();
        for arm in ARMS {
            let raw = read(path(stem, arm), 12 << 20)?;
            if Digest::of(&raw) != hashes[&(stem, arm)] {
                return Err("predictions changed".into());
            }
            let (classes, routes) = parsed(&raw, source, pin, n, arm)?;
            let pages = routes.iter().step_by(9).copied().collect::<Vec<_>>();
            if arm == "off" {
                lang = pages;
            } else if !matches!(arm, "blind" | "shuffle") && pages != lang {
                return Err("language routing drift".into());
            }
            if arm == "observe" {
                if pred["pilot"] != classes {
                    return Err("observation changed answers".into());
                }
                shadow = routes;
            } else if matches!(arm, "lexical" | "roles" | "full" | "guarded") && shadow != routes {
                return Err("unequal routes or work".into());
            }
            pred.insert(arm, classes);
        }
        if stem.starts_with("hans-") {
            for classes in pred.values_mut() {
                classes.iter_mut().for_each(|c| *c = (*c).min(1));
            }
        }
        let labels = pinned(&format!("{stem}.gold"))?
            .lines()
            .map(|x| x.parse::<u8>())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        individual.examine(
            stem,
            &labels,
            hashes[&(stem, "full")],
            hashes[&(stem, "mask")],
        )?;
        for arm in [
            "off", "pilot", "lexical", "roles", "full", "guarded", "blind", "shuffle", "64", "512",
            "4096", "12500",
        ] {
            let lost = compare(stem, &labels, &pred, "pilot", arm)?;
            if arm == "full" {
                losses[0] += lost;
            }
            if arm == "guarded" {
                losses[1] += lost;
            }
        }
        let mut history = sml_core::tutor::posit_nli::progressive::Retention::new(&labels)?;
        for phase in ["off", "pilot", "64", "512", "4096", "12500"] {
            history.protect(&pred[phase])?;
        }
        for mode in ["full", "guarded"] {
            let violations = history.violations(&pred[mode])?;
            println!(
                "history={stem} mode={mode} protected={} losses={violations} admitted=false",
                history.protected()
            );
        }
        losses[2] += compare(stem, &labels, &pred, "off", "full")?;
        losses[3] += compare(stem, &labels, &pred, "off", "guarded")?;
        for (a, b) in [
            ("lexical", "roles"),
            ("roles", "full"),
            ("64", "512"),
            ("512", "4096"),
            ("4096", "12500"),
            ("12500", "full"),
        ] {
            compare(stem, &labels, &pred, a, b)?;
        }
    }
    individual.finish()?;
    println!("losses_vs_pilot_full={} losses_vs_pilot_guarded={} losses_vs_off_full={} losses_vs_off_guarded={} qualified=0 promotion=none",
        losses[0],losses[1],losses[2],losses[3]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_wrong_pins_untrained_and_repeated_units() {
        let a = Digest::of(b"corpus");
        let b = Digest::of(b"bank");
        let mut bytes = [
            a.0.as_slice(),
            b.0.as_slice(),
            &[2, 0, 0, 0, 62, 0, 255, 255, 255, 255],
        ]
        .concat();
        assert!(parsed(&bytes, a, b, 1, "64").is_ok());
        assert!(parsed(&bytes, b, a, 1, "64").is_err());
        assert!(parsed(&bytes, a, b, 1, "pilot").is_err());
        for v in [0, 63, 64] {
            bytes[68] = v;
            assert!(parsed(&bytes, a, b, 1, "64").is_err());
        }
        bytes[68] = 62;
        bytes[67] = 255;
        bytes[66] = 255;
        assert!(parsed(&bytes, a, b, 1, "64").is_err());
    }
}
