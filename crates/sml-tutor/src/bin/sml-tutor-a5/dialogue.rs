#[path = "a8.rs"]
pub(super) mod a8;
// A7 bounded, extractive dialogue. Only explicit notes outlive a session.
use super::*;
use std::collections::VecDeque;
use std::io::BufRead;
use std::process::{Command, Stdio};
const LIMIT: usize = 256 * 1024;
// Reversible text spans. Up to eight scalars of one class, punctuation singly.
fn tokens(s: &str) -> usize {
    let (mut n, mut kind, mut len) = (0, 0, 0);
    for c in s.chars() {
        let k = if c.is_alphanumeric() {
            1
        } else if c.is_whitespace() {
            2
        } else {
            3
        };
        if k != kind || len == 8 || k == 3 {
            n += 1;
            len = 0;
        }
        kind = k;
        len += 1;
    }
    n
}
#[derive(Default)]
struct Window {
    turns: VecDeque<(String, String, usize)>,
    used: usize,
}
impl Window {
    fn reserve(&mut self, cost: usize) -> Result<()> {
        if cost > LIMIT {
            return Err("turn exceeds 262144 tokens".into());
        }
        while self.used + cost > LIMIT {
            self.used -= self.turns.pop_front().ok_or("window invariant")?.2;
        }
        Ok(())
    }
    fn push(&mut self, q: &str, a: &str) -> Result<()> {
        let cost = tokens(q) + tokens(a) + 4;
        self.reserve(cost)?;
        self.turns.push_back((q.into(), a.into(), cost));
        self.used += cost;
        Ok(())
    }
}
fn valid_line(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}
fn remember(dir: &Path, s: &str) -> Result<()> {
    if !valid_line(s) || tokens(s) > 4096 {
        return Err("invalid note".into());
    }
    let id = Digest::of(s.as_bytes()).to_hex();
    let mut f = File::create_new(dir.join(id))?;
    f.write_all(s.as_bytes())?;
    f.sync_all()?;
    Ok(())
}
fn recall(dir: &Path) -> Result<Vec<String>> {
    let mut files = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|e| e.file_name());
    let mut notes = vec![];
    let mut budget = 16 * 1024 * 1024;
    for e in files {
        let md = fs::symlink_metadata(e.path())?;
        if !md.is_file() || md.len() > 131072 || md.len() > budget || notes.len() >= 4096 {
            return Err("invalid archive or quota".into());
        }
        budget -= md.len();
        let s = fs::read_to_string(e.path())?;
        if !valid_line(&s)
            || tokens(&s) > 4096
            || e.file_name() != OsString::from(Digest::of(s.as_bytes()).to_hex())
        {
            return Err("corrupt note".into());
        }
        notes.push(s);
    }
    Ok(notes)
}
fn search(worker: &Path, q: &str, docs: &[&str]) -> Result<Vec<(usize, f64)>> {
    let mut child = Command::new(worker)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = (|| -> Result<()> {
        let mut input = BufWriter::new(child.stdin.take().ok_or("worker stdin")?);
        writeln!(input, "{q}")?;
        for d in docs {
            writeln!(input, "{d}")?;
        }
        input.flush()?;
        Ok(())
    })();
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err("CCOS failed".into());
    }
    let mut hits = vec![];
    for row in std::str::from_utf8(&output.stdout)?.lines() {
        let (i, v) = row.split_once(' ').ok_or("CCOS row")?;
        let i = i.parse::<usize>()?;
        let v = v.parse::<f64>()?;
        if i >= docs.len() || !v.is_finite() || v <= 0. || hits.len() >= 16 {
            return Err("invalid CCOS hit".into());
        }
        hits.push((i, v));
    }
    Ok(hits)
}
fn terms(q: &str) -> Vec<String> {
    words(q)
        .filter(|w| {
            !matches!(
                w.as_str(),
                "le" | "la"
                    | "les"
                    | "de"
                    | "du"
                    | "des"
                    | "est"
                    | "quel"
                    | "quelle"
                    | "mon"
                    | "ma"
                    | "et"
                    | "un"
                    | "une"
                    | "pour"
                    | "dans"
                    | "où"
                    | "a"
                    | "an"
                    | "the"
                    | "is"
                    | "of"
                    | "what"
                    | "which"
                    | "where"
                    | "my"
                    | "for"
                    | "and"
                    | "it"
                    | "son"
                    | "lui"
                    | "elle"
                    | "sa"
                    | "its"
                    | "do"
                    | "you"
                    | "remember"
            )
        })
        .collect()
}
fn suffix(s: &str) -> &str {
    let mut i = s.len().saturating_sub(256);
    while !s.is_char_boundary(i) {
        i += 1;
    }
    &s[i..]
}
struct Engine {
    lanes: [Lane; 2],
    freq: Vec<Vec<u32>>,
    worker: OsString,
}
impl Engine {
    fn load(m: &Path, r: &Path, x: &Path, worker: &OsString) -> Result<Self> {
        let lanes = load7(m, r, x)?;
        let mut freq = vec![];
        for l in 0..2 {
            freq.push(
                fs::read(x.join(bank(l, 0)))?
                    .chunks_exact(4)
                    .map(|a| u32::from_le_bytes(a.try_into().unwrap()))
                    .collect(),
            );
        }
        Ok(Self {
            lanes,
            freq,
            worker: worker.clone(),
        })
    }
    fn relevance(&self, q: &[String], doc: &str) -> f64 {
        let w = words(doc).collect::<Vec<_>>();
        let mut keys = BTreeSet::new();
        for t in &w {
            keys.insert(term(1, t));
        }
        for pair in w.windows(2) {
            keys.insert(term(term(1, &pair[0]) ^ 0x80000, &pair[1]));
        }
        let weight = |k: usize| {
            if keys.contains(&k) {
                1. / (2. + (self.freq[0][k] + self.freq[1][k]) as f64).ln()
            } else {
                0.
            }
        };
        let unigram = q.iter().map(|t| weight(term(1, t))).sum::<f64>();
        unigram
            + q.windows(2)
                .map(|p| weight(term(term(1, &p[0]) ^ 0x80000, &p[1])))
                .sum::<f64>()
    }
    // Conditional query likelihood given a retrieved suffix, with no training.
    fn cost(&self, doc: &str, q: &str) -> f64 {
        let mut b = suffix(doc).as_bytes().to_vec();
        b.push(b' ');
        let start = b.len();
        b.extend_from_slice(q.as_bytes());
        let loss = |s: &[u8]| {
            mixture(
                self.lanes[0].measure::<6, 5>(s).0[5],
                self.lanes[1].measure::<6, 5>(s).0[5],
            )
        };
        (loss(&b) - loss(&b[..start])) / q.len() as f64
    }
    fn answer(
        &self,
        win: &Window,
        notes: &[String],
        q: &str,
        mode: Mode,
    ) -> Result<Option<String>> {
        let mut t = terms(q);
        t.truncate(128);
        let required = t.len().min(4);
        if q.split(|c: char| !c.is_alphanumeric()).any(|x| {
            matches!(
                x.to_lowercase().as_str(),
                "son" | "sa" | "its" | "it" | "lui" | "elle"
            )
        }) {
            if let Some((_, a, _)) = win.turns.back() {
                t.extend(terms(suffix(a)).into_iter().take(6));
            }
        }
        if t.is_empty() {
            return Ok(None);
        }
        let query = t.join(" ");
        let mut docs = vec![];
        let mut seen = BTreeSet::new();
        for (user, assistant, _) in win.turns.iter().rev() {
            if !user.ends_with('?') && !user.starts_with('/') {
                if let Some((key, _)) = user.split_once('=') {
                    if !seen.insert(key.trim().to_lowercase()) {
                        continue;
                    }
                }
                docs.push(user.as_str());
            }
            if let Some(s) = assistant.strip_prefix("> ") {
                if !s.contains('=') {
                    docs.push(s);
                }
            }
        }
        docs.extend(notes.iter().map(String::as_str));
        let parts = docs.iter().flat_map(|doc| chunks(doc)).collect::<Vec<_>>();
        let docs = parts;
        let hits = if mode == Mode::Recent {
            docs.iter()
                .enumerate()
                .take(16)
                .filter(|(_, doc)| words(doc).any(|w| t.contains(&w)))
                .map(|(i, _)| (i, 1.))
                .collect()
        } else {
            search(self.worker.as_ref(), &query, &docs)?
        };
        let mut best = None;
        let mut score = f64::NEG_INFINITY;
        for (i, bm) in hits {
            let doc = docs[i];
            if !covers(doc, &t[..required]) {
                continue;
            }
            let lexical = if mode == Mode::NoWords {
                0.
            } else {
                self.relevance(&t, doc)
            };
            let value = bm + lexical
                - if mode == Mode::NoLocal {
                    0.
                } else {
                    0.01 * self.cost(doc, suffix(&query))
                };
            if value > score {
                score = value;
                best = Some(doc.chars().take(512).collect());
            }
        }
        Ok(best)
    }
}
fn covers(doc: &str, required: &[String]) -> bool {
    let set = words(doc).collect::<BTreeSet<_>>();
    required.iter().all(|w| set.contains(w))
}
fn chunks(mut doc: &str) -> Vec<&str> {
    let mut out = vec![];
    while !doc.is_empty() {
        let end = doc.char_indices().nth(512).map_or(doc.len(), |(i, _)| i);
        out.push(&doc[..end]);
        if end == doc.len() {
            break;
        }
        doc = &doc[doc.char_indices().nth(448).unwrap().0..];
    }
    out
}
pub(super) fn chat(m: &Path, r: &Path, x: &Path, worker: &OsString, dir: &Path) -> Result<()> {
    let model = Engine::load(m, r, x, worker)?;
    let mut win = Window::default();
    if !dir.exists() {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err("expected dedicated notes directory".into());
    }
    let mut notes = recall(dir)?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let q = line.trim();
        if !valid_line(q) {
            return Err("one nonempty message per line".into());
        }
        if q == "/reset" {
            win = Window::default();
            println!("RESET");
            continue;
        }
        if q == "/usage" {
            println!("{}", win.used);
            continue;
        }
        if let Some(s) = q.strip_prefix("/save ") {
            if notes.len() >= 4096
                || notes.iter().map(String::len).sum::<usize>() + s.len() > 16 * 1024 * 1024
            {
                return Err("archive full".into());
            }
            remember(dir, s)?;
            notes = recall(dir)?;
            println!("SAVED");
            continue;
        }
        win.reserve(tokens(q) + 4)?;
        let a = if q.ends_with('?') {
            match model.answer(&win, &notes, q, Mode::Full)? {
                Some(excerpt) => format!("> {excerpt}"),
                None => "Je ne sais pas.".to_owned(),
            }
        } else {
            "OK".to_owned()
        };
        win.push(q, &a)?;
        println!("{a}");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Full,
    Recent,
    NoWords,
    NoLocal,
}

pub(super) fn bench(m: &Path, r: &Path, x: &Path, worker: &OsString) -> Result<()> {
    let model = Engine::load(m, r, x, worker)?;
    println!("mode\tlang\tposition\ttokens\tturns\texact\tmicros");
    for (lang, q, gold) in [
        (
            "fr",
            "Quel est le code du satellite Églantine ?",
            "Le code du satellite Églantine est R91F.",
        ),
        (
            "en",
            "What is the code of satellite Primrose?",
            "The code of satellite Primrose is G87D.",
        ),
    ] {
        for pos in [0, 25, 50, 75, 100] {
            let mut w = Window::default();
            let reserved = tokens(q) + 4;
            let available = LIMIT - reserved - tokens(gold) - 5;
            let first = (available * pos) / 100;
            let mut id = 0;
            for mut left in [first, available - first] {
                while left > 0 {
                    let s = if lang == "fr" {
                        format!("Le code du satellite Uranus{id} est T{id}.")
                    } else {
                        format!("The code of satellite Venus{id} is K{id}.")
                    };
                    let n = tokens(&s) + 5;
                    if left < n + 6 {
                        w.push(&".".repeat(left - 5), "OK")?;
                        break;
                    }
                    w.push(&s, "OK")?;
                    id += 1;
                    left -= n;
                }
                if w.used == first {
                    w.push(gold, "OK")?;
                }
            }
            w.reserve(reserved)?;
            if w.used + reserved != LIMIT {
                return Err("bad benchmark size".into());
            }
            for mode in [Mode::Recent, Mode::NoWords, Mode::NoLocal, Mode::Full] {
                let now = std::time::Instant::now();
                let result = model.answer(&w, &[], q, mode)?;
                let exact = usize::from(result.as_deref() == Some(gold));
                println!(
                    "{mode:?}\t{lang}\t{pos}\t{LIMIT}\t{}\t{exact}\t{}",
                    w.turns.len(),
                    now.elapsed().as_micros()
                );
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_suffix() {
        let mut t = Table::new(256);
        let mut key = [3; 256];
        t.observe(&key, 7);
        assert!(t.predict(&key, 7, 0.5).1);
        assert!(!t.predict(&key[1..], 7, 0.5).1);
        key[0] = 4;
        assert!(!t.predict(&key, 7, 0.5).1);
        assert_ne!(table_magic(256), table_magic(64));
    }
    #[test]
    fn exact_limit() {
        let mut w = Window::default();
        w.push("é", "🙂").unwrap();
        w.push(&".".repeat(LIMIT - 11), "b").unwrap();
        assert_eq!(w.used, LIMIT);
        assert!(w.reserve(LIMIT + 1).is_err());
        assert_eq!(w.used, LIMIT);
        w.reserve(1).unwrap();
        assert_eq!(w.turns.len(), 1);
        assert_eq!(w.used, LIMIT - 6);
    }
    #[test]
    fn avoid_partial_match() {
        assert!(terms("Et lui ?").is_empty());
        assert!(!covers(
            "Le code du satellite Alpha",
            &terms("Quel est le code du satellite Beta ?")
        ));
        assert!(covers(
            "Le code du satellite Beta",
            &terms("Quel est le code du satellite Beta ?")
        ));
    }
    #[test]
    fn boundaries() {
        assert_eq!(tokens("éà abcdefghi!"), 5);
        assert_eq!(tokens("😃😃"), 2);
        let s = "é😃".repeat(900);
        assert!(suffix(&s).len() <= 256);
        assert!(chunks(&s).last().unwrap().ends_with("é😃"));
        assert!(chunks(&s).iter().all(|p| p.chars().count() <= 512));
    }
    #[test]
    fn persistence() {
        let dir = env::temp_dir().join(format!("sml-a7-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        remember(&dir, "code été").unwrap();
        assert_eq!(recall(&dir).unwrap(), ["code été"]);
        assert!(remember(&dir, "code été").is_err());
        fs::write(dir.join("bad"), "wrong").unwrap();
        assert!(recall(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
