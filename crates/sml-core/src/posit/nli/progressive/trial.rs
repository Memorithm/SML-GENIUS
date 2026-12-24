//! Private research replay of the eligible votes. The externally pinned receipt
//! is data, never a production admission or an authenticated examiner identity.
use super::{
    qualification::{eligible, Effect, Report},
    Arm, Bank, Decision, Digest, Inference, Result, DENSE_BYTES,
};
use crate::tutor::{g25::UNITS, posit_nli::restore};

const FORMAT: &str = "SML_G25_TRIAL_V1";
const SIZE: usize = UNITS as usize;

impl Report {
    /// Fixed policy for the replay CLI. Do not silently relax a stricter exam.
    pub fn trial_receipt(&self, exclusions: Digest) -> Result<String> {
        use std::fmt::Write;
        let mut out = format!(
            "{FORMAT}\t{}\t{}\t{}\t{}\t{}\n",
            self.bank.to_hex(),
            self.checkpoint.to_hex(),
            self.panels[0].to_hex(),
            self.panels[1].to_hex(),
            exclusions.to_hex(),
        );
        for unit in &self.units {
            let [a, b] = unit.panels;
            if unit.eligible != eligible(unit.panels, 2, 1) {
                return Err("unsupported examination policy");
            }
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                unit.id,
                a.routed,
                a.families,
                a.gains,
                a.losses,
                b.routed,
                b.families,
                b.gains,
                b.losses
            )
            .map_err(|_| "receipt")?;
        }
        mask(&out, self.bank, self.checkpoint)?;
        Ok(out)
    }
}

fn mask(raw: &str, bank: Digest, anchor: Digest) -> Result<Vec<bool>> {
    let mut lines = raw
        .strip_suffix('\n')
        .ok_or("unfinished receipt")?
        .split('\n');
    let mut head = lines.next().ok_or("header")?.split('\t');
    if head.next() != Some(FORMAT) {
        return Err("trial format");
    }
    let mut digest = || {
        head.next()
            .and_then(Digest::from_hex)
            .filter(|x| *x != Digest::ZERO)
            .ok_or("missing identity")
    };
    if digest()? != bank || digest()? != anchor || digest()? == digest()? {
        return Err("wrong generation, anchor or repeated panel");
    }
    digest()?;
    if head.next().is_some() {
        return Err("extra header");
    }
    let mut kept = Vec::with_capacity(SIZE);
    for id in 0..SIZE {
        let mut row = lines.next().ok_or("short population")?.split('\t');
        let mut number = || {
            row.next()
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| *n <= 100_000)
                .ok_or("invalid count")
        };
        if number()? != id {
            return Err("unit order");
        }
        let mut effect = || {
            let e = Effect {
                routed: number()?,
                families: number()?,
                gains: number()?,
                losses: number()?,
            };
            if e.families > e.routed
                || e.gains + e.losses > e.routed
                || (e.gains > 0 && e.families == 0)
            {
                return Err("impossible effect");
            }
            Ok(e)
        };
        let panels = [effect()?, effect()?];
        if row.next().is_some() {
            return Err("extra field");
        }
        kept.push(eligible(panels, 2, 1));
    }
    if lines.next().is_some() {
        return Err("extra unit");
    }
    Ok(kept)
}

/// A read-only replica of the two in-image anchors and the frozen bank.
/// The routing set always stays identical, even if none of its votes is read.
pub struct Trial {
    bank: Bank,
    anchor: Inference,
    kept: Vec<bool>,
}
impl Trial {
    pub fn open(bank: Bank, image: &Inference, receipt: &[u8], pin: Digest) -> Result<Self> {
        if bank.count() != SIZE
            || receipt.len() > 4 << 20
            || pin == Digest::ZERO
            || Digest::of(receipt) != pin
        {
            return Err("incomplete or unpinned trial");
        }
        // Recreate the actual model bytes instead of trusting a declared anchor.
        let mut bytes = image.reference.to_vec();
        for expert in &image.candidates.as_ref().ok_or("missing anchor")?.0 {
            bytes.extend(
                expert
                    .checkpoint(DENSE_BYTES)
                    .map_err(|_| "anchor encoding")?,
            );
        }
        let checkpoint = Digest::of(&bytes);
        let kept = mask(
            std::str::from_utf8(receipt).map_err(|_| "trial encoding")?,
            bank.pin,
            checkpoint,
        )?;
        Ok(Self {
            bank,
            anchor: restore(&bytes, checkpoint)?,
            kept,
        })
    }
    pub fn count(&self) -> usize {
        self.kept.iter().filter(|&&v| v).count()
    }
    /// Return the decision and the number of eligible routed members. A vote
    /// that leaves the class unchanged is different from an empty route.
    pub fn predict(&self, p: &str, h: &str, apply: bool) -> Result<(Decision, usize)> {
        let arm = if apply { Arm::Full } else { Arm::Observe };
        let d = self
            .anchor
            .predict_masked(p, h, &self.bank, SIZE, arm, Some(&self.kept))?;
        let n = d.units.iter().filter(|id| self.kept[id.0 as usize]).count();
        Ok((d, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::nli::progressive::qualification::Unit;
    fn report() -> Report {
        let good = Effect {
            routed: 3,
            families: 2,
            gains: 1,
            losses: 0,
        };
        let mut units: Vec<_> = (0..UNITS)
            .map(|id| Unit {
                id,
                panels: [Effect::default(); 2],
                eligible: false,
            })
            .collect();
        for i in [0, SIZE - 1] {
            units[i].panels = [good; 2];
            units[i].eligible = true;
        }
        units[1].panels = [good, Effect { losses: 1, ..good }];
        Report {
            bank: Digest::of(b"b"),
            checkpoint: Digest::of(b"c"),
            panels: [Digest::of(b"0"), Digest::of(b"1")],
            units,
            global_gains: [0; 2],
            global_losses: [0; 2],
            languages: Default::default(),
        }
    }
    #[test]
    fn trial_recomputes_each_admission_and_binds_the_generation() {
        let mut r = report();
        let ex = Digest::of(b"ex");
        let text = r.trial_receipt(ex).unwrap();
        let kept = mask(&text, r.bank, r.checkpoint).unwrap();
        assert_eq!(kept.len(), SIZE);
        assert!(kept[0] && kept[SIZE - 1] && !kept[1]);
        assert_eq!(kept.iter().filter(|&&v| v).count(), 2);
        assert!(mask(&text, ex, r.checkpoint).is_err());
        assert!(mask(&text, r.bank, ex).is_err());
        assert!(mask(text.trim_end(), r.bank, r.checkpoint).is_err());
        assert!(mask(&(text.clone() + "1\n"), r.bank, r.checkpoint).is_err());
        r.units[1].eligible = true;
        assert!(r.trial_receipt(ex).is_err());
        r.units[1].eligible = false;
        r.units[1].panels[1].routed = 0;
        assert!(r.trial_receipt(ex).is_err());
    }
    #[test]
    fn trial_rejects_repeated_panels_and_short_or_permuted_records() {
        let mut r = report();
        let ex = Digest::of(b"ex");
        assert!(r.trial_receipt(Digest::ZERO).is_err());
        r.units.swap(8, 9);
        assert!(r.trial_receipt(ex).is_err());
        r.units.swap(8, 9);
        r.units.pop();
        assert!(r.trial_receipt(ex).is_err());
        let mut r = report();
        r.panels[0] = r.panels[1];
        assert!(r.trial_receipt(ex).is_err());
    }
}
