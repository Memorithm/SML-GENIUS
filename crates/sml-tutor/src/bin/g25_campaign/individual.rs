//! Leave exactly one output out after routing. Labels are only read in review.
//! An effect is conditional on the other selected members. Effects do not add.
use super::{anchor, load, path, pinned, read, review, save, Arm, Digest, Path, Result, STEMS};
use std::fmt::Write;

fn ids(row: &[u8]) -> impl Iterator<Item = u16> + '_ {
    row[2..]
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .take_while(|&v| v != u16::MAX)
}

pub(super) fn mask(dir: &Path, pin: Digest) -> Result<()> {
    let model = anchor()?;
    let bank = load(dir, 25000, pin)?;
    for stem in STEMS {
        let input = pinned(&format!("{stem}.input"))?;
        let full = read(path(stem, "full"), 12 << 20)?;
        review::parsed(
            &full,
            Digest::of(input.as_bytes()),
            pin,
            input.lines().count(),
            "full",
        )?;
        let mut out = Digest::of(&full).0.to_vec();
        let mut count = 0;
        for (pair, row) in input.lines().zip(full[64..].chunks_exact(10)) {
            let (p, h) = pair.split_once('\t').ok_or("pair")?;
            let mut ablated = [255; 4];
            for (slot, unit) in ids(row).enumerate() {
                let d =
                    model.predict_progressive(p, h, &bank, 25000, Arm::Without(u32::from(unit)))?;
                if d.page != u32::from(row[1])
                    || d.units.iter().map(|u| u.0).ne(ids(row).map(u32::from))
                {
                    return Err("changed mask route".into());
                }
                ablated[slot] = d.class;
                count += 1;
            }
            out.extend(ablated);
        }
        save(path(stem, "mask"), &out)?;
        println!(
            "masked={stem} evaluations={count} trace={}",
            Digest::of(&out).to_hex()
        );
    }
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct Effect {
    routed: usize,
    changed: usize,
    gains: usize,
    losses: usize,
}
impl Effect {
    fn record(&mut self, without: u8, with: u8, gold: u8) {
        self.routed += 1;
        self.changed += usize::from(without != with);
        self.gains += usize::from(without != gold && with == gold);
        self.losses += usize::from(without == gold && with != gold);
    }
}
#[derive(Default)]
pub(super) struct Report {
    evidence: Vec<Effect>,
    output: String,
}
fn summarize(name: &str, values: &[Effect]) {
    let count = |f: fn(&Effect) -> bool| values.iter().filter(|v| f(v)).count();
    println!("effects={name} routed={} changed={} gained={} lost={} gains_without_loss={} never_selected={} certified=0",
        count(|x|x.routed>0), count(|x|x.changed>0), count(|x|x.gains>0),count(|x|x.losses>0),
        count(|x|x.gains>0 && x.losses==0), count(|x|x.routed==0));
}
impl Report {
    pub(super) fn examine(
        &mut self,
        stem: &str,
        labels: &[u8],
        trace: Digest,
        masks: Digest,
    ) -> Result<()> {
        let full = read(path(stem, "full"), 12 << 20)?;
        let masked = read(path(stem, "mask"), 12 << 20)?;
        if Digest::of(&full) != trace
            || Digest::of(&masked) != masks
            || masked.len() != 32 + 4 * labels.len()
            || masked[..32] != trace.0
            || full.len() != 64 + 10 * labels.len()
        {
            return Err("ablation receipt".into());
        }
        let class = |v: u8| {
            if stem.starts_with("hans-") {
                v.min(1)
            } else {
                v
            }
        };
        let mut panel = vec![Effect::default(); 25000];
        if self.evidence.is_empty() {
            self.evidence.resize(25000, Effect::default());
            writeln!(self.output, "panel\tunit\trouted\tchanged\tgains\tlosses")?;
        }
        for ((row, ablated), &gold) in full[64..]
            .chunks_exact(10)
            .zip(masked[32..].chunks_exact(4))
            .zip(labels)
        {
            let n = ids(row).count();
            if ablated[n..].iter().any(|&v| v != 255) || ablated[..n].iter().any(|&v| v > 2) {
                return Err("ablation alignment".into());
            }
            for (unit, &without) in ids(row).zip(ablated) {
                panel[unit as usize].record(class(without), class(row[0]), gold);
                if !stem.starts_with("diag-") && !stem.starts_with("hans-") {
                    self.evidence[unit as usize].record(class(without), class(row[0]), gold);
                }
            }
        }
        summarize(stem, &panel);
        for (id, x) in panel.iter().enumerate().filter(|(_, x)| x.routed > 0) {
            writeln!(
                self.output,
                "{stem}\t{id}\t{}\t{}\t{}\t{}",
                x.routed, x.changed, x.gains, x.losses
            )?;
        }
        Ok(())
    }
    pub(super) fn finish(mut self) -> Result<()> {
        summarize("corpora-excluding-hans-and-diag", &self.evidence);
        for (id, x) in self.evidence.iter().enumerate() {
            writeln!(
                self.output,
                "corpora\t{id}\t{}\t{}\t{}\t{}",
                x.routed, x.changed, x.gains, x.losses
            )?;
        }
        save("individual.tsv", self.output.as_bytes())?;
        println!("individual={}", Digest::of(self.output.as_bytes()).to_hex());
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gains_losses_and_wrong_to_wrong_are_separate() {
        let mut e = Effect::default();
        for (without, with) in [(0, 1), (1, 0), (0, 2), (1, 1)] {
            e.record(without, with, 1);
        }
        assert_eq!((e.routed, e.changed, e.gains, e.losses), (4, 3, 1, 1));
    }
}
