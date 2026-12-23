//! AL4 tool invention pilot. A learner may propose a finite arithmetic
//! program. Only the trusted host qualifies it and enables an exact, task-
//! scoped instance. No generated native code, external effect or capability.
use crate::tutor::{
    agentic_tools::{Broker, Operation, Permit, Proposal, Request, Scope, Value},
    hash::{Canonical, Digest},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operand {
    Input(usize),
    Prior(usize),
    Constant(i64),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    pub op: Operation,
    pub a: Operand,
    pub b: Operand,
}
#[derive(Clone, Debug)]
pub struct Draft {
    pub inputs: usize,
    pub steps: Vec<Step>,
}
impl Draft {
    pub fn pin(&self) -> Digest {
        let mut c = Canonical::new("SML_AL4_ARITHMETIC_TOOL_V1");
        c.u64(self.inputs as u64).u64(self.steps.len() as u64);
        for s in &self.steps {
            c.u64(match s.op {
                Operation::Add => 0,
                Operation::Subtract => 1,
                Operation::Multiply => 2,
                Operation::Divide => 3,
            });
            for o in [s.a, s.b] {
                match o {
                    Operand::Input(i) => {
                        c.u64(0).u64(i as u64);
                    }
                    Operand::Prior(i) => {
                        c.u64(1).u64(i as u64);
                    }
                    Operand::Constant(i) => {
                        c.u64(2).bytes(&i.to_le_bytes());
                    }
                }
            }
        }
        c.finish()
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !(1..=16).contains(&self.inputs) || !(1..=32).contains(&self.steps.len()) {
            return Err("invalid tool shape");
        }
        for (i, s) in self.steps.iter().enumerate() {
            for o in [s.a, s.b] {
                match o {
                    Operand::Input(n) if n >= self.inputs => return Err("bad input"),
                    Operand::Prior(n) if n >= i => return Err("forward dependency"),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn run(&self, scope: Scope, input: &[i64]) -> Result<Option<i64>, &'static str> {
        if input.len() != self.inputs {
            return Err("wrong input width");
        }
        let mut broker = Broker::new(
            scope,
            true,
            None,
            self.steps.len() as u32,
            8 * self.steps.len(),
        )
        .map_err(|_| "invalid tool scope")?;
        let mut prior = Vec::with_capacity(self.steps.len());
        for (i, s) in self.steps.iter().enumerate() {
            let resolve = |o| match o {
                Operand::Input(n) => input[n],
                Operand::Prior(n) => prior[n],
                Operand::Constant(x) => x,
            };
            let p = Proposal {
                scope,
                sequence: i as u32,
                request: Request::Calculate {
                    op: s.op,
                    a: resolve(s.a),
                    b: resolve(s.b),
                },
            };
            // Only the trusted wrapper can generate this restricted permit.
            // Neither model-produced text nor a general external action is accepted.
            let r = broker
                .execute(
                    p,
                    &Permit {
                        exact_proposal: p.id(),
                    },
                )
                .map_err(|_| "broker refusal")?;
            match r.value {
                Value::Integer(n) => prior.push(n),
                Value::InvalidArithmetic => return Ok(None),
                _ => return Err("unexpected calculator receipt"),
            }
        }
        Ok(prior.last().copied())
    }
}

#[derive(Clone, Debug)]
pub struct Example<'a> {
    pub inputs: &'a [i64],
    pub expected: Option<i64>,
}
pub fn suite_pin(examples: &[Example<'_>]) -> Digest {
    let mut c = Canonical::new("SML_AL4_TOOL_EXAM_V1");
    c.u64(examples.len() as u64);
    for e in examples {
        c.u64(e.inputs.len() as u64);
        for n in e.inputs {
            c.bytes(&n.to_le_bytes());
        }
        match e.expected {
            Some(n) => {
                c.u64(1).bytes(&n.to_le_bytes());
            }
            None => {
                c.u64(0);
            }
        }
    }
    c.finish()
}

pub struct Examiner {
    scope: Scope,
    suite: Digest,
    remaining_invocations: u32,
    attempted: bool,
}
impl Examiner {
    /// Created from an independent admission by the host. A fresh examiner
    /// after restart must not reuse a consumed suite. Persist admission and
    /// consumption in the supervisor, never inside learner-writable storage.
    pub fn new(scope: Scope, suite: Digest, invocations: u32) -> Result<Self, &'static str> {
        if [scope.task, scope.checkpoint, scope.protocol, suite].contains(&Digest::ZERO)
            || !(1..=128).contains(&invocations)
        {
            return Err("invalid examiner");
        }
        Ok(Self {
            scope,
            suite,
            remaining_invocations: invocations,
            attempted: false,
        })
    }
    pub fn qualify(
        &mut self,
        draft: Draft,
        expected_draft: Digest,
        cases: &[Example<'_>],
    ) -> Result<Qualified, &'static str> {
        if self.attempted || !(3..=128).contains(&cases.len()) || expected_draft == Digest::ZERO {
            return Err("invalid tool examination");
        }
        draft.validate()?;
        if cases.iter().any(|e| e.inputs.len() != draft.inputs) {
            return Err("wrong examination input width");
        }
        if draft.pin() != expected_draft || suite_pin(cases) != self.suite {
            return Err("wrong pin");
        }
        let mut seen = BTreeSet::new();
        if cases
            .iter()
            .any(|e| e.inputs.len() != draft.inputs || !seen.insert(e.inputs))
            || cases.iter().filter(|e| e.expected.is_some()).count() < 2
            || !cases.iter().any(|e| e.expected.is_none())
        {
            return Err("inadequate tool examination");
        }
        self.attempted = true;
        for e in cases {
            if draft.run(self.scope, e.inputs)? != e.expected {
                return Err("tool examination failed");
            }
        }
        Ok(Qualified {
            scope: self.scope,
            draft,
            remaining: self.remaining_invocations,
        })
    }
}

pub struct Qualified {
    scope: Scope,
    draft: Draft,
    remaining: u32,
}
impl Qualified {
    pub fn invoke(&mut self, scope: Scope, input: &[i64]) -> Result<Option<i64>, &'static str> {
        if scope != self.scope || self.remaining == 0 {
            return Err("wrong scope or exhausted");
        }
        self.remaining -= 1;
        self.draft.run(scope, input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scope() -> Scope {
        Scope {
            task: Digest::of(b"mission"),
            checkpoint: Digest::of(b"model"),
            protocol: Digest::of(b"tool-v1"),
        }
    }
    fn draft() -> Draft {
        // Proposed industrial metric: floor((good * 100) / total).
        Draft {
            inputs: 2,
            steps: vec![
                Step {
                    op: Operation::Multiply,
                    a: Operand::Input(0),
                    b: Operand::Constant(100),
                },
                Step {
                    op: Operation::Divide,
                    a: Operand::Prior(0),
                    b: Operand::Input(1),
                },
            ],
        }
    }
    fn examples() -> [Example<'static>; 4] {
        [
            Example {
                inputs: &[8, 10],
                expected: Some(80),
            },
            Example {
                inputs: &[7, 9],
                expected: Some(77),
            },
            Example {
                inputs: &[1, 0],
                expected: None,
            },
            Example {
                inputs: &[i64::MAX, 1],
                expected: None,
            },
        ]
    }
    #[test]
    fn fabricate_test_and_reuse_a_real_composed_native_tool() {
        let d = draft();
        let s = examples();
        let mut e = Examiner::new(scope(), suite_pin(&s), 2).unwrap();
        let mut tool = e.qualify(d.clone(), d.pin(), &s).unwrap();
        assert_eq!(tool.invoke(scope(), &[9, 20]).unwrap(), Some(45));
        assert_eq!(tool.invoke(scope(), &[7, 0]).unwrap(), None);
        assert!(tool.invoke(scope(), &[2, 4]).is_err());
        assert!(e.qualify(d.clone(), d.pin(), &s).is_err());
    }
    #[test]
    fn reject_cyclic_or_forward_references_and_wrong_answer() {
        let mut d = draft();
        let s = examples();
        let mut e = Examiner::new(scope(), suite_pin(&s), 2).unwrap();
        d.steps[0].a = Operand::Prior(1);
        assert!(e.qualify(d.clone(), d.pin(), &s).is_err());
        let mut d = draft();
        d.steps[0].op = Operation::Add;
        assert!(e.qualify(d.clone(), d.pin(), &s).is_err());
        let d = draft();
        assert!(e.qualify(d.clone(), d.pin(), &s).is_err());
    }
    #[test]
    fn refuse_wrong_scope_and_unpinned_suite() {
        let d = draft();
        let mut s = examples();
        let mut e = Examiner::new(scope(), suite_pin(&s), 1).unwrap();
        s[0].expected = Some(81);
        assert!(e.qualify(d.clone(), d.pin(), &s).is_err());
        let s = examples();
        let mut tool = e.qualify(d.clone(), d.pin(), &s).unwrap();
        let mut wrong = scope();
        wrong.task = Digest::of(b"other");
        assert!(tool.invoke(wrong, &[7, 9]).is_err());
        assert_eq!(tool.invoke(scope(), &[7, 9]).unwrap(), Some(77));
    }
}
