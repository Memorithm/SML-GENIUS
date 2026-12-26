//! Opt-in NIR-01 schedule of the first reader. Conversations of a journal are
//! independent, because a final question clears the memory. Their episodic
//! answers can thus be computed ahead, on several workers.
//!
//! The ordinary loop stays in charge: it reads every row, checks that each
//! answer belongs to exactly the rows it has read, prints in journal order and
//! runs the previous reader. A conversation that is too long to read ahead, or
//! that the scheduler refuses or fails, runs in that loop row by row, as
//! without this option, and the receipt counts it.
use super::{dated, reply, ProfileMode, Reply, Result};
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    run_threaded, Backend, BackendClass, Binding, Effect, End, Fault, Limits, OpId, OpRequest,
    OperatorId, OutputSize, Plan, Planner, Scheduler, WorkOrder,
};
use sml_tutor::episodic::engine::{Conversation, Engine};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::{BufRead, BufReader, Read},
    sync::{atomic::AtomicBool, Mutex, PoisonError},
    time::Instant,
};

pub(super) const MAX_WORKERS: usize = 64;
/// Declared outputs and working memory of the operations in flight.
const HOST: u64 = 64 << 20;
/// Conversations read ahead for each worker, and their total text. One
/// conversation is never held beyond the same number of bytes.
const AHEAD: usize = 8;
const AHEAD_BYTES: usize = 4 << 20;
/// Held for a row besides its text.
const ROW_BYTES: usize = 128;

/// Identity of the rows of a conversation up to one of them.
pub(super) fn chain(previous: &Digest, kind: &str, key: &str, body: &str) -> Digest {
    let mut c = Canonical::new("SML_NIR_SCHEDULE_ROW_V1");
    c.digest(previous).str(kind).str(key).str(body);
    c.finish()
}

enum Step {
    Observe(u64, String),
    Ask { rows: Digest, nli: bool, q: String },
}

/// Rows of one conversation, then the answers of the first reader, with the
/// time that each one took.
#[derive(Default)]
struct Talk {
    steps: Vec<Step>,
    asks: usize,
    bytes: usize,
    /// Too long to read ahead: its rows are not held.
    long: bool,
    answers: Option<VecDeque<(Digest, Reply, u64)>>,
}

impl Talk {
    fn run(&self, engine: &Engine) -> Result<Vec<(Reply, u64)>> {
        let mut talk = Conversation::new(engine);
        let mut all = Vec::with_capacity(self.asks);
        for step in &self.steps {
            match step {
                Step::Observe(session, text) => talk.observe(*session, text),
                Step::Ask { nli, q, .. } => {
                    let start = Instant::now();
                    let reply = reply(&talk, q, *nli, ProfileMode::Checked, None)?;
                    all.push((reply, start.elapsed().as_nanos() as u64));
                }
            }
        }
        Ok(all)
    }

    fn accept(&mut self, replies: Vec<(Reply, u64)>) {
        let rows = self.steps.iter().filter_map(|s| match s {
            Step::Ask { rows, .. } => Some(*rows),
            Step::Observe(..) => None,
        });
        let all = rows
            .zip(replies)
            .map(|(rows, (reply, ns))| (rows, reply, ns));
        self.answers = Some(all.collect());
    }

    /// Declared, not measured. Beyond it, the conversation is not scheduled.
    fn output_bytes(&self) -> u64 {
        (self.asks as u64).saturating_mul(4096 + 2 * self.bytes as u64)
    }

    fn hold(&mut self, step: Step) {
        self.long |= self.bytes > AHEAD_BYTES || self.output_bytes() > HOST;
        if self.long {
            self.steps = Vec::new();
        } else {
            self.steps.push(step);
        }
    }
}

struct Readers<'a> {
    engine: &'a Engine,
    talks: BTreeMap<OpId, &'a Talk>,
    /// Durations are not part of an output: an output must be reproducible.
    times: Mutex<BTreeMap<OpId, Vec<u64>>>,
}

impl Backend for Readers<'_> {
    fn execute(&self, order: &WorkOrder) -> std::result::Result<Vec<u8>, Fault> {
        let talk = self.talks.get(&order.op());
        let talk = talk.ok_or_else(|| Fault::Operator("unknown conversation".into()))?;
        let all = talk.run(self.engine);
        let all = all.map_err(|e| Fault::Operator(e.to_string()))?;
        let mut bytes = Vec::new();
        let mut times = Vec::with_capacity(all.len());
        for (reply, ns) in all {
            bytes.push(u8::from(reply.unknown));
            bytes.extend_from_slice(&(reply.columns.len() as u64).to_le_bytes());
            bytes.extend_from_slice(reply.columns.as_bytes());
            times.push(ns);
        }
        let mut log = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        log.insert(order.op(), times);
        Ok(bytes)
    }
}

fn decode(mut bytes: &[u8]) -> Option<Vec<Reply>> {
    let mut all = Vec::new();
    while let Some((&unknown, rest)) = bytes.split_first() {
        let (len, rest) = rest.split_first_chunk::<8>()?;
        let len = usize::try_from(u64::from_le_bytes(*len)).ok()?;
        let (columns, rest) = rest.split_at_checked(len)?;
        all.push(Reply {
            unknown: unknown == 1,
            columns: std::str::from_utf8(columns).ok()?.to_owned(),
        });
        bytes = rest;
    }
    Some(all)
}

pub(super) struct Schedule<'a> {
    engine: &'a Engine,
    lessons: Digest,
    workers: usize,
    scheduler: Scheduler,
    /// A second position in the journal, ahead of the ordinary loop.
    ahead: BufReader<File>,
    ended: bool,
    ready: VecDeque<Talk>,
    read: u64,
    scheduled: u64,
    direct: u64,
    windows: u64,
}

impl<'a> Schedule<'a> {
    pub(super) fn new(
        engine: &'a Engine,
        image: Digest,
        lessons: Digest,
        workers: usize,
        journal: &std::ffi::OsString,
    ) -> Result<Self> {
        let binding = Binding {
            model: image,
            memory: lessons,
        };
        let limits = Limits {
            host_bytes: HOST,
            max_in_flight: workers,
            max_live_ops: workers * AHEAD,
            max_batch: 1,
            max_bypass: 8,
        };
        Ok(Self {
            engine,
            lessons,
            workers,
            scheduler: Scheduler::new(limits, BackendClass::Cpu, binding)
                .map_err(|_| "schedule limits")?,
            ahead: BufReader::new(File::open(journal)?),
            ended: false,
            ready: VecDeque::new(),
            read: 0,
            scheduled: 0,
            direct: 0,
            windows: 0,
        })
    }

    /// The next conversation. A row that the ordinary loop will refuse ends
    /// the reading ahead: that loop reports the error at its place.
    fn next(&mut self, ask: &impl Fn(bool, &str) -> bool) -> Option<Talk> {
        let mut talk = Talk::default();
        let mut rows = Digest::ZERO;
        let mut plain = true;
        while !self.ended {
            let mut row = String::new();
            let read = Read::by_ref(&mut self.ahead)
                .take(1 << 20)
                .read_line(&mut row);
            let mut parts = match (read, row.strip_suffix('\n')) {
                (Ok(_), Some(row)) => row.splitn(3, '\t'),
                _ => break,
            };
            let (Some(kind), Some(key), Some(body)) = (parts.next(), parts.next(), parts.next())
            else {
                break;
            };
            rows = chain(&rows, kind, key, body);
            talk.bytes += body.len() + ROW_BYTES;
            match kind {
                "M" | "D" => {
                    let mut fields = key.split(',');
                    let Some(Ok(session)) = fields.next().map(str::parse) else {
                        break;
                    };
                    plain &= fields.next().is_none();
                    talk.hold(Step::Observe(session, body.to_owned()));
                }
                "E" | "T" | "Z" | "H" => plain = false,
                "Q" | "R" | "N" => {
                    if super::valid_query(body) && ask(plain, body) {
                        talk.asks += 1;
                        talk.hold(Step::Ask {
                            rows,
                            nli: kind == "N",
                            q: body.to_owned(),
                        });
                    }
                    if kind != "R" {
                        return Some(talk);
                    }
                }
                _ => break,
            }
        }
        self.ended = true;
        (talk.bytes > 0).then_some(talk)
    }

    fn plan(&self, ordinal: u64, talk: &Talk) -> Option<(OpId, Plan)> {
        let mut input = Canonical::new("SML_NIR_SCHEDULE_TALK_V1");
        for step in &talk.steps {
            match step {
                Step::Observe(session, text) => input.str("observe").u64(*session).str(text),
                Step::Ask { rows, nli, q } => {
                    input.str("ask").digest(rows).u64(u64::from(*nli)).str(q)
                }
            };
        }
        let task = Digest::of(&ordinal.to_le_bytes());
        let mut planner = Planner::new(task, self.scheduler.binding(), 1);
        let id = planner
            .push(OpRequest {
                operator: OperatorId {
                    name: "episodic-checked-conversation",
                    revision: self.lessons,
                },
                input: input.finish(),
                deps: Vec::new(),
                effect: Effect::Pure,
                backend: BackendClass::Cpu,
                output: OutputSize::AtMost(talk.output_bytes()),
                scratch_bytes: 8 * talk.bytes as u64 + 4096,
            })
            .ok()?;
        Some((id, planner.finish().ok()?))
    }

    /// Called where a conversation starts. True when its answers are ready;
    /// otherwise the ordinary loop remembers it and answers. Reads ahead and
    /// computes once the previous conversations are used up. `ask` tells
    /// whether the first reader is consulted for a question.
    pub(super) fn prepare(&mut self, ask: impl Fn(bool, &str) -> bool) -> bool {
        if self.ready.is_empty() {
            self.window(ask);
        }
        self.ready.front().is_some_and(|t| t.answers.is_some())
    }

    fn window(&mut self, ask: impl Fn(bool, &str) -> bool) {
        let mut bytes = 0;
        let mut talks = Vec::new();
        while talks.len() < self.workers * AHEAD && bytes < AHEAD_BYTES {
            let Some(talk) = self.next(&ask) else { break };
            bytes += talk.bytes;
            talks.push(talk);
        }
        let mut order = Vec::new();
        let mut plans = Vec::new();
        for (i, talk) in talks.iter().enumerate() {
            self.read += 1;
            if talk.asks > 0 && !talk.long {
                if let Some((id, plan)) = self.plan(self.read, talk) {
                    order.push((i, id));
                    plans.push(plan);
                }
            }
        }
        let mut done = Vec::new();
        if !plans.is_empty() {
            self.windows += 1;
            let readers = Readers {
                engine: self.engine,
                talks: order.iter().map(|&(i, id)| (id, &talks[i])).collect(),
                times: Mutex::default(),
            };
            let run = AtomicBool::new(false);
            let results = run_threaded(&mut self.scheduler, plans, &readers, self.workers, &run);
            let times = readers.times.into_inner();
            let mut times = times.unwrap_or_else(PoisonError::into_inner);
            for ((i, id), result) in order.into_iter().zip(results) {
                let record = result.ok().and_then(|mut r| r.pop());
                if let Some(End::Committed { output, .. }) = record.map(|r| r.end) {
                    let all = decode(&output).zip(times.remove(&id));
                    done.extend(all.map(|(r, ns)| (i, r.into_iter().zip(ns).collect::<Vec<_>>())));
                }
            }
        }
        for (i, replies) in done {
            if replies.len() == talks[i].asks {
                self.scheduled += 1;
                talks[i].accept(replies);
            }
        }
        let direct = talks.iter().filter(|t| t.asks > 0 && t.answers.is_none());
        self.direct += direct.count() as u64;
        self.ready.extend(talks);
    }

    /// The first reader's answer to the question that ends `rows`.
    pub(super) fn answer(&mut self, rows: &Digest) -> Result<(Reply, u64)> {
        let changed = "the journal changed while it was read";
        let talk = self.ready.front_mut().ok_or(changed)?;
        let next = talk.answers.as_mut().and_then(VecDeque::pop_front);
        let (expected, reply, ns) = next.ok_or(changed)?;
        if expected != *rows {
            return Err(changed.into());
        }
        Ok((reply, ns))
    }

    /// The ordinary loop has cleared its memory.
    pub(super) fn end_conversation(&mut self) {
        self.ready.pop_front();
    }

    pub(super) fn finish(self) {
        eprintln!(
            "NIR_SCHEDULE workers={} conversations={} scheduled={} direct={} windows={} peak_declared_bytes={}",
            self.workers, self.read, self.scheduled, self.direct, self.windows,
            self.scheduler.peak_bytes()
        );
    }
}

/// Whether the first reader is consulted, as in the ordinary loop.
pub(super) fn consulted(plain: bool, quoted: impl Fn(&str) -> bool, last: bool, q: &str) -> bool {
    last || plain && !quoted(dated(q).1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_tutor::episodic::{
        inference::{Judge, BITS, CLASSES},
        kinds::Kinds,
        reader::Reader,
        signature::Signatures,
        syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
    };

    #[test]
    fn an_answer_is_given_only_to_the_rows_it_was_computed_from() {
        let votes = || Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let engine = Engine {
            reader: Reader::new(Signatures::new(vec![]), Kinds::default(), vec![0], 1.).unwrap(),
            syntax: Syntax::new([votes(), votes()], Default::default()).unwrap(),
            judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
        };
        let path = std::env::temp_dir().join(format!("sml-schedule-rows-{}", std::process::id()));
        let fact = "2026-04-02 I ordered the gearbox on March 28, 2026.";
        let ask = "When did I order the gearbox?";
        std::fs::write(&path, format!("M\t1\t{fact}\nQ\t-\t{ask}\n")).unwrap();
        let rows = |fact: &str| {
            let first = chain(&Digest::ZERO, "M", "1", fact);
            chain(&first, "Q", "-", ask)
        };
        let pin = Digest::of(b"public test");
        for (read, same) in [(fact, true), ("Another fact.", false)] {
            let mut s = Schedule::new(&engine, pin, pin, 2, &path.clone().into()).unwrap();
            s.prepare(|_, _| true);
            let answer = s.answer(&rows(read));
            assert_eq!(
                answer.is_ok_and(|a| a.0.columns.contains("2026-03-28")),
                same
            );
        }
        std::fs::remove_file(path).unwrap();
    }
}
