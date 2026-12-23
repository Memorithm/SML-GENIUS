//! A9 opt-in routing and retrieval over the A8 index.
use super::*;
#[path = "a10.rs"]
pub(super) mod a10;
const MODELS: [&str; 7] = [
    "francais",
    "new",
    "science-en",
    "science-fr",
    "tasks",
    "FR",
    "EN",
];
pub(super) struct Router {
    models: Vec<Model>,
    graph: BTreeMap<String, Vec<(String, f64)>>,
}
pub(super) fn keywords(q: &str) -> Vec<String> {
    let mut used = BTreeSet::new();
    terms(q)
        .into_iter()
        .filter(|w| {
            !matches!(
                w.as_str(),
                "i" | "me"
                    | "we"
                    | "that"
                    | "to"
                    | "in"
                    | "on"
                    | "was"
                    | "did"
                    | "have"
                    | "had"
                    | "has"
                    | "about"
                    | "with"
                    | "when"
                    | "how"
                    | "many"
                    | "at"
                    | "from"
                    | "can"
                    | "you"
                    | "my"
                    | "were"
                    | "would"
                    | "s"
                    | "m"
                    | "je"
                    | "il"
                    | "j"
                    | "que"
                    | "qui"
                    | "ai"
                    | "ce"
                    | "dans"
                    | "qu"
                    | "en"
                    | "au"
                    | "sur"
                    | "est"
                    | "mes"
                    | "l"
                    | "d"
            ) && used.insert(w.clone())
        })
        .take(48)
        .collect()
}
fn route(models: &[Model], q: &str) -> usize {
    let b = suffix(q).as_bytes();
    models
        .iter()
        .map(|m| m.loss(b)[3])
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(i, _)| i)
}
pub(super) fn variants(w: &str) -> Vec<String> {
    let mut v = vec![];
    if w.len() > 4 {
        for ending in ["s", "ed", "ing"] {
            if let Some(base) = w.strip_suffix(ending) {
                if base.len() >= 3 {
                    v.push(base.to_owned());
                }
            }
        }
        if !w.ends_with('s') {
            v.push(format!("{w}s"));
        }
    }
    v
}
fn ranks(
    x: &Index,
    t: &[String],
    hits: Vec<(u64, f64)>,
    model: &Model,
    graph: &BTreeMap<String, Vec<(String, f64)>>,
) -> Vec<u64> {
    let mut scores = vec![];
    for (id, bm) in hits {
        let doc = &x.docs[&id].text;
        let set = words(doc).collect::<BTreeSet<_>>();
        let mut score = bm;
        let mut direct = 0;
        for w in t {
            if set.contains(w) {
                direct += 1;
                score += 1.;
            } else if variants(w).iter().any(|v| set.contains(v)) {
                direct += 1;
                score += 0.5;
            }
            if let Some(edges) = graph.get(w) {
                for (v, s) in edges {
                    if set.contains(v) {
                        score += s;
                    }
                }
            }
        }
        if direct == 0 {
            continue;
        }
        let b = suffix(doc).as_bytes();
        score -= 0.08 * model.loss(b)[3] / b.len().max(1) as f64;
        scores.push((id, score));
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
    scores.into_iter().map(|(id, _)| id).collect()
}
impl Router {
    pub(super) fn load(b: &Path, n: &Path) -> Result<Self> {
        let mut models = vec![];
        let mut receipt = String::new();
        for (i, name) in MODELS.iter().enumerate() {
            let dir = if i < 5 { b } else { n }.join(name);
            let p = dir.join("counts.a5");
            let pin = fs::read_to_string(dir.join("COMPLETE"))?;
            if pin.len() != 64 {
                return Err("invalid specialist receipt".into());
            }
            receipt.push_str(&digest(&p, BANK_LEN)?);
            models.push(Model::restore(&p, &pin)?);
        }
        let path = n.join("graph.tsv");
        let len = fs::metadata(&path)?.len();
        if len > 8_000_000 {
            return Err("oversized association table".into());
        }
        receipt.push_str(&digest(&path, len)?);
        if Digest::of(receipt.as_bytes()).to_hex()
            != "865b03a6c4e42ddf80132dcf78d1d72dc77e6f8587c26b42a897aecc170b579a"
        {
            return Err("A9 model set mismatch".into());
        }
        let mut graph = BTreeMap::new();
        for line in fs::read_to_string(path)?.lines() {
            let mut parts = line.split('\t');
            let a = parts.next().ok_or("source")?;
            let v = parts.next().ok_or("target")?;
            let s = parts.next().ok_or("weight")?.parse::<f64>()?;
            graph
                .entry(a.to_owned())
                .or_insert_with(Vec::new)
                .push((v.to_owned(), s));
        }
        Ok(Self { models, graph })
    }
    pub(super) fn ranked(&self, w: &mut Worker, x: &Index, q: &str) -> Result<(usize, Vec<u64>)> {
        self.variant(w, x, q, true, true)
    }
    fn variant(
        &self,
        w: &mut Worker,
        x: &Index,
        q: &str,
        routing: bool,
        associations: bool,
    ) -> Result<(usize, Vec<u64>)> {
        let k = if routing { route(&self.models, q) } else { 1 };
        let t = keywords(q);
        let mut expanded = t.clone();
        for term in &t {
            for alt in variants(term) {
                if x.lists.contains_key(&alt) {
                    expanded.push(alt);
                }
            }
        }
        let hits = if t.is_empty() {
            vec![]
        } else {
            w.query(x, &expanded)?
        };
        let empty = BTreeMap::new();
        Ok((
            k,
            ranks(
                x,
                &t,
                hits,
                &self.models[k],
                if associations { &self.graph } else { &empty },
            ),
        ))
    }
    pub(super) fn sources(&self, worker: &mut Worker, x: &Index, q: &str) -> Result<()> {
        let (k, ids) = self.ranked(worker, x, q)?;
        println!("MODEL {}", MODELS[k]);
        for id in ids.into_iter().take(5) {
            println!("{} {}", id, x.docs[&id].text);
        }
        println!(".");
        Ok(())
    }
    pub(super) fn answer(
        &self,
        e: &Engine,
        df: &[u32],
        w: &mut Worker,
        x: &Index,
        q: &str,
    ) -> Result<String> {
        let (_, ids) = self.ranked(w, x, q)?;
        if keywords(q).len() < 3 {
            return reply(e, df, w, x, q);
        }
        if let Some(&id) = ids.first() {
            let doc = &x.docs[&id].text;
            let set = words(doc).collect::<BTreeSet<_>>();
            let keys = keywords(q);
            let coverage = keys
                .iter()
                .filter(|z| set.contains(*z) || variants(z).iter().any(|alt| set.contains(alt)))
                .count();
            if coverage >= 3 && coverage * 2 >= keys.len() {
                return Ok(format!("> {doc}"));
            }
        }
        reply(e, df, w, x, q)
    }
}
pub(super) fn guard(baseline: String, candidate: String, q: &str) -> String {
    if baseline == "Je ne sais pas."
        || !covers(
            &candidate,
            &terms(q).into_iter().take(4).collect::<Vec<_>>(),
        )
    {
        baseline
    } else {
        candidate
    }
}
fn sessions(ids: &[u64], origin: &BTreeMap<u64, usize>) -> String {
    let mut seen = BTreeSet::new();
    ids.iter()
        .map(|id| origin[id])
        .filter(|i| seen.insert(*i))
        .take(5)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}
impl Router {
    // Input contains anonymous session ordinals and text only. No answer key.
    pub(super) fn benchmark(
        &self,
        e: &Engine,
        df: &[u32],
        w: &mut Worker,
        path: &Path,
        reader: Option<&a10::Reader>,
        generator: Option<&a11::Generator>,
    ) -> Result<()> {
        let mut x = Index::default();
        let mut origin = BTreeMap::new();
        let mut count = 0;
        for row in BufReader::new(File::open(path)?).lines() {
            let row = row?;
            let mut parts = row.splitn(3, '\t');
            let kind = parts.next().ok_or("kind")?;
            let i = parts.next().ok_or("ordinal")?.parse::<usize>()?;
            let s = parts.next().ok_or("missing text")?;
            if !valid_line(s) {
                return Err("invalid replay text".into());
            }
            match kind {
                "T" if i == count && x.question_day.is_none() && !x.turns.is_empty() => {
                    if !history::date(s) {
                        return Err("invalid question day".into());
                    }
                    x.question_day = Some(s.to_owned());
                }
                "M" if x.question_day.is_none() => {
                    if s.ends_with('?') || s.contains('=') {
                        return Err("use quoted messages".into());
                    }
                    let first = x.next;
                    x.restore(frame(s, "OK", false))?;
                    for id in first..x.next {
                        origin.insert(id, i);
                    }
                }
                "Q" if i == count && !x.turns.is_empty() => {
                    x.reserve(tokens(s) + 4)?;
                    let mut t = terms(s);
                    t.truncate(128);
                    let raw = w
                        .query(&x, &t)?
                        .into_iter()
                        .map(|v| v.0)
                        .collect::<Vec<_>>();
                    let (k, ids) = self.ranked(w, &x, s)?;
                    let baseline = reply(e, df, w, &x, s)?;
                    let answer = self.answer(e, df, w, &x, s)?;
                    let safe = guard(baseline.clone(), answer.clone(), s);
                    if let Some(r) = reader {
                        let out = r.run(&x, s, &ids);
                        if let Some(g) = generator {
                            let mut row = format!(
                                "{i}\t{}\t{}\t{}",
                                x.used + tokens(s) + 4,
                                sessions(&out.ids, &origin),
                                a10::protect(&safe, &out.text)
                            );
                            for cap in [256, 512, 1024] {
                                let result = g.answer(&x, None, s, &out.ids, cap);
                                row.push_str(&format!(
                                    "\t{}\t{}\t{}",
                                    result.used,
                                    sessions(&result.evidence, &origin),
                                    result.text
                                ));
                            }
                            row.push('\t');
                            row.push_str(&g.protected(&x, None, s, &out.ids, g.limit).text);
                            if g.enabled() {
                                let result = g.baseline_dialogue(&x, None, s, |part| {
                                    if part == s {
                                        return Ok(out.ids.clone());
                                    }
                                    let (_, ids) = self.ranked(w, &x, part)?;
                                    Ok(r.run(&x, part, &ids).ids)
                                })?;
                                row.push('\t');
                                row.push_str(&result);
                                if let Some(decoder) = &g.decoder {
                                    let response = decoder.answer(
                                        &x,
                                        s,
                                        &out.ids,
                                        g.limit,
                                        g.resolve(&x, None, s, &out.ids, g.limit),
                                    );
                                    let verified = if s.matches('?').count() > 1 {
                                        g.dialogue(&x, None, s, |part| {
                                            if part == s {
                                                return Ok(out.ids.clone());
                                            }
                                            let (_, ids) = self.ranked(w, &x, part)?;
                                            Ok(r.run(&x, part, &ids).ids)
                                        })?
                                    } else {
                                        response.verified.0
                                    };
                                    row.push_str(&format!("\t{}\t{}", response.raw, verified));
                                    if let Some(ranked) = decoder.audit(&x, s, &out.ids) {
                                        // Only opaque passage identifiers. Labels stay outside the engine.
                                        for list in [&out.ids, &ranked] {
                                            row.push('\t');
                                            row.push_str(
                                                &list
                                                    .iter()
                                                    .take(16)
                                                    .map(u64::to_string)
                                                    .collect::<Vec<_>>()
                                                    .join(","),
                                            );
                                        }
                                    }
                                }
                            }
                            println!("{row}");
                        } else {
                            println!(
                                "{i}\t{}\t{}\t{}\t{}\t{}\t{safe}\t{}\t{}\t{}",
                                x.used + tokens(s) + 4,
                                sessions(&ids, &origin),
                                sessions(&out.ids, &origin),
                                sessions(&out.no_vector, &origin),
                                sessions(&out.no_cost, &origin),
                                out.plain,
                                out.text,
                                a10::protect(&safe, &out.text)
                            );
                        }
                    } else {
                        let (_, flat) = self.variant(w, &x, s, false, true)?;
                        let (_, plain) = self.variant(w, &x, s, true, false)?;
                        let flat = sessions(&flat, &origin);
                        let plain = sessions(&plain, &origin);
                        println!(
                            "{i}\t{}\t{}\t{}\t{}\t{baseline}\t{answer}\t{safe}\t{flat}\t{plain}",
                            x.used + tokens(s) + 4,
                            MODELS[k],
                            sessions(&raw, &origin),
                            sessions(&ids, &origin)
                        );
                    }
                    count += 1;
                    x = Index::default();
                    origin.clear();
                }
                _ => return Err("invalid replay order".into()),
            }
        }
        if count != 500 || !x.turns.is_empty() {
            return Err("incomplete replay".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guard_keeps_abstention() {
        assert_eq!(
            guard("Je ne sais pas.".into(), "> projet bleu".into(), "projet ?"),
            "Je ne sais pas."
        );
        assert_eq!(
            guard("> badge vert".into(), "> autre".into(), "badge ?"),
            "> badge vert"
        );
    }
    #[test]
    fn query_normalization() {
        assert_eq!(
            keywords("What was my first first bicycle?"),
            ["first", "bicycle"]
        );
        assert_eq!(keywords("Où est mon vélo ?"), ["vélo"]);
        assert!(variants("tickets").contains(&"ticket".to_owned()));
    }
    #[test]
    fn independent_session_ranking() {
        let map = BTreeMap::from([(0, 2), (1, 2), (2, 5), (3, 1)]);
        assert_eq!(sessions(&[1, 2, 0, 3], &map), "2,5,1");
    }
}
