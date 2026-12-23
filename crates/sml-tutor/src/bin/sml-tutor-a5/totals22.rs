//! Two explicit purchases, each supported by a different message.
//! Never reuse a number from the question, an assistant reply or another item.
use super::*;

struct Item(Vec<String>);
fn stem(s: &str) -> &str {
    if s.len() > 4 && !s.ends_with("ss") {
        s.strip_suffix('s').unwrap_or(s)
    } else {
        s
    }
}
impl Item {
    fn new(s: &str) -> Option<Self> {
        if s.contains([',', '[', ']', '?', '/', ';', '+', '$', '€', '£']) {
            return None;
        }
        let s = strip_any(
            s,
            &[
                "my ", "the ", "a ", "an ", "mon ", "ma ", "mes ", "le ", "la ", "les ", "du ",
                "de la ", "de mon ", "de ma ", "des ", "l'", "de l'",
            ],
        )
        .unwrap_or(s);
        let label = words(s).map(|w| stem(&w).to_owned()).collect::<Vec<_>>();
        let blocked="and et or ou without sauf except with avec together per each every pour par both combined now if yesterday today last week ago since before after month months en depuis year past recent recentement hors sans plus but all only discount tax taxe remise";
        if !(1..=6).contains(&label.len())
            || label.iter().any(|w| {
                blocked.split_whitespace().any(|x| x == w) || w.chars().any(|c| c.is_ascii_digit())
            })
            || label.iter().all(|w| w.chars().count() < 3)
        {
            return None;
        }
        Some(Self(label))
    }
    fn named(&self, s: &str) -> bool {
        let tokens = words(s).collect::<Vec<_>>();
        tokens
            .windows(self.0.len())
            .any(|win| win.iter().zip(&self.0).all(|(t, key)| stem(t) == key))
    }
    fn possible(&self, p: &Passage) -> bool {
        self.0.iter().all(|k| p.terms.iter().any(|w| stem(w) == k))
    }
}
fn request(q: &str) -> Option<(Item, Item)> {
    let t = strip_any(
        q,
        &[
            "what is the total cost of ",
            "what was the total cost of ",
            "what is the total amount i spent on ",
            "how much did i spend in total on ",
            "how much did i pay in total for ",
            "combien ai-je dépensé au total pour ",
            "combien ai-je payé au total pour ",
            "quel est le coût total de ",
            "quel est le prix total de ",
        ],
    )?;
    let t = [
        " i purchased",
        " i bought",
        " que j'ai achetés",
        " que j'ai achetées",
    ]
    .iter()
    .find_map(|p| t.strip_suffix(p))
    .unwrap_or(t);
    let (a, b) = t.split_once(" and ").or_else(|| t.split_once(" et "))?;
    let (a, b) = (Item::new(a)?, Item::new(b)?);
    if a.0.starts_with(&b.0) || b.0.starts_with(&a.0) || a.0.ends_with(&b.0) || b.0.ends_with(&a.0)
    {
        return None;
    }
    Some((a, b))
}

fn currency(s: &str) -> bool {
    s.contains(['€', '$', '£'])
}
fn unsafe_context(s: &str) -> bool {
    let deny="incorrect inaccurate error mistaken false faux erreur not never no didnt don didn might would could may maybe estimate estimated probably want planning planned future wish hope quoted about around approximately refund discounted free correction instead per each plus tax shipping sale off budget quoted almost wrong pas jamais non prévu envisage devis environ peut remboursement remise réduction chaque rectification taxes hors frère sœur ami amie he she they mother father friend brother sister wife husband you their his her";
    s.contains(['[', ']', '%', '"', '“', '”', '−', '+'])
        || s.contains("didn't")
        || s.contains("n't ")
        || s.contains("n'ai ")
        || words(s).any(|w| deny.split_whitespace().any(|t| t == w))
}
// Replace exactly one bounded currency expression. The arithmetic parser
// independently checks units, precision and overflow.
fn template(s: &str) -> Option<String> {
    if s.contains('@') {
        return None;
    }
    let mut tokens = s.split_whitespace().collect::<Vec<_>>();
    let i = tokens.iter().position(|v| currency(v))?;
    let symbol = tokens[i].trim_end_matches([',', '!']);
    let j = if symbol.chars().count() == 1 {
        if !matches!(symbol, "€" | "$" | "£") {
            return None;
        }
        tokens.remove(i);
        i.checked_sub(1)?
    } else {
        i
    };
    let v = tokens[j].trim_end_matches([',', '!']);
    let num = v.trim_matches(['$', '€', '£']);
    if num.is_empty()
        || !num
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b','))
    {
        return None;
    }
    tokens[j] = "@";
    Some(tokens.join(" "))
}
fn paid(s: &str, previous: &str, item: &Item) -> bool {
    if s.ends_with('?') || unsafe_context(s) {
        return false;
    }
    let Some(t) = template(s) else {
        return false;
    };
    let same = |label: &str| Item::new(label.trim()).is_some_and(|k| k.0 == item.0);
    if !item.named(s) {
        // A price pronoun refers only to the immediately preceding topic.
        // An introductory clause may precede the topic. A list or a
        // competing noun after the topic cannot supply that anchor.
        let previous = match previous.split_once(", ") {
            Some((lead, focus)) if !item.named(lead) && lead.split_whitespace().count() <= 5 => {
                focus
            }
            _ => previous,
        };
        if !item.named(previous)
            || previous.contains([',', ';', '"', '[', ']'])
            || [
                " and ", " or ", " et ", " ou ", " not ", " never ", " pas ", " but ", " mais ",
            ]
            .iter()
            .any(|p| previous.contains(p))
        {
            return false;
        }
        let topic = previous.trim_end_matches(['?', '!']);
        let topic_matches = [
            "the cost of ",
            "le prix de ",
            "about ",
            "concernant ",
            "au sujet de ",
        ]
        .iter()
        .any(|mark| {
            topic.split_once(mark).is_some_and(|(_, v)| {
                let name = v.split_once(" on ").map_or(v, |(a, _)| a);
                same(name)
                    || (*mark == "the cost of "
                        && item.0.len() >= 2
                        && words(name).count() <= item.0.len() + 2
                        && words(name).collect::<Vec<_>>().ends_with(&item.0))
            })
        }) || ["i bought ", "i purchased ", "j'ai acheté "]
            .iter()
            .any(|p| topic.strip_prefix(p).is_some_and(same));
        if !topic_matches {
            return false;
        }
        let price = t
            .split_once("@ and ")
            .map_or(t.as_str(), |(p, _)| &t[..p.len() + 1]);
        return matches!(
            price,
            "it cost me @"
                | "i remember it cost me @"
                | "i paid @ for it"
                | "it ended up costing me @"
                | "il m'a coûté @"
                | "elle m'a coûté @"
                | "je l'ai payé @"
                | "je l'ai payée @"
        );
    }
    // Bound a past purchase before a description of its properties.
    // Negations and changed amounts are checked over the entire sentence.
    let bound = t
        .split_once("@ that ")
        .map_or(t.as_str(), |(p, _)| &t[..p.len() + 1]);
    if [
        " and ", " or ", " et ", " ou ", " but ", " mais ", " while ", " then ", " puis ",
    ]
    .iter()
    .any(|x| bound.contains(x))
    {
        return false;
    }
    if strip_any(
        &t,
        &[
            "i paid @ for ",
            "i spent @ on ",
            "j'ai dépensé @ pour ",
            "j'ai payé @ pour ",
        ],
    )
    .is_some_and(same)
    {
        return true;
    }
    if let Some(obj) = strip_any(
        &t,
        &[
            "i bought ",
            "i purchased ",
            "i got ",
            "j'ai acheté ",
            "j'ai payé ",
        ],
    ) {
        if [" for @", " pour @", " @"]
            .iter()
            .any(|tail| obj.strip_suffix(tail).is_some_and(same))
        {
            return true;
        }
    }
    if [" cost me @", " m'a coûté @"]
        .iter()
        .any(|tail| t.strip_suffix(tail).is_some_and(same))
    {
        return true;
    }
    // "… filters … like the one I got from a shop for $X".
    let Some((topic, clause)) = t.split_once(" like the one i ") else {
        return false;
    };
    let Some(rest) = strip_any(clause, &["got ", "bought ", "purchased "]) else {
        return false;
    };
    let cost = rest.split_once(" that ").map_or(rest, |(p, _)| p);
    item.named(topic)
        && !topic.contains(';')
        && !topic.trim_end_matches(',').contains(',')
        && (cost == "for @"
            || strip_any(cost, &["from ", "at "])
                .and_then(|u| u.strip_suffix(" for @"))
                .is_some_and(|seller| {
                    (1..=4).contains(&seller.split_whitespace().count())
                        && !seller.contains([',', ';'])
                }))
}
struct Price<'a> {
    cents: i64,
    unit: String,
    source: Note<'a>,
}
fn find<'a>(x: &'a Index, item: &Item, other: &Item, at: Option<i64>) -> Option<Price<'a>> {
    let mut found = None;
    for (i, (&id, p)) in x.docs.iter().filter(|(_, p)| p.first).enumerate() {
        if i >= MAX_MATCHES {
            return None;
        }
        if !item.possible(p) {
            continue;
        }
        let Some(n) = note(id, p) else {
            continue;
        };
        let Some(day) = n.recorded else {
            continue;
        };
        if at.is_some_and(|limit| day > limit) {
            continue;
        }
        let t = folded(n.text);
        if !item.named(&t) {
            continue;
        }
        if t.contains("correction")
            || t.contains("rectification")
            || t.contains("retract")
            || t.contains("je retire")
        {
            return None;
        }
        if !currency(&t) {
            continue;
        }
        if found.is_some()
            || other.named(&t)
            || x.docs.get(&(id + 1)).is_some_and(|u| !u.first)
            || t.matches(['$', '€', '£']).count() != 1
        {
            return None;
        }
        // Split at sentence boundaries, keeping the decimal point in a price.
        let mut previous = "";
        for sentence in t
            .split(". ")
            .flat_map(|part| part.split_inclusive(['?', '!', ';']))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if currency(sentence) {
                if !paid(sentence, previous, item) {
                    return None;
                }
                let (cents, unit) = reason16::amount(sentence)?;
                if cents <= 0 || !matches!(unit.as_str(), "€" | "$" | "£") {
                    return None;
                }
                found = Some(Price {
                    cents,
                    unit,
                    source: n,
                });
            }
            previous = sentence;
        }
    }
    found
}

pub(super) fn answer(x: &Index, q: &str, at: Option<i64>, cap: usize, fr: bool) -> Option<Reply20> {
    let (a, b) = request(q)?;
    // A wholly undated journal belongs to the existing arithmetic reader.
    // Do not pass an as-of query to a reader that cannot enforce its cutoff.
    if at.is_none()
        && !x
            .docs
            .iter()
            .filter(|(_, p)| p.first)
            .take(MAX_MATCHES)
            .any(|(&id, p)| note(id, p).is_some_and(|n| n.recorded.is_some()))
    {
        return None;
    }
    let compute = || {
        let u = find(x, &a, &b, at)?;
        let v = find(x, &b, &a, at)?;
        if u.source.id == v.source.id || u.unit != v.unit {
            return None;
        }
        let sum = u.cents.checked_add(v.cents)?;
        result(&compose::show(sum, &u.unit, fr), &[u.source, v.source], cap)
    };
    Some(compute().unwrap_or_else(|| (missing_text(fr).to_owned(), 0)))
}
