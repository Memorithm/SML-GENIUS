//! Same Q/R path as the selected reader. Only N (inference) goes through
//! the paired A26 + eligible vote experiment, with the original CCOS budget.
use super::*;
use sml_core::{
    posit::nli::progressive::{trial::Trial, Bank},
    tutor::posit_nli::progressive::STAGES,
};
fn pin(s: &OsString) -> Result<Digest> {
    Digest::from_hex(s.to_str().ok_or("identity")?)
        .filter(|d| *d != Digest::ZERO)
        .ok_or("identity".into())
}
fn read(path: &Path, cap: usize) -> Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err("regular input".into());
    }
    let mut b = Vec::new();
    File::open(path)?.take(cap as u64 + 1).read_to_end(&mut b)?;
    if b.is_empty() || b.len() > cap {
        return Err("trial input bounds".into());
    }
    Ok(b)
}
pub(super) struct Replay {
    trial: Trial,
    apply: bool,
    rows: usize,
    empty: usize,
    no_vote: usize,
}
impl Replay {
    pub(super) fn predict(&mut self, p: &str, h: &str) -> Result<u8> {
        let (d, eligible) = self.trial.predict(p, h, self.apply)?;
        self.rows += 1;
        self.empty += usize::from(d.units.is_empty());
        self.no_vote += usize::from(eligible == 0);
        Ok(d.class)
    }
}
pub(super) fn run(args: &[OsString]) -> Result<()> {
    let [path, model_pin, lessons, lesson_pin, dir, bank_pin, receipt, receipt_pin, arm, input] =
        args
    else {
        return Err(
            "--g25-read IMAGE PIN LESSONS|- PIN|- PACKS PIN RECEIPT PIN observe|eligible JOURNAL"
                .into(),
        );
    };
    let apply = match arm.to_str() {
        Some("eligible") => true,
        Some("observe") => false,
        _ => return Err("trial mode".into()),
    };
    let engine = if lessons == "-" && lesson_pin == "-" {
        None
    } else {
        Some(Engine::open(lessons.as_ref(), pin(lesson_pin)?)?)
    };
    let mut profile = facets::Profile::new("epa", 2, BUDGET)?;
    (profile.chronology, profile.preserve) = (true, true);
    let mut model = load(path, model_pin, Some(profile))?;
    let packs = STAGES
        .iter()
        .map(|n| read(&Path::new(dir).join(format!("{n}.g25")), 48 << 20))
        .collect::<Result<Vec<_>>>()?;
    let bank = Bank::restore(&packs, pin(bank_pin)?)?;
    drop(packs);
    let trial = Trial::open(
        bank,
        &model.image.experts,
        &read(receipt.as_ref(), 4 << 20)?,
        pin(receipt_pin)?,
    )?;
    model.replay = Some(Replay {
        trial,
        apply,
        rows: 0,
        empty: 0,
        no_vote: 0,
    });
    stream(Some(model), engine.as_ref(), Arm::Integrated, input, false)
}
pub(super) fn summary(replay: &Replay) {
    eprintln!(
        "trial_rows={} eligible={} empty_routes={} no_eligible_vote={} applied={} promotion=none",
        replay.rows,
        replay.trial.count(),
        replay.empty,
        replay.no_vote,
        replay.apply
    );
}
