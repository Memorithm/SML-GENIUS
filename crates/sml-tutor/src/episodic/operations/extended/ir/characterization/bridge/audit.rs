//! Value necessity with the document and its validated relations held fixed.
//! No product is evaluated and no certificate authorizes a call to execute.
use super::{raw, witness, Mode, Model, Plan, Refusal};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Strict,
    /// Only a missing lexical role outside the proven path may be isolated.
    /// All structural, numeric, cycle and role-conflict checks still apply.
    Isolate,
}

#[derive(Debug, Serialize)]
pub struct Audit {
    pub schema: &'static str,
    pub policy: Policy,
    pub plan: Plan,
    pub certificate: Option<Certificate>,
    pub refusal: Option<Refusal>,
}

/// All indices refer to plan.mentions, including the conditional source.
#[derive(Debug, Serialize, Eq, PartialEq)]
pub struct Certificate {
    /// Structural dependencies in flow order, before fixing any values.
    pub path: Vec<usize>,
    /// Mentions with no edge to the requested quantity.
    pub outside: Vec<usize>,
    /// Structurally checked facts without a trained predicate vote.
    pub isolated: Vec<usize>,
    /// Every minimal set of observed *values* determining the product.
    /// Each set is in mention order. Their union need not be indispensable.
    pub minimal_supports: Vec<Vec<usize>>,
    /// Intersection of the minimal supports. Empty can be a valid result.
    pub indispensable: Vec<usize>,
}

impl Model {
    /// Conditional on the fixed homogeneous product model, independent
    /// nonnegative integer slots and a complete source check. Does not
    /// certify hardware feasibility or permit deletion of statements.
    pub fn audit(&self, q: &str, p: &str, mode: Mode, policy: Policy) -> Audit {
        let plan = self.select(q, p, mode);
        let (certificate, refusal) = match self.certify(q, p, &plan, policy) {
            Ok(c) => (Some(c), None),
            Err(e) => (None, Some(e)),
        };
        Audit {
            schema: "sml.astra.necessity.product.v1",
            policy,
            plan,
            certificate,
            refusal,
        }
    }

    fn certify(
        &self,
        q: &str,
        p: &str,
        plan: &Plan,
        policy: Policy,
    ) -> Result<Certificate, Refusal> {
        let fallback = (policy == Policy::Isolate).then_some(self);
        let (path, isolated) = witness::checked_path(q, p, plan, fallback)?;
        let mut outside = Vec::new();
        let mut minimal_supports = Vec::new();
        for (i, m) in plan.mentions.iter().enumerate() {
            if !path.contains(&i) {
                outside.push(i);
            } else if raw(m.number, q, p)? == "0" {
                // A fixed zero suffices even if all other values are hidden.
                minimal_supports.push(vec![i]);
            }
        }
        // Without any fixed zero, omitting a factor allows completions with
        // different results (fill all holes with 1, then one with 0).
        if minimal_supports.is_empty() {
            minimal_supports.push(plan.needed.clone());
        }
        let indispensable = if minimal_supports.len() == 1 {
            minimal_supports[0].clone()
        } else {
            // Multiple singleton zero supports have empty intersection.
            Vec::new()
        };
        Ok(Certificate {
            path,
            outside,
            isolated,
            minimal_supports,
            indispensable,
        })
    }
}
