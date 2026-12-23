//! Optional A17. A passage must be attributable to the user. The two
//! references in a proof must come from distinct observations.
use super::align::{self, dot, Aligner, AFTER, BEFORE, DIFF, GAP, LESS, MORE, SUM};
use super::compose::{day, show};
#[path = "quantity18.rs"]
mod quantity18;
use super::*;

pub(super) struct Lookup<'a> {
    x: &'a Index,
    question: &'a str,
    model: &'a Aligner,
    idf: &'a span::Specificity,
    initial: &'a [u64],
    docs: BTreeSet<u64>,
    tagged: bool,
}
#[derive(Clone, Copy)]
struct Line<'a> {
    id: u64,
    text: &'a str,
    cost: usize,
    date: Option<i64>,
}
struct Proof<'a, T> {
    line: Line<'a>,
    value: T,
    score: f32,
}
type Answer17 = (String, usize);

impl<'a> Lookup<'a> {
    pub(super) fn new(
        x: &'a Index,
        question: &'a str,
        ids: &'a [u64],
        model: &'a Aligner,
        idf: &'a span::Specificity,
    ) -> Self {
        let mut docs = ids.iter().copied().take(16).collect::<BTreeSet<_>>();
        docs.extend(x.docs.keys().rev().take(64));
        for w in words(question).filter(|w| w.len() >= 4).take(12) {
            if let Some(matches) = x.lists.get(&w) {
                docs.extend(matches.keys().rev().take(24));
            }
        }
        // Continuations have no role prefix. Never treat a continuation as
        // a separate speaker or a second independent observation.
        docs.retain(|id| x.docs[id].first);
        let tagged = docs.iter().any(|id| body(&x.docs[id].text).1.is_some());
        Self {
            x,
            question,
            initial: ids,
            model,
            idf,
            docs,
            tagged,
        }
    }
    fn lines(&self) -> impl Iterator<Item = Line<'a>> + '_ {
        self.docs.iter().flat_map(|&id| {
            let record = self.x.docs[&id].text.as_str();
            let (s, role) = body(record);
            let valid = role == Some(true) || (!self.tagged && role.is_none());
            let date = role.and_then(|_| day(&record[..10].replace('/', "-")));
            selector::phrases(s)
                .filter(move |_| valid)
                .map(move |text| Line {
                    id,
                    text,
                    date,
                    cost: text.len() + record.len() - s.len(),
                })
        })
    }
    fn relevance(&self, q: &Query, s: &str) -> f32 {
        dot(&self.model.pass, &align::passage(q, s, self.idf))
    }
    pub(super) fn ranked(&self) -> Vec<u64> {
        let q = Query::new(self.question);
        let mut top = BTreeMap::<u64, f32>::new();
        for line in self.lines() {
            if q.overlap(line.text).0 == 0 {
                continue;
            }
            let prior = self
                .initial
                .iter()
                .position(|&i| i == line.id)
                .map_or(0., |i| 2. / (1. + i as f32));
            let score = self.relevance(&q, line.text) + prior;
            top.entry(line.id)
                .and_modify(|v| *v = v.max(score))
                .or_insert(score);
        }
        let mut ids = top.keys().copied().collect::<Vec<_>>();
        ids.sort_by(|i, j| top[j].total_cmp(&top[i]));
        ids.truncate(16);
        ids
    }
    // A personal span can replace silence only in an explicitly attributed
    // history. A competing extract must be separated by a logit margin.
    pub(super) fn extract(&self, cap: usize, model: &Weights) -> Option<Answer17> {
        let text = norm(self.question);
        if !self.tagged
            || self.question.len() > 600
            || has(
                &text,
                &[
                    "most",
                    "last",
                    "first",
                    "recent",
                    "latest",
                    "current",
                    "currently",
                    "now",
                    "since",
                    "each",
                    "both",
                    "together",
                    "left",
                    "ago",
                    "different",
                    "plus",
                    "depuis",
                    "dernier",
                    "premier",
                    "reste",
                    "chaque",
                    "maintenant",
                    "and",
                    "et",
                    "or",
                    "ou",
                    "all",
                    "tous",
                    "total",
                    "times",
                    "fois",
                    "often",
                    "average",
                    "moyenne",
                ],
            )
        {
            return None;
        }
        let q = Query::new(self.question);
        let ranking = self.ranked();
        let mut candidates = Vec::new();
        for line in self.lines().filter(|l| ranking.contains(&l.id)) {
            let (m, _) = q.overlap(line.text);
            if line.cost > cap || m < 2 || uncertain(line.text) {
                continue;
            }
            let (_, ratio) = self.idf.alignment(&q, line.text);
            if ratio < 0.5 {
                continue;
            }
            let x = align::passage(&q, line.text, self.idf);
            let Some((lo, hi, p)) = Sample::new(&q, line.text).prediction(&model.span) else {
                continue;
            };
            let span = &line.text[lo..hi];
            let key = norm(span);
            if key.is_empty()
                || span.len() > 128
                || !guarded(self.question, span)
                || format!(" {text} ").contains(&format!(" {key} "))
                || !a12::compatible(self.question, line.text, span)
            {
                continue;
            }
            let base =
                span::logit(&model.verify, &span::evidence(&q, line.text)) + 1.2 * p.max(1e-6).ln();
            let p = Proposal {
                id: line.id,
                s: line.text,
                doc: line.text,
                text: span,
                score: base,
                p,
                m,
            };
            let cost = line.cost;
            let z = dot(
                &self.model.read,
                &align::extraction(&q, p.s, p.text, p.p, p.score, &x),
            );
            let support = dot(&self.model.pass, &x);
            candidates.push((z, support, p, key, cost));
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (z, support, p, key, cost) = candidates.first()?;
        if *z < self.model.cutoff
            || *support < 0.
            || candidates.iter().skip(1).any(|(v, _, other, k, _)| {
                k != key && (*z - *v < 1. || (other.m >= p.m && other.p >= p.p * 0.8))
            })
        {
            return None;
        }
        Some((format!("{} [#{}]", p.text, p.id), *cost))
    }
    fn unique<T: PartialEq>(
        &self,
        key: &[String],
        read: impl Fn(Line<'a>) -> Option<T>,
    ) -> Result<Option<Proof<'a, T>>> {
        let mut best: Option<Proof<'a, T>> = None;
        let q = Query::new(&key.join(" "));
        for line in self.lines() {
            let tokens = concepts(line.text);
            if !key.iter().all(|w| tokens.contains(w)) {
                continue;
            }
            if uncertain(line.text) {
                return Err("withdrawn or uncertain".into());
            }
            let Some(value) = read(line) else { continue };
            let score = self.relevance(&q, &tokens.join(" "));
            if let Some(p) = &best {
                if p.value != value {
                    return Err("conflict".into());
                }
                if p.score >= score {
                    continue;
                }
            }
            best = Some(Proof { line, value, score });
        }
        Ok(best)
    }
    pub(super) fn compose(&self, cap: usize, fr: bool, silent: bool) -> Option<Answer17> {
        let q = norm(self.question);
        if self.question.len() > 480
            || self.question.matches('?').count() > 1
            || has(
                &q,
                &[
                    "sauf",
                    "except",
                    "sans",
                    "hors",
                    "excluding",
                    "if",
                    "si",
                    "average",
                    "moyenne",
                    "not",
                    "pas",
                    "never",
                    "jamais",
                    "maybe",
                    "either",
                    "unless",
                    "ou",
                    "or",
                    "approximately",
                    "per",
                    "each",
                    "chaque",
                    "hour",
                    "hours",
                    "minutes",
                    "weeks",
                    "semaines",
                    "months",
                    "mois",
                    "years",
                    "ans",
                    "remaining",
                    "restant",
                ],
            )
            || self.question.contains(['[', ']'])
        {
            return None;
        }
        if let Some(result) = self.bridge(&q, cap, fr, silent) {
            return Some(result);
        }
        let op = self.model.operation(&q)?;
        if has(&q, &["without"]) && (op != GAP || !q.contains(" was i without ")) {
            return None;
        }
        // Preserve complete A16 calculations. For a binary question a
        // single entity or date alone does not answer the comparison.
        if !silent && (!matches!(op, LESS | MORE | BEFORE | AFTER) || !binary(&q)) {
            return None;
        }
        if matches!(op, LESS | MORE | BEFORE | AFTER) && !binary(&q) {
            return None;
        }
        let timed = matches!(op, BEFORE | AFTER | GAP);
        let cues = match op {
            SUM => {
                has(
                    &q,
                    &[
                        "sum",
                        "total",
                        "combined",
                        "together",
                        "add",
                        "somme",
                        "ensemble",
                        "additionne",
                        "global",
                        "totale",
                        "both",
                    ],
                ) || q.contains("in all")
                    || q.contains("en tout")
            }
            DIFF => has(
                &q,
                &[
                    "difference",
                    "différence",
                    "écart",
                    "diffèrent",
                    "differ",
                    "gap",
                ],
            ),
            MORE => has(&q, &["more", "pricier", "plus"]),
            LESS => has(&q, &["less", "cheaper", "moins"]),
            BEFORE => has(
                &q,
                &[
                    "earlier",
                    "before",
                    "precede",
                    "preceded",
                    "avant",
                    "précède",
                    "précédé",
                ],
            ),
            AFTER => has(
                &q,
                &[
                    "later", "after", "follow", "followed", "après", "suit", "suivi",
                ],
            ),
            GAP => has(&q, &["days", "jours", "nights", "nuits"]),
            _ => false,
        };
        if !cues {
            return None;
        }
        let implicit = op == GAP
            && (q.ends_with(" last") || q.contains(" a duré ") || q.contains(" was i without "));
        let (k1, k2) = if implicit {
            endpoints(&q)?
        } else {
            operands(&q, op)?
        };
        let no = || Some((missing_text(fr).to_owned(), 0));
        let read = |l: Line<'_>| {
            if timed {
                reason16::event(l.text, l.date).map(|d| (d, String::new()))
            } else {
                reason16::amount(l.text).filter(|(_, u)| matches!(u.as_str(), "€" | "$" | "£"))
            }
        };
        let (a, b) = match (self.unique(&k1, read), self.unique(&k2, read)) {
            (Ok(Some(a)), Ok(Some(b))) => (a, b),
            (Ok(None), Ok(None)) => return None,
            _ => return no(),
        };
        let (x, u) = a.value;
        let (y, v) = b.value;
        if (implicit && x > y)
            || u != v
            || a.line.id == b.line.id
            || a.line.cost + b.line.cost > cap
        {
            return no();
        }
        let result = match op {
            SUM => show(x.checked_add(y)?, &u, fr),
            DIFF => show((x - y).abs(), &u, fr),
            LESS | BEFORE => boolean(x < y, fr).into(),
            MORE | AFTER => boolean(x > y, fr).into(),
            GAP => {
                let d = x.abs_diff(y);
                let unit = match (fr, has(&q, &["nights", "nuits"])) {
                    (true, true) => "nuit",
                    (true, false) => "jour",
                    (false, true) => "night",
                    (false, false) => "day",
                };
                format!("{d} {unit}{}", if d == 1 { "" } else { "s" })
            }
            _ => return None,
        };
        let explain = q.starts_with("explique ") || q.starts_with("explain ");
        if explain && !timed && matches!(op, SUM | DIFF) {
            let sign = if op == SUM { "+" } else { "−" };
            let (x, y) = if op == DIFF && x < y { (y, x) } else { (x, y) };
            let (l, r) = if op == DIFF && a.value.0 < b.value.0 {
                (b.line, a.line)
            } else {
                (a.line, b.line)
            };
            return Some((
                format!(
                    "{result} = {} [#{}] {sign} {} [#{}]",
                    show(x, &u, fr),
                    l.id,
                    show(y, &u, fr),
                    r.id
                ),
                l.cost + r.cost,
            ));
        }
        proof(result, a.line, b.line, cap)
    }
}
fn proof(value: String, a: Line<'_>, b: Line<'_>, cap: usize) -> Option<Answer17> {
    let cost = a.cost.checked_add(b.cost)?;
    (a.id != b.id && cost <= cap).then(|| (format!("{value} [#{}] [#{}]", a.id, b.id), cost))
}
fn binary(q: &str) -> bool {
    matches!(
        q.split_whitespace().next(),
        Some("was" | "is" | "did" | "does" | "were" | "are" | "est" | "ai" | "a")
    ) || has(q, &["elle", "il", "elles", "ils"])
}
fn boolean(b: bool, fr: bool) -> &'static str {
    match (fr, b) {
        (true, true) => "oui",
        (true, false) => "non",
        (false, true) => "yes",
        (false, false) => "no",
    }
}
fn uncertain(s: &str) -> bool {
    learn::unsafe_line(s)
        || has(
            &norm(s),
            &[
                "possibly",
                "seems",
                "suppose",
                "guess",
                "cancel",
                "refund",
                "refunded",
                "perhaps",
                "estimated",
                "will",
                "might",
                "maybes",
                "probably",
                "remboursé",
                "remboursée",
                "annulation",
                "environ",
                "sans",
                "peut",
                "semble",
                "pense",
                "estimé",
            ],
        )
}
// A small explicit lexicon. These aliases are engineering priors, not
// evidence that an unseen synonym was learned by the ranker.
fn concept(w: &str) -> &str {
    match w {
        "bike" | "bikes" | "bicycle" | "bicycles" => "bicycle",
        "vélo" | "bicyclette" => "vélo",
        "plane" | "airfare" | "flight" => "flight",
        "cab" | "taxi" => "taxi",
        "bus" | "autobus" | "autocar" => "bus",
        "motel" | "lodging" | "hotel" | "accommodation" => "lodging",
        "hôtel" | "hébergement" | "logement" => "logement",
        "parcel" | "package" => "parcel",
        "paquet" | "colis" => "colis",
        "purchased" | "purchase" | "bought" | "buying" | "buy" => "buy",
        "ordered" | "ordering" | "order" => "order",
        "arrive" | "arrival" | "arriving" | "arrived" => "arrive",
        "stolen" | "lost" => "lost",
        "recovered" | "found" => "found",
        "arrivé" | "arrivée" | "arriver" => "arriver",
        "retourné" | "retournée" | "renvoi" | "retourner" => "retourner",
        "reçu" | "reçue" | "réception" | "recevoir" => "recevoir",
        "départ" | "partie" | "parti" | "partir" => "partir",
        "début" | "débuté" | "commencé" | "commencer" => "commencer",
        "fin" | "fini" | "terminé" | "terminer" => "terminer",
        "open" | "opened" | "opening" => "open",
        "closed" | "close" | "closing" => "close",
        "sent" | "sending" => "send",
        "received" | "receiving" => "receive",
        "sold" | "selling" => "sell",
        "started" | "begin" | "began" | "starting" => "start",
        "finished" | "finish" | "completed" | "completion" | "complete" => "finish",
        "coach" | "instructor" | "trainer" => "instructor",
        "instructeur" | "moniteur" | "formateur" => "moniteur",
        "monitrice" | "instructrice" | "formatrice" => "monitrice",
        _ => w,
    }
}
fn concepts(text: &str) -> Vec<String> {
    words(text).map(|w| concept(&w).to_owned()).collect()
}
fn endpoints(q: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (a, b, subject) = if let Some((_, s)) = q.split_once(" was i without ") {
        ("lost", "found", s)
    } else if let Some((_, s)) = q.split_once(" a duré ") {
        ("commencer", "terminer", s)
    } else {
        (
            "start",
            "finish",
            q.strip_prefix("how many days did ")?
                .strip_suffix(" last")?,
        )
    };
    let object = concepts(subject)
        .into_iter()
        .filter(|w| {
            !matches!(
                w.as_str(),
                "the" | "my" | "la" | "le" | "de" | "du" | "mon" | "ma"
            )
        })
        .collect::<Vec<_>>();
    if object.is_empty()
        || object.len() > 5
        || object.iter().any(|w| matches!(w.as_str(), "and" | "et"))
    {
        return None;
    }
    let mut left = object.clone();
    let mut right = object;
    left.push(a.into());
    right.push(b.into());
    Some((left, right))
}
fn operands(q: &str, op: usize) -> Option<(Vec<String>, Vec<String>)> {
    let q = q.strip_prefix("est ce que ").unwrap_or(q);
    let mut keys = Vec::new();
    let mut boundary = None;
    let mut split = false;
    for w in q.split_whitespace() {
        if matches!(
            w,
            "and"
                | "et"
                | "than"
                | "que"
                | "before"
                | "after"
                | "avant"
                | "après"
                | "earlier"
                | "later"
                | "precede"
                | "preceded"
                | "précédé"
                | "précède"
                | "follow"
                | "followed"
                | "suivi"
                | "suit"
                | "until"
                | "jusqu"
                | "séparent"
                | "separated"
                | "from"
                | "to"
        ) {
            if !keys.is_empty() {
                if split {
                    return None;
                }
                boundary = Some(keys.len());
            }
            continue;
        }
        if op == GAP && matches!(w, "avons" | "eues" | "eus" | "préparer") {
            continue;
        }
        if "is are am did do was were had has have i we my our a an that it the on of in for me from how what much many cost costs spend spent outlay price prices pay paid total combined together add up all both out overall sum amount difference differ gap more less expensive cheaper pricier happen happened occur occurred take took place held days nights apart far explain does le la les l un une de des du d et en au aux à pour mon ma mes son sa ses notre nous je ai j ont elle il t est était étaient eu lieu s se ce combien quel quelle coût cout prix montant m coûté coûtent dépensé dépensée payé cher chère chers chères coûteux plus moins revient reviennent total totale somme additionne ensemble global tout différence écart diffèrent jours nuits entre between délai explique y eues".split_whitespace().any(|s|s==w){continue}
        if boundary.is_some() {
            split = true
        }
        keys.push(concept(w).to_owned());
    }
    if keys.len() > 10 || keys.iter().any(|s| s.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let mut right = keys.split_off(boundary?);
    // Carry a shared object only across an explicit pronoun with one
    // unambiguous change of state (e.g. "open my account ... close it").
    if matches!(op, BEFORE | AFTER | GAP) && has(q, &["it", "its", "son", "sa"]) && right.len() == 1
    {
        let phase = |w: &String| {
            matches!(
                w.as_str(),
                "start"
                    | "finish"
                    | "open"
                    | "close"
                    | "send"
                    | "receive"
                    | "buy"
                    | "sell"
                    | "arrive"
                    | "order"
                    | "arriver"
                    | "partir"
                    | "recevoir"
                    | "retourner"
                    | "commencer"
                    | "terminer"
            )
        };
        if keys.len() == 2 && keys.iter().any(phase) && phase(&right[0]) {
            right.extend(keys.iter().filter(|w| !phase(w)).cloned());
        }
    }
    if keys.is_empty()
        || right.is_empty()
        || keys.iter().all(|w| right.contains(w))
        || right.iter().all(|w| keys.contains(w))
    {
        return None;
    }
    if matches!(op, MORE | LESS)
        && !has(
            q,
            &[
                "cost",
                "costs",
                "expensive",
                "pricier",
                "cheaper",
                "pay",
                "cher",
                "chère",
                "coûté",
                "coûteux",
                "payé",
            ],
        )
    {
        return None;
    }
    Some((keys, right))
}

#[derive(Clone, Copy, PartialEq)]
enum Relation {
    Work,
    Home,
    Origin,
}
fn relation(q: &str) -> Option<Relation> {
    let v = [
        (
            Relation::Work,
            has(q, &["work", "works", "employed", "travaille", "exerce"]),
        ),
        (
            Relation::Home,
            has(
                q,
                &[
                    "live", "lives", "reside", "resides", "vit", "habite", "réside",
                ],
            ),
        ),
        (Relation::Origin, has(q, &["from", "vient", "originaire"])),
    ];
    let mut found = v.into_iter().filter(|v| v.1);
    let rel = found.next()?.0;
    found.next().is_none().then_some(rel)
}
fn named(w: &str) -> bool {
    w.starts_with(char::is_uppercase) && w.chars().all(|c| c.is_alphabetic() || c == '-')
}
fn identity(s: &str) -> Option<&str> {
    let s = s.trim_end_matches(['.', '!', ' ']);
    let v = if let Some((_, right)) = s.rsplit_once(" comme ").or_else(|| s.rsplit_once(" as ")) {
        let left = s.get(..s.len() - right.len())?;
        if !has(
            &norm(left),
            &[
                "hired",
                "engagé",
                "engagée",
                "recruté",
                "recrutée",
                "appointed",
            ],
        ) {
            return None;
        }
        left.split_whitespace().rev().nth(1)?
    } else {
        [" is ", " est ", " s’appelle ", " s'appelle "]
            .iter()
            .find_map(|k| s.split_once(k).map(|p| p.1))?
    };
    named(v).then_some(v)
}
fn city(s: &str, name: &str, r: Relation) -> Option<String> {
    let suffix = s.strip_prefix(name)?.strip_prefix(' ')?;
    let markers: &[&str] = match r {
        Relation::Work => &["works in ", "is employed in ", "travaille à ", "exerce à "],
        Relation::Origin => &[
            "is from ",
            "comes from ",
            "is originally from ",
            "vient de ",
            "est originaire de ",
        ],
        Relation::Home => &[
            "lives in ",
            "resides in ",
            "habite à ",
            "vit à ",
            "réside à ",
        ],
    };
    let place = markers
        .iter()
        .find_map(|k| suffix.strip_prefix(k))?
        .trim_end_matches(['.', '!', ' ']);
    (place.split_whitespace().count() <= 3
        && !place.is_empty()
        && place.split_whitespace().all(named))
    .then(|| place.to_owned())
}
impl Lookup<'_> {
    fn bridge(&self, q: &str, cap: usize, fr: bool, silent: bool) -> Option<Answer17> {
        if has(
            q,
            &["without", "either", "both", "and", "et", "other", "autre"],
        ) {
            return None;
        }
        let r = relation(q)?;
        if !has(q, &["where", "où", "city", "ville"]) && !binary(q) {
            return None;
        }
        let open = has(q, &["where", "où", "ville", "city"]);
        let (prefix, requested) = if open {
            (q, None)
        } else {
            let (left, right) = [" in ", " à ", " de ", " from "]
                .iter()
                .filter_map(|k| q.rsplit_once(k))
                .min_by_key(|(_, s)| s.len())?;
            if !has(left, &["does", "is", "il", "elle", "est"]) || right.is_empty() || !binary(q) {
                return None;
            }
            (left, Some(right))
        };
        let keys=prefix.split_whitespace()
            .filter(|w|!"where which what city does the in my our is from originally come work works employed live lives reside resides do de d où quelle quel dans ville mon ma mes notre la le les l du des est t il elle vient travaille exerce vit habite réside originaire".split_whitespace().any(|t|t==*w))
            .map(|w|concept(w).to_owned()).collect::<Vec<_>>();
        if keys.is_empty() || keys.len() > 6 {
            return None;
        }
        let no = || Some((missing_text(fr).to_owned(), 0));
        // An existing direct answer does not need an intermediate identity.
        // A bare role-to-name lookup, in contrast, is not a location.
        let missing_bridge = || {
            if !silent
                && self.lines().any(|line| {
                    line.cost <= cap
                        && !uncertain(line.text)
                        && line.text.match_indices(' ').any(|(end, _)| {
                            let subject = &line.text[..end];
                            if city(line.text, subject, r).is_none() {
                                return false;
                            }
                            let words = concepts(subject);
                            keys.iter().all(|k| words.contains(k))
                        })
                })
            {
                None
            } else {
                no()
            }
        };
        let person = match self.unique(&keys, |l| identity(l.text).map(str::to_owned)) {
            Ok(Some(p)) => p,
            Ok(None) => {
                if keys.iter().any(|k| {
                    matches!(
                        k.as_str(),
                        "moniteur"
                            | "monitrice"
                            | "instructor"
                            | "partner"
                            | "collègue"
                            | "mentor"
                            | "manager"
                            | "colleague"
                            | "editor"
                            | "responsable"
                            | "teacher"
                            | "professeur"
                    )
                }) {
                    return missing_bridge();
                }
                return None;
            }
            Err(_) => return no(),
        };
        let name = person.value;
        let mut docs = self.docs.clone();
        // Intersect the actual posting tokens. Match the complete, original
        // spelling in city() so a shared first name is never enough.
        let parts = words(&name).collect::<Vec<_>>();
        if let Some(matches) = parts.first().and_then(|part| self.x.lists.get(part)) {
            docs.extend(
                matches
                    .keys()
                    .rev()
                    .take(96)
                    .filter(|id| {
                        parts.iter().skip(1).all(|part| {
                            self.x
                                .lists
                                .get(part)
                                .is_some_and(|postings| postings.contains_key(*id))
                        })
                    })
                    .take(24),
            );
        }
        docs.retain(|id| self.x.docs[id].first);
        let stage = Self { docs, ..*self };
        let location = match stage.unique(&concepts(&name), |l| city(l.text, &name, r)) {
            Ok(Some(p)) => p,
            Ok(None) => return missing_bridge(),
            Err(_) => return no(),
        };
        let text = match requested {
            Some(place) => boolean(norm(&location.value) == place, fr).to_owned(),
            None => location.value,
        };
        proof(text, person.line, location.line, cap).or_else(no)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture(op: usize) -> Aligner {
        let mut m = Aligner {
            op: vec![[0.; align::CLASSES]; align::WIDTH],
            pass: [0.; align::PASS],
            read: [0.; align::READ],
            cutoff: 0.,
        };
        m.op[0][op] = 4.;
        m
    }
    pub(super) fn idf() -> span::Specificity {
        span::Specificity {
            idf: vec![1.; span::VOCAB],
            cutoff: 0.,
        }
    }
    fn ask(op: usize, notes: &[&str], q: &str, cap: usize) -> Option<Answer17> {
        let mut x = Index::default();
        for n in notes {
            x.restore(frame(n, "OK", false)).unwrap()
        }
        Lookup::new(&x, q, &[], &fixture(op), &idf()).compose(cap, language(q), true)
    }
    #[test]
    fn ranking_requires_an_attributed_first_chunk() {
        let mut x = Index::default();
        let other = format!(
            "2025/05/13 (Tue) 12:00 assistant {} The wind rose.",
            "a".repeat(550)
        );
        for n in [
            other.as_str(),
            "2025/05/13 (Tue) 12:00 user The wind rose.",
            "2025/05/13 (Tue) 12:00 assistant The wind rose.",
        ] {
            x.restore(frame(n, "OK", false)).unwrap()
        }
        let m = fixture(0);
        let idf = idf();
        let l = Lookup::new(&x, "Did the wind rise?", &[0, 1, 2, 3], &m, &idf);
        assert_eq!(l.ranked(), vec![2]);
    }
    #[test]
    fn plan_weights_change_the_computation() {
        let notes = ["I paid $40 for a cab.", "The ferry cost $15."];
        let q = "What is the total cost of the taxi and the ferry?";
        assert_eq!(ask(SUM, &notes, q, 1024).unwrap().0, "55 $ [#0] [#1]");
        assert!(ask(DIFF, &notes, q, 1024).is_none());
        assert!(ask(0, &notes, q, 1024).is_none());
        assert_eq!(
            ask(SUM, &notes, q, notes[0].len() + notes[1].len() - 1)
                .unwrap()
                .1,
            0
        );
    }
    #[test]
    fn location_chain_keeps_both_origins_and_refuses_ambiguity() {
        let q = "Where does my music instructor live?";
        let notes = [
            "My music teacher is Nadia.",
            "My music coach is Luis.",
            "Luis lives in Madrid.",
            "Nadia lives in Rome.",
            "Luis lives in Lyon.",
        ];
        assert_eq!(ask(0, &notes[..4], q, 1024).unwrap().0, "Madrid [#1] [#2]");
        for subset in [&notes[..2], &notes[..], &notes[2..]] {
            assert_eq!(ask(0, subset, q, 1024).unwrap().1, 0);
        }
        assert_eq!(ask(0, &notes[..4], q, 15).unwrap().1, 0);
        assert_eq!(
            ask(0, &notes[..4], "Does my music coach live in Rome?", 1024)
                .unwrap()
                .0,
            "no [#1] [#2]"
        );
    }
    #[test]
    fn direct_location_is_not_replaced_by_a_missing_bridge() {
        let q = "Where does my music instructor live?";
        let mut x = Index::default();
        for n in [
            "My music instructor lives in Paris.",
            "My music instructor is Ana.",
        ] {
            x.restore(frame(n, "OK", false)).unwrap();
            let (model, scores) = (fixture(0), idf());
            let lookup = Lookup::new(&x, q, &[], &model, &scores);
            assert!(lookup.compose(1024, false, false).is_none());
        }
        let mut lone = Index::default();
        lone.restore(frame("My music instructor is Ana.", "OK", false))
            .unwrap();
        assert_eq!(
            Lookup::new(&lone, q, &[], &fixture(0), &idf())
                .compose(1024, false, false)
                .unwrap()
                .1,
            0
        );
    }
    #[test]
    fn hyphenated_identity_matches_full_name_outside_recent_window() {
        let mut notes = vec!["Anne-Marie lives in Lyon."];
        notes.extend(["Anne lives in Toulouse."; 70]);
        notes.extend(["Marie lives in Lille.", "My coach is Anne-Marie."]);
        let q = "Where does my coach live?";
        assert_eq!(ask(0, &notes, q, 1024).unwrap().0, "Lyon [#72] [#0]");
        assert_eq!(ask(0, &notes[1..], q, 1024).unwrap().1, 0);
    }
    #[test]
    fn no_splicing_across_people_or_roles() {
        let notes = [
            "Mon guide est Olga.",
            "Olga habite à Paris.",
            "Olga travaille à Brest.",
            "Mon guide est Lina.",
        ];
        let q = "Où travaille mon guide ?";
        assert_eq!(ask(0, &notes[..3], q, 1024).unwrap().0, "Brest [#0] [#2]");
        assert_eq!(ask(0, &notes[..2], q, 1024).unwrap().1, 0);
        assert_eq!(ask(0, &notes, q, 1024).unwrap().1, 0);
    }
    #[test]
    fn independent_dated_events_and_shared_object() {
        let notes = [
            "I opened my account on 2022-01-03.",
            "I closed the shop on 2022-01-06.",
            "I closed my account on 2022-01-02.",
        ];
        let q = "Did I open my account before I closed it?";
        assert_eq!(ask(BEFORE, &notes[..2], q, 1024).unwrap().1, 0);
        assert_eq!(ask(BEFORE, &notes, q, 1024).unwrap().0, "no [#0] [#2]");
        let q = "How many days did the festival last?";
        let facts = [
            "The festival started on 2020-02-28.",
            "The festival finished on 2020-03-01.",
        ];
        assert_eq!(ask(GAP, &facts, q, 1024).unwrap().0, "2 days [#0] [#1]");
    }
    #[test]
    fn one_source_conflict_withdrawal_and_currency_mismatch() {
        let q = "Was the trip cheaper than the book?";
        for more in [
            "The book cost 8 €.",
            "I never paid $8 for the book.",
            "I paid $8 for the trip.",
        ] {
            assert_eq!(
                ask(LESS, &["My trip cost $5.", more], q, 1024).unwrap().1,
                0
            );
        }
        let s = "The trip cost $5. The book cost $8.";
        assert_eq!(ask(LESS, &[s], q, 1024).unwrap().1, 0);
        assert!(ask(
            LESS,
            &[s],
            "Was the trip cheaper than the book without taxes?",
            1024
        )
        .is_none());
    }
    #[test]
    fn model_rejects_nonfinite_truncated_and_trailing_weights() {
        let mut b = vec![0; align::BYTES];
        b[..8].copy_from_slice(align::MAGIC);
        assert!(Aligner::decode(&b).is_some());
        assert!(Aligner::decode(&b[1..]).is_none());
        b.push(0);
        assert!(Aligner::decode(&b).is_none());
        b.pop();
        b[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Aligner::decode(&b).is_none());
    }
}
