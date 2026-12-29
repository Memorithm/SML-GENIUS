//! Experimental corpus-scale numeric relation learning. No production admission.
//! Source-bound operand/operator labels are weak supervision, not semantic proof.
//! External sorted runs, exact front coding, bounded immutable compaction and
//! on-disk weight lookup are native Rust using the existing SML SHA-256 core.
//! The caller must qualify corpus provenance, disjoint splits and source labels.
//! Never use the frozen historical benchmark for fit or tuning.
use serde::{Deserialize, Serialize};
use sml_core::elastic_ngram_paged_sha::{hex, Sha256};
use sml_tutor::episodic::operations::extended::ir::{
    characterization::{
        goal_contract, goal_inventory, grounded_problem::inventory_research as inventory,
    },
    Source, Span,
};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Leaf {
    Source {
        question: bool,
        start: usize,
        end: usize,
    },
    Structural {
        id: String,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}
#[derive(Clone, Debug)]
struct Slot {
    leaf: Leaf,
    question: bool,
    dim: String,
    item: String,
    pred: String,
    actor: bool,
    peer: bool,
    goal_actor: bool,
    goal_item: bool,
    ratio: bool,
    percent: bool,
    rank: usize,
    ctx: BTreeSet<String>,
}
#[derive(Clone, Debug)]
struct Frame {
    slots: Vec<Slot>,
    q: BTreeSet<String>,
    goal: BTreeSet<String>,
}
fn raw<'a>(q: &'a str, p: &'a str, s: Span) -> Option<&'a str> {
    let t = if s.source == Source::Question { q } else { p };
    t.get(s.start..s.end)
}
fn leaf(s: Span) -> Leaf {
    Leaf::Source {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn lemma(s: &str) -> String {
    let v = s.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase();
    match v.as_str() {
        "feet" => "foot".into(),
        "people" => "person".into(),
        "children" => "child".into(),
        "dollars" | "money" => "usd".into(),
        "gave" | "gives" | "give" => "give".into(),
        "received" | "receives" | "receive" => "receive".into(),
        "bought" | "buys" | "buy" => "buy".into(),
        "sold" | "sells" | "sell" => "sell".into(),
        "has" | "had" | "have" => "have".into(),
        "lost" | "loses" | "lose" => "lose".into(),
        "earned" | "earns" | "earn" => "earn".into(),
        "spent" | "spends" | "spend" => "spend".into(),
        "made" | "makes" | "make" => "make".into(),
        "worked" | "works" | "work" => "work".into(),
        _ => {
            if let Some(s) = v.strip_suffix("ies") {
                format!("{s}y")
            } else if let Some(s) = v.strip_suffix("ches") {
                format!("{s}ch")
            } else if v.ends_with('s') && !v.ends_with("ss") {
                v[..v.len() - 1].to_owned()
            } else {
                v
            }
        }
    }
}
fn tokens(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(lemma)
        .filter(|w| {
            !w.is_empty()
                && !matches!(
                    w.as_str(),
                    "the"
                        | "a"
                        | "an"
                        | "of"
                        | "to"
                        | "is"
                        | "was"
                        | "are"
                        | "and"
                        | "in"
                        | "on"
                        | "at"
                        | "it"
                        | "s"
                )
        })
        .collect()
}
fn head(s: &str) -> String {
    let v: Vec<_> = s
        .split_whitespace()
        .map(lemma)
        .filter(|x| !x.is_empty())
        .collect();
    let i = v.iter().position(|x| x == "of").unwrap_or(v.len());
    i.checked_sub(1).map(|i| v[i].clone()).unwrap_or_default()
}
fn role_ctx(q: &str, p: &str, s: Span) -> BTreeSet<String> {
    let t = if s.source == Source::Question { q } else { p };
    let a = t[..s.start]
        .char_indices()
        .rev()
        .take(48)
        .last()
        .map_or(0, |(i, _)| i);
    let b = t[s.end..]
        .char_indices()
        .take(48)
        .last()
        .map_or(s.end, |(i, c)| s.end + i + c.len_utf8());
    tokens(&t[a..b])
}
fn frame(q: &str, p: &str) -> Option<Frame> {
    let inv = inventory(q, p).ok()?;
    if inv.candidates.len() > 64 {
        return None;
    }
    let go = goal_inventory::suggest(q, p, &inv);
    let g = goal_contract::suggest(q, &go);
    let target_item = g
        .as_ref()
        .and_then(|x| x.target_phrase)
        .or(inv.target.item)
        .and_then(|s| raw(q, p, s))
        .map(head)
        .unwrap_or_default();
    let goal_refs: Vec<_> = g
        .as_ref()
        .map(|x| {
            x.query_referents
                .iter()
                .filter_map(|s| raw(q, p, *s))
                .map(lemma)
                .collect()
        })
        .unwrap_or_default();
    let mut goals = BTreeSet::new();
    if let Some(g) = g {
        for k in g.kinds {
            goals.insert(format!("{k:?}"));
        }
    }
    let mut slots = vec![];
    for (i, c) in inv.candidates.iter().enumerate() {
        let o = &c.observation;
        let question = o.number.source == Source::Question;
        let item = o
            .item
            .and_then(|s| raw(q, p, s))
            .map(head)
            .unwrap_or_default();
        let actor = o.subject.and_then(|s| raw(q, p, s));
        let goal_actor = actor.is_some_and(|x| goal_refs.contains(&lemma(x)));
        slots.push(Slot {
            leaf: leaf(o.number),
            question,
            dim: c.dimension.clone().unwrap_or_default(),
            item: item.clone(),
            pred: o
                .predicate
                .and_then(|s| raw(q, p, s))
                .map(lemma)
                .unwrap_or_default(),
            actor: actor.is_some(),
            peer: o.counterparty.is_some(),
            goal_actor,
            goal_item: !item.is_empty() && item == target_item,
            ratio: o.ratio,
            percent: o.percent,
            rank: i,
            ctx: role_ctx(q, p, o.number),
        });
    }
    Some(Frame {
        slots,
        q: tokens(q),
        goal: goals,
    })
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
struct Anchor {
    question: bool,
    start: usize,
    end: usize,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
struct Label {
    op: Op,
    left: Anchor,
    right: Anchor,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    question: String,
    passage: String,
    labels: Option<Vec<Label>>,
}
#[derive(Clone, Debug, Serialize)]
struct Candidate {
    label: Label,
    score: i32,
}
fn anchor(l: &Leaf) -> Option<Anchor> {
    match l {
        Leaf::Source {
            question,
            start,
            end,
        } => Some(Anchor {
            question: *question,
            start: *start,
            end: *end,
        }),
        _ => None,
    }
}
fn label(op: Op, a: &Slot, b: &Slot) -> Option<Label> {
    let mut l = anchor(&a.leaf)?;
    let mut r = anchor(&b.leaf)?;
    if matches!(op, Op::Add | Op::Mul) && l > r {
        std::mem::swap(&mut l, &mut r)
    }
    Some(Label {
        op,
        left: l,
        right: r,
    })
}
fn dis(a: &BTreeSet<String>, b: &BTreeSet<String>, w: &[&str]) -> bool {
    w.iter().any(|x| a.contains(*x) || b.contains(*x))
}
fn features(fr: &Frame, a: &Slot, b: &Slot, op: Op) -> BTreeSet<String> {
    let mut f = BTreeSet::new();
    let o = format!("{op:?}");
    let mut put = |tag: &str, x: String| {
        f.insert(format!("{o}:{tag}:{x}"));
    };
    put("bias", "1".into());
    put("dim", format!("{}:{}", a.dim, b.dim));
    put("pred", format!("{}:{}", a.pred, b.pred));
    put(
        "item_equal",
        (!a.item.is_empty() && a.item == b.item).to_string(),
    );
    put(
        "same_dim",
        (!a.dim.is_empty() && a.dim == b.dim).to_string(),
    );
    put(
        "item_known",
        format!("{}:{}", !a.item.is_empty(), !b.item.is_empty()),
    );
    put("goal_item", format!("{}:{}", a.goal_item, b.goal_item));
    put("goal_actor", format!("{}:{}", a.goal_actor, b.goal_actor));
    put("part", format!("{}:{}", a.question, b.question));
    put("order", (a.rank <= b.rank).to_string());
    put(
        "gap",
        match a.rank.abs_diff(b.rank) {
            0 => "same",
            1 => "adjacent",
            2..=3 => "near",
            _ => "far",
        }
        .into(),
    );
    put("actor", format!("{}:{}", a.actor, b.actor));
    put("peer", format!("{}:{}", a.peer, b.peer));
    put("ratio", format!("{}:{}", a.ratio, b.ratio));
    put("percent", format!("{}:{}", a.percent, b.percent));
    let common = a.ctx.intersection(&b.ctx).count();
    put("context_overlap", common.min(8).to_string());
    for g in &fr.goal {
        put("goal", g.clone())
    }
    for w in &fr.q {
        put("q", w.clone())
    }
    for w in &a.ctx {
        put("left_ctx", w.clone())
    }
    for w in &b.ctx {
        put("right_ctx", w.clone())
    }
    for w in [
        "per",
        "each",
        "every",
        "times",
        "more",
        "less",
        "fewer",
        "remaining",
        "left",
        "total",
        "together",
        "combined",
        "average",
        "difference",
        "for",
        "after",
        "during",
        "first",
        "second",
        "next",
        "last",
        "before",
        "extra",
        "half",
        "double",
        "twice",
        "cost",
        "pay",
        "spent",
        "received",
        "gave",
        "hour",
        "day",
        "week",
        "month",
    ] {
        if a.ctx.contains(w) || b.ctx.contains(w) {
            put(
                "relation_cue",
                format!("{w}:{}:{}", a.ctx.contains(w), b.ctx.contains(w)),
            )
        }
    }
    f
}
fn baseline(fr: &Frame, a: &Slot, b: &Slot, op: Op) -> i32 {
    let mut n = 0;
    if a.question == b.question {
        n += 2
    }
    if a.goal_item || b.goal_item {
        n += 3
    }
    if a.goal_actor || b.goal_actor {
        n += 2
    }
    if a.rank.abs_diff(b.rank) <= 1 {
        n += 3
    }
    if !a.item.is_empty() && a.item == b.item {
        n += 2
    }
    let same_dim = !a.dim.is_empty() && a.dim == b.dim;
    match op {
        Op::Add => {
            if same_dim {
                n += 3
            }
            if dis(
                &fr.q,
                &a.ctx,
                &["total", "together", "combined", "sum", "altogether"],
            ) {
                n += 5
            }
        }
        Op::Sub => {
            if same_dim {
                n += 3
            }
            if dis(
                &fr.q,
                &a.ctx,
                &[
                    "less",
                    "fewer",
                    "difference",
                    "left",
                    "remaining",
                    "more",
                    "lost",
                    "spent",
                ],
            ) {
                n += 5
            }
        }
        Op::Mul => {
            if dis(
                &a.ctx,
                &b.ctx,
                &["per", "each", "every", "times", "double", "twice"],
            ) {
                n += 6
            }
        }
        Op::Div => {
            if dis(
                &fr.q,
                &a.ctx,
                &["per", "each", "average", "divide", "among"],
            ) {
                n += 5
            }
        }
    }
    n
}
fn pool(fr: &Frame) -> Vec<(Label, BTreeSet<String>, i32)> {
    let mut out = vec![];
    if fr.slots.len() > 24 {
        return out;
    }
    for (i, a) in fr.slots.iter().enumerate() {
        for (j, b) in fr.slots.iter().enumerate() {
            for op in [Op::Add, Op::Sub, Op::Mul, Op::Div] {
                if matches!(op, Op::Add | Op::Mul) && i > j {
                    continue;
                }
                if let Some(l) = label(op, a, b) {
                    out.push((l, features(fr, a, b, op), baseline(fr, a, b, op)))
                }
            }
        }
    }
    out
}
const MAX_KEYS: usize = 50_000;
const MAX_DOCS: usize = 256;
const FAN_IN: usize = 24;
type Count = [u64; 2];
type Stat = BTreeMap<String, Count>;
type Entry = (String, Count);
#[derive(Default, Serialize, Deserialize)]
struct Meter {
    fit_docs: u64,
    positive: u64,
    negative: u64,
    reachable_labels: u64,
    missing_labels: u64,
    peak_batch_keys: usize,
    run_count: usize,
    merge_count: usize,
    run_bytes: u64,
    features: usize,
    peak_active_runs: usize,
}
fn new_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().create_new(true).write(true).open(path)
}
// Sorted exact-key records use a native front-coded byte representation.
// Prefix compression preserves full identity, unlike a hash-only index.
struct RunWriter {
    out: BufWriter<File>,
    previous: Vec<u8>,
}
impl RunWriter {
    fn new(path: &Path) -> io::Result<Self> {
        let mut out = BufWriter::new(new_file(path)?);
        out.write_all(b"SMLNR202")?;
        Ok(Self {
            out,
            previous: vec![],
        })
    }
    fn entry(&mut self, x: &Entry) -> io::Result<()> {
        let key = x.0.as_bytes();
        if key.is_empty()
            || key.len() > 65536
            || (!self.previous.is_empty() && key <= self.previous.as_slice())
        {
            return Err(io::Error::other("run key order/bounds"));
        }
        let prefix = key
            .iter()
            .zip(&self.previous)
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = &key[prefix..];
        self.out.write_all(&(prefix as u32).to_le_bytes())?;
        self.out.write_all(&(suffix.len() as u32).to_le_bytes())?;
        self.out.write_all(&x.1[0].to_le_bytes())?;
        self.out.write_all(&x.1[1].to_le_bytes())?;
        self.out.write_all(suffix)?;
        self.previous.clear();
        self.previous.extend_from_slice(key);
        Ok(())
    }
    fn finish(mut self) -> io::Result<()> {
        self.out.flush()?;
        self.out.get_ref().sync_all()
    }
}
fn flush_run(stats: &mut Stat, dir: &Path, m: &mut Meter) -> io::Result<PathBuf> {
    let ordinal = m.run_count;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let root = dir.join(format!("run-{ordinal:06}-{nonce}.bin"));
    let tmp = dir.join(format!("run-{ordinal:06}-{nonce}.tmp"));
    let mut w = RunWriter::new(&tmp)?;
    for (k, v) in std::mem::take(stats) {
        w.entry(&(k, v))?
    }
    w.finish()?;
    fs::rename(&tmp, &root)?;
    let bytes = root.metadata()?.len();
    m.run_count += 1;
    m.run_bytes += bytes;
    Ok(root)
}
struct Reader {
    buf: BufReader<File>,
    previous: Vec<u8>,
}
impl Reader {
    fn open(p: &Path) -> io::Result<Self> {
        let mut buf = BufReader::new(File::open(p)?);
        let mut version = [0u8; 8];
        buf.read_exact(&mut version)?;
        if &version != b"SMLNR202" {
            return Err(io::Error::other("run magic"));
        }
        Ok(Self {
            buf,
            previous: vec![],
        })
    }
    fn next(&mut self) -> io::Result<Option<Entry>> {
        let mut h = [0u8; 24];
        loop {
            match self.buf.read(&mut h[..1]) {
                Ok(0) => return Ok(None),
                Ok(1) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                _ => unreachable!(),
            }
        }
        self.buf.read_exact(&mut h[1..])?;
        let prefix = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
        let suffix = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        if prefix > self.previous.len()
            || suffix == 0
            || prefix.checked_add(suffix).filter(|n| *n <= 65536).is_none()
        {
            return Err(io::Error::other("run front code"));
        }
        let mut key = self.previous[..prefix].to_vec();
        key.resize(prefix + suffix, 0);
        self.buf.read_exact(&mut key[prefix..])?;
        if key <= self.previous {
            return Err(io::Error::other("run key order"));
        }
        let counts = [
            u64::from_le_bytes(h[8..16].try_into().unwrap()),
            u64::from_le_bytes(h[16..24].try_into().unwrap()),
        ];
        self.previous = key.clone();
        let key = String::from_utf8(key).map_err(io::Error::other)?;
        Ok(Some((key, counts)))
    }
    fn close(self) {}
}
fn merge(inputs: &[PathBuf], out: &Path) -> io::Result<()> {
    let mut readers: Vec<_> = inputs
        .iter()
        .map(|p| Reader::open(p))
        .collect::<Result<_, _>>()?;
    let mut heap = BinaryHeap::<Reverse<(String, usize, Count)>>::new();
    for (i, r) in readers.iter_mut().enumerate() {
        if let Some((k, c)) = r.next()? {
            heap.push(Reverse((k, i, c)))
        }
    }
    let tmp = out.with_extension("tmp");
    let mut w = RunWriter::new(&tmp)?;
    let mut current: Option<Entry> = None;
    while let Some(Reverse((key, i, cnt))) = heap.pop() {
        match current.as_mut() {
            Some((k, c)) if *k == key => {
                c[0] = c[0]
                    .checked_add(cnt[0])
                    .ok_or_else(|| io::Error::other("counter overflow"))?;
                c[1] = c[1]
                    .checked_add(cnt[1])
                    .ok_or_else(|| io::Error::other("counter overflow"))?
            }
            _ => {
                if let Some(x) = current.take() {
                    w.entry(&x)?
                }
                current = Some((key, cnt));
            }
        }
        if let Some((k, c)) = readers[i].next()? {
            heap.push(Reverse((k, i, c)))
        }
    }
    if let Some(x) = current {
        w.entry(&x)?
    }
    for r in readers {
        r.close();
    }
    w.finish()?;
    fs::rename(&tmp, out)?;
    Ok(())
}
fn reduce(mut runs: Vec<PathBuf>, dir: &Path, m: &mut Meter) -> io::Result<PathBuf> {
    let mut level = 0;
    while runs.len() > 1 {
        let mut next = vec![];
        for (i, g) in runs.chunks(FAN_IN).enumerate() {
            if g.len() == 1 {
                next.push(g[0].clone());
                continue;
            }
            let out = dir.join(format!("merge-{level:03}-{i:06}.bin"));
            merge(g, &out)?;
            m.merge_count += 1;
            next.push(out);
            // Retain original checkpoint runs. A crash during merge must not
            // destroy the last committed point; final generations are isolated.
        }
        runs = next;
        level += 1;
    }
    runs.pop().ok_or_else(|| io::Error::other("empty training"))
}
fn learn_doc(r: &Request, stats: &mut Stat, m: &mut Meter) {
    let gold: BTreeSet<_> = r.labels.as_ref().unwrap().iter().cloned().collect();
    m.fit_docs += 1;
    let Some(f) = frame(&r.question, &r.passage) else {
        m.missing_labels += gold.len() as u64;
        return;
    };
    let p = pool(&f);
    let possible: BTreeSet<_> = p.iter().map(|x| x.0.clone()).collect();
    m.reachable_labels += gold.intersection(&possible).count() as u64;
    m.missing_labels += gold.difference(&possible).count() as u64;
    for (l, fs, _) in p {
        let y = gold.contains(&l);
        if y {
            m.positive += 1
        } else {
            m.negative += 1
        }
        for x in fs {
            stats.entry(x).or_default()[usize::from(!y)] += 1
        }
    }
    m.peak_batch_keys = m.peak_batch_keys.max(stats.len());
}
// Exact key lookup without loading the complete vocabulary into RAM.
// A generation is visible only after both files are durable and renamed together.
struct PagedWeights {
    offsets: File,
    data: File,
    rows: u64,
    cache: BTreeMap<u64, (Vec<u8>, i32)>,
    fifo: VecDeque<u64>,
    cache_bytes: usize,
    lookups: u64,
    disk_rows: u64,
}
impl PagedWeights {
    fn open(dir: &Path) -> io::Result<Self> {
        let offsets = File::open(dir.join("offsets.bin"))?;
        let data = File::open(dir.join("weights.bin"))?;
        let bytes = offsets.metadata()?.len();
        if bytes % 8 != 0 {
            return Err(io::Error::other("invalid index length"));
        }
        Ok(Self {
            offsets,
            data,
            rows: bytes / 8,
            cache: BTreeMap::new(),
            fifo: VecDeque::new(),
            cache_bytes: 0,
            lookups: 0,
            disk_rows: 0,
        })
    }
    fn disk_read_at(&mut self, i: u64) -> io::Result<(Vec<u8>, i32)> {
        if i >= self.rows {
            return Err(io::Error::other("index bounds"));
        }
        let mut off = [0; 8];
        self.offsets.seek(SeekFrom::Start(
            i.checked_mul(8)
                .ok_or_else(|| io::Error::other("offset overflow"))?,
        ))?;
        self.offsets.read_exact(&mut off)?;
        self.data.seek(SeekFrom::Start(u64::from_le_bytes(off)))?;
        let mut hdr = [0; 8];
        self.data.read_exact(&mut hdr)?;
        let len = u32::from_le_bytes(hdr[..4].try_into().unwrap()) as usize;
        if len > 65536 {
            return Err(io::Error::other("key bounds"));
        }
        let score = i32::from_le_bytes(hdr[4..].try_into().unwrap());
        let mut key = vec![0; len];
        self.data.read_exact(&mut key)?;
        Ok((key, score))
    }
    // Cache the hot binary-search pivots across documents, strictly bounded
    // by both row count and key bytes. Cache misses still compare exact keys.
    fn read_at(&mut self, i: u64) -> io::Result<(Vec<u8>, i32)> {
        const CACHE_ROWS: usize = 4096;
        const CACHE_BYTES: usize = 2 * 1024 * 1024;
        self.lookups += 1;
        if let Some(v) = self.cache.get(&i) {
            return Ok(v.clone());
        }
        self.disk_rows += 1;
        let v = self.disk_read_at(i)?;
        let cost = v.0.len() + 64;
        if cost <= CACHE_BYTES {
            while self.cache.len() >= CACHE_ROWS || self.cache_bytes + cost > CACHE_BYTES {
                let old = self
                    .fifo
                    .pop_front()
                    .ok_or_else(|| io::Error::other("cache cursor"))?;
                let x = self
                    .cache
                    .remove(&old)
                    .ok_or_else(|| io::Error::other("cache entry"))?;
                self.cache_bytes -= x.0.len() + 64;
            }
            self.cache_bytes += cost;
            self.fifo.push_back(i);
            self.cache.insert(i, v.clone());
        }
        Ok(v)
    }
    fn get(&mut self, key: &str) -> io::Result<Option<i32>> {
        let (mut lo, mut hi) = (0, self.rows);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (k, v) = self.read_at(mid)?;
            match k.as_slice().cmp(key.as_bytes()) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(Some(v)),
            }
        }
        Ok(None)
    }
}
fn weights(path: &Path, m: &mut Meter, dir: &Path) -> io::Result<PagedWeights> {
    let tmp = dir.join("weights.tmp");
    let out = dir.join("weights");
    fs::create_dir(&tmp)?;
    let mut ix = BufWriter::new(new_file(&tmp.join("offsets.bin"))?);
    let mut dt = BufWriter::new(new_file(&tmp.join("weights.bin"))?);
    let mut r = Reader::open(path)?;
    let mut offset = 0u64;
    let mut last: Option<String> = None;
    while let Some((k, [a, b])) = r.next()? {
        if last.as_ref().is_some_and(|x| *x >= k) {
            return Err(io::Error::other("unsorted weights"));
        }
        if a.checked_add(b)
            .ok_or_else(|| io::Error::other("count overflow"))?
            < 8
        {
            continue;
        }
        let x = ((a as f64 + 2.0) / (m.positive as f64 + 4.0)).ln()
            - ((b as f64 + 2.0) / (m.negative as f64 + 4.0)).ln();
        let v = (40.0 * x).round().clamp(-100.0, 100.0) as i32;
        let len = u32::try_from(k.len()).map_err(|_| io::Error::other("key length"))?;
        if len > 65536 {
            return Err(io::Error::other("key bounds"));
        }
        ix.write_all(&offset.to_le_bytes())?;
        dt.write_all(&len.to_le_bytes())?;
        dt.write_all(&v.to_le_bytes())?;
        dt.write_all(k.as_bytes())?;
        offset = offset
            .checked_add(8 + u64::from(len))
            .ok_or_else(|| io::Error::other("data offset overflow"))?;
        m.features += 1;
        last = Some(k);
    }
    r.close();
    ix.flush()?;
    dt.flush()?;
    ix.get_ref().sync_all()?;
    dt.get_ref().sync_all()?;
    drop(ix);
    drop(dt);
    File::open(&tmp)?.sync_all()?;
    fs::rename(&tmp, &out)?;
    File::open(dir)?.sync_all()?;
    PagedWeights::open(&out)
}
fn score(
    w: &mut PagedWeights,
    memo: &mut BTreeMap<String, Option<i32>>,
    fs: &BTreeSet<String>,
) -> io::Result<i32> {
    let mut s = 0;
    let mut n = 0;
    for f in fs {
        let v = if let Some(v) = memo.get(f) {
            *v
        } else {
            let v = w.get(f)?;
            memo.insert(f.clone(), v);
            v
        };
        if let Some(v) = v {
            s += v;
            n += 1;
        }
    }
    Ok((s * 100_i32).checked_div(n).unwrap_or(0))
}
fn predict(r: &Request, w: &mut PagedWeights) -> io::Result<()> {
    let mut memo = BTreeMap::new();
    let p = frame(&r.question, &r.passage).map_or_else(Vec::new, |f| pool(&f));
    let mut b: Vec<_> = p
        .iter()
        .map(|x| Candidate {
            label: x.0.clone(),
            score: x.2,
        })
        .collect();
    let mut c: Vec<_> = p
        .iter()
        .map(|x| {
            Ok(Candidate {
                label: x.0.clone(),
                score: score(w, &mut memo, &x.1)?,
            })
        })
        .collect::<io::Result<_>>()?;
    b.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
    c.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
    b.truncate(12);
    c.truncate(12);
    println!(
        "{}",
        serde_json::json!({"index":r.index,"baseline":b,"learned":c,"pool":p.len(),"admissible":false})
    );
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
struct RunRef {
    name: String,
    digest: String,
    level: u32,
}
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    version: u32,
    fit_sha: String,
    held_sha: String,
    cursor: u64,
    meter: Meter,
    runs: Vec<RunRef>,
}
fn sha(path: &Path) -> io::Result<String> {
    let mut input = BufReader::new(File::open(path)?);
    let mut state = Sha256::default();
    let mut buf = [0u8; 65536];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        state.update(&buf[..n]);
    }
    Ok(hex(&state.finish()))
}
fn commit(dir: &Path, c: &Checkpoint) -> io::Result<()> {
    let tmp = dir.join("resume.tmp");
    let mut out = File::create(&tmp)?;
    serde_json::to_writer(&mut out, c)?;
    out.sync_all()?;
    drop(out);
    fs::rename(tmp, dir.join("resume.json"))?;
    File::open(dir)?.sync_all()
}
fn checked_path(dir: &Path, name: &str) -> io::Result<PathBuf> {
    if !name.starts_with("run-") || !name.ends_with(".bin") || name.contains(['/', '\\']) {
        return Err(io::Error::other("run path"));
    }
    Ok(dir.join(name))
}
// Keep at most FAN_IN-1 committed sorted runs at each hierarchical level.
// A carry is a transaction: immutable new data first, durable manifest next,
// then and only then reclaim files no longer reachable from the manifest.
fn nonce() -> io::Result<u128> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos())
}
fn describe(p: &Path, level: u32) -> io::Result<RunRef> {
    Ok(RunRef {
        name: p
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or_else(|| io::Error::other("filename"))?
            .into(),
        digest: sha(p)?,
        level,
    })
}
fn validate_runs(dir: &Path, c: &Checkpoint) -> io::Result<()> {
    let mut levels = BTreeMap::<u32, usize>::new();
    let mut names = BTreeSet::new();
    let mut base = 0u64;
    for r in &c.runs {
        if !names.insert(&r.name) || r.level >= 32 {
            return Err(io::Error::other("manifest run identity"));
        }
        let n = levels.entry(r.level).or_default();
        *n += 1;
        if *n >= FAN_IN {
            return Err(io::Error::other("too many active runs per level"));
        }
        let represented = (FAN_IN as u64)
            .checked_pow(r.level)
            .ok_or_else(|| io::Error::other("run level overflow"))?;
        base = base
            .checked_add(represented)
            .ok_or_else(|| io::Error::other("run count overflow"))?;
        if sha(&checked_path(dir, &r.name)?)? != r.digest {
            return Err(io::Error::other("run digest mismatch"));
        }
    }
    if base != c.meter.run_count as u64 {
        return Err(io::Error::other("manifest run count mismatch"));
    }
    Ok(())
}
fn carry(dir: &Path, c: &mut Checkpoint, p: PathBuf) -> io::Result<Vec<String>> {
    c.runs.push(describe(&p, 0)?);
    c.meter.peak_active_runs = c.meter.peak_active_runs.max(c.runs.len());
    let mut retired = vec![];
    for level in 0..32 {
        let inputs: Vec<_> = c
            .runs
            .iter()
            .filter(|r| r.level == level)
            .cloned()
            .collect();
        if inputs.len() < FAN_IN {
            continue;
        }
        if inputs.len() != FAN_IN {
            return Err(io::Error::other("compaction level"));
        }
        let paths = inputs
            .iter()
            .map(|r| checked_path(dir, &r.name))
            .collect::<io::Result<Vec<_>>>()?;
        let id = nonce()?;
        let out = dir.join(format!("run-merge-{level:02}-{id}.bin"));
        merge(&paths, &out)?;
        let output = describe(&out, level + 1)?;
        let ap = dir.join(format!("merge-audit-{id}.json"));
        let mut audit = new_file(&ap)?;
        serde_json::to_writer(
            &mut audit,
            &serde_json::json!({"input":inputs,"output":output,"fit_docs":c.meter.fit_docs}),
        )?;
        audit.sync_all()?;
        c.runs.retain(|r| r.level != level);
        retired.extend(inputs.into_iter().map(|r| r.name));
        c.runs.push(output);
        c.meter.merge_count += 1;
    }
    Ok(retired)
}
fn commit_and_reclaim(dir: &Path, c: &Checkpoint, retired: Vec<String>) -> io::Result<()> {
    commit(dir, c)?; // the new immutable generation is now durable
    for n in retired {
        if c.runs.iter().any(|r| r.name == n) {
            return Err(io::Error::other("active file retirement"));
        }
        fs::remove_file(checked_path(dir, &n)?)?;
    }
    File::open(dir)?.sync_all()
}
const RECORD_BYTES: u64 = 256 * 1024;
fn bounded_request(input: &mut impl BufRead) -> io::Result<Option<Request>> {
    let mut line = String::new();
    let n = (&mut *input).take(RECORD_BYTES + 1).read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if n as u64 > RECORD_BYTES || !line.ends_with('\n') {
        return Err(io::Error::other("record exceeds bound or lacks newline"));
    }
    let r: Request = serde_json::from_str(&line)?;
    if r.question.len() + r.passage.len() > 32768
        || r.labels.as_ref().is_some_and(|x| x.len() > 256)
    {
        return Err(io::Error::other("document/label quota"));
    }
    Ok(Some(r))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !(5..=6).contains(&args.len()) {
        return Err("dir fit held expected-fit-sha256 expected-held-sha256 [stop-docs]".into());
    }
    let dir = PathBuf::from(&args[0]);
    let fit = PathBuf::from(&args[1]);
    let held = PathBuf::from(&args[2]);
    let stop = args.get(5).map(|s| s.parse::<u64>()).transpose()?;
    let fit_sha = sha(&fit)?;
    let held_sha = sha(&held)?;
    if fit_sha != args[3] || held_sha != args[4] || fit_sha == held_sha {
        return Err("source pin mismatch or identical split".into());
    }
    let mut c = if dir.exists() {
        let c: Checkpoint = serde_json::from_reader(File::open(dir.join("resume.json"))?)?;
        if c.version != 3 || c.fit_sha != fit_sha || c.held_sha != held_sha {
            return Err("resume identity mismatch".into());
        }
        validate_runs(&dir, &c)?;
        c
    } else {
        fs::create_dir(&dir)?;
        let c = Checkpoint {
            version: 3,
            fit_sha,
            held_sha,
            cursor: 0,
            meter: Meter::default(),
            runs: vec![],
        };
        commit(&dir, &c)?;
        c
    };
    let mut input = BufReader::new(File::open(&fit)?);
    if c.cursor > input.get_ref().metadata()?.len() {
        return Err("cursor bounds".into());
    }
    // A corrupted cursor may otherwise silently skip or repeat a lesson.
    // Scan the pinned prefix in bounded memory, checking its record boundary.
    if c.cursor > 0 {
        let mut prefix = (&mut input).take(c.cursor);
        let mut buf = [0u8; 65536];
        let mut lines = 0u64;
        let mut last = 0;
        loop {
            let n = prefix.read(&mut buf)?;
            if n == 0 {
                break;
            }
            lines = lines
                .checked_add(buf[..n].iter().filter(|b| **b == b'\n').count() as u64)
                .ok_or("line count overflow")?;
            last = buf[n - 1];
        }
        if lines != c.meter.fit_docs || last != b'\n' {
            return Err("cursor/count mismatch".into());
        }
    } else if c.meter.fit_docs != 0 {
        return Err("zero cursor with nonempty fit".into());
    }
    input.seek(SeekFrom::Start(c.cursor))?;
    let mut stats = Stat::new();
    let mut batch_docs = 0;
    while let Some(r) = bounded_request(&mut input)? {
        if r.labels.is_none() {
            return Err("fit labels missing".into());
        }
        learn_doc(&r, &mut stats, &mut c.meter);
        batch_docs += 1;
        if stats.len() >= MAX_KEYS || batch_docs >= MAX_DOCS {
            let retired = if !stats.is_empty() {
                let p = flush_run(&mut stats, &dir, &mut c.meter)?;
                carry(&dir, &mut c, p)?
            } else {
                vec![]
            };
            c.cursor = input.stream_position()?;
            commit_and_reclaim(&dir, &c, retired)?;
            batch_docs = 0;
            if stop.is_some_and(|x| c.meter.fit_docs >= x) {
                eprintln!("checkpoint-only {}", c.meter.fit_docs);
                return Ok(());
            }
        }
    }
    let retired = if !stats.is_empty() {
        let p = flush_run(&mut stats, &dir, &mut c.meter)?;
        carry(&dir, &mut c, p)?
    } else {
        vec![]
    };
    c.cursor = input.stream_position()?;
    if sha(&fit)? != c.fit_sha || sha(&held)? != c.held_sha {
        return Err("source changed".into());
    }
    commit_and_reclaim(&dir, &c, retired)?;
    validate_runs(&dir, &c)?;
    // Each finalization gets a fresh isolated output folder. Never overwrite
    // a previous generation, or destroy committed input runs during merge.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let gen = dir.join(format!("final-{nonce}"));
    fs::create_dir(&gen)?;
    let runs = c
        .runs
        .iter()
        .map(|r| checked_path(&dir, &r.name))
        .collect::<io::Result<Vec<_>>>()?;
    let merged = reduce(runs, &gen, &mut c.meter)?;
    let mut w = weights(&merged, &mut c.meter, &gen)?;
    let mut held_input = BufReader::new(File::open(&held)?);
    while let Some(r) = bounded_request(&mut held_input)? {
        if r.labels.is_some() {
            return Err("held labels forbidden".into());
        }
        predict(&r, &mut w)?;
    }
    if sha(&fit)? != c.fit_sha || sha(&held)? != c.held_sha {
        return Err("source changed during finalization".into());
    }
    eprintln!(
        "{}",
        serde_json::json!({"cache_pivot_lookups":w.lookups,"disk_rows":w.disk_rows,"resident_cache_bytes":w.cache_bytes,"resident_cache_rows":w.cache.len()})
    );
    eprintln!("{}", serde_json::to_string(&c.meter)?);
    let mut f = new_file(&gen.join("training-receipt.json"))?;
    serde_json::to_writer(&mut f, &c.meter)?;
    f.sync_all()?;
    File::open(&gen)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "sml-numeric-stream-{}-{}-{}",
            name,
            std::process::id(),
            nonce().unwrap()
        ));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn exact_front_code_reconstructs_utf8_and_rejects_truncation() {
        let d = scratch("front-code");
        let p = d.join("run.bin");
        let expected = [
            ("Ada".to_owned(), [1, 2]),
            ("Ada donne".to_owned(), [3, 4]),
            ("Ada donne à Béa".to_owned(), [5, 6]),
            ("Ada donne à Éva".to_owned(), [7, 8]),
        ];
        let mut w = RunWriter::new(&p).unwrap();
        for e in &expected {
            w.entry(e).unwrap();
        }
        w.finish().unwrap();
        let mut r = Reader::open(&p).unwrap();
        for e in expected {
            assert_eq!(r.next().unwrap(), Some(e));
        }
        assert!(r.next().unwrap().is_none());
        let bytes = fs::read(&p).unwrap();
        fs::write(&p, &bytes[..bytes.len() - 1]).unwrap();
        let mut r = Reader::open(&p).unwrap();
        for _ in 0..3 {
            r.next().unwrap();
        }
        assert!(r.next().is_err());
        drop(r);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn run_store_rejects_duplicate_and_unordered_keys() {
        let d = scratch("order");
        let mut w = RunWriter::new(&d.join("run.bin")).unwrap();
        w.entry(&("b".into(), [1, 0])).unwrap();
        assert!(w.entry(&("b".into(), [2, 0])).is_err());
        assert!(w.entry(&("a".into(), [1, 0])).is_err());
        drop(w);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn record_quota_and_newline_fail_closed() {
        let mut a = io::Cursor::new(vec![b'x'; RECORD_BYTES as usize + 1]);
        assert!(bounded_request(&mut a).is_err());
        let mut b = io::Cursor::new(b"{\"index\":0,\"question\":\"What?\",\"passage\":\"\"}");
        assert!(bounded_request(&mut b).is_err());
        let mut c = io::Cursor::new(b"{\"index\":0,\"question\":\"What?\",\"passage\":\"\"}\n");
        assert_eq!(bounded_request(&mut c).unwrap().unwrap().index, 0);
        assert!(bounded_request(&mut c).unwrap().is_none());
    }
    #[test]
    fn exact_index_cache_keeps_distinct_keys() {
        let d = scratch("cache");
        let p = d.join("run.bin");
        let mut r = RunWriter::new(&p).unwrap();
        for key in ["Ada source", "Ada target", "Béa source", "Béa target"] {
            r.entry(&(key.to_owned(), [10, 12])).unwrap();
        }
        r.finish().unwrap();
        let mut meter = Meter {
            positive: 30,
            negative: 40,
            ..Default::default()
        };
        let mut w = weights(&p, &mut meter, &d).unwrap();
        assert!(w.get("Ada source").unwrap().is_some());
        assert!(w.get("Ada target").unwrap().is_some());
        assert_eq!(w.get("Ada absent").unwrap(), None);
        for _ in 0..10 {
            w.get("Béa target").unwrap();
        }
        assert!(w.disk_rows < w.lookups);
        drop(w);
        fs::remove_dir_all(d).unwrap();
    }
}
