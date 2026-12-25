//! Candidate next-byte language organ. It ranks explicitly requested lexical
//! continuations, never semantic answers, proofs, facts, or citations.
use sml_core::{
    byte_factorization::ByteFactorization,
    next_byte_eval::{NextBytePredictor, Q4AtlasPredictor},
    q4_checkpoint::Q4Checkpoint,
};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const MAX_CONTEXT: usize = 4096;
const MAX_ALTERNATIVE: usize = 256;
const MAX_ALTERNATIVES: usize = 8;
const MAX_ROWS: usize = 1024;
const MAX_SCORED_BYTES: usize = 1 << 20;
const MAX_PARAMETERS: u64 = 50_000_896;

pub(super) struct Expert {
    checkpoint: Q4Checkpoint,
    predictor: Q4AtlasPredictor,
    rows: usize,
    bytes: usize,
}

fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}

impl Expert {
    pub(super) fn open(root: &Path, q4: &str, metrics: &str, manifest: &str) -> Result<Self> {
        if ![q4, metrics, manifest].into_iter().all(pin) {
            return Err("R3 requires three independent canonical pins".into());
        }
        let checkpoint = Q4Checkpoint::open_verified_pinned(root, q4)?;
        if checkpoint.metrics_sha256 != metrics
            || checkpoint.manifest_sha256 != manifest
            || checkpoint.factorization != ByteFactorization::MsbTree
            || checkpoint.config.total_parameters() > MAX_PARAMETERS
        {
            return Err("R3 checkpoint identity, factorization or capacity mismatch".into());
        }
        let predictor = Q4AtlasPredictor::new(
            "r3_language_only",
            checkpoint.open_atlas()?,
            checkpoint.factorization,
        );
        Ok(Self {
            checkpoint,
            predictor,
            rows: 0,
            bytes: 0,
        })
    }

    /// The caller explicitly requests language ranking, not which claim is true.
    /// The returned ordinal is zero based. No candidate becomes evidence.
    pub(super) fn rank(&mut self, body: &str) -> Result<String> {
        let (context, alternatives, bytes) = fields(body)?;
        if self.rows == MAX_ROWS || bytes > MAX_SCORED_BYTES - self.bytes {
            return Err("R3 language budget exhausted".into());
        }
        let scores = scores(&mut self.predictor, context, &alternatives)?;
        let best = winner(&scores).ok_or("empty R3 score list")?;
        self.rows += 1;
        self.bytes += bytes;
        Ok(format!(
            "{best}:{}",
            scores
                .iter()
                .map(|s| format!("{s:.9}"))
                .collect::<Vec<_>>()
                .join(",")
        ))
    }

    /// A terminal receipt is necessary; a partial run is not qualified.
    pub(super) fn finish(self) -> Result<()> {
        let final_checkpoint =
            Q4Checkpoint::open_verified_pinned(&self.checkpoint.root, &self.checkpoint.q4_sha256)?;
        if final_checkpoint != self.checkpoint {
            return Err("R3 checkpoint changed during run".into());
        }
        eprintln!(
            "R3_LANGUAGE_ONLY_COMPLETE rows={} scored_bytes={} page_loads={} model_mutated=false",
            self.rows,
            self.bytes,
            self.predictor.page_loads(),
        );
        Ok(())
    }
}

fn fields(body: &str) -> Result<(&str, Vec<&str>, usize)> {
    let mut parts = body.split('\t');
    let context = parts.next().ok_or("missing R3 context")?;
    let alternatives: Vec<_> = parts.take(MAX_ALTERNATIVES + 1).collect();
    if !(2..=MAX_CONTEXT).contains(&context.len())
        || context.chars().any(char::is_control)
        || !(2..=MAX_ALTERNATIVES).contains(&alternatives.len())
        || alternatives.iter().any(|value| {
            value.trim().is_empty()
                || value.len() > MAX_ALTERNATIVE
                || value.chars().any(char::is_control)
        })
    {
        return Err("R3 malformed or oversized lexical alternatives".into());
    }
    let bytes = alternatives.iter().map(|s| s.len()).sum();
    Ok((context, alternatives, bytes))
}

fn scores(
    predictor: &mut impl NextBytePredictor,
    context: &str,
    alternatives: &[&str],
) -> Result<Vec<f64>> {
    let mut output = Vec::with_capacity(alternatives.len());
    for candidate in alternatives {
        predictor.begin_document()?;
        let mut history = context.as_bytes().to_vec();
        let mut loss = 0.0;
        for byte in candidate.bytes() {
            let lp = predictor.log2_probability(&history, byte)?;
            if !lp.is_finite() || lp > 0.0 {
                return Err("invalid R3 probability".into());
            }
            loss -= lp;
            history.push(byte);
        }
        output.push(loss / candidate.len() as f64);
    }
    Ok(output)
}

fn winner(values: &[f64]) -> Option<usize> {
    let mut best = None::<(usize, f64)>;
    for (i, &v) in values.iter().enumerate() {
        if best.is_none_or(|(_, x)| v < x) {
            best = Some((i, v));
        }
    }
    best.map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::next_byte_eval::{NextBytePredictor, Result as EvalResult};

    #[derive(Default)]
    struct Oracle {
        starts: usize,
    }

    impl NextBytePredictor for Oracle {
        fn arm(&self) -> &str {
            "synthetic_oracle"
        }
        fn begin_document(&mut self) -> EvalResult<()> {
            self.starts += 1;
            Ok(())
        }
        fn log2_probability(&mut self, history: &[u8], next: u8) -> EvalResult<f64> {
            // Fixed independently specified costs sensitive to the last byte.
            Ok(if history.last() == Some(&b'a') && next == b'b' {
                -1.0
            } else {
                -3.0
            })
        }
        fn top1(&mut self, _: &[u8]) -> EvalResult<u8> {
            unreachable!("ranking never invokes top1")
        }
    }

    #[test]
    fn lexical_scores_are_normalized_and_reset_per_alternative() {
        let mut oracle = Oracle::default();
        let result = scores(&mut oracle, "aa", &["b", "ab", "aa"]).unwrap();
        assert_eq!(result, [1.0, 2.0, 3.0]);
        assert_eq!(oracle.starts, 3);
        assert_eq!(winner(&result), Some(0));
        assert_eq!(winner(&[1., 1., 2.]), Some(0));
    }

    #[test]
    fn malformed_inputs_are_rejected_before_scoring() {
        assert!(fields("a\tb\tc").is_err());
        assert!(fields("ab\t\txyz").is_err());
        assert!(fields("ab\txyz").is_err());
        assert!(fields("ab\txyz\t\u{7f}").is_err());
        assert!(fields(&format!("ab\t{}\txyz", "z".repeat(257))).is_err());
        assert!(fields(&format!("ab{}", "\tx".repeat(9))).is_err());
        assert_eq!(fields("ab\té\txy").unwrap().2, 4);
        assert!(!pin(&"0".repeat(64)));
        assert!(!pin(&"A".repeat(64)));
    }
}
