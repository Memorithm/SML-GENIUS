//! Bounded, opt-in observations of actions actually executed by SML.
//! No invented narrative, no second inference or unbounded document dump.
use serde::Serialize;

const MAX_STEPS: usize = 96;
const MAX_EVIDENCE: usize = 32;
const MAX_VALUE_BYTES: usize = 256;

#[derive(Debug, Serialize)]
pub struct TraceStep {
    pub stage: &'static str,
    pub decision: &'static str,
    pub operation: Option<&'static str>,
    pub evidence_ids: Vec<usize>,
    pub evidence_count: usize,
    pub evidence_bytes: Option<usize>,
    pub observed_value: Option<String>,
    pub value_truncated: bool,
}
#[derive(Debug, Default, Serialize)]
pub struct ReasoningTrace {
    pub steps: Vec<TraceStep>,
    pub omitted_steps: usize,
}
impl ReasoningTrace {
    /// A step records the branch actually taken. Evidence identifiers are
    /// bounded and never include source-document text or hidden weights.
    pub fn record(
        &mut self,
        stage: &'static str,
        decision: &'static str,
        operation: Option<&'static str>,
        ids: &[usize],
        bytes: Option<usize>,
        value: Option<&str>,
    ) {
        if self.steps.len() >= MAX_STEPS {
            self.omitted_steps = self.omitted_steps.saturating_add(1);
            return;
        }
        let value_truncated = value.is_some_and(|s| s.len() > MAX_VALUE_BYTES);
        let observed_value = value.map(|s| {
            let mut end = s.len().min(MAX_VALUE_BYTES);
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            s[..end].to_owned()
        });
        self.steps.push(TraceStep {
            stage,
            decision,
            operation,
            evidence_ids: ids.iter().copied().take(MAX_EVIDENCE).collect(),
            evidence_count: ids.len(),
            evidence_bytes: bytes,
            observed_value,
            value_truncated,
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_unicode_safe() {
        let mut t = ReasoningTrace::default();
        let ids = (0..100).collect::<Vec<_>>();
        let val = "é😀".repeat(100);
        for _ in 0..100 {
            t.record("test", "observed", None, &ids, Some(500), Some(&val));
        }
        assert_eq!(t.steps.len(), 96);
        assert_eq!(t.omitted_steps, 4);
        assert_eq!(t.steps[0].evidence_count, 100);
        assert_eq!(t.steps[0].evidence_ids.len(), 32);
        assert!(t.steps[0].value_truncated);
        assert!(t.steps[0].observed_value.as_ref().unwrap().len() <= 256);
    }
}
