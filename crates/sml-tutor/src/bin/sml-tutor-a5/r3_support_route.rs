//! Optional ordinary Q/R/N support gate. This module has no API to return
//! a factual answer or a class: only Keep/Veto. Unknown and typed refusals
//! are never passed to a lexical model.
use sml_core::{
    r3_context_residual::{FrozenR3Prior, MsbPrior},
    r3_support::{admits, Case, DecisionSignal, Model, Receipt, MAX_MODEL_BYTES},
    tutor::hash::Digest,
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) use sml_core::r3_support::{Decision, Language};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Active,
    Shadow,
    Control,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Shadow => "shadow",
            Self::Control => "control_shadow",
        }
    }
}

/// A diagnostic episodic-only image identity is never eligible for active veto.
pub(super) fn probe_image() -> String {
    Digest::of(b"SML_R3_SUPPORT_EPISODIC_PROBE_ONLY_V1").to_hex()
}

struct Pinned {
    path: PathBuf,
    digest: String,
    max: usize,
}
impl Pinned {
    fn read(path: PathBuf, expected: String, max: usize) -> Result<(Self, Vec<u8>)> {
        if Digest::from_hex(&expected).is_none()
            || expected.bytes().all(|b| b == b'0')
            || !expected
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid support pin".into());
        }
        let pin = Self {
            path,
            digest: expected,
            max,
        };
        let b = pin.bytes()?;
        Ok((pin, b))
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        let metadata = self.path.symlink_metadata()?;
        if !metadata.file_type().is_file() || metadata.len() > self.max as u64 {
            return Err("support regular file/bounds".into());
        }
        let file = File::open(&self.path)?;
        if !file.metadata()?.is_file() {
            return Err("support regular file required".into());
        }
        let mut b = Vec::new();
        file.take(self.max as u64 + 1).read_to_end(&mut b)?;
        if b.len() > self.max || Digest::of(&b).to_hex() != self.digest {
            return Err("support artifact digest/bounds".into());
        }
        Ok(b)
    }
}

pub(super) fn language(q: &str) -> Language {
    if sml_tutor::episodic::text::french(q) {
        Language::Fr
    } else {
        Language::En
    }
}
pub(super) fn class(n: u8) -> Option<Decision> {
    match n {
        0 => Some(Decision::Follows),
        1 => Some(Decision::Open),
        2 => Some(Decision::Contradicts),
        _ => None,
    }
}
pub(super) fn abstain(q: &str, nli: bool) -> &'static str {
    if nli {
        "-"
    } else if language(q) == Language::Fr {
        "Je ne sais pas."
    } else {
        "I don't know."
    }
}

/// Parse only a complete trailing sequence of unique, decimal citation
/// identifiers. No free-form extraction or invented evidence.
pub(super) fn cited_suffix(mut text: &str) -> Option<(&str, Vec<u64>)> {
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    while text.ends_with(']') {
        let at = text.rfind(" [#")?;
        let digits = text.get(at + 3..text.len() - 1)?;
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || (digits.len() > 1 && digits.starts_with('0'))
        {
            return None;
        }
        let id = digits.parse().ok()?;
        if !seen.insert(id) {
            return None;
        }
        ids.push(id);
        text = &text[..at];
    }
    if ids.is_empty() || text.trim().is_empty() || text.contains("[#") {
        return None;
    }
    ids.reverse();
    Some((text, ids))
}
#[derive(Default)]
struct Accounting {
    rows: u64,
    scored: u64,
    model_unscored: u64,
    bypass: u64,
    raw_veto: u64,
    admitted_veto: u64,
    applied_veto: u64,
    scored_bytes: u64,
    feature_ns: u128,
    parent_head_calls: u64,
}
struct CountedPrior<'a> {
    parent: &'a mut FrozenR3Prior,
    calls: &'a mut u64,
}
impl MsbPrior for CountedPrior<'_> {
    fn p1(&mut self, a: u8, b: u8, head: usize) -> sml_core::r3_context_residual::Result<f64> {
        let p = self.parent.p1(a, b, head)?;
        *self.calls = self
            .calls
            .checked_add(1)
            .ok_or("support parent head accounting")?;
        Ok(p)
    }
}
pub(super) struct Session {
    mode: Mode,
    model: Model,
    receipt: Receipt,
    prior: FrozenR3Prior,
    model_pin: Pinned,
    receipt_pin: Pinned,
    count: Accounting,
}
impl Session {
    pub(super) fn open(
        mode: Mode,
        args: &[OsString],
        image: &OsString,
        lessons: &OsString,
    ) -> Result<Self> {
        let [root, q4, metrics, manifest, model, model_pin, receipt, receipt_pin] = args else {
            return Err(
                "expected ROOT Q4 METRICS MANIFEST MODEL MODEL_PIN RECEIPT RECEIPT_PIN".into(),
            );
        };
        let s = |x: &OsString| -> Result<String> {
            Ok(x.to_str().ok_or("support pin encoding")?.to_owned())
        };
        let prior = FrozenR3Prior::open(Path::new(root), &s(q4)?, &s(metrics)?, &s(manifest)?)?;
        let (model_pin, model_bytes) = Pinned::read(model.into(), s(model_pin)?, MAX_MODEL_BYTES)?;
        let model = Model::decode(&model_bytes)?;
        let (receipt_pin, receipt_bytes) = Pinned::read(receipt.into(), s(receipt_pin)?, 4096)?;
        let receipt = Receipt::decode(&receipt_bytes)?;
        let matches_mode = if mode == Mode::Control {
            !model.parent_features
                && receipt.control == model_pin.digest
                && receipt.binding == model.binding
        } else {
            receipt.binds(&model, &model_pin.digest)
        };
        if !matches_mode
            || model.binding.image != s(image)?
            || model.binding.lessons != s(lessons)?
            || model.binding.prior != prior.binding()
            || (mode == Mode::Active && (receipt.mask == 0 || model.binding.image == probe_image()))
        {
            return Err("support reader/parent/control/qualification mismatch".into());
        }
        Ok(Self {
            mode,
            model,
            receipt,
            prior,
            model_pin,
            receipt_pin,
            count: Accounting::default(),
        })
    }

    pub(super) fn probe_only(&self) -> bool {
        self.model.binding.image == probe_image()
    }
    pub(super) fn rows(&self) -> u64 {
        self.count.rows
    }

    /// Keep a typed, existing abstention or unavailable evidence unchanged.
    /// Exactly one status per ordinary Q/R/N row, including bypasses.
    pub(super) fn bypass(&mut self, reason: &'static str) -> Result<()> {
        self.count.rows = self
            .count
            .rows
            .checked_add(1)
            .ok_or("support row accounting")?;
        self.count.bypass = self
            .count
            .bypass
            .checked_add(1)
            .ok_or("support bypass accounting")?;
        eprintln!(
            "R3_SUPPORT_ROW\t{}\tbypass\t{reason}\t0\t0",
            self.count.rows
        );
        Ok(())
    }

    /// Call only after the actual A26 decision has passed its authoritative
    /// gates; the supplied evidence must be the exact compared/cited strings,
    /// never extra ranked pages or partial observations.
    pub(super) fn review(
        &mut self,
        language: Language,
        decision: Decision,
        q: &str,
        answer: &str,
        evidence: &[&str],
    ) -> Result<bool> {
        if evidence.is_empty() || evidence.iter().any(|s| s.trim().is_empty()) {
            self.bypass("uncited")?;
            return Ok(false);
        }
        let bytes = evidence.iter().try_fold(0usize, |n, s| {
            n.checked_add(s.len()).ok_or("support evidence size")
        })?;
        let case_bytes = q
            .len()
            .checked_add(answer.len())
            .and_then(|n| n.checked_add(bytes))
            .ok_or("support case size")?;
        if case_bytes > self.model.limits.case_bytes {
            // Complete admitted evidence is never truncated to fit this organ.
            // Retain the checked reader output and record the coverage gap.
            self.bypass("complete_evidence_over_support_envelope")?;
            return Ok(false);
        }
        if !self.model.trained_lane(language, decision) {
            self.bypass("untrained_support_lane")?;
            return Ok(false);
        }
        let case = Case {
            language,
            decision,
            query: q,
            answer,
            evidence,
        };
        let start = Instant::now();
        let signal = if self.mode == Mode::Control {
            self.model.signal(case, None)?
        } else {
            let mut counted = CountedPrior {
                parent: &mut self.prior,
                calls: &mut self.count.parent_head_calls,
            };
            self.model.signal(case, Some(&mut counted))?
        };
        let ns = start.elapsed().as_nanos();
        self.count.rows = self
            .count
            .rows
            .checked_add(1)
            .ok_or("support row accounting")?;
        self.count.feature_ns = self
            .count
            .feature_ns
            .checked_add(ns)
            .ok_or("support feature time accounting")?;
        // Bytes supplied to the scoring call, including an unscored outcome,
        // are accounted separately from effect counts.
        self.count.scored_bytes = self
            .count
            .scored_bytes
            .checked_add(case_bytes as u64)
            .ok_or("support byte accounting")?;
        if signal == DecisionSignal::Unscored {
            self.count.model_unscored += 1;
        } else {
            self.count.scored += 1;
        }
        let admitted = admits(self.receipt.mask, language, decision, signal);
        let veto = self.mode == Mode::Active && admitted;
        self.count.raw_veto += u64::from(signal == DecisionSignal::Veto);
        self.count.admitted_veto += u64::from(admitted);
        self.count.applied_veto += u64::from(veto);
        eprintln!(
            "R3_SUPPORT_ROW\t{}\t{:?}\t{}:{}\t{case_bytes}\t{ns}",
            self.count.rows,
            signal,
            u8::from(admitted),
            u8::from(veto)
        );
        Ok(veto)
    }

    pub(super) fn finish(self) -> Result<()> {
        self.prior.verify_unchanged()?;
        self.model_pin.bytes()?;
        self.receipt_pin.bytes()?;
        let probe_only = self.probe_only();
        let c = self.count;
        if c.scored + c.model_unscored + c.bypass != c.rows
            || c.raw_veto > c.scored
            || c.admitted_veto > c.raw_veto
            || c.applied_veto > c.admitted_veto
            || (self.mode != Mode::Active && c.applied_veto != 0)
            || (self.mode == Mode::Control && c.parent_head_calls != 0)
        {
            return Err("support accounting".into());
        }
        eprintln!("R3_SUPPORT_COMPLETE mode={} rows={} scored={} model_unscored={} bypass={} raw_veto={} admitted_veto={} applied_veto={} scored_bytes={} feature_ns={} parent_head_calls={} page_loads={} probe_only={} model_mutated=false",
            self.mode.name(), c.rows, c.scored, c.model_unscored, c.bypass,
            c.raw_veto, c.admitted_veto, c.applied_veto, c.scored_bytes, c.feature_ns,
            c.parent_head_calls, self.prior.page_loads(), probe_only);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_cited_suffix_is_exposed() {
        assert_eq!(
            cited_suffix("Valve blue [#7] [#2]"),
            Some(("Valve blue", vec![7, 2]))
        );
        assert!(cited_suffix("Valve blue [#07]").is_none());
        assert!(cited_suffix("Valve blue [#7] [#7]").is_none());
        assert!(cited_suffix("Valve [#1] blue [#7]").is_none());
        assert!(cited_suffix("Valve blue").is_none());
        assert!(cited_suffix(" [#7]").is_none());
    }
}
