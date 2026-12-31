//! A23. Native file-backed memory. All arms use the same bounded, transient
//! Index, semantic reader, expert weights and A22 decoder. No Worker or MCP.
#[path = "facets.rs"]
mod facets;
#[path = "g25_trial.rs"]
mod g25_trial;
#[path = "memory_snapshot.rs"]
mod memory_snapshot;
#[path = "nir_route.rs"]
mod nir_route;
#[path = "nir_schedule.rs"]
mod nir_schedule;
#[path = "r3_fields.rs"]
mod r3_fields;
#[path = "r3_language.rs"]
mod r3_language;
#[path = "r3_support_route.rs"]
mod r3_support_route;
#[path = "remembered.rs"]
mod remembered;
pub(crate) fn g25(args: &[OsString]) -> Result<()> {
    g25_trial::run(args)
}
#[path = "utterance26.rs"]
mod utterance;
use super::*;
use ccos_enterprise_qpages::{
    causal::{Edge, Event, Relation},
    temporal::{Interval, TemporalPage},
};
use sml_core::tutor::hash::Canonical;
use sml_runtime::native_exec::derived::Policy;
use sml_tutor::episodic::nir_analysis::{Analysis, MAX_ENTRIES};
use sml_tutor::episodic::trace::ReasoningTrace;
use std::hash::{DefaultHasher, Hash, Hasher};

enum Experiment {
    Binding(Box<r3_fields::Session>),
    Support(Box<r3_support_route::Session>),
    Votes(Digest, bool),
    Memory(PathBuf),
    Schedule(usize),
    LanguageResidual(u16),
    Syntax {
        tenant: Digest,
        policy: Option<Policy>,
        entries: usize,
        profile: bool,
    },
}

#[derive(Default)]
struct Extras<'a> {
    binding: Option<Box<r3_fields::Session>>,
    support: Option<Box<r3_support_route::Session>>,
    votes: Option<nir_route::NirSession<'a>>,
    analysis: Option<Analysis<'a>>,
    memory: Option<PathBuf>,
    snapshot: Option<memory_snapshot::Query>,
    schedule: Option<nir_schedule::Schedule<'a>>,
    reasoning_trace: bool,
}

struct ReadMode<'a, 's> {
    clock: (i64, i64),
    nli: bool,
    profile: Option<(&'a Analysis<'a>, u64)>,
    support: Option<&'s mut r3_support_route::Session>,
    support_allowed: bool,
    reasoning_trace: Option<&'s mut ReasoningTrace>,
    eval: Option<EvalObservation>,
}

fn fingerprint(x: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
use sml_tutor::{
    ccos::{image::Image, BUDGET, MAX_PAGES},
    episodic::engine::{dated, Conversation, Engine, NliOutcome, Outcome},
};
use std::{
    io::{Seek, SeekFrom},
    path::PathBuf,
    time::Instant,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Arm {
    Local,
    Integrated,
    Oracle,
}
struct Page {
    offset: u64,
    size: usize,
    digest: Digest,
    session: u64,
    cold: bool,
    user_turn: bool,
    turn_start: usize,
    meta: TemporalPage,
    len: usize,
}
#[derive(Default)]
struct Archive {
    pages: Vec<Page>,
    postings: BTreeMap<String, Vec<(usize, usize)>>,
    units: usize,
    edges: Vec<Edge>,
    total: usize,
}
fn interval(a: &str, b: &str) -> Result<Interval> {
    let from = a.parse()?;
    let until = if b == "-" { None } else { Some(b.parse()?) };
    if until.is_some_and(|n| n <= from) {
        return Err("empty time interval".into());
    }
    Ok(Interval { from, until })
}
impl Archive {
    /// A typed record can be proven absent only on both host-supplied time
    /// axes. A low lexical score does not prove that a claim is irrelevant.
    fn has_visible_typed(&self, clock: (i64, i64)) -> bool {
        let contains =
            |i: Interval, point| i.from <= point && i.until.is_none_or(|end| point < end);
        self.pages.iter().any(|p| {
            p.meta.claim < 1 << 63
                && contains(p.meta.valid, clock.0)
                && contains(p.meta.recorded, clock.1)
        })
    }

    fn append(&mut self, tag: &str, fields: &str, text: &str, offset: u64) -> Result<()> {
        if !valid_line(text) || text.contains('=') || text.ends_with('?') {
            return Err("quote message first".into());
        }
        let parts: Vec<_> = fields.split(',').collect();
        let unbounded = Interval {
            from: i64::MIN,
            until: None,
        };
        let (session, claim, valid, recorded) = match parts.as_slice() {
            [session] => (session.parse()?, None, unbounded, unbounded),
            [session, claim, a, b, c, d] if tag == "D" && text.chars().count() <= 512 => {
                let key = claim.parse::<u64>()?;
                if key >= 1 << 63 {
                    return Err("claim range".into());
                }
                (
                    session.parse()?,
                    Some(key),
                    interval(a, b)?,
                    interval(c, d)?,
                )
            }
            _ => return Err("page metadata".into()),
        };
        self.units += tokens(text);
        if self.units > 8_500_000 {
            return Err("searchable capacity".into());
        }
        let turn_start = self.pages.len();
        for part in chunks(text) {
            let i = self.pages.len();
            if i >= MAX_PAGES {
                return Err("page limit".into());
            }
            let mut tf = BTreeMap::new();
            for w in words(part) {
                *tf.entry(w).or_insert(0usize) += 1;
            }
            let len = tf.values().sum::<usize>();
            for (w, n) in tf {
                self.postings.entry(w).or_default().push((i, n))
            }
            let id = i as u64 + 1;
            let meta = TemporalPage {
                id,
                claim: claim.unwrap_or((1 << 63) | id),
                valid,
                recorded,
            };
            let delta = part.as_ptr() as usize - text.as_ptr() as usize;
            self.pages.push(Page {
                offset: offset + delta as u64,
                size: part.len(),
                digest: Digest::of(part.as_bytes()),
                session,
                cold: tag == "D",
                turn_start,
                // A9 replay convention. Ranking hint only, never authorization.
                user_turn: part.as_ptr() == text.as_ptr()
                    && text.split_whitespace().nth(3) == Some("user"),
                meta,
                len,
            });
            self.total += len;
        }
        Ok(())
    }
    fn edge(&mut self, kind: &str, line: &str) -> Result<()> {
        let v: Vec<_> = line
            .split(',')
            .map(str::parse::<u64>)
            .collect::<std::result::Result<_, _>>()?;
        let &[source, target, evidence] = v.as_slice() else {
            return Err("causal edge".into());
        };
        if self.edges.len() >= 4096
            || source == 0
            || source >= target
            || target > self.pages.len() as u64
            || evidence == 0
            || evidence > self.pages.len() as u64
        {
            return Err("event bounds".into());
        }
        let relation = match kind {
            "support" => Relation::ObservedSupport,
            "object" => Relation::ObservedObjection,
            _ => return Err("unreviewed relation".into()),
        };
        self.edges.push(Edge {
            id: self.edges.len() as u64 + 1,
            source,
            target,
            evidence,
            relation,
            cost: 1,
        });
        Ok(())
    }
    fn score(&self, term: &str, weight: f64, scores: &mut BTreeMap<usize, f64>, arm: Arm) {
        let Some(list) = self.postings.get(term) else {
            return;
        };
        let n = self.pages.len() as f64;
        let idf = ((n + 1.) / (list.len() as f64 + 0.5)).ln();
        let avg = self.total.max(1) as f64 / n;
        for &(i, count) in list {
            let p = &self.pages[i];
            if arm == Arm::Local && p.cold {
                continue;
            }
            let tf = count as f64;
            *scores.entry(i).or_default() +=
                weight * idf * tf * 2.2 / (tf + 0.3 + 0.9 * p.len as f64 / avg);
        }
    }
    fn read(&self, i: usize, file: &mut File) -> Result<String> {
        let p = &self.pages[i];
        file.seek(SeekFrom::Start(p.offset))?;
        let mut b = vec![0; p.size];
        file.read_exact(&mut b)?;
        if Digest::of(&b) != p.digest {
            return Err("changed evidence".into());
        }
        Ok(String::from_utf8(b)?)
    }
}
#[derive(Default, Clone, Copy)]
struct Reserved {
    pages: usize,
    bytes: usize,
}
impl Archive {
    fn fill(
        &self,
        pick: &Selection,
        budget: usize,
        reserved: Reserved,
    ) -> Result<(Vec<usize>, usize)> {
        let pages = 16usize
            .checked_sub(reserved.pages)
            .ok_or("page reservation")?;
        let limit = budget
            .checked_sub(reserved.bytes)
            .ok_or("byte reservation")?;
        let mut selected = vec![];
        let mut bytes = 0;
        if !pick.conflict {
            for &i in pick.ids.iter().take(64) {
                // Check before selecting, including when all slots are held.
                if selected.len() == pages {
                    break;
                }
                let n = self.pages[i].size;
                if bytes + n <= limit {
                    selected.push(i);
                    bytes += n;
                }
            }
        }
        Ok((selected, bytes))
    }
}
#[derive(Default)]
struct Selection {
    ids: Vec<usize>,
    wakes: usize,
    paths: usize,
    conflict: bool,
}
fn select(
    a: &Archive,
    model: &mut Image,
    q: &str,
    arm: Arm,
    clock: (i64, i64),
    nli: bool,
) -> Result<Selection> {
    let mut scores = BTreeMap::new();
    let mut out = Selection::default();
    let mut keys = a9::keywords(q);
    if keys.is_empty() {
        keys = words(q).take(16).collect()
    }
    for key in &keys {
        a.score(key, 1., &mut scores, arm);
        for variant in a9::variants(key) {
            a.score(&variant, 0.6, &mut scores, arm)
        }
        if arm == Arm::Integrated {
            for wake in [false, true] {
                for alias in model.expand(key, wake)? {
                    if a.postings.contains_key(&alias.term) {
                        out.wakes += usize::from(alias.dormant);
                        a.score(&alias.term, if wake { 0.12 } else { 0.2 }, &mut scores, arm);
                    }
                }
            }
        }
    }
    if arm == Arm::Oracle || (nli && a.pages.len() == 1) {
        // Already projected by the evaluator. No document ID or answer in q.
        for i in 0..a.pages.len() {
            scores.entry(i).or_insert(0.);
        }
    }
    // Under a hard byte limit an assistant's long echo can crowd out
    // both personal observations. Use the same prior for every arm.
    let personal =
        words(q).any(|w| matches!(w.as_str(), "i" | "my" | "me" | "mon" | "mes" | "ma" | "je"));
    if personal {
        for (&i, score) in &mut scores {
            if a.pages[i].user_turn {
                *score *= 2.0;
            }
        }
    }
    let mut order: Vec<_> = scores.into_iter().collect();
    order.sort_by(|(i, x), (j, y)| y.total_cmp(x).then(j.cmp(i)));
    out.ids = order.into_iter().map(|(i, _)| i).collect();
    if arm != Arm::Integrated {
        return Ok(out);
    }
    // Include all versions of a touched claim even when a correction
    // shares no vocabulary with the old value.
    let mut claims = BTreeSet::new();
    for &i in &out.ids {
        let claim = a.pages[i].meta.claim;
        if claim < 1 << 63 {
            claims.insert(claim);
        }
    }
    // Every ordinary M page has a distinct claim and two unbounded
    // intervals. No temporal projection is needed without a version or edge.
    if claims.is_empty() && a.edges.is_empty() {
        return Ok(out);
    }
    let mut seen: BTreeSet<_> = out.ids.iter().copied().collect();
    {
        for (i, p) in a.pages.iter().enumerate() {
            if (claims.contains(&p.meta.claim) || !a.edges.is_empty()) && seen.insert(i) {
                out.ids.push(i)
            }
        }
    }
    let ranked: Vec<_> = out.ids.iter().map(|&i| a.pages[i].meta).collect();
    let mut identity = Canonical::new("A23_TIMELINE");
    for &i in &out.ids {
        let p = &a.pages[i];
        identity
            .digest(&p.digest)
            .u64(p.session)
            .str(&format!("{:?}", p.meta));
    }
    let pin = identity.finish();
    let index = model.memory.timeline(&ranked, pin)?;
    let hits = model.memory.select(&index, clock.0, clock.1)?;
    let live: BTreeSet<_> = hits.ids.iter().copied().collect();
    let conflicts: BTreeSet<_> = hits.multiple_records.into_iter().collect();
    out.ids.retain(|&i| live.contains(&(i as u64 + 1)));
    if out
        .ids
        .iter()
        .take(64)
        .any(|&i| conflicts.contains(&a.pages[i].meta.claim))
    {
        out.conflict = true;
        return Ok(out);
    }
    if !a.edges.is_empty() {
        let events: Vec<_> = live
            .iter()
            .map(|&id| Event {
                id,
                time: id as i64,
            })
            .collect();
        let edges: Vec<_> = a
            .edges
            .iter()
            .filter(|e| {
                [e.source, e.target, e.evidence]
                    .iter()
                    .all(|n| live.contains(n))
            })
            .copied()
            .collect();
        let anchors: BTreeSet<_> = order_anchors(a, &keys);
        out.ids.retain(|i| anchors.contains(i));
        // The most similar page can be the source. Check each matched
        // destination before admitting a supported path, regardless of rank.
        let targets: BTreeSet<_> = edges
            .iter()
            .map(|e| e.target as usize - 1)
            .filter(|i| anchors.contains(i))
            .collect();
        if targets.len() > 8 {
            return Err("causal target budget".into());
        }
        let mut prior = vec![];
        for target in targets {
            let target = target as u64 + 1;
            let sources: BTreeSet<_> = edges
                .iter()
                .filter(|e| e.source < target)
                .map(|e| e.source)
                .collect();
            if sources.len() > 32 {
                return Err("causal fanout".into());
            }
            for source in sources {
                let path = model.memory.path(&events, &edges, source, target, pin)?;
                if path.objection_candidate.is_some() {
                    out.conflict = true;
                    return Ok(out);
                }
                if let Some(support) = path.support_candidate {
                    out.paths += 1;
                    for id in support.edge_ids {
                        let e = &a.edges[id as usize - 1];
                        prior.extend([e.source as usize - 1, e.evidence as usize - 1]);
                    }
                }
            }
        }
        if !prior.is_empty() {
            out.ids.splice(1..1, prior);
            let mut unique = BTreeSet::new();
            out.ids.retain(|i| unique.insert(*i));
        }
    }
    Ok(out)
}
fn order_anchors(a: &Archive, keys: &[String]) -> BTreeSet<usize> {
    keys.iter()
        .filter_map(|k| a.postings.get(k))
        .flatten()
        .map(|&(i, _)| i)
        .collect()
}

// Do not return an old ISO date while ignoring a correction of the
// same subject. This guard never invents the replacement value.
fn uncited_revision(x: &Index, q: &str, answer: &str) -> bool {
    if !answer.get(..10).is_some_and(history::date) {
        return false;
    }
    let keys = a9::keywords(q);
    x.docs.iter().any(|(id, p)| {
        if answer.contains(&format!("[#{id}]")) {
            return false;
        }
        let text = p.text.to_lowercase();
        [
            "je rectifie ",
            "rectification ",
            "rectification:",
            "correction:",
            "correction :",
            "i retract ",
            "je retire ",
            "correct date ",
            "i was wrong about ",
        ]
        .iter()
        .any(|marker| text.contains(marker))
            && keys
                .iter()
                .any(|key| key.chars().count() > 3 && p.terms.contains(key))
    })
}
struct Native {
    image: Image,
    reader: a9::a10::Reader,
    residual: Option<(a9::a10::Reader, u16, Option<usize>)>,
    generator: a11::Generator,
    facets: Option<facets::Profile>,
    replay: Option<g25_trial::Replay>,
}
impl Native {
    fn load(path: &Path, pin: &str) -> Result<Self> {
        let image = Image::open(path, Digest::from_hex(pin).ok_or("model pin")?)?;
        let (w, key) = image.weights();
        let reader = a9::a10::Reader::load(w, key)?;
        let generator = a11::Generator::load(
            &w.join("pointer.bin"),
            BUDGET,
            Some(&w.join("selector.bin")),
            Some((w, Mode::A22)),
        )?;
        Ok(Self {
            image,
            reader,
            residual: None,
            generator,
            facets: None,
            replay: None,
        })
    }
    fn quoted(&self, q: &str) -> bool {
        self.facets.as_ref().is_some_and(|p| p.chronology)
            && self
                .image
                .chronology
                .as_ref()
                .is_some_and(|t| utterance::Request::parse(t, q).is_some())
    }
    fn answer(
        &mut self,
        a: &Archive,
        file: &mut File,
        arm: Arm,
        q: &str,
        mode: ReadMode<'_, '_>,
    ) -> Result<()> {
        let ReadMode {
            clock,
            nli,
            profile,
            support,
            support_allowed,
            mut reasoning_trace,
            eval,
        } = mode;
        if !(if eval.is_some() {
            valid_eval_query(q)
        } else {
            valid_query(q)
        }) {
            return Err("invalid query".into());
        }
        let start = Instant::now();
        let mut pick = select(a, &mut self.image, q, arm, clock, nli)?;
        let time = self
            .facets
            .as_ref()
            .filter(|p| p.chronology && !nli && !pick.conflict)
            .and(self.image.chronology.as_ref());
        let mut mention = time.and_then(|model| utterance::Request::parse(model, q));
        let mut budget = BUDGET;
        let mut reserved = Reserved::default();
        if let Some(facets) = &mut self.facets {
            budget = facets.budget;
            if let Some(lookup) = &mut mention {
                lookup.restrict(a, &mut pick, facets);
            }
            reserved = facets.route(&self.image, a, file, q, &mut pick, profile.map(|p| p.0))?;
        }
        let (selected, mut bytes) = a.fill(&pick, budget, reserved)?;
        if let Some((probe, generation)) = profile {
            probe.record(
                "epa_selection",
                start,
                selected.len() * size_of::<usize>(),
                || fingerprint((generation, q, clock, nli)),
            );
        }
        let mut context = Index::default();
        let mut refs = vec![];
        let mut rank = vec![];
        let mut visible = BTreeMap::new();
        // Allocate only for the explicit support arm. Archive page identity
        // is distinct from the transient reader citation ID.
        let mut support_pages = BTreeMap::new();
        let mut continuations = Vec::new();
        let mut ids = selected.clone();
        ids.sort_unstable();
        for i in ids {
            let body = match self.facets.as_mut().and_then(|p| p.bodies.remove(&i)) {
                Some(text) => text,
                None => a.read(i, file)?,
            };
            let id = context.next;
            context.restore(frame(&body, "OK", body.ends_with('?')))?;
            if context.next != id + 1 {
                return Err("passage framing".into());
            }
            if self.facets.as_ref().is_some_and(|p| p.scalar.is_some()) {
                visible.insert(i, id);
            }
            let p = &a.pages[i];
            if support.is_some() {
                let complete =
                    p.turn_start == i && a.pages.get(i + 1).is_none_or(|next| next.turn_start != i);
                support_pages.insert(id, complete);
            }
            if time.is_some() && p.turn_start != i {
                continuations.push(id);
            }
            refs.push(format!("{id}:{}:{i}", p.session));
            rank.push((selected.iter().position(|&x| x == i).ok_or("page")?, id));
        }
        rank.sort_unstable();
        let local: Vec<_> = rank.into_iter().map(|(_, i)| i).collect();
        let mut chronology_used = false;
        if let Some(t) = reasoning_trace.as_deref_mut() {
            let ids = local.iter().map(|&id| id as usize).collect::<Vec<_>>();
            t.record(
                "native_retrieval",
                if pick.conflict {
                    "conflict"
                } else {
                    "context_selected"
                },
                None,
                &ids,
                Some(bytes),
                None,
            );
        }
        let text = if nli {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                let ids = local
                    .first()
                    .map(|&id| vec![id as usize])
                    .unwrap_or_default();
                t.record(
                    "native_route",
                    if ids.is_empty() {
                        "no_premise"
                    } else if self.replay.is_some() {
                        "g25_replay"
                    } else {
                        "posit_anf_nli"
                    },
                    None,
                    &ids,
                    None,
                    None,
                );
            }
            if let Some(id) = local.first() {
                let p = &context.docs[id].text;
                match &mut self.replay {
                    Some(r) => r.predict(p, q)?,
                    None => {
                        let timing = profile.map(|_| Instant::now());
                        let prediction = self.image.experts.predict(
                            p,
                            q,
                            Some(sml_core::posit::coupled::Mode::Apply),
                        )?;
                        if let Some(((probe, _), t)) = profile.zip(timing) {
                            probe.record("posit_anf_head", t, size_of_val(&prediction), || {
                                fingerprint((p, q))
                            });
                        }
                        prediction.class
                    }
                }
                .to_string()
            } else {
                "-".into()
            }
        } else if let Some((value, steps)) = self.facets.as_ref().and_then(|p| p.scalar.as_ref()) {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                let ids = steps
                    .iter()
                    .filter_map(|i| visible.get(i).map(|id| *id as usize))
                    .collect::<Vec<_>>();
                t.record("native_route", "facet_scalar", None, &ids, None, None);
            }
            let mut answer = value.to_string();
            for i in steps {
                let id = visible.get(i).ok_or("uncited step")?;
                answer.push_str(&format!(" [#{id}]"));
            }
            answer
        } else if let Some(lookup) = &mention {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                t.record("native_route", "dated_quotation", None, &[], None, None);
            }
            lookup.answer(&context)
        } else if local.is_empty() {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                t.record("native_route", "empty_context", None, &[], None, None);
            }
            match words(q).next().as_deref() {
                Some("what" | "when" | "how" | "why" | "where" | "who" | "which") => {
                    "I don't know."
                }
                _ => "Je ne sais pas.",
            }
            .into()
        } else {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                t.record("native_route", "dialogue_generator", None, &[], None, None);
            }
            let prior = self.generator.dialogue(&context, None, q, |part| {
                let selected = match &self.residual {
                    None => self.reader.run(&context, part, &local),
                    Some((other, strength, Some(lane))) => self
                        .reader
                        .run_single_residual(other, *strength, *lane, &context, part, &local),
                    Some((other, strength, None)) => self
                        .reader
                        .run_residual(other, *strength, &context, part, &local),
                };
                if let Some(t) = reasoning_trace.as_deref_mut() {
                    let ids = selected
                        .ids
                        .iter()
                        .map(|&id| id as usize)
                        .collect::<Vec<_>>();
                    t.record(
                        "native_reader",
                        if self.residual.is_some() {
                            "a10_residual_returned"
                        } else {
                            "a10_returned"
                        },
                        None,
                        &ids,
                        None,
                        None,
                    );
                }
                Ok(selected.ids)
            })?;
            // Framing each visible page for the original reader must not
            // promote a continuation into a new speaker or timestamp.
            for id in continuations {
                context
                    .docs
                    .get_mut(&id)
                    .ok_or("missing continuation")?
                    .first = false;
            }
            match time.and_then(|t| a11::a13::chronology(&context, q, budget, t, &prior)) {
                Some(answer) => {
                    chronology_used = true;
                    if let Some(t) = reasoning_trace.as_deref_mut() {
                        t.record("native_route", "chronology_used", None, &[], None, None);
                    }
                    answer
                }
                None => prior,
            }
        };
        let text = if !nli && uncited_revision(&context, q, &text) {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                t.record(
                    "native_grounding",
                    "uncited_revision_refused",
                    None,
                    &[],
                    None,
                    None,
                );
            }
            if words(q)
                .next()
                .is_some_and(|s| matches!(s.as_str(), "when" | "what" | "which" | "on" | "how"))
            {
                "I don't know."
            } else {
                "Je ne sais pas."
            }
        } else {
            &text
        };
        // A lexical residual can only veto an existing checked assertion.
        // Never reinterpret a typed procedure, timeline, quoted turn,
        // conflict, G25 replay or partial page as a support candidate.
        let veto = if let Some(support) = support {
            if !support_allowed
                || pick.conflict
                || chronology_used
                || mention.is_some()
                || self.replay.is_some()
                || self.facets.as_ref().is_some_and(|p| p.scalar.is_some())
            {
                support.bypass("typed_or_governed_scope")?;
                false
            } else if nli {
                let class = text.parse::<u8>().ok().and_then(r3_support_route::class);
                match (class, local.first()) {
                    (Some(class), Some(id)) if support_pages.get(id) == Some(&true) => {
                        // POSIT actually sees only its first full premise, not
                        // the entire ranked context.
                        support.review(
                            r3_support_route::language(q),
                            class,
                            q,
                            "",
                            &[context.docs[id].text.as_str()],
                        )?
                    }
                    _ => {
                        support.bypass("no_complete_asserted_premise")?;
                        false
                    }
                }
            } else if let Some((answer, cited)) = r3_support_route::cited_suffix(text) {
                if cited.iter().all(|id| support_pages.get(id) == Some(&true)) {
                    let evidence: Vec<_> = cited
                        .iter()
                        .map(|id| context.docs[id].text.as_str())
                        .collect();
                    support.review(
                        r3_support_route::language(q),
                        r3_support_route::Decision::Answer,
                        q,
                        answer,
                        &evidence,
                    )?
                } else {
                    support.bypass("fragmented_cited_evidence")?;
                    false
                }
            } else {
                support.bypass("uncited_or_existing_abstention")?;
                false
            }
        } else {
            false
        };
        let text = if veto {
            if let Some(t) = reasoning_trace.as_deref_mut() {
                t.record("native_grounding", "r3_veto", None, &[], None, None);
            }
            refs.clear();
            bytes = 0;
            r3_support_route::abstain(q, nli)
        } else {
            text
        };
        if let Some(t) = reasoning_trace {
            let cited = r3_support_route::cited_suffix(text);
            let ids = if nli && text != "-" && !veto {
                local
                    .first()
                    .map(|&id| vec![id as usize])
                    .unwrap_or_default()
            } else {
                cited
                    .as_ref()
                    .map(|(_, ids)| ids.iter().map(|&id| id as usize).collect::<Vec<_>>())
                    .unwrap_or_default()
            };
            // Native NLI without a premise and an uncited lexical output are never labeled as proven.
            let decision =
                if veto || text == "-" || text == "Je ne sais pas." || text == "I don't know." {
                    "abstention"
                } else if ids.is_empty() {
                    "uncited_output"
                } else {
                    "cited_output"
                };
            t.record("native_answer", decision, None, &ids, None, Some(text));
        }
        let ns = start.elapsed().as_nanos();
        if let Some(profile) = &self.facets {
            if !profile.bodies.is_empty() {
                return Err("partial facet delivery".into());
            }
            eprintln!("a24\t{}", profile.trace);
        }
        if let Some(eval) = eval {
            eval.emit(
                ns,
                "native",
                text,
                text == "-" || text == "Je ne sais pas." || text == "I don't know.",
            );
        } else {
            println!(
                "{ns}\t{}\t{bytes}\t{}\t{}\t{}\t{}\t{text}",
                a.units,
                pick.wakes,
                pick.paths,
                u8::from(pick.conflict),
                refs.join(",")
            );
        }
        Ok(())
    }
}
fn arm(name: &OsString) -> Result<Arm> {
    Ok(match name.to_str() {
        Some("local") => Arm::Local,
        Some("ccos") => Arm::Integrated,
        Some("oracle") => Arm::Oracle,
        _ => return Err("unknown arm".into()),
    })
}
pub(crate) fn run(args: &[OsString]) -> Result<()> {
    let [path, pin, name, input] = args else {
        return Err("--a23-read IMAGE PIN local|ccos|oracle JOURNAL".into());
    };
    stream(Some(load(path, pin, None)?), None, arm(name)?, input, false)
}
/// A26 defaults to the measured checked episodic+EPA configuration.
/// The historical six-argument grammar explicitly selects a baseline mask;
/// preserve it for pinned replay scripts, not as the default reader.
pub(crate) fn a26(args: &[OsString]) -> Result<()> {
    if let [path, pin, lessons, lessons_pin, input, switch, source_pin] = args {
        if switch == "--eval-jsonl" {
            return eval_jsonl([path, pin, lessons, lessons_pin, input, source_pin], false);
        }
    }
    if args.len() == 6 && args.last().is_none_or(|x| x != "--reasoning-trace") {
        eprintln!("a26_profile=baseline_explicit; prefer --a26-baseline-read for replay");
        return replay("--a26-baseline-read", args);
    }
    checked_a26("--a26-read", args, ProfileMode::Checked)
}

/// A cold, host-pinned multi-session snapshot and one private query file.
pub(crate) fn memory_query(args: &[OsString], probe: bool) -> Result<()> {
    let (args, lasting) = match args {
        [rest @ .., switch, policy] if switch == "--memory-policy" => {
            let lasting = match policy.to_str() {
                Some("lasting") => true,
                Some("historical") => false,
                _ => return Err("invalid snapshot memory policy".into()),
            };
            (rest, lasting)
        }
        _ => (args, true),
    };
    let [path, pin, lessons, lessons_pin, history, history_pin, tenant, max, question] = args
    else {
        return Err(
            "expected IMAGE PIN EPISODIC PIN SNAPSHOT PIN TENANT_PIN MAX_BYTES QUERY_FILE".into(),
        );
    };
    if (probe && (path != "-" || pin != "-"))
        || (!probe && (path == "-" || pin == "-"))
        || lessons == "-"
        || lessons_pin == "-"
    {
        return Err("memory reader requires pinned images".into());
    }
    let mut query = memory_snapshot::Query::parse(tenant, history_pin, max, question)?;
    query.lasting = lasting;
    eprintln!(
        "memory_read_policy={}",
        if lasting { "lasting" } else { "historical" }
    );
    let expected = Digest::from_hex(lessons_pin.to_str().ok_or("pin")?).ok_or("pin")?;
    let engine = Engine::open(lessons.as_ref(), expected)?;
    let model = if probe {
        None
    } else {
        let mut p = facets::Profile::new("epa", 2, BUDGET)?;
        (p.chronology, p.preserve) = (true, true);
        Some(load(path, pin, Some(p))?)
    };
    stream_profile(
        model,
        Some(&engine),
        Arm::Integrated,
        history,
        ProfileMode::Checked,
        None,
        Extras {
            snapshot: Some(query),
            ..Extras::default()
        },
    )
}
pub(crate) fn memory_build(args: &[OsString]) -> Result<()> {
    memory_snapshot::build(args)
}

/// A27 candidate uses the same pinned checked reader. No new weights or
/// qualification follow from the alias.
pub(crate) fn a27(args: &[OsString]) -> Result<()> {
    checked_a26("--a27-read", args, ProfileMode::Checked)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileMode {
    Plain,
    Checked,
    Candidate,
}

pub(crate) fn candidate(args: &[OsString]) -> Result<()> {
    checked_a26("--a27-candidate-read", args, ProfileMode::Candidate)
}

/// Explicit language-only requests share the checked A26/A27 journal;
/// all normal Q/R/N requests retain the same checked model path.
pub(crate) fn r3(args: &[OsString], probe: bool) -> Result<()> {
    let (args, support) = if args.len() == 14 {
        let mode = match args[9].to_str() {
            Some("--support") => r3_support_route::Mode::Active,
            Some("--support-shadow") => r3_support_route::Mode::Shadow,
            Some("--support-control") => r3_support_route::Mode::Control,
            _ => return Err("unknown R3 support switch".into()),
        };
        if probe && mode == r3_support_route::Mode::Active {
            return Err("active R3 support requires the real pinned checked reader".into());
        }
        let effective_image = if probe {
            OsString::from(r3_support_route::probe_image())
        } else {
            args[1].clone()
        };
        let support_args = args[5..9]
            .iter()
            .chain(&args[10..])
            .cloned()
            .collect::<Vec<_>>();
        let session =
            r3_support_route::Session::open(mode, &support_args, &effective_image, &args[3])?;
        (&args[..9], Some(Experiment::Support(Box::new(session))))
    } else {
        (args, None)
    };
    let [path, pin, lessons, lessons_pin, input, checkpoint, q4, metrics, manifest] = args else {
        return Err(
            "expected IMAGE PIN EPISODIC PIN JOURNAL CHECKPOINT Q4_PIN METRICS_PIN MANIFEST_PIN"
                .into(),
        );
    };
    if (probe && (path != "-" || pin != "-"))
        || (!probe && (path == "-" || pin == "-"))
        || lessons == "-"
        || lessons_pin == "-"
    {
        return Err("R3 reader requires the declared model and pinned lessons".into());
    }
    let get =
        |s: &OsString| -> Result<String> { Ok(s.to_str().ok_or("R3 pin encoding")?.to_owned()) };
    let expert = if support.is_some() {
        // This profile serves ordinary Q/R/N, not the separate lexical L
        // protocol. Do not map the same frozen Q4 checkpoint twice.
        None
    } else {
        Some(r3_language::Expert::open(
            checkpoint.as_ref(),
            &get(q4)?,
            &get(metrics)?,
            &get(manifest)?,
        )?)
    };
    episodic_profile_with_language(
        &[
            path.clone(),
            pin.clone(),
            lessons.clone(),
            lessons_pin.clone(),
            "epa".into(),
            input.clone(),
        ],
        ProfileMode::Checked,
        expert,
        support,
    )
}

/// Qualification-only route through the ordinary checked A26 reader.
pub(crate) fn nir_read(args: &[OsString], probe: bool) -> Result<()> {
    let [path, pin, lessons, lessons_pin, input, tenant] = args else {
        return Err("expected IMAGE PIN EPISODIC PIN JOURNAL TENANT_PIN".into());
    };
    if (probe && (path != "-" || pin != "-"))
        || (!probe && (path == "-" || pin == "-"))
        || lessons == "-"
        || lessons_pin == "-"
    {
        return Err("NIR route requires declared pinned images".into());
    }
    let tenant = Digest::from_hex(tenant.to_str().ok_or("tenant pin")?).ok_or("tenant pin")?;
    if tenant == Digest::ZERO {
        return Err("zero tenant pin".into());
    }
    episodic_profile_with_language(
        &[
            path.clone(),
            pin.clone(),
            lessons.clone(),
            lessons_pin.clone(),
            "epa".into(),
            input.clone(),
        ],
        ProfileMode::Checked,
        None,
        Some(Experiment::Votes(tenant, probe)),
    )
}

fn schedule_workers(workers: &OsString) -> Result<usize> {
    let workers = workers.to_str().ok_or("workers")?.parse::<usize>()?;
    if !(1..=nir_schedule::MAX_WORKERS).contains(&workers) {
        return Err("invalid NIR workers".into());
    }
    Ok(workers)
}

fn checked_a26(flag: &str, args: &[OsString], mode: ProfileMode) -> Result<()> {
    let (args, reasoning_trace) = match args {
        [rest @ .., switch] if switch == "--reasoning-trace" => (rest, true),
        _ => (args, false),
    };
    if reasoning_trace && !(args.len() == 5 || (args.len() == 7 && args[5] == "--memory")) {
        return Err("reasoning trace supports the standard reader and --memory FILE only".into());
    }
    let (args, experiment) = match args {
        [_, _, _, _, _, switch, root, q4, metrics, manifest]
            if mode == ProfileMode::Checked
                && (switch == "--r3-binding" || switch == "--r3-binding-centered") =>
        {
            let r3 = r3_fields::Session::open(
                root,
                [q4, metrics, manifest],
                switch == "--r3-binding-centered",
            )?;
            (&args[..5], Some(Experiment::Binding(Box::new(r3))))
        }
        [_, _, _, _, _, switch, tenant, policy, cap]
            if mode == ProfileMode::Checked
                && (switch == "--nir-analysis" || switch == "--nir-profile") =>
        {
            let profile = switch == "--nir-profile";
            let policy = match policy.to_str() {
                Some("direct") if profile => None,
                Some("lru") => Some(Policy::Recency),
                Some("work") => Some(Policy::WorkPerByte),
                _ => return Err("invalid NIR policy".into()),
            };
            let tenant = Digest::from_hex(tenant.to_str().ok_or("tenant")?).ok_or("tenant")?;
            let entries = cap.to_str().ok_or("entries")?.parse::<usize>()?;
            if tenant == Digest::ZERO || !(1..=MAX_ENTRIES).contains(&entries) {
                return Err("invalid NIR tenant or capacity".into());
            }
            (
                &args[..5],
                Some(Experiment::Syntax {
                    tenant,
                    policy,
                    entries,
                    profile,
                }),
            )
        }
        [_, _, _, _, _, switch, strength]
            if mode == ProfileMode::Checked && switch == "--language-residual" =>
        {
            let strength: u16 = strength.to_str().ok_or("residual strength")?.parse()?;
            if strength > 1000 {
                return Err("residual strength outside 0..1000".into());
            }
            (&args[..5], Some(Experiment::LanguageResidual(strength)))
        }
        [_, _, _, _, _, switch, memory] if mode == ProfileMode::Checked && switch == "--memory" => {
            (&args[..5], Some(Experiment::Memory(memory.into())))
        }
        [_, _, _, _, _, switch, workers]
            if mode == ProfileMode::Checked && switch == "--nir-schedule" =>
        {
            (
                &args[..5],
                Some(Experiment::Schedule(schedule_workers(workers)?)),
            )
        }
        _ => (args, None),
    };
    let [path, pin, lessons, lessons_pin, input] = args else {
        return Err(format!(
            "{flag} IMAGE PIN EPISODIC PIN JOURNAL [--memory FILE | --nir-schedule WORKERS | --nir-analysis TENANT_PIN lru|work ENTRIES]"
        )
        .into());
    };
    if [path, pin, lessons, lessons_pin].iter().any(|s| *s == "-") {
        return Err(format!("{flag} requires both pinned images").into());
    }
    if mode == ProfileMode::Candidate {
        eprintln!("a26_profile=candidate_checked_epa weights=unchanged");
    } else {
        eprintln!("a26_profile=checked_episodic_epa");
    }
    episodic_profile_with_language_trace(
        &[
            path.clone(),
            pin.clone(),
            lessons.clone(),
            lessons_pin.clone(),
            "epa".into(),
            input.clone(),
        ],
        mode,
        None,
        experiment,
        reasoning_trace,
    )
}
/// The episodic engine answers first and the previous reader keeps every
/// question it abstains from: A23 with `local`, `ccos` or `oracle`, A26 with
/// `epa`. `- -` in place of the image leaves the abstention as the answer.
pub(crate) fn episodic(args: &[OsString], checked: bool) -> Result<()> {
    if let ([path, pin, lessons, lessons_pin, name, input, switch, source_pin], true) =
        (args, checked)
    {
        if switch == "--eval-jsonl" {
            if path != "-" || pin != "-" || name != "epa" {
                return Err(
                    "evaluation probe requires - - EPISODIC PIN epa INPUT --eval-jsonl PIN".into(),
                );
            }
            return eval_jsonl([path, pin, lessons, lessons_pin, input, source_pin], true);
        }
    }
    if checked {
        if let [rest @ .., switch] = args {
            if switch == "--reasoning-trace" {
                return episodic_profile_with_language_trace(
                    rest,
                    ProfileMode::Checked,
                    None,
                    None,
                    true,
                );
            }
        }
    }
    if let ([args @ .., switch, value], true) = (args, checked) {
        let experiment = match switch.to_str() {
            Some("--memory") if args.len() == 6 => Some(Experiment::Memory(value.into())),
            Some("--nir-schedule") => Some(Experiment::Schedule(schedule_workers(value)?)),
            _ => None,
        };
        if experiment.is_some() {
            return episodic_profile_with_language(args, ProfileMode::Checked, None, experiment);
        }
    }
    episodic_profile(
        args,
        if checked {
            ProfileMode::Checked
        } else {
            ProfileMode::Plain
        },
    )
}
fn episodic_profile(args: &[OsString], mode: ProfileMode) -> Result<()> {
    episodic_profile_with_language(args, mode, None, None)
}
fn episodic_profile_with_language(
    args: &[OsString],
    mode: ProfileMode,
    expert: Option<r3_language::Expert>,
    experiment: Option<Experiment>,
) -> Result<()> {
    episodic_profile_with_language_trace(args, mode, expert, experiment, false)
}
fn episodic_profile_with_language_trace(
    args: &[OsString],
    mode: ProfileMode,
    expert: Option<r3_language::Expert>,
    experiment: Option<Experiment>,
    reasoning_trace: bool,
) -> Result<()> {
    let [path, pin, lessons, lessons_pin, name, input] = args else {
        return Err(
            "--episodic-read IMAGE|- PIN|- EPISODIC PIN local|ccos|oracle|epa JOURNAL".into(),
        );
    };
    let start = Instant::now();
    let expected = Digest::from_hex(lessons_pin.to_str().ok_or("pin")?).ok_or("pin")?;
    let engine = Engine::open(lessons.as_ref(), expected)?;
    eprintln!("episodic_load_us={}", start.elapsed().as_micros());
    let mut profile = None;
    let arm = if name == "epa" {
        let mut p = facets::Profile::new("epa", 2, BUDGET)?;
        (p.chronology, p.preserve) = (true, true);
        profile = Some(p);
        Arm::Integrated
    } else {
        arm(name)?
    };
    let mut model = if path == "-" && pin == "-" {
        None
    } else {
        Some(load(path, pin, profile)?)
    };
    if let Some(Experiment::LanguageResidual(w)) = &experiment {
        if mode != ProfileMode::Checked || name != "epa" || expert.is_some() {
            return Err("invalid checked language residual".into());
        }
        let model = model.as_mut().ok_or("expected pinned native image")?;
        if *w != 0 {
            let lane = model.image.residual_lane().map(|l| l.index());
            let (path, pin) = model
                .image
                .residual_weights()?
                .ok_or("expected explicit residual-candidate image")?;
            let reader = a9::a10::Reader::load(&path, &pin)?;
            model.residual = Some((reader, *w, lane));
        }
    }
    let mut extras = Extras {
        reasoning_trace,
        ..Extras::default()
    };
    if let Some(Experiment::Memory(path)) = &experiment {
        extras.memory = Some(path.clone());
    }
    if let Some(Experiment::Votes(tenant, probe)) = experiment {
        if mode != ProfileMode::Checked || name != "epa" || expert.is_some() {
            return Err("invalid NIR profile".into());
        }
        let image = if probe {
            Digest::of(b"SML_NIR_EPISODIC_PROBE_ONLY_V1")
        } else {
            Digest::from_hex(pin.to_str().ok_or("NIR image pin")?).ok_or("NIR image pin")?
        };
        extras.votes = Some(nir_route::NirSession::new(
            &engine, image, expected, tenant, probe,
        )?);
    }
    if let Some(Experiment::Syntax {
        tenant,
        policy,
        entries,
        profile,
    }) = experiment
    {
        if mode != ProfileMode::Checked || name != "epa" || expert.is_some() || model.is_none() {
            return Err("invalid NIR reader".into());
        }
        let image = Digest::from_hex(pin.to_str().ok_or("image")?).ok_or("image")?;
        extras.analysis = Some(Analysis::new(
            &engine, image, expected, tenant, policy, entries, profile,
        )?);
    }
    if let Some(Experiment::Schedule(workers)) = experiment {
        if mode != ProfileMode::Checked || name != "epa" || expert.is_some() {
            return Err("invalid NIR schedule".into());
        }
        // Without the native image, only the lessons identify the reader.
        let image = Digest::from_hex(pin.to_str().ok_or("image")?).unwrap_or(expected);
        extras.schedule = Some(nir_schedule::Schedule::new(
            &engine, image, expected, workers, input,
        )?);
    }
    match experiment {
        Some(Experiment::Binding(r3)) => {
            if mode != ProfileMode::Checked || name != "epa" || expert.is_some() || model.is_none()
            {
                return Err("invalid R3 binding profile".into());
            }
            extras.binding = Some(r3);
        }
        Some(Experiment::Support(session)) => {
            if mode != ProfileMode::Checked
                || name != "epa"
                || expert.is_some()
                || (model.is_none() != session.probe_only())
            {
                return Err("invalid R3 support profile".into());
            }
            extras.support = Some(session);
        }
        _ => {}
    }
    stream_profile(model, Some(&engine), arm, input, mode, expert, extras)
}
pub(crate) fn replay_residual(args: &[OsString]) -> Result<()> {
    let [path, pin, group, width, bytes, strength, input] = args else {
        return Err("expected IMAGE PIN MODE WIDTH BYTES RESIDUAL_MILLI JOURNAL".into());
    };
    let w: u16 = strength.to_str().ok_or("residual strength")?.parse()?;
    if w > 1000 {
        return Err("residual strength outside 0..1000".into());
    }
    let mask = group.to_str().ok_or("mask")?;
    let mut profile = facets::Profile::new(
        mask,
        width.to_str().ok_or("width")?.parse()?,
        bytes.to_str().ok_or("bytes")?.parse()?,
    )?;
    profile.chronology = mask != "off";
    profile.preserve = mask != "off";
    let arm = if mask == "oracle" {
        Arm::Oracle
    } else {
        Arm::Integrated
    };
    let mut model = load(path, pin, Some(profile))?;
    if w != 0 {
        let (path, pin) = model
            .image
            .residual_weights()?
            .ok_or("expected explicit residual-candidate image")?;
        let reader = a9::a10::Reader::load(&path, &pin)?;
        model.residual = Some((reader, w, model.image.residual_lane().map(|l| l.index())));
    }
    stream(Some(model), None, arm, input, false)
}

pub(crate) fn replay(flag: &str, args: &[OsString]) -> Result<()> {
    let [path, pin, group, width, bytes, input] = args else {
        return Err("expected IMAGE PIN off|e|p|a|ep|ea|pa|epa|oracle WIDTH BYTES JOURNAL".into());
    };
    let mask = group.to_str().ok_or("mask")?;
    let mut profile = facets::Profile::new(
        mask,
        width.to_str().ok_or("width")?.parse()?,
        bytes.to_str().ok_or("bytes")?.parse()?,
    )?;
    profile.chronology = flag == "--a26-baseline-read" && mask != "off";
    profile.preserve = (flag == "--a25-read" || profile.chronology) && mask != "off";
    let arm = if mask == "oracle" {
        Arm::Oracle
    } else {
        Arm::Integrated
    };
    stream(
        Some(load(path, pin, Some(profile))?),
        None,
        arm,
        input,
        false,
    )
}
fn load(path: &OsString, pin: &OsString, profile: Option<facets::Profile>) -> Result<Native> {
    let start = Instant::now();
    let mut model = Native::load(path.as_ref(), pin.to_str().ok_or("pin")?)?;
    if profile.as_ref().is_some_and(|p| p.chronology) && model.image.chronology.is_none() {
        return Err("A26 requires reviewed clock lessons".into());
    }
    model.facets = profile;
    eprintln!(
        "load_us={} (addresses,active,dormant)={:?}",
        start.elapsed().as_micros(),
        model.image.memory.counts()
    );
    Ok(model)
}
/// One answer of the episodic engine, in the columns of A23 after the time.
struct Reply {
    /// It abstains: the previous reader answers when there is one.
    unknown: bool,
    columns: String,
}
fn valid_query(q: &str) -> bool {
    valid_line(q) && q.len() <= 8192
}
fn reply(
    talk: &Conversation,
    q: &str,
    nli: bool,
    mode: ProfileMode,
    nir: Option<&mut nir_route::NirSession<'_>>,
) -> Result<Reply> {
    reply_with_support(talk, q, nli, mode, nir, None, None)
}
fn reply_with_support(
    talk: &Conversation,
    q: &str,
    nli: bool,
    mode: ProfileMode,
    nir: Option<&mut nir_route::NirSession<'_>>,
    support: Option<&mut r3_support_route::Session>,
    reasoning_trace: Option<&mut ReasoningTrace>,
) -> Result<Reply> {
    if !valid_query(q) {
        return Err("invalid query".into());
    }
    reply_validated(talk, q, nli, mode, nir, support, reasoning_trace)
}
fn reply_validated(
    talk: &Conversation,
    q: &str,
    nli: bool,
    mode: ProfileMode,
    nir: Option<&mut nir_route::NirSession<'_>>,
    support: Option<&mut r3_support_route::Session>,
    mut reasoning_trace: Option<&mut ReasoningTrace>,
) -> Result<Reply> {
    let mut unknown = false;
    let (text, bytes, refs, operator) = if nli {
        match if let Some(nir) = nir {
            nir.judge(talk, q)?
        } else if mode == ProfileMode::Candidate {
            talk.judge_candidate_outcome(q)
        } else {
            talk.judge_outcome(q)
        } {
            NliOutcome::Answer(judgement) => {
                if let Some(t) = reasoning_trace.as_deref_mut() {
                    let ids = judgement
                        .evidence
                        .iter()
                        .map(|(i, _)| *i)
                        .collect::<Vec<_>>();
                    t.record(
                        "episodic_judge",
                        "compared_premise",
                        Some("nli"),
                        &ids,
                        Some(judgement.bytes),
                        Some(&(judgement.verdict as u8).to_string()),
                    );
                }
                let veto = if let Some(session) = support {
                    let premise = talk.compared_statements(&judgement);
                    match (r3_support_route::class(judgement.verdict as u8), premise) {
                        (Some(class), Some(premise)) => session.review(
                            r3_support_route::language(dated(q).1),
                            class,
                            dated(q).1,
                            "",
                            &premise,
                        )?,
                        _ => {
                            session.bypass("unresolved_compared_premise")?;
                            false
                        }
                    }
                } else {
                    false
                };
                let refs: Vec<_> = judgement
                    .evidence
                    .iter()
                    .map(|(i, s)| format!("{i}:{s}:{i}"))
                    .collect();
                if veto {
                    ("-".into(), 0, String::new(), "abstain")
                } else {
                    (
                        (judgement.verdict as u8).to_string(),
                        judgement.bytes,
                        refs.join(","),
                        "infer",
                    )
                }
            }
            // An ungrounded episodic attempt is unknown, not a final class.
            // Keep the existing native/CCOS fall-through when available.
            other => {
                unknown = matches!(other, NliOutcome::Unknown);
                if let Some(t) = reasoning_trace.as_deref_mut() {
                    t.record(
                        "episodic_judge",
                        if unknown { "unknown" } else { "refused" },
                        Some("nli"),
                        &[],
                        None,
                        None,
                    );
                }
                ("-".into(), 0, String::new(), "abstain")
            }
        }
    } else {
        match if mode == ProfileMode::Candidate {
            match reasoning_trace.as_deref_mut() {
                Some(t) => talk.ask_candidate_traced(q, t),
                None => talk.ask_candidate(q),
            }
        } else if mode == ProfileMode::Checked {
            match reasoning_trace.as_deref_mut() {
                Some(t) => talk.ask_checked_traced(q, t),
                None => talk.ask_checked(q),
            }
        } else {
            talk.ask(q)
        } {
            Outcome::Answer(a) => {
                let veto = if let Some(session) = support {
                    match (
                        r3_support_route::cited_suffix(&a.text),
                        talk.cited_statements(&a.evidence),
                    ) {
                        (Some((answer, ids)), Some(evidence))
                            if ids
                                .iter()
                                .copied()
                                .eq(a.evidence.iter().map(|(i, _)| *i as u64))
                                && evidence.iter().map(|p| p.len()).sum::<usize>() == a.bytes =>
                        {
                            session.review(
                                r3_support_route::language(dated(q).1),
                                r3_support_route::Decision::Answer,
                                dated(q).1,
                                answer,
                                &evidence,
                            )?
                        }
                        _ => {
                            session.bypass("unresolved_cited_statements")?;
                            false
                        }
                    }
                } else {
                    false
                };
                let refs: Vec<_> = a
                    .evidence
                    .iter()
                    .map(|(i, s)| format!("{i}:{s}:{i}"))
                    .collect();
                if veto {
                    (
                        r3_support_route::abstain(dated(q).1, false).into(),
                        0,
                        String::new(),
                        "abstain",
                    )
                } else {
                    (a.text, a.bytes, refs.join(","), a.operator)
                }
            }
            other => {
                unknown = matches!(other, Outcome::Unknown);
                let french = sml_tutor::episodic::text::french(dated(q).1);
                let none = if french {
                    "Je ne sais pas."
                } else {
                    "I don't know."
                };
                (none.into(), 0, String::new(), "abstain")
            }
        }
    };
    if let Some(t) = reasoning_trace {
        let ids = refs
            .split(',')
            .filter_map(|x| x.split(':').next()?.parse::<usize>().ok())
            .collect::<Vec<_>>();
        t.record(
            "episodic_delivery",
            if unknown {
                "unknown"
            } else if operator == "abstain" {
                "refusal"
            } else {
                "answer"
            },
            Some(operator),
            &ids,
            Some(bytes),
            Some(&text),
        );
    }
    Ok(Reply {
        unknown,
        columns: format!(
            "{}\t{bytes}\t0\t{operator}\t0\t{refs}\t{text}",
            talk.statements()
        ),
    })
}
/// Exact source-only benchmark transport. It never accepts memory rows,
/// gold labels or evaluation-provided evidence. The audited underlying organ
/// remains the checked episodic+EPA reader, not a free-running chat generator.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalPrompt {
    prompt: String,
}

#[derive(Clone, Copy)]
struct EvalObservation {
    ordinal: usize,
    question_digest: Digest,
}
impl EvalObservation {
    fn emit(&self, ns: u128, route: &str, text: &str, refused: bool) {
        println!(
            "{}",
            serde_json::json!({
                "schema":"sml.a26_eval_response/v1",
                "ordinal":self.ordinal,
                "question_digest":self.question_digest.to_hex(),
                "route":route,
                "response":text,
                "refused":refused,
                "latency_ns":ns
            })
        );
    }
}
const MAX_EVAL_INPUT: u64 = 16 * 1024 * 1024;
const MAX_EVAL_ROWS: usize = 100_000;

fn valid_eval_query(q: &str) -> bool {
    q.len() <= 8192
        && !q.trim().is_empty()
        && !q
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
fn eval_inputs(file: &mut File, pin: Digest) -> Result<Vec<EvalPrompt>> {
    let mut raw = Vec::new();
    Read::by_ref(file)
        .take(MAX_EVAL_INPUT + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_EVAL_INPUT || raw.last() != Some(&b'\n') || Digest::of(&raw) != pin {
        return Err("evaluation input pin or quota".into());
    }
    let text = std::str::from_utf8(&raw)?;
    let mut prompts = Vec::new();
    for line in text.split_terminator('\n') {
        if prompts.len() >= MAX_EVAL_ROWS || line.len() > 6 * 8192 + 64 {
            return Err("evaluation row quota".into());
        }
        let row: EvalPrompt = serde_json::from_str(line)?;
        if !valid_eval_query(&row.prompt) {
            return Err("invalid evaluation prompt".into());
        }
        prompts.push(row);
    }
    if prompts.is_empty() {
        return Err("empty evaluation panel".into());
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(prompts)
}

fn eval_jsonl(args: [&OsString; 6], probe: bool) -> Result<()> {
    let [path, pin, lessons, lessons_pin, input, source_pin] = args;
    if lessons == "-"
        || lessons_pin == "-"
        || input == "-"
        || (!probe && (path == "-" || pin == "-"))
    {
        return Err("evaluation requires pinned model and source-only file".into());
    }
    let expected =
        Digest::from_hex(lessons_pin.to_str().ok_or("lessons pin")?).ok_or("lessons pin")?;
    let input_pin =
        Digest::from_hex(source_pin.to_str().ok_or("source pin")?).ok_or("source pin")?;
    let mut file = journal(input)?;
    // Prevalidate the entire bounded panel before producing any answers.
    let prompts = eval_inputs(&mut file, input_pin)?;
    let engine = Engine::open(lessons.as_ref(), expected)?;
    let mut model = if probe {
        None
    } else {
        let mut profile = facets::Profile::new("epa", 2, BUDGET)?;
        (profile.chronology, profile.preserve) = (true, true);
        Some(load(path, pin, Some(profile))?)
    };
    for (index, row) in prompts.iter().enumerate() {
        let q = &row.prompt;
        let obs = EvalObservation {
            ordinal: index + 1,
            question_digest: Digest::of(q.as_bytes()),
        };
        let talk = Conversation::new(&engine);
        let empty_archive = Archive::default();
        let mut trace = ReasoningTrace::default();
        // Preserve the actual Q-only router and checked native fallback.
        let quoted = model.as_ref().is_some_and(|m| m.quoted(dated(q).1));
        let done = if !quoted || model.is_none() {
            let start = Instant::now();
            let reply = reply_validated(
                &talk,
                q,
                false,
                ProfileMode::Checked,
                None,
                None,
                Some(&mut trace),
            )?;
            if !reply.unknown || model.is_none() {
                let mut cols = reply.columns.splitn(7, '\t');
                let operator = cols.nth(3).ok_or("episodic response metadata")?;
                let text = cols.nth(2).ok_or("episodic response body")?;
                obs.emit(
                    start.elapsed().as_nanos(),
                    "episodic",
                    text,
                    operator == "abstain",
                );
                true
            } else {
                false
            }
        } else {
            false
        };
        trace.record(
            "router",
            if done {
                "episodic_answer_or_final_refusal"
            } else {
                "native_fallback"
            },
            None,
            &[],
            None,
            None,
        );
        if let Some(m) = model.as_mut().filter(|_| !done) {
            m.answer(
                &empty_archive,
                &mut file,
                Arm::Integrated,
                dated(q).1,
                ReadMode {
                    clock: (i64::MAX, i64::MAX),
                    nli: false,
                    profile: None,
                    support: None,
                    support_allowed: false,
                    reasoning_trace: Some(&mut trace),
                    eval: Some(obs),
                },
            )?;
        }
        eprintln!(
            "reasoning_trace_v1\t{}",
            serde_json::json!({
                "schema":"sml.reasoning_observations/v1",
                "ordinal":obs.ordinal,"kind":"Q","question_digest":obs.question_digest.to_hex(),"trace":trace
            })
        );
        // Match ordinary stateless Q reset; no document memory is consulted.
        if let Some(p) = model.as_mut().and_then(|m| m.facets.as_mut()) {
            p.notes = facets::Notes::default();
        }
    }
    eprintln!(
        "SML_A26_EVAL_JSONL_OK\trows={}\tinput_sha256={}\tprobe={probe}",
        prompts.len(),
        input_pin.to_hex()
    );
    Ok(())
}

/// Prints an answer. False when the engine abstains and the previous reader
/// is there to answer.
fn deliver(reply: &Reply, ns: u128, last: bool) -> bool {
    if reply.unknown && !last {
        return false;
    }
    println!("{ns}\t{}", reply.columns);
    true
}
fn stream(
    model: Option<Native>,
    engine: Option<&Engine>,
    arm: Arm,
    input: &OsString,
    checked: bool,
) -> Result<()> {
    stream_profile(
        model,
        engine,
        arm,
        input,
        if checked {
            ProfileMode::Checked
        } else {
            ProfileMode::Plain
        },
        None,
        Extras::default(),
    )
}
fn journal(path: &OsString) -> Result<File> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("regular journal".into());
    }
    Ok(file)
}
fn stream_profile(
    mut model: Option<Native>,
    engine: Option<&Engine>,
    arm: Arm,
    input: &OsString,
    mode: ProfileMode,
    mut expert: Option<r3_language::Expert>,
    extras: Extras<'_>,
) -> Result<()> {
    let Extras {
        binding: mut r3,
        mut support,
        votes: mut nir,
        analysis,
        memory,
        snapshot: query,
        mut schedule,
        reasoning_trace,
    } = extras;
    let mut question_ordinal = 0usize;
    let mut archive = Archive::default();
    let profile = analysis.as_ref().filter(|a| a.profiling());
    let mut generation = 0u64;
    let new_talk = || match &analysis {
        Some(a) => Some(Conversation::analyzed(a)),
        // Both admitted multi-session paths need the same conservative reader.
        // This does not change ordinary journals or the NIR scheduler.
        None if memory.is_some() || query.as_ref().is_some_and(|q| q.lasting) => {
            engine.map(Conversation::lasting)
        }
        None => engine.map(Conversation::new),
    };
    let mut talk = new_talk();
    let mut rows = Digest::ZERO;
    // With a memory, evidence is read from it and the journal only brings
    // new rows, possibly live from the standard input.
    let mut kept = None;
    let (mut file, mut src): (File, Box<dyn BufRead>) = if let Some(path) = &memory {
        let start = Instant::now();
        let store = remembered::Remembered::open(path, |session, text, at| {
            archive.append("M", &session.to_string(), text, at)?;
            if let Some(t) = &mut talk {
                t.observe(session, text);
            }
            Ok(())
        })?;
        eprintln!("episodic_memory_us={}", start.elapsed().as_micros());
        let evidence = store.evidence()?;
        kept = Some(store);
        if input == "-" {
            (evidence, Box::new(std::io::stdin().lock()))
        } else {
            (evidence, Box::new(BufReader::new(journal(input)?)))
        }
    } else {
        let file = match &query {
            Some(q) => memory_snapshot::open_private(input.as_ref(), q.max)?,
            None => journal(input)?,
        };
        let src = Box::new(BufReader::new(file.try_clone()?));
        (file, src)
    };
    // Typed claims, edges, clocks and reviewed annotations stay with CCOS.
    let mut plain = true;
    let mut snapshot = query
        .as_ref()
        .map(|q| memory_snapshot::ReadSnapshot::start(&mut src, q.tenant, q.expected, q.max))
        .transpose()?;
    let mut pos = snapshot
        .as_ref()
        .map_or(0, memory_snapshot::ReadSnapshot::bytes);
    let mut clock = (i64::MAX, i64::MAX);
    loop {
        let mut row = String::new();
        let n = Read::by_ref(&mut src).take(1 << 20).read_line(&mut row)?;
        if n == 0 {
            if let Some(state) = snapshot.take() {
                state.finish()?;
                let q = query.as_ref().ok_or("missing memory query")?;
                // For typed claims a lexical date is not a trusted bitemporal
                // clock. Supply both axes explicitly or ask for current state.
                if !plain && q.question.starts_with('@') && q.clock.is_none() {
                    return Err("dated typed-memory question requires both clocks".into());
                }
                clock = q.clock.unwrap_or((i64::MAX, i64::MAX));
                // No typed record is ever smuggled into the plain lasting
                // conversation. Explicit host clocks can prove that all
                // such records are invisible. Otherwise keep the native
                // typed route (including conflict and correction checks).
                if q.lasting && !plain {
                    if q.clock.is_some() && !archive.has_visible_typed(clock) {
                        plain = true;
                    } else if model.is_none() {
                        return Err(
                            "visible or unprojected typed memory requires the native image".into(),
                        );
                    }
                }
                row = format!("{}\t-\t{}\n", q.kind, q.question);
            } else {
                break;
            }
        } else {
            pos += n as u64;
            if let Some(state) = &mut snapshot {
                let Some(payload) = state.accept(&row)? else {
                    continue;
                };
                // The payload is a suffix: the raw body offset remains pos
                // minus its length and LF, even for an enveloped V2 record.
                if payload.len() != row.len() {
                    row = payload.to_owned();
                }
            }
        }
        let mut parts = row
            .strip_suffix('\n')
            .ok_or("incomplete or oversized row")?
            .splitn(3, '\t');
        let (Some(kind), Some(key), Some(body)) = (parts.next(), parts.next(), parts.next()) else {
            return Err("journal columns".into());
        };
        if let Some(store) = &mut kept {
            match kind {
                "M" => {
                    let session = key.parse()?;
                    let Some(at) = store.place(session, body) else {
                        continue;
                    };
                    // Validated and within capacity before it is written.
                    archive.append("M", key, body, at)?;
                    store.keep(session, body)?;
                    if let Some(t) = &mut talk {
                        t.observe(session, body);
                    }
                    continue;
                }
                "Q" | "R" | "N" => store.sync()?,
                // These rows number the pages of one journal, or change the
                // reader until the next question.
                _ => return Err("--memory accepts M, Q, R and N rows only".into()),
            }
        }
        if let Some(s) = &mut schedule {
            if rows == Digest::ZERO {
                let quoted = |q: &str| model.as_ref().is_some_and(|m| m.quoted(q));
                let last = model.is_none();
                let ready = s.prepare(|plain, q| nir_schedule::consulted(plain, quoted, last, q));
                // A scheduled conversation is remembered by its operation only.
                talk = new_talk().filter(|_| !ready);
            }
            rows = nir_schedule::chain(&rows, kind, key, body);
        }
        if matches!(kind, "M" | "D" | "E" | "T" | "Z" | "H") {
            if let Some(nir) = &mut nir {
                nir.observe(kind, key, body)?;
            }
            if profile.is_some() {
                generation = fingerprint((generation, kind, key, body));
            }
        }
        match kind {
            "D" | "E" if arm == Arm::Local => {}
            "Z" | "H" => {
                plain = false;
                let notes = model.as_mut().and_then(|m| m.facets.as_mut());
                let notes = &mut notes.ok_or("unknown row")?.notes;
                if kind == "Z" {
                    notes.note(&archive, body)?
                } else {
                    notes.hypothesis(key, body, pos - 1 - body.len() as u64)?
                }
            }
            "M" | "D" => {
                archive.append(kind, key, body, pos - 1 - body.len() as u64)?;
                let page = archive.pages.last().ok_or("page")?;
                plain &= page.meta.claim >= 1 << 63;
                // A host-pinned lasting query uses the plain conversation
                // only for M observations; D is handled by the typed reader
                // after both time axes and the complete snapshot are verified.
                if let Some(t) = talk
                    .as_mut()
                    .filter(|_| kind != "D" || !query.as_ref().is_some_and(|q| q.lasting))
                {
                    t.observe(page.session, body)
                }
            }
            "E" => {
                plain = false;
                archive.edge(key, body)?
            }
            "T" => {
                plain = false;
                clock = (key.parse()?, body.parse()?)
            }
            "L" => {
                if key != "-" {
                    return Err("R3 language row requires '-' key".into());
                }
                let expert = expert.as_mut().ok_or("R3 language organ not selected")?;
                let start = Instant::now();
                let result = expert.rank(body)?;
                println!(
                    "{}\t0\t0\t0\tr3_language_only\t0\t\t{result}",
                    start.elapsed().as_nanos()
                );
                // Never observe a lexical alternative as a fact, nor clear the
                // checked conversation/archive or alter its clock.
            }
            "Q" | "R" | "N" => {
                let mut trace = reasoning_trace.then(ReasoningTrace::default);
                if reasoning_trace {
                    question_ordinal = question_ordinal
                        .checked_add(1)
                        .ok_or("reasoning ordinal overflow")?;
                }
                let nli = kind == "N";
                // A dated quotation has its own complete lookup in A26.
                let quoted = model.as_ref().is_some_and(|m| m.quoted(dated(body).1));
                let support_allowed =
                    plain && !quoted && clock == (i64::MAX, i64::MAX) && dated(body).0.is_none();
                let support_before = support.as_ref().map(|s| s.rows());
                let handled = if let (Some(b), Some(m), false) = (&mut r3, &mut model, nli) {
                    let at = file.stream_position()?;
                    let res = b.try_question(
                        m,
                        &archive,
                        &mut file,
                        body,
                        plain && clock == (i64::MAX, i64::MAX),
                    )?;
                    file.seek(SeekFrom::Start(at))?;
                    res
                } else {
                    false
                };
                // In a memory of everything, the previous reader finds some
                // page for any question: this abstention is the answer.
                // Host-pinned snapshots are lasting memory too. An abstention
                // from the ordinary text reader must not be overridden by a
                // lexical fallback. Typed CCOS claims and dated quotations
                // retain the explicit routing conditions below.
                let last =
                    model.is_none() || kept.is_some() || query.as_ref().is_some_and(|q| q.lasting);
                let done = handled
                    || match &talk {
                        _ if nli && model.as_ref().is_some_and(|m| m.replay.is_some()) => false,
                        _ if !(plain && !quoted || model.is_none()) => false,
                        Some(t) => {
                            let start = Instant::now();
                            let reply = if support_allowed && support.is_some() || reasoning_trace {
                                reply_with_support(
                                    t,
                                    body,
                                    nli,
                                    mode,
                                    nir.as_mut(),
                                    if support_allowed {
                                        support.as_deref_mut()
                                    } else {
                                        None
                                    },
                                    trace.as_mut(),
                                )?
                            } else {
                                reply(t, body, nli, mode, nir.as_mut())?
                            };
                            deliver(&reply, start.elapsed().as_nanos(), last)
                        }
                        None => match &mut schedule {
                            Some(_) if !valid_query(body) => return Err("invalid query".into()),
                            Some(s) => {
                                let (reply, ns) = s.answer(&rows)?;
                                deliver(&reply, u128::from(ns), model.is_none())
                            }
                            None => false,
                        },
                    };
                if let Some(t) = trace.as_mut() {
                    t.record(
                        "router",
                        if done {
                            "episodic_answer_or_final_refusal"
                        } else if model.is_some() {
                            "native_fallback"
                        } else {
                            "no_native_reader"
                        },
                        None,
                        &[],
                        None,
                        None,
                    );
                }
                if let Some(model) = model.as_mut().filter(|_| !done) {
                    let q = if engine.is_some() {
                        dated(body).1
                    } else {
                        body
                    };
                    // try_clone shares the file position. Restore the
                    // underlying position (including read-ahead) after
                    // fetching cold pages.
                    let at = file.stream_position()?;
                    model.answer(
                        &archive,
                        &mut file,
                        arm,
                        q,
                        ReadMode {
                            clock,
                            nli,
                            profile: profile.map(|p| (p, generation)),
                            support: support.as_deref_mut(),
                            support_allowed,
                            reasoning_trace: trace.as_mut(),
                            eval: None,
                        },
                    )?;
                    file.seek(SeekFrom::Start(at))?;
                }
                if let (Some(s), Some(before)) = (&mut support, support_before) {
                    if s.rows() == before {
                        s.bypass("existing_or_governed_abstention")?;
                    }
                    if s.rows() != before.checked_add(1).ok_or("support row overflow")? {
                        return Err("support ordinary row accounting".into());
                    }
                }
                if let Some(t) = trace {
                    // Output only on this explicit diagnostic path, separate from ordinary TSV.
                    eprintln!(
                        "reasoning_trace_v1\t{}",
                        serde_json::json!({"schema":"sml.reasoning_observations/v1","ordinal":question_ordinal,"kind":kind,"question_digest":Digest::of(body.as_bytes()).to_hex(),"trace":t})
                    );
                }
                if kind != "R" && kept.is_none() {
                    if let Some(p) = model.as_mut().and_then(|m| m.facets.as_mut()) {
                        p.notes = facets::Notes::default()
                    }
                    archive = Archive::default();
                    talk = new_talk();
                    rows = Digest::ZERO;
                    if let Some(s) = &mut schedule {
                        s.end_conversation();
                    }
                    generation = 0;
                    if let Some(nir) = &mut nir {
                        nir.reset()?;
                    }
                    plain = true;
                }
                clock = (i64::MAX, i64::MAX);
            }
            _ => return Err("unknown row".into()),
        }
    }
    if let Some(store) = kept {
        store.finish()?;
    }
    if let Some(replay) = model.as_ref().and_then(|m| m.replay.as_ref()) {
        g25_trial::summary(replay);
    }
    if let Some(binding) = r3 {
        binding.finish()?;
    }
    if let Some(s) = support {
        s.finish()?;
    }
    if let Some(expert) = expert {
        expert.finish()?;
    }
    if let Some(nir) = nir {
        nir.finish();
    }
    if let Some(s) = schedule {
        s.finish();
    }
    if let Some(a) = analysis {
        a.finish();
    }
    Ok(())
}
/// Explicit NLI qualification over supplied premise-hypothesis pairs. Unlike
/// normal dialogue, the benchmark supplies the premise (no retrieval needed).
/// It uses this same loaded native A26 and exact NLI head, with an experimental
/// immutable proposal bank. No label, training, writeback or ordinary default
/// route is exposed here. Proposals and independently certified verdicts differ.
pub(crate) fn semantic_r2_eval(args: &[OsString]) -> Result<()> {
    use sml_core::posit::nli::semantic_r2::{RuleBank, Verdict};
    use std::io::{BufRead, BufReader, BufWriter, Write};
    #[derive(serde::Deserialize)]
    struct Input {
        id: usize,
        p: String,
        h: String,
    }
    let [path, pin, bank_path, bank_pin, input, input_pin, depth] = args else {
        return Err("IMAGE PIN BANK BANK_PIN INPUT INPUT_PIN MAX_DEPTH".into());
    };
    let max_depth: u32 = depth.to_str().ok_or("depth")?.parse()?;
    if max_depth == 0 {
        return Err("a positive requested diagnostic depth is required".into());
    }
    let model = Native::load(path.as_ref(), pin.to_str().ok_or("pin")?)?;
    let bank_raw = std::fs::read(bank_path)?;
    if Digest::of(&bank_raw).to_hex() != bank_pin.to_str().ok_or("bank pin")? {
        return Err("bank identity".into());
    }
    let bank = RuleBank::restore(&bank_raw)?;
    let input_raw = std::fs::read(input)?;
    if Digest::of(&input_raw).to_hex() != input_pin.to_str().ok_or("input pin")? {
        return Err("input identity".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut seen = BTreeSet::new();
    let mut n = 0usize;
    for line in BufReader::new(input_raw.as_slice()).lines() {
        let r: Input = serde_json::from_str(&line?)?;
        if !seen.insert(r.id) {
            return Err("duplicate input identity".into());
        }
        let start = Instant::now();
        let mut state = model.image.experts.semantic_r2(&r.p, &r.h, &bank)?;
        let mut ns = 0;
        let mut prior_executed = 0;
        for d in 1..=max_depth {
            let s = state.tick(d);
            if s.executed != prior_executed {
                ns = start.elapsed().as_nanos();
                prior_executed = s.executed;
            }
            let cls = |x: Option<u8>| x.map(i16::from).unwrap_or(-1);
            let verdict = match s.verdict {
                Verdict::Entailed => 0,
                Verdict::Contradicted => 2,
                Verdict::Unknown => -1,
                Verdict::Inconsistent => -2,
            };
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.id,
                d,
                s.executed,
                s.pending,
                cls(s.proposal),
                cls(s.relation_only),
                cls(s.hypothesis_only),
                verdict,
                u8::from(s.terminal),
                s.evidence_count,
                ns
            )?;
        }
        n += 1;
        if n % 256 == 0 {
            out.flush()?;
            eprintln!("SEMANTIC_R2_DEV rows={n}");
        }
    }
    out.flush()?;
    eprintln!("SEMANTIC_R2_DEV_COMPLETE rows={n} depth={max_depth} counts={:?} features={:?} PROPOSALS_NOT_PROOFS TEST_UNOPENED NOT_PROMOTED",bank.counts(),bank.sizes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn candidates_and_fallback_share_slots_and_bytes() {
        let mut a = Archive::default();
        for _ in 0..18 {
            a.append("M", "7", "short", 0).unwrap();
        }
        let pick = Selection {
            ids: (0..18).collect(),
            ..Selection::default()
        };
        for (pages, bytes, expected) in
            [(0, 0, 16), (1, 5, 15), (16, 80, 0), (1, 91, 1), (3, 100, 0)]
        {
            let (ids, n) = a.fill(&pick, 100, Reserved { pages, bytes }).unwrap();
            assert_eq!(ids, (0..expected).collect::<Vec<_>>());
            assert_eq!(n, expected * 5);
            assert!(n + bytes <= 100 && ids.len() + pages <= 16);
        }
        assert!(a
            .fill(
                &pick,
                100,
                Reserved {
                    pages: 17,
                    bytes: 85
                }
            )
            .is_err());
        assert!(a
            .fill(
                &pick,
                100,
                Reserved {
                    pages: 1,
                    bytes: 101
                }
            )
            .is_err());
    }
    #[test]
    fn never_use_an_old_date_in_spite_of_an_uncited_revision() {
        let mut x = Index::default();
        for row in [
            "2026-03-19 J’ai signé mon devis le 18/03/2026.",
            "2026-03-21 Je rectifie la date du devis.",
        ] {
            x.restore(frame(row, "OK", false)).unwrap();
        }
        let q = "Quand ai-je signé mon devis ?";
        assert!(uncited_revision(&x, q, "2026-03-18 [#0]"));
        assert!(!uncited_revision(&x, q, "2026-03-18 [#0] [#1]"));
        assert!(!uncited_revision(
            &x,
            "Quand ai-je ouvert mon dossier ?",
            "2026-03-18 [#0]"
        ));
    }
    #[test]
    fn invalid_claims_and_causal_events_are_rejected() {
        let mut a = Archive::default();
        assert!(a.append("D", "1,2,3,3,1,-", "x", 0).is_err());
        assert!(a.append("D", "1", "x=y", 0).is_err());
        a.append("M", "7", "hello", 0).unwrap();
        assert!(a.edge("support", "1,2,1").is_err());
    }
    #[test]
    fn cold_postings_are_not_local_candidates() {
        let mut a = Archive::default();
        a.append("D", "4", "distant", 0).unwrap();
        let mut s = BTreeMap::new();
        a.score("distant", 1., &mut s, Arm::Local);
        assert!(s.is_empty());
        a.score("distant", 1., &mut s, Arm::Integrated);
        assert!(s[&0] > 0.);
    }
}
