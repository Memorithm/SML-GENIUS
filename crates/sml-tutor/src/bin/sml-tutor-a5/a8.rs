//! A8. One private journal per conversation. Persist each passage's
//! frequencies so restart never tokenizes the conversation again.
use super::*;
#[path = "a11.rs"]
mod a11;
#[path = "a9.rs"]
mod a9;
#[path = "history.rs"]
mod history;
#[path = "native.rs"]
pub(crate) mod native;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    A13,
    Flex,
    A14,
    A14Wide,
    A15,
    A15Wide,
    A16,
    A17,
    Pair17,
    Read17,
    Audit17,
    A18,
    Guard18,
    A19Recap,
    A19Forms,
    A19,
    A20State,
    A20,
    A21Link,
    A21,
    A22Revision,
    A22,
    Plan,
    Verify,
    Support,
}
impl Mode {
    fn indirect(self) -> bool {
        matches!(self, Self::A22Revision | Self::A22)
    }
    fn temporal(self) -> bool {
        self.indirect() || matches!(self, Self::A20State | Self::A20 | Self::A21Link | Self::A21)
    }
    fn receipts(self) -> bool {
        matches!(self, Self::A19Recap | Self::A19Forms | Self::A19)
    }
    fn planner(self) -> bool {
        self.temporal() || self.receipts() || matches!(self, Self::Guard18 | Self::A18)
    }
    fn alignment(self) -> bool {
        matches!(
            self,
            Self::A17 | Self::Read17 | Self::Pair17 | Self::Audit17
        ) || self.planner()
    }
    fn reasoning(self) -> bool {
        self.alignment() || matches!(self, Self::A16 | Self::Plan | Self::Verify)
    }
    fn edited(self) -> bool {
        self.reasoning() || matches!(self, Self::A15 | Self::A15Wide | Self::Support)
    }
}
pub(crate) struct Config<'a> {
    pub(crate) base: &'a Path,
    pub(crate) pin: &'a str,
    pub(crate) selector: Option<&'a Path>,
    pub(crate) decoder: Option<(&'a Path, Mode)>,
    pub(crate) generation: Option<(&'a Path, usize)>,
}
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::process::{Child, ChildStdin, ChildStdout};
const CAP: usize = 2_097_152;
const MAX: u64 = 384 * 1024 * 1024;
type Postings = BTreeMap<String, BTreeMap<u64, u32>>;
struct Passage {
    first: bool,
    text: String,
    len: u32,
    terms: Vec<String>,
}
struct Turn {
    record: String,
    ids: Vec<u64>,
    cost: usize,
    answer: String,
    key: Option<String>,
}
#[derive(Default)]
struct Index {
    // Optional replay metadata for exactly one question. Never a source passage.
    question_day: Option<String>,
    used: usize,
    turns: VecDeque<Turn>,
    notes: Vec<String>,
    docs: BTreeMap<u64, Passage>,
    lists: Postings,
    total: u64,
    next: u64,
    keys: BTreeMap<String, Vec<u64>>,
}
fn frame(q: &str, a: &str, note: bool) -> String {
    let cost = if note { 0 } else { tokens(q) + tokens(a) + 4 };
    let mut row = format!("A8.1\t{cost}\t{q}\t{a}");
    if note || !q.ends_with('?') {
        for text in chunks(q) {
            let mut counts = BTreeMap::new();
            for w in words(text) {
                *counts.entry(w).or_insert(0u32) += 1;
            }
            row.push('\t');
            row.push_str(text);
            row.push('\t');
            for (w, n) in counts {
                row.push_str(&format!("{w} {n} "));
            }
        }
    }
    format!("{}\t{row}\n", Digest::of(row.as_bytes()).to_hex())
}
impl Index {
    fn remove(&mut self, id: u64) {
        if let Some(doc) = self.docs.remove(&id) {
            self.total -= u64::from(doc.len);
            for w in doc.terms {
                if let Some(list) = self.lists.get_mut(&w) {
                    list.remove(&id);
                    if list.is_empty() {
                        self.lists.remove(&w);
                    }
                }
            }
        }
    }
    fn reserve(&mut self, cost: usize) -> Result<()> {
        if cost > CAP {
            return Err("A8 turn exceeds 2097152 tokens".into());
        }
        while self.used + cost > CAP {
            let turn = self.turns.pop_front().ok_or("bad accounting")?;
            if let Some(k) = turn.key {
                if self.keys.get(&k) == Some(&turn.ids) {
                    self.keys.remove(&k);
                }
            }
            for id in turn.ids {
                self.remove(id);
            }
            self.used -= turn.cost;
        }
        Ok(())
    }
    fn restore(&mut self, record: String) -> Result<()> {
        let (hash, row) = record
            .strip_suffix('\n')
            .ok_or("partial A8 frame")?
            .split_once('\t')
            .ok_or("missing checksum")?;
        if Digest::of(row.as_bytes()).to_hex() != hash {
            return Err("damaged A8 frame".into());
        }
        let mut cols = row.split('\t');
        if cols.next() != Some("A8.1") {
            return Err("index version".into());
        }
        let cost: usize = cols.next().ok_or("cost")?.parse()?;
        let q = cols.next().ok_or("message")?;
        let answer = cols.next().ok_or("reply")?.to_owned();
        self.reserve(cost)?;
        let mut ids = vec![];
        while let Some(text) = cols.next() {
            let id = self.next;
            self.next += 1;
            let mut terms = vec![];
            let mut len = 0u32;
            let mut pairs = cols
                .next()
                .ok_or("missing postings")?
                .split_ascii_whitespace();
            while let Some(term) = pairs.next() {
                let n: u32 = pairs.next().ok_or("tf")?.parse()?;
                self.lists.entry(term.into()).or_default().insert(id, n);
                len = len.checked_add(n).ok_or("passage too long")?;
                terms.push(term.to_owned());
            }
            self.total += u64::from(len);
            self.docs.insert(
                id,
                Passage {
                    first: ids.is_empty(),
                    text: text.to_owned(),
                    len,
                    terms,
                },
            );
            ids.push(id);
        }
        if cost == 0 {
            self.notes.push(record);
        } else {
            let key = if ids.is_empty() {
                None
            } else {
                q.split_once('=').map(|(k, _)| k.trim().to_lowercase())
            };
            if let Some(k) = &key {
                if let Some(old) = self.keys.insert(k.clone(), ids.clone()) {
                    for id in old {
                        self.remove(id);
                    }
                }
            }
            self.used += cost;
            self.turns.push_back(Turn {
                record,
                ids,
                cost,
                answer,
                key,
            });
        }
        Ok(())
    }
}
struct Store {
    _lock: File,
    dir: std::path::PathBuf,
    log: File,
    index: Index,
}
impl Store {
    fn open(dir: &Path) -> Result<Self> {
        if !dir.exists() {
            let mut b = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            b.create(dir)?;
        }
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err("private directory required".into());
        }
        let open = |name: &str| -> Result<File> {
            let p = dir.join(name);
            if p.is_symlink() {
                return Err("unexpected symlink".into());
            }
            Ok(OpenOptions::new()
                .create(true)
                .append(true)
                .read(true)
                .open(p)?)
        };
        let lock = open("session.lock")?;
        lock.try_lock().map_err(|_| "A8 session in use")?;
        let log = open("index.a8")?;
        if log.metadata()?.len() > MAX {
            return Err("oversized journal".into());
        }
        let mut index = Index::default();
        let mut reader = BufReader::new(&log);
        loop {
            let mut row = String::new();
            if reader.read_line(&mut row)? == 0 {
                break;
            }
            index.restore(row)?;
        }
        Ok(Self {
            _lock: lock,
            dir: dir.into(),
            log,
            index,
        })
    }
    fn compact(&mut self, reset: bool) -> Result<()> {
        let tmp = self.dir.join("index.tmp");
        if tmp.exists() {
            fs::remove_file(&tmp)?;
        }
        let mut f = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(&tmp)?;
        for s in &self.index.notes {
            f.write_all(s.as_bytes())?;
        }
        if !reset {
            for t in &self.index.turns {
                f.write_all(t.record.as_bytes())?;
            }
        }
        f.sync_all()?;
        fs::rename(tmp, self.dir.join("index.a8"))?;
        self.log = f;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        if reset {
            let notes = std::mem::take(&mut self.index.notes);
            self.index = Index::default();
            for s in notes {
                self.index.restore(s)?;
            }
        }
        Ok(())
    }
    fn add(&mut self, q: &str, a: &str, note: bool) -> Result<()> {
        if !valid_line(q) || !valid_line(a) {
            return Err("invalid turn".into());
        }
        if note
            && (tokens(q) > 4096
                || self.index.notes.len() >= 4096
                || self.index.notes.iter().map(String::len).sum::<usize>() + q.len() * 10
                    > 64 * 1024 * 1024)
        {
            return Err("notes quota".into());
        }
        let s = frame(q, a, note);
        let n = s.len() as u64;
        if self.log.metadata()?.len() + n > MAX {
            self.compact(false)?;
        }
        if self.log.metadata()?.len() + n > MAX {
            return Err("journal quota".into());
        }
        self.index.restore(s.clone())?;
        self.log.write_all(s.as_bytes())?;
        self.log.sync_data()?;
        Ok(())
    }
}
struct Worker {
    child: Child,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    fn start(p: &OsString) -> Result<Self> {
        let mut child = Command::new(p)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = BufWriter::new(child.stdin.take().ok_or("stdin")?);
        let output = BufReader::new(child.stdout.take().ok_or("stdout")?);
        Ok(Self {
            child,
            input,
            output,
        })
    }
    fn query(&mut self, x: &Index, t: &[String]) -> Result<Vec<(u64, f64)>> {
        let w = &mut self.input;
        writeln!(w, "{}\t{}\t{}", x.docs.len(), x.total, t.join(" "))?;
        for term in t.iter().collect::<BTreeSet<_>>() {
            if let Some(list) = x.lists.get(term) {
                write!(w, "{term}")?;
                for (id, tf) in list {
                    write!(w, " {id} {} {tf}", x.docs[id].len)?;
                }
                writeln!(w)?;
            }
        }
        writeln!(w)?;
        w.flush()?;
        let mut hits = vec![];
        loop {
            let mut row = String::new();
            if self.output.read_line(&mut row)? == 0 {
                return Err("CCOS worker closed".into());
            }
            if row.trim() == "." {
                return Ok(hits);
            }
            let (i, v) = row.trim().split_once(' ').ok_or("CCOS response")?;
            let i = i.parse::<u64>()?;
            let v = v.parse::<f64>()?;
            if hits.len() >= 16 || !x.docs.contains_key(&i) || !v.is_finite() || v <= 0. {
                return Err("invalid score".into());
            }
            hits.push((i, v));
        }
    }
}
fn phrase(t: &[String], doc: &str, df: &[u32]) -> f64 {
    if t.len() < 3 {
        return 0.;
    }
    let w = words(doc).collect::<Vec<_>>();
    t.windows(3)
        .filter(|p| w.windows(3).any(|s| s == *p))
        .map(|p| 1. / (2. + f64::from(df[triple(p)])).ln())
        .sum()
}
fn reply(engine: &Engine, df: &[u32], worker: &mut Worker, x: &Index, q: &str) -> Result<String> {
    let mut t = terms(q);
    t.truncate(128);
    let required = t.len().min(4);
    if words(q).any(|w| matches!(w.as_str(), "son" | "sa" | "its" | "it" | "lui" | "elle")) {
        if let Some(last) = x.turns.back() {
            if let Some(a) = last.answer.strip_prefix("> ") {
                t.extend(terms(suffix(a)).into_iter().take(6));
            }
        }
    }
    let mut answer = "Je ne sais pas.".to_owned();
    if t.is_empty() {
        return Ok(answer);
    }
    let query = t.join(" ");
    let mut high = f64::NEG_INFINITY;
    for (id, bm) in worker.query(x, &t)? {
        let doc = &x.docs[&id].text;
        if !covers(doc, &t[..required]) {
            continue;
        }
        let score = bm + engine.relevance(&t, doc) + phrase(&t, doc, df)
            - 0.01 * engine.cost(doc, suffix(&query));
        if score > high {
            high = score;
            answer = format!("> {doc}");
        }
    }
    Ok(answer)
}
pub(crate) fn chat8(m: &Path, r: &Path, x: &Path, p: &OsString, dir: &Path) -> Result<()> {
    run(m, r, x, p, dir, None, None)
}
pub(crate) fn run(
    m: &Path,
    r: &Path,
    x: &Path,
    p: &OsString,
    dir: &Path,
    extension: Option<(&Path, &Path, bool)>,
    pretraining: Option<Config<'_>>,
) -> Result<()> {
    verify8(x)?;

    let engine = Engine::load(m, r, x, p)?;
    let df = fs::read(x.join("triples.df"))?
        .chunks_exact(4)
        .map(|a| u32::from_le_bytes(a.try_into().unwrap()))
        .collect::<Vec<_>>();
    let mut worker = Worker::start(p)?;
    let generator = pretraining
        .as_ref()
        .and_then(|c| c.generation)
        .map(|(p, n)| {
            a11::Generator::load(
                p,
                n,
                pretraining.as_ref().and_then(|c| c.selector),
                pretraining.as_ref().and_then(|c| c.decoder),
            )
        })
        .transpose()?;
    let reader = pretraining
        .map(|c| a9::a10::Reader::load(c.base, c.pin))
        .transpose()?;
    let ext = if let Some((b, n, bench)) = extension {
        let a = a9::Router::load(b, n)?;
        if bench {
            return a.benchmark(
                &engine,
                &df,
                &mut worker,
                dir,
                reader.as_ref(),
                generator.as_ref(),
            );
        }
        Some(a)
    } else {
        None
    };
    let mut store = Store::open(dir)?;
    let mut history = reader
        .as_ref()
        .map(|_| history::History::open(dir))
        .transpose()?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let q = line.trim();
        if !valid_line(q) {
            return Err("one message per line".into());
        }
        if let (Some(model), Some(query)) = (&reader, q.strip_prefix("/related ")) {
            model.related(&store.index, query);
            continue;
        }
        if let (Some(model), Some(router), Some(query)) = (&reader, &ext, q.strip_prefix("/synth "))
        {
            let (_, ids) = router.ranked(&mut worker, &store.index, query)?;
            println!("{}", model.run(&store.index, query, &ids).text);
            continue;
        }
        if let (Some(g), Some(model), Some(router), Some(query)) =
            (&generator, &reader, &ext, q.strip_prefix("/explore "))
        {
            let (_, ids) = router.ranked(&mut worker, &store.index, query)?;
            let out = model.run(&store.index, query, &ids);
            println!(
                "{}",
                g.answer(&store.index, history.as_ref(), query, &out.ids, g.limit)
                    .text
            );
            continue;
        }
        if let (Some(g), Some(model), Some(router)) = (&generator, &reader, &ext) {
            if g.enabled()
                && (q.ends_with('?')
                    || a11::request(q)
                    || (g.decoder.is_some() && a11::a13::imperative(q)))
                && !q.starts_with('/')
            {
                store.index.reserve(tokens(q) + 4)?;
                let answer = g.dialogue(&store.index, history.as_ref(), q, |part| {
                    let (_, ids) = router.ranked(&mut worker, &store.index, part)?;
                    Ok(model.run(&store.index, part, &ids).ids)
                })?;
                let record = if q.ends_with('?') {
                    q.to_owned()
                } else {
                    format!("{q} ?")
                };
                store.add(&record, &answer, false)?;
                println!("{answer}");
                continue;
            }
        }
        if let Some(h) = &mut history {
            if let Some(msg) = h.command(q)? {
                println!("{msg}");
                continue;
            }
        }
        match q {
            "/usage" => println!("{}", store.index.used),
            "/reset" => {
                store.compact(true)?;
                println!("RESET");
            }
            "/compact" => {
                store.compact(false)?;
                println!("COMPACTED");
            }
            _ => {
                if let Some(s) = q.strip_prefix("/save ") {
                    store.add(s, "SAVED", true)?;
                    println!("SAVED");
                    continue;
                }
                if let Some(ext) = &ext {
                    if let Some(s) = q.strip_prefix("/sources ") {
                        ext.sources(&mut worker, &store.index, s)?;
                        continue;
                    }
                    if let Some(s) = q.strip_prefix("/correct ") {
                        let (key, value) = s.split_once('=').ok_or("expected key = value")?;
                        if !store.index.keys.contains_key(&key.trim().to_lowercase())
                            || value.trim().is_empty()
                            || s.ends_with('?')
                        {
                            return Err("unknown key or invalid correction".into());
                        }
                        store.add(s, "CORRECTED", false)?;
                        println!("CORRECTED");
                        continue;
                    }
                }
                store.index.reserve(tokens(q) + 4)?;
                let a = if q.ends_with('?') {
                    if let (Some(a), Some(r), Some(g)) = (&ext, &reader, &generator) {
                        let (_, ids) = a.ranked(&mut worker, &store.index, q)?;
                        let out = r.run(&store.index, q, &ids);
                        let generated =
                            g.protected(&store.index, history.as_ref(), q, &out.ids, g.limit);
                        generated.text
                    } else if let (Some(a), Some(r)) = (&ext, &reader) {
                        let (_, ids) = a.ranked(&mut worker, &store.index, q)?;
                        if store
                            .index
                            .keys
                            .contains_key(&q.trim_end_matches('?').trim().to_lowercase())
                        {
                            reply(&engine, &df, &mut worker, &store.index, q)?
                        } else {
                            let safe = a9::guard(
                                reply(&engine, &df, &mut worker, &store.index, q)?,
                                a.answer(&engine, &df, &mut worker, &store.index, q)?,
                                q,
                            );
                            a9::a10::protect(&safe, &r.run(&store.index, q, &ids).text).to_owned()
                        }
                    } else if let Some(a) = &ext {
                        a9::guard(
                            reply(&engine, &df, &mut worker, &store.index, q)?,
                            a.answer(&engine, &df, &mut worker, &store.index, q)?,
                            q,
                        )
                    } else {
                        reply(&engine, &df, &mut worker, &store.index, q)?
                    }
                } else {
                    "OK".to_owned()
                };
                store.add(q, &a, false)?;
                println!("{a}");
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_window_and_eviction() -> Result<()> {
        let mut x = Index::default();
        let f = frame("ancienne", "OK", false);
        x.restore(f)?;
        x.reserve(CAP - x.used)?;
        assert!(x.lists.contains_key("ancienne"));
        assert!(x.reserve(CAP + 1).is_err());
        x.reserve(CAP)?;
        assert!(x.lists.is_empty() && x.docs.is_empty() && x.total == 0 && x.used == 0);
        Ok(())
    }
    #[test]
    fn postings_and_corrections() -> Result<()> {
        let mut x = Index::default();
        x.restore(frame("clé = été été", "OK", false))?;
        assert_eq!(x.lists["été"][&0], 2);
        x.restore(frame("CLÉ = hiver", "OK", false))?;
        assert_eq!(x.total, 2);
        assert!(!x.lists.contains_key("été"));
        assert_eq!(x.docs.len(), 1);
        assert!(x
            .restore(frame("bad", "OK", false).replace("bad", "cut"))
            .is_err());
        assert!(x
            .restore(frame("bad", "OK", false).trim_end().into())
            .is_err());
        Ok(())
    }
    #[test]
    fn journal_restart_reset_lock() -> Result<()> {
        let dir = env::temp_dir().join(format!("a8-journal-{}", std::process::id()));
        let mut s = Store::open(&dir)?;
        assert!(Store::open(&dir).is_err());
        s.add("archive lune", "SAVED", true)?;
        s.add("projet Orion", "OK", false)?;
        s.add("projet ?", "> projet Orion", false)?;
        let used = s.index.used;
        s.compact(false)?;
        drop(s);
        let mut s = Store::open(&dir)?;
        assert_eq!(s.index.used, used);
        assert!(s.index.lists.contains_key("orion"));
        assert_eq!(s.index.turns.back().unwrap().answer, "> projet Orion");
        s.compact(true)?;
        drop(s);
        let s = Store::open(&dir)?;
        assert_eq!(s.index.used, 0);
        assert!(!s.index.lists.contains_key("orion"));
        assert!(s.index.lists.contains_key("lune"));
        s.log.try_clone()?.write_all(b"partial")?;
        drop(s);
        assert!(Store::open(&dir).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    #[test]
    fn exact_phrases_only() {
        let df = vec![5; WIDTH];
        let t = terms("red green blue");
        assert!(phrase(&t, "red green blue", &df) > 0.);
        assert_eq!(phrase(&t, "blue green red", &df), 0.);
    }
}
