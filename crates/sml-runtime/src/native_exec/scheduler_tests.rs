use super::*;
use crate::native_exec::{
    run_threaded, serial_reference, Backend, Effect, OpRequest, PlanError, Planner,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn binding(n: u8) -> Binding {
    Binding {
        model: Digest::of(b"model"),
        memory: Digest::of(&[n]),
    }
}

/// One operation: dependency mask, output bytes, scratch bytes, ordered.
#[derive(Clone, Copy, Debug)]
struct Shape {
    deps: u32,
    out: u64,
    scratch: u64,
    ordered: bool,
}

fn shape(deps: u32, out: u64, scratch: u64) -> Shape {
    Shape {
        deps,
        out,
        scratch,
        ordered: false,
    }
}

fn plan(task: u64, b: Binding, shapes: &[Shape]) -> Plan {
    let mut p = Planner::new(Digest::of(&task.to_le_bytes()), b, shapes.len());
    let mut ids = Vec::new();
    for (i, s) in shapes.iter().enumerate() {
        let request = OpRequest {
            operator: OperatorId {
                name: "test",
                revision: Digest::ZERO,
            },
            input: Digest::of(&[i as u8]),
            deps: (0..i)
                .filter(|d| s.deps >> d & 1 == 1)
                .map(|d| ids[d])
                .collect(),
            effect: if s.ordered {
                Effect::Ordered { stream: 0 }
            } else {
                Effect::Pure
            },
            backend: BackendClass::Cpu,
            output: OutputSize::Exact(s.out),
            scratch_bytes: s.scratch,
        };
        ids.push(p.push(request).unwrap());
    }
    p.finish().unwrap()
}

/// Output derived from everything the order carries, so that a missing,
/// swapped or stale input changes the bytes.
struct Mixer {
    failing: Vec<OpId>,
}

impl Mixer {
    fn new(plan: &Plan, mask: u32) -> Self {
        Self {
            failing: (0..plan.len())
                .filter(|i| mask >> i & 1 == 1)
                .filter_map(|i| plan.op_id(i))
                .collect(),
        }
    }
}

fn mix(order: &WorkOrder) -> Vec<u8> {
    let mut all = order.input().0.to_vec();
    all.extend(order.op().0 .0);
    all.extend(order.binding().memory.0);
    for i in order.inputs() {
        all.extend((i.len() as u64).to_le_bytes());
        all.extend(i.iter());
    }
    let seed = Digest::of(&all).0;
    let len = order.output().reserved() as usize;
    seed.iter().copied().cycle().take(len).collect()
}

impl Backend for Mixer {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        if self.failing.contains(&order.op()) {
            return Err(Fault::Operator("injected".into()));
        }
        Ok(mix(order))
    }
}

fn limits(host_bytes: u64, max_in_flight: usize) -> Limits {
    Limits {
        host_bytes,
        max_in_flight,
        max_live_ops: 16,
        max_batch: 16,
        max_bypass: 2,
    }
}

fn scheduler(l: Limits) -> Scheduler {
    Scheduler::new(l, BackendClass::Cpu, binding(0)).unwrap()
}

/// Recomputes every counter from the operations themselves.
fn check(s: &Scheduler) {
    let ops = || {
        let rows = s.plans.values();
        rows.flat_map(|p| p.ops.iter().zip(&p.plan.ops))
    };
    assert!(s.held <= s.limits.host_bytes, "budget exceeded");
    assert!(s.in_flight <= s.limits.max_in_flight);
    assert!(s.live_ops <= s.limits.max_live_ops);
    assert_eq!(s.held, ops().map(|(l, _)| l.held).sum::<u64>());
    assert_eq!(s.live_ops, ops().count());
    let flying = |l: &LiveOp| matches!(l.phase, Phase::Planned | Phase::Submitted);
    assert_eq!(s.in_flight, ops().filter(|(l, _)| flying(l)).count());
    for (l, op) in ops().filter(|(l, _)| flying(l)) {
        assert_eq!(l.held, op.peak_bytes(), "in-flight memory was released");
    }
    // The backend still reads the inputs of a submitted operation, even after
    // their producer has been cancelled.
    for p in s.plans.values() {
        for (live, op) in p.ops.iter().zip(&p.plan.ops) {
            for &d in op.deps.iter().filter(|_| live.phase == Phase::Submitted) {
                let bytes = p.plan.ops[d].output_bytes();
                assert_eq!(p.ops[d].held, bytes, "an input in use was released");
            }
        }
    }
    if s.is_idle() {
        assert_eq!((s.held, s.in_flight, s.live_ops), (0, 0, 0));
    }
}

fn copy(o: &WorkOrder) -> WorkOrder {
    WorkOrder {
        ticket: o.ticket,
        op: o.op,
        binding: o.binding,
        operator: o.operator,
        input: o.input,
        inputs: o.inputs.clone(),
        output: o.output,
    }
}

type Log = BTreeMap<PlanId, Vec<Record>>;

fn log(into: &mut Log, records: Vec<(PlanId, Record)>) {
    for (p, r) in records {
        let list = into.entry(p).or_default();
        assert_eq!(list.len(), r.index, "records out of plan order");
        list.push(r);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interruption {
    None,
    Cancel,
    Advance,
}

/// Visits every completion order of the admitted plans and, if asked, one
/// cancellation or generation change at every point of every order.
struct Explorer<'a> {
    backends: BTreeMap<PlanId, &'a Mixer>,
    expected: BTreeMap<PlanId, Vec<Record>>,
    interruption: Interruption,
    runs: usize,
}

impl Explorer<'_> {
    fn explore(&mut self, mut s: Scheduler, mut flying: Vec<(PlanId, WorkOrder)>, seen: &Log) {
        loop {
            let batch = s.prepare();
            check(&s);
            if batch.is_empty() {
                break;
            }
            for p in batch {
                let key = PlanId(s.locate(p.ticket).unwrap().0);
                flying.push((key, s.submit(p).unwrap()));
                check(&s);
            }
        }
        if flying.is_empty() {
            assert!(s.is_idle(), "live work, nothing in flight");
            assert_eq!(*seen, self.expected);
            self.runs += 1;
            return;
        }
        if self.interruption != Interruption::None {
            self.interrupt(&s, &flying, seen);
        }
        for i in 0..flying.len() {
            let mut rest: Vec<_> = flying.iter().map(|(k, o)| (*k, copy(o))).collect();
            let (key, order) = rest.remove(i);
            let result = self.backends[&key].execute(&order);
            let (mut s, mut seen) = (s.clone(), seen.clone());
            let receipt = order.finish(result);
            log(&mut seen, s.complete(receipt.clone()).unwrap());
            check(&s);
            assert_eq!(s.complete(receipt), Err(CompletionError::AlreadySettled));
            self.explore(s, rest, &seen);
        }
    }

    /// Stops everything here, then drains in both orders.
    fn interrupt(&mut self, s: &Scheduler, flying: &[(PlanId, WorkOrder)], seen: &Log) {
        for reversed in [false, true] {
            let (mut s, mut seen) = (s.clone(), seen.clone());
            let held: u64 = {
                let ops = s.plans.values().flat_map(|p| &p.ops);
                ops.filter(|o| o.phase == Phase::Submitted)
                    .map(|o| o.held)
                    .sum()
            };
            let end = if self.interruption == Interruption::Cancel {
                for p in s.live_plans() {
                    let records = s.cancel(p).unwrap();
                    log(&mut seen, records);
                }
                End::Cancelled
            } else {
                log(&mut seen, s.advance(binding(1)));
                // The old generation comes back: the work stays refused.
                assert!(s.advance(binding(0)).is_empty());
                End::Refused(Refusal::StaleGeneration)
            };
            check(&s);
            assert_eq!(s.in_flight, flying.len());
            assert!(s.held >= held, "memory still in use was released");
            assert!(s.prepare().is_empty());
            let mut orders: Vec<_> = flying.iter().collect();
            if reversed {
                orders.reverse();
            }
            for (_, o) in orders {
                let done = copy(o).finish(Ok(mix(o)));
                log(&mut seen, s.complete(done).unwrap());
                check(&s);
            }
            assert!(s.is_idle());
            for (plan, records) in &seen {
                let expected = &self.expected[plan];
                assert_eq!(records.len(), expected.len(), "lost operation");
                let mut stopped = false;
                for (r, e) in records.iter().zip(expected) {
                    // Everything recorded before the stop is the reference,
                    // and nothing is committed after it.
                    if r.end == end {
                        stopped = true;
                    } else if r != e {
                        assert!(matches!(r.end, End::Refused(_)));
                    }
                    assert!(!(stopped && matches!(r.end, End::Committed { .. })));
                }
            }
            assert_eq!(seen.len(), self.expected.len());
            self.runs += 1;
        }
    }
}

/// Peak of the serial order, computed by listing what is alive at each step.
fn serial_peak(shapes: &[Shape]) -> u64 {
    let n = shapes.len();
    let read_later = |j: usize, i: usize| (i..n).any(|k| shapes[k].deps >> j & 1 == 1);
    (0..n)
        .map(|i| {
            let alive: u64 = (0..i)
                .filter(|&j| read_later(j, i))
                .map(|j| shapes[j].out)
                .sum();
            alive + shapes[i].out + shapes[i].scratch
        })
        .max()
        .unwrap()
}

/// Every graph of `n` operations: `n(n-1)/2` possible dependencies.
fn graphs(n: usize) -> impl Iterator<Item = Vec<u32>> {
    (0..1u32 << (n * (n - 1) / 2)).map(move |mut code| {
        (0..n)
            .map(|i| {
                let deps = code & ((1 << i) - 1);
                code >>= i;
                deps
            })
            .collect()
    })
}

fn explore_all(n: usize, ordered: u32, interruption: Interruption, faults: bool) -> usize {
    const SIZES: [(u64, u64); 4] = [(2, 1), (3, 0), (1, 3), (2, 2)];
    let mut runs = 0;
    for deps in graphs(n) {
        let shapes: Vec<Shape> = (0..n)
            .map(|i| Shape {
                deps: deps[i],
                out: SIZES[i].0,
                scratch: SIZES[i].1,
                ordered: ordered >> i & 1 == 1,
            })
            .collect();
        let p = plan(0, binding(0), &shapes);
        let peak = serial_peak(&shapes);
        let tight = scheduler(limits(peak - 1, 4)).admit(p.clone());
        assert!(matches!(
            tight.unwrap_err().reason,
            AdmissionError::OverBudget { .. }
        ));
        for mask in 0..if faults { 1u32 << n } else { 1 } {
            let backend = Mixer::new(&p, mask);
            let reference = serial_reference(&p, &backend);
            for (bytes, flight) in [(peak, n), (peak + 2, n), (1000, n), (1000, 2)] {
                let mut s = scheduler(limits(bytes, flight));
                let id = s.admit(p.clone()).unwrap();
                let mut e = Explorer {
                    backends: [(id, &backend)].into(),
                    expected: [(id, reference.clone())].into(),
                    interruption,
                    runs: 0,
                };
                e.explore(s, Vec::new(), &Log::new());
                runs += e.runs;
            }
        }
    }
    runs
}

#[test]
fn transitions_are_exactly_those_of_the_roadmap() {
    use Phase::*;
    let all = [
        Requested, Admitted, Planned, Submitted, Completed, Examined, Committed, Refused,
        Cancelled, Failed,
    ];
    let allowed: [(Phase, &[Phase]); 10] = [
        (Requested, &[Admitted, Refused]),
        (Admitted, &[Planned, Refused, Cancelled]),
        (Planned, &[Submitted, Refused, Cancelled]),
        // No shortcut: memory in use is never released early.
        (Submitted, &[Completed]),
        (Completed, &[Examined, Refused, Cancelled, Failed]),
        (Examined, &[Committed, Refused, Cancelled]),
        (Committed, &[]),
        (Refused, &[]),
        (Cancelled, &[]),
        (Failed, &[]),
    ];
    for (from, next) in allowed {
        for to in all {
            assert_eq!(from.can_become(to), next.contains(&to), "{from:?} {to:?}");
        }
        assert_eq!(from.is_terminal(), next.is_empty());
    }
}

#[test]
fn every_small_graph_and_completion_order_equals_the_serial_reference() {
    let mut runs = 0;
    for n in 1..=4 {
        runs += explore_all(n, 0, Interruption::None, true);
    }
    assert!(runs > 10_000, "{runs}");
}

#[test]
fn ordered_steps_follow_commits_in_every_order() {
    // Steps 0, 2 and 3 form one stream, operation 1 is independent of it.
    assert!(explore_all(4, 0b1101, Interruption::None, true) > 1000);
    assert!(explore_all(3, 0b111, Interruption::None, true) > 100);
}

#[test]
fn an_ordered_step_waits_for_the_commit_not_only_for_the_result() {
    let mut shapes = [shape(0, 1, 0); 3];
    (shapes[1].ordered, shapes[2].ordered) = (true, true);
    let mut s = scheduler(limits(100, 4));
    let id = s.admit(plan(0, binding(0), &shapes)).unwrap();
    let mut orders: Vec<_> = submit_all(&mut s);
    assert_eq!(orders.len(), 2, "the second step must wait");
    let first_step = orders.remove(1);
    let out = mix(&first_step);
    assert!(s.complete(first_step.finish(Ok(out))).unwrap().is_empty());
    assert_eq!(s.phase(id, 1), Some(Phase::Examined));
    assert!(s.prepare().is_empty(), "step 1 is not committed yet");
    let zero = orders.remove(0);
    let out = mix(&zero);
    assert_eq!(s.complete(zero.finish(Ok(out))).unwrap().len(), 2);
    assert_eq!(s.prepare().len(), 1);
}

#[test]
fn cancellation_at_every_point_drains_before_releasing() {
    assert!(explore_all(3, 0, Interruption::Cancel, true) > 1000);
    assert!(explore_all(4, 0, Interruption::Cancel, false) > 1000);
}

#[test]
fn a_generation_change_at_every_point_publishes_nothing_stale() {
    assert!(explore_all(3, 0b110, Interruption::Advance, true) > 500);
    assert!(explore_all(4, 0, Interruption::Advance, false) > 1000);
}

#[test]
fn two_interleaved_plans_keep_their_own_references() {
    let mut runs = 0;
    for a in graphs(2) {
        for b in graphs(3) {
            for interruption in [
                Interruption::None,
                Interruption::Cancel,
                Interruption::Advance,
            ] {
                let build = |task, g: &[u32]| {
                    let shapes: Vec<_> = g.iter().map(|&d| shape(d, 2, 1)).collect();
                    (plan(task, binding(0), &shapes), serial_peak(&shapes))
                };
                let ((pa, ka), (pb, kb)) = (build(1, &a), build(2, &b));
                let (ma, mb) = (Mixer::new(&pa, 0b01), Mixer::new(&pb, 0b010));
                for bytes in [ka.max(kb), ka + kb, 1000] {
                    let mut s = scheduler(limits(bytes, 5));
                    let ia = s.admit(pa.clone()).unwrap();
                    let ib = s.admit(pb.clone()).unwrap();
                    let mut e = Explorer {
                        backends: [(ia, &ma), (ib, &mb)].into(),
                        expected: [
                            (ia, serial_reference(&pa, &ma)),
                            (ib, serial_reference(&pb, &mb)),
                        ]
                        .into(),
                        interruption,
                        runs: 0,
                    };
                    e.explore(s, Vec::new(), &Log::new());
                    runs += e.runs;
                }
            }
        }
    }
    assert!(runs > 1000, "{runs}");
}

fn submit_all(s: &mut Scheduler) -> Vec<WorkOrder> {
    let batch = s.prepare();
    batch.into_iter().map(|p| s.submit(p).unwrap()).collect()
}

#[test]
fn foreign_receipts_change_nothing() {
    let mut s = scheduler(limits(100, 1));
    s.admit(plan(0, binding(0), &[shape(0, 4, 4), shape(0, 4, 4)]))
        .unwrap();
    let order = submit_all(&mut s).remove(0);
    let bytes = mix(&order);
    let good = order.finish(Ok(bytes));
    let before = format!("{s:?}");
    let mut c = good.clone();
    c.ticket = 99;
    assert_eq!(s.complete(c), Err(CompletionError::UnknownTicket));
    let mut c = good.clone();
    c.ticket = 1;
    assert_eq!(s.complete(c), Err(CompletionError::NotSubmitted));
    let mut c = good.clone();
    c.op = OpId(Digest::ZERO);
    assert_eq!(s.complete(c), Err(CompletionError::WrongOperation));
    assert_eq!(format!("{s:?}"), before);
    let records = s.complete(good.clone()).unwrap();
    assert!(matches!(records[0].1.end, End::Committed { .. }));
    assert_eq!(s.complete(good), Err(CompletionError::AlreadySettled));
    // Still a duplicate once the plan itself is gone.
    let order = submit_all(&mut s).remove(0);
    let last = order.finish(Err(Fault::Drained));
    s.complete(last.clone()).unwrap();
    assert!(s.is_idle());
    assert_eq!(s.complete(last), Err(CompletionError::AlreadySettled));
}

#[test]
fn damaged_results_fail_explicitly_and_release_their_memory() {
    type Damage = fn(&mut Completion);
    let cases: [(Damage, Fault); 6] = [
        (|c| c.binding = binding(9), Fault::ForeignGeneration),
        (|c| c.result.as_mut().unwrap().bytes[0] ^= 1, Fault::Corrupt),
        (
            |c| c.result.as_mut().unwrap().digest = Digest::ZERO,
            Fault::Corrupt,
        ),
        (
            |c| {
                c.result.as_mut().unwrap().bytes.pop();
            },
            Fault::OutputSize { len: 3 },
        ),
        (
            |c| c.result.as_mut().unwrap().bytes.push(0),
            Fault::OutputSize { len: 5 },
        ),
        (|c| c.result = Err(Fault::Drained), Fault::Drained),
    ];
    for (damage, fault) in cases {
        let mut s = scheduler(limits(100, 1));
        s.admit(plan(0, binding(0), &[shape(0, 4, 4)])).unwrap();
        let order = submit_all(&mut s).remove(0);
        let bytes = mix(&order);
        let mut c = order.finish(Ok(bytes));
        damage(&mut c);
        let records = s.complete(c).unwrap();
        assert_eq!(records[0].1.end, End::Failed(fault));
        assert!(s.is_idle());
        check(&s);
    }
}

#[test]
fn cancelling_a_prepared_operation_frees_it_and_blocks_its_submission() {
    let mut s = scheduler(limits(100, 4));
    let id = s.admit(plan(0, binding(0), &[shape(0, 4, 4)])).unwrap();
    let mut prepared = s.prepare();
    assert_eq!(s.held_bytes(), 8);
    assert_eq!(s.cancel(id).unwrap()[0].1.end, End::Cancelled);
    assert_eq!(s.held_bytes(), 0);
    assert_eq!(s.submit(prepared.remove(0)), Err(NotPlanned));
    assert_eq!(s.cancel(id), Err(UnknownPlan));
}

#[test]
fn admission_refuses_without_side_effect_and_backpressure_is_retryable() {
    let mut l = limits(10, 4);
    l.max_live_ops = 3;
    let mut s = scheduler(l);
    let reason = |s: &mut Scheduler, p: &Plan| {
        let before = format!("{s:?}");
        let r = s.admit(p.clone()).unwrap_err();
        assert_eq!(format!("{s:?}"), before);
        assert_eq!(*r.plan, *p);
        r.reason
    };
    let two = plan(1, binding(0), &[shape(0, 1, 1); 2]);
    assert_eq!(
        reason(&mut s, &plan(1, binding(7), &[shape(0, 1, 1)])),
        AdmissionError::StaleGeneration
    );
    assert_eq!(
        reason(&mut s, &plan(1, binding(0), &[shape(0, 1, 1); 4])),
        AdmissionError::TooManyOperations
    );
    assert_eq!(
        reason(
            &mut s,
            &plan(1, binding(0), &[shape(0, 1, 1), shape(0, 5, 6)])
        ),
        AdmissionError::OverBudget { index: 1 }
    );
    let mut gpu = two.clone();
    gpu.ops[1].request.backend = BackendClass::Gpu;
    assert_eq!(
        reason(&mut s, &gpu),
        AdmissionError::BackendUnavailable { index: 1 }
    );
    s.admit(two.clone()).unwrap();
    assert_eq!(reason(&mut s, &two), AdmissionError::Backpressure);
    for o in submit_all(&mut s) {
        let b = mix(&o);
        s.complete(o.finish(Ok(b))).unwrap();
    }
    s.admit(two).unwrap();
    for zero in 0..3 {
        let mut l = limits(1, 1);
        *[&mut l.max_in_flight, &mut l.max_live_ops, &mut l.max_batch][zero] = 0;
        assert!(Scheduler::new(l, BackendClass::Cpu, binding(0)).is_err());
    }
    let mut s = scheduler(l);
    s.next_ticket = u64::MAX;
    assert_eq!(
        reason(&mut s, &plan(1, binding(0), &[shape(0, 1, 1)])),
        AdmissionError::IdentifiersExhausted
    );
}

#[test]
fn byte_sums_near_the_integer_limit_do_not_wrap() {
    let big = u64::MAX - 1;
    let mut s = scheduler(limits(u64::MAX, 4));
    s.admit(plan(0, binding(0), &[shape(0, big, 0), shape(0, big, 1)]))
        .unwrap();
    assert_eq!(s.prepare().len(), 1);
    assert_eq!(s.held_bytes(), big);
}

/// A large plan behind a stream of small ones starts after a bounded number
/// of younger operations, whatever the stream.
#[test]
fn a_waiting_operation_is_not_bypassed_for_ever() {
    let mut l = limits(10, 4);
    l.max_bypass = 3;
    let mut s = scheduler(l);
    let mut task = 0;
    let mut small = |s: &mut Scheduler| {
        task += 1;
        s.admit(plan(task, binding(0), &[shape(0, 2, 0)])).unwrap()
    };
    small(&mut s);
    let mut flying = submit_all(&mut s);
    let large = s.admit(plan(1000, binding(0), &[shape(0, 9, 0)])).unwrap();
    let mut younger = 0;
    for _ in 0..40 {
        small(&mut s);
        let before = s.phase(large, 0);
        let new = submit_all(&mut s);
        if before == Some(Phase::Admitted) && s.phase(large, 0) == before {
            younger += new.len();
        }
        flying.extend(new);
        if s.phase(large, 0) != Some(Phase::Admitted) {
            assert_eq!(younger, 3);
            return;
        }
        let o = flying.remove(0);
        let b = mix(&o);
        s.complete(o.finish(Ok(b))).unwrap();
    }
    panic!("the large operation never started");
}

#[test]
fn a_batch_holds_one_representation_and_respects_its_bound() {
    let mut p = Planner::new(Digest::ZERO, binding(0), 5);
    for (i, name) in ["a", "b", "a", "a", "b"].into_iter().enumerate() {
        let id: Result<_, PlanError> = p.push(OpRequest {
            operator: OperatorId {
                name,
                revision: Digest::ZERO,
            },
            input: Digest::of(&[i as u8]),
            deps: vec![],
            effect: Effect::Pure,
            backend: BackendClass::Cpu,
            output: OutputSize::AtMost(1),
            scratch_bytes: 0,
        });
        id.unwrap();
    }
    let mut l = limits(100, 5);
    l.max_batch = 2;
    let mut s = scheduler(l);
    s.admit(p.finish().unwrap()).unwrap();
    let tickets: Vec<Vec<u64>> = (0..4)
        .map(|_| s.prepare().iter().map(|p| p.ticket).collect())
        .collect();
    assert_eq!(tickets, [vec![0, 2], vec![1, 4], vec![3], vec![]]);
}

/// Deterministic pseudo-random numbers for the tests below.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
}

fn random_plans(rng: &mut Rng, count: u64) -> Vec<Plan> {
    (0..count)
        .map(|task| {
            let shapes: Vec<Shape> = (0..1 + rng.below(8))
                .map(|_| Shape {
                    deps: (rng.below(256) & rng.below(256)) as u32,
                    out: rng.below(6),
                    scratch: rng.below(6),
                    ordered: rng.below(4) == 0,
                })
                .collect();
            plan(task, binding(0), &shapes)
        })
        .collect()
}

/// Larger random plans under tight budgets, with random completion orders.
#[test]
fn random_plans_under_pressure_match_their_references() {
    let mut rng = Rng(0x5eed);
    for _ in 0..300 {
        let plans = random_plans(&mut rng, 2);
        let backend = Mixer::new(&plans[0], rng.below(256) as u32 & 0x55);
        let admits = |bytes: u64| {
            let ok = |p: &Plan| scheduler(limits(bytes, 1)).admit(p.clone()).is_ok();
            plans.iter().all(ok)
        };
        let least = (0..).find(|&b| admits(b)).unwrap();
        let mut s = scheduler(limits(least + rng.below(4), 1 + rng.below(6) as usize));
        let mut expected = Log::new();
        for p in &plans {
            let id = s.admit(p.clone()).unwrap();
            expected.insert(id, serial_reference(p, &backend));
        }
        let (mut flying, mut seen) = (Vec::new(), Log::new());
        while !s.is_idle() {
            flying.extend(submit_all(&mut s));
            check(&s);
            assert!(!flying.is_empty(), "stuck at {least} bytes");
            let o = flying.swap_remove(rng.below(flying.len() as u64) as usize);
            let r = backend.execute(&o);
            log(&mut seen, s.complete(o.finish(r)).unwrap());
            check(&s);
        }
        assert_eq!(seen, expected);
    }
}

/// Uneven timing and panics, keyed by identity so that the reference sees
/// the same faults.
struct Uneven;
impl Backend for Uneven {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        let k = order.op().0 .0[0];
        std::thread::sleep(std::time::Duration::from_micros(u64::from(k % 8) * 20));
        match k % 16 {
            3 => Err(Fault::Operator("injected".into())),
            4 => std::panic::panic_any(0u8),
            5 => Ok(vec![0; 99]),
            _ => Ok(mix(order)),
        }
    }
}

#[test]
fn worker_threads_match_the_serial_reference() {
    let plans = random_plans(&mut Rng(7), 60);
    let expected: Vec<_> = plans.iter().map(|p| serial_reference(p, &Uneven)).collect();
    for (workers, batch) in [(1, 1), (2, 1), (4, 3), (64, 1)] {
        let mut l = limits(40, 6);
        l.max_batch = batch;
        let mut s = scheduler(l);
        let run = AtomicBool::new(false);
        let got = run_threaded(&mut s, plans.clone(), &Uneven, workers, &run);
        let got: Vec<_> = got.into_iter().map(Result::unwrap).collect();
        assert_eq!(got, expected);
        assert!(s.is_idle() && s.peak_bytes() <= 40);
    }
}

#[test]
fn a_refused_plan_does_not_disturb_its_neighbours() {
    let mut plans = random_plans(&mut Rng(3), 3);
    plans[1] = plan(9, binding(5), &[shape(0, 1, 0)]);
    let backend = Mixer { failing: vec![] };
    let run = AtomicBool::new(false);
    let mut s = scheduler(limits(100, 2));
    let got = run_threaded(&mut s, plans.clone(), &backend, 2, &run);
    assert_eq!(got[1], Err(AdmissionError::StaleGeneration));
    for i in [0, 2] {
        assert_eq!(got[i], Ok(serial_reference(&plans[i], &backend)));
    }
}

/// Requests a cancellation during its third execution.
struct Stopper<'a>(&'a AtomicBool, AtomicUsize);
impl Backend for Stopper<'_> {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        if self.1.fetch_add(1, Ordering::Relaxed) == 2 {
            self.0.store(true, Ordering::Release);
        }
        Ok(mix(order))
    }
}

#[test]
fn a_cancelled_run_drains_and_reports_every_plan() {
    let shapes = [
        shape(0, 1, 0),
        shape(1, 1, 0),
        shape(2, 1, 0),
        shape(4, 1, 0),
    ];
    let plans: Vec<_> = (0..8).map(|t| plan(t, binding(0), &shapes)).collect();
    let stop = AtomicBool::new(false);
    let mut s = scheduler(limits(100, 2));
    let got = run_threaded(
        &mut s,
        plans,
        &Stopper(&stop, AtomicUsize::new(0)),
        2,
        &stop,
    );
    assert!(s.is_idle());
    check(&s);
    let refused = |r: &&Result<_, _>| **r == Err(AdmissionError::Cancelled);
    assert!(got.iter().filter(refused).count() >= 4);
    for records in got.iter().flatten() {
        assert_eq!(records.len(), 4);
        assert_eq!(records[3].end, End::Cancelled);
    }
}
