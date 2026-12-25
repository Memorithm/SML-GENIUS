//! Drivers: the serial reference and a fixed pool of CPU workers.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};

use sml_core::tutor::hash::Digest;

use super::plan::Plan;
use super::scheduler::{
    AdmissionError, Completion, End, Fault, Output, PlanId, Record, Refusal, Scheduler, WorkOrder,
};

/// Executes operations. The result must be a pure function of the order: same
/// operator, input identity and input bytes, same output.
pub trait Backend: Sync {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault>;
}

fn guarded<B: Backend>(backend: &B, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
    catch_unwind(AssertUnwindSafe(|| backend.execute(order))).unwrap_or(Err(Fault::Panicked))
}

/// Control: one operation at a time, in plan order, without the scheduler.
pub fn serial_reference<B: Backend>(plan: &Plan, backend: &B) -> Vec<Record> {
    let mut outputs: Vec<Option<Output>> = Vec::with_capacity(plan.len());
    let mut records = Vec::with_capacity(plan.len());
    for (index, op) in plan.ops.iter().enumerate() {
        let needed = op.deps.iter().chain(&op.previous);
        let missing = needed.copied().filter(|&d| outputs[d].is_none()).min();
        let end = if let Some(d) = missing {
            End::Refused(Refusal::Dependency(plan.ops[d].id))
        } else {
            let order = WorkOrder {
                ticket: 0,
                op: op.id,
                binding: plan.binding(),
                operator: op.request.operator,
                input: op.request.input,
                inputs: op.deps.iter().filter_map(|&d| outputs[d].clone()).collect(),
                output: op.request.output,
            };
            match guarded(backend, &order) {
                Err(fault) => End::Failed(fault),
                Ok(bytes) if !op.request.output.admits(bytes.len()) => {
                    End::Failed(Fault::OutputSize { len: bytes.len() })
                }
                Ok(bytes) => End::Committed {
                    digest: Digest::of(&bytes),
                    output: Arc::new(bytes),
                },
            }
        };
        outputs.push(match &end {
            End::Committed { output, .. } => Some(Arc::clone(output)),
            _ => None,
        });
        records.push(Record {
            index,
            op: op.id,
            end,
        });
    }
    records
}

/// Runs the plans on `workers` threads (at least one) and returns, for each
/// plan in input order, its records or the reason it was not admitted.
///
/// Setting `cancel` stops admissions and cancels live plans the next time an
/// operation completes. The call returns after all work in flight has ended,
/// so no worker outlives its reservation.
///
/// # Panics
/// If the scheduler is not idle, or on a violated scheduler invariant.
pub fn run_threaded<B: Backend>(
    scheduler: &mut Scheduler,
    plans: Vec<Plan>,
    backend: &B,
    workers: usize,
    cancel: &AtomicBool,
) -> Vec<Result<Vec<Record>, AdmissionError>> {
    assert!(scheduler.is_idle(), "the scheduler already has live plans");
    let limits = scheduler.limits();
    // At most `capacity` operations are in flight, so no send can block.
    let capacity = limits.max_in_flight.min(limits.max_live_ops);
    let (orders, queue) = sync_channel::<Vec<WorkOrder>>(capacity);
    let (receipts, done) = sync_channel::<Completion>(capacity);
    let queue = &Mutex::new(queue);
    std::thread::scope(move |scope| {
        for _ in 0..workers.clamp(1, capacity) {
            let receipts = receipts.clone();
            scope.spawn(move || work(queue, &receipts, backend));
        }
        drop(receipts);
        // Dropping `orders`, also on a panic, is what lets the workers exit.
        coordinate(scheduler, plans, cancel, orders, done)
    })
}

fn work<B: Backend>(
    queue: &Mutex<Receiver<Vec<WorkOrder>>>,
    receipts: &SyncSender<Completion>,
    backend: &B,
) {
    loop {
        let next = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(batch) = next else { return };
        for order in batch {
            let result = guarded(backend, &order);
            if receipts.send(order.finish(result)).is_err() {
                return;
            }
        }
    }
}

type Results = Vec<Result<Vec<Record>, AdmissionError>>;

/// Appends each record to the result of its plan.
fn store(results: &mut Results, slots: &BTreeMap<PlanId, usize>, records: Vec<(PlanId, Record)>) {
    for (plan, record) in records {
        if let Ok(list) = &mut results[slots[&plan]] {
            list.push(record);
        }
    }
}

fn coordinate(
    scheduler: &mut Scheduler,
    plans: Vec<Plan>,
    cancel: &AtomicBool,
    orders: SyncSender<Vec<WorkOrder>>,
    done: Receiver<Completion>,
) -> Results {
    let mut results: Results = plans.iter().map(|_| Ok(Vec::new())).collect();
    let mut slots = BTreeMap::new();
    let mut waiting = plans.into_iter().enumerate();
    let mut next = waiting.next();
    loop {
        if cancel.load(Ordering::Acquire) {
            while let Some((slot, _)) = next.take() {
                results[slot] = Err(AdmissionError::Cancelled);
                next = waiting.next();
            }
            for plan in scheduler.live_plans() {
                let records = scheduler.cancel(plan).expect("a live plan");
                store(&mut results, &slots, records);
            }
        }
        while let Some((slot, plan)) = next.take() {
            match scheduler.admit(plan) {
                Ok(id) => {
                    slots.insert(id, slot);
                }
                Err(r) if r.reason == AdmissionError::Backpressure => {
                    next = Some((slot, *r.plan));
                    break;
                }
                Err(r) => results[slot] = Err(r.reason),
            }
            next = waiting.next();
        }
        loop {
            let batch = scheduler.prepare();
            if batch.is_empty() {
                break;
            }
            let batch: Vec<WorkOrder> = batch
                .into_iter()
                .map(|p| scheduler.submit(p).expect("a planned operation"))
                .collect();
            orders.send(batch).expect("the workers outlive this loop");
        }
        if scheduler.is_idle() && next.is_none() {
            return results;
        }
        assert!(scheduler.in_flight() > 0, "live work but nothing in flight");
        let completion = done.recv().expect("a worker owes a completion");
        let records = scheduler
            .complete(completion)
            .expect("workers report each order once");
        store(&mut results, &slots, records);
    }
}
