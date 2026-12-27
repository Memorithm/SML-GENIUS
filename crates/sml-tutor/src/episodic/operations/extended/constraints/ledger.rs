//! Treat a transaction as a signed price times a quantity, not as the
//! left-to-right fold of all numbers. Refuse ambiguous price assignment.
use super::*;

pub(super) struct Context {
    pub(super) before: String,
    pub(super) after: String,
}
impl Context {
    pub(super) fn new(x: &Problem, i: usize) -> Self {
        let h = &x.hits[i];
        let (s, mut l, mut r) = if let Some(id) = h.sid {
            (x.p, x.spans[id].0, x.spans[id].1)
        } else {
            (x.q, 0, x.q.len())
        };
        if i > 0 && x.hits[i - 1].sid == h.sid {
            l = x.hits[i - 1].range.end
        }
        if let Some(next) = x.hits.get(i + 1).filter(|n| n.sid == h.sid) {
            r = next.range.start
        }
        Self {
            before: words(&s[l..h.range.start]),
            after: words(&s[h.range.end..r]),
        }
    }
    fn local(&self) -> &str {
        self.before
            .rsplit_once(" and ")
            .or_else(|| self.before.rsplit_once(" et "))
            .map_or(self.before.as_str(), |(_, s)| s)
    }
    fn each(&self) -> bool {
        if has(
            self.local(),
            &["total", "altogether", "overall", "ensemble"],
        ) {
            return false;
        }
        has(self.local(), &["each", "per", "chaque", "par"])
            || has(
                &self
                    .after
                    .split_whitespace()
                    .take(7)
                    .take_while(|w| {
                        !matches!(*w, "and" | "et" | "but" | "then" | "if" | "cost" | "costs")
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
                &["each", "per", "apiece", "chacun", "chacune", "par"],
            )
    }
    fn mentions(&self, noun: &str) -> bool {
        let here = self.local();
        let before = here.split_whitespace().rev().take(7);
        let after = self
            .after
            .split_whitespace()
            .take_while(|w| !matches!(*w, "and" | "et" | "then" | "if" | "cost" | "costs"));
        let price_first = !has(here, &["each", "chaque", "per", "par"]);
        before
            .chain(after.take(if price_first { 7 } else { 0 }))
            .any(|w| {
                text::lemma(w) == noun
                    || w.trim_end_matches('s') == noun
                    || (noun.len() == 3 && noun.ends_with('s') && w == &noun[..2])
            })
    }
    fn mentions_item(&self, h: &Hit) -> bool {
        self.mentions(&h.noun)
            || singulars(h).is_some_and(|forms| forms.iter().any(|name| self.mentions(name)))
    }
    pub(super) fn kind(&self) -> Option<Kind> {
        if self.after.starts_with("budget")
            || self.after.starts_with("bill")
            || self.after.starts_with("left")
            || phrase(
                &self.before,
                &[
                    "gave him",
                    "gave her",
                    "gave them",
                    "gave me",
                    "paid with",
                    "pays with",
                    "hands the",
                    "was given",
                ],
            )
        {
            return Some(Kind::Stock);
        }
        self.before.split_whitespace().rev().find_map(|w| match w {
            "buy" | "buys" | "buying" | "bought" | "purchase" | "purchased" | "purchases"
            | "spends" | "spend" | "spent" | "expenses" | "cost" | "costs" | "pays" | "paid"
            | "rent" | "dépense" | "dépensé" | "achète" | "acheté" | "coûte" | "coûtent"
            | "gave" => Some(Kind::Cost),
            "earns" | "earn" | "receives" | "earned" | "sold" | "sell" | "selling" | "sells"
            | "made" | "makes" | "revenue" | "gagne" | "vend" | "vendu" => Some(Kind::Income),
            "balance" | "has" | "have" | "had" | "possède" | "saved" | "found" | "got"
            | "given" | "gets" | "deposits" | "paycheck" | "dispose" | "budget" => {
                Some(Kind::Stock)
            }
            _ => None,
        })
    }
}
// Use the original count noun for -ves plurals. The stemmer by itself
// loses the difference between a final -f and -fe. An ambiguous match
// is still rejected by the assignment pass.
fn singulars(h: &Hit) -> Option<[String; 2]> {
    let stem = h.after.split_whitespace().next()?.strip_suffix("ves")?;
    (stem.len() >= 2).then(|| [format!("{stem}f"), format!("{stem}fe")])
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Cost,
    Income,
    Stock,
}
#[derive(PartialEq)]
enum Target {
    Profit,
    Shortfall,
    Remaining,
    Start,
    Expense,
}
fn target(q: &str) -> Option<Target> {
    if !phrase(
        q,
        &["how much", "how many dollars", "how many cents", "combien"],
    ) || has(
        q,
        &[
            "per",
            "average",
            "discount",
            "less",
            "difference",
            "par",
            "moyenne",
        ],
    ) {
        return None;
    }
    if has(q, &["profit", "profits", "net", "bénéfice"]) {
        Some(Target::Profit)
    } else if phrase(
        q,
        &[
            "at first",
            "to start",
            "initially",
            "originally",
            "au début",
            "au départ",
        ],
    ) {
        Some(Target::Start)
    } else if has(
        q,
        &[
            "change",
            "left",
            "remains",
            "remaining",
            "leftover",
            "reste",
            "restera",
            "monnaie",
        ],
    ) {
        Some(Target::Remaining)
    } else if has(q, &["need", "needs", "short", "manque"])
        && has(q, &["more", "save", "additional", "encore", "plus"])
    {
        Some(Target::Shortfall)
    } else if has(
        q,
        &[
            "spend",
            "spent",
            "pay",
            "paid",
            "cost",
            "coûtent",
            "coûte",
            "dépensé",
            "paie",
        ],
    ) && !has(
        q,
        &[
            "each",
            "more",
            "still",
            "extra",
            "additional",
            "unité",
            "chaque",
        ],
    ) {
        Some(Target::Expense)
    } else {
        None
    }
}

struct Line {
    money: usize,
    count: Option<usize>,
    kind: Kind,
}
fn prices(x: &Problem, ctx: &[Context], target: &Target) -> Option<Vec<Line>> {
    let counts = x
        .hits
        .iter()
        .enumerate()
        .filter(|(_, h)| h.unit.is_none())
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut used = vec![false; x.hits.len()];
    let mut result: Vec<Line> = Vec::new();
    for (i, h) in x.hits.iter().enumerate() {
        if h.unit.is_none() {
            continue;
        }
        let mut count = None;
        if ctx[i].each() {
            let mut matching = Vec::new();
            for &j in &counts {
                let noun = &x.hits[j].noun;
                if noun.len() < 2
                    || matches!(
                        noun.as_str(),
                        "day" | "week" | "month" | "year" | "time" | "more" | "other" | "one"
                    )
                {
                    continue;
                }
                let name = ctx[i].mentions_item(&x.hits[j])
                    || (matches!(noun.as_str(), "new" | "large" | "small" | "fresh")
                        && ctx[j]
                            .after
                            .split_whitespace()
                            .nth(1)
                            .is_some_and(|s| ctx[i].mentions(&text::lemma(s))));
                if name {
                    matching.push(j)
                }
            }
            count = match matching.as_slice() {
                [j] => Some(*j),
                [] if i > 0
                    && x.hits[i - 1].unit.is_none()
                    && x.hits[i - 1].sid == h.sid
                    && !has(
                        &ctx[i].before,
                        &["and", "et", "then", "but", "more", "less", "after"],
                    )
                    && ctx[i].after.starts_with("each") =>
                {
                    Some(i - 1)
                }
                [] if counts.len() == 1 && *target == Target::Profit => Some(counts[0]),
                _ => return None,
            };
        }
        if let Some(j) = count {
            if used[j] && *target != Target::Profit {
                return None;
            }
            used[j] = true;
        }
        let kind = ctx[i]
            .kind()
            .or_else(|| {
                result
                    .last()
                    .filter(|prev| {
                        x.hits[prev.money].sid == h.sid
                            && (has(&ctx[i].before, &["and", "et"])
                                || count.is_some_and(|j| {
                                    j < i && j > prev.money && has(&ctx[j].before, &["and", "et"])
                                }))
                    })
                    .map(|l| l.kind)
            })
            .or_else(|| count.and_then(|j| ctx[j].kind()))?;
        result.push(Line {
            money: i,
            count,
            kind,
        });
    }
    if counts.into_iter().any(|i| !used[i]) {
        return None;
    }
    Some(result)
}

fn accounts(x: &Problem, ctx: &[Context], factor: N) -> Option<Proof> {
    let target = target(&x.query)?;
    let lines = prices(x, ctx, &target)?;
    // A list of lump sums alone gives too little evidence for reassigning
    // debits and credits. Demand a quantity bound to a unit price.
    if !lines.iter().any(|l| l.count.is_some()) {
        return None;
    }
    let stock = lines.iter().filter(|l| l.kind == Kind::Stock).count();
    let sales = lines.iter().filter(|l| l.kind == Kind::Income).count();
    let cost = lines.len() - stock - sales;
    let q = &x.query;
    let p = &x.body;
    if target == Target::Expense
        && (phrase(
            p,
            &[
                "in total",
                "total cost",
                "spent a total",
                "paid a total",
                "altogether",
            ],
        ) || has(q, &["did", "does"])
            && has(q, &["cost"])
            && !has(q, &["total", "all", "altogether"]))
    {
        return None;
    }
    if cost == 0
        || lines.len() < 2
        || has(
            p,
            &[
                "weekly",
                "monthly",
                "hourly",
                "daily",
                "annually",
                "every",
                "debt",
                "interest",
                "loan",
                "thrice",
                "salary",
                "savings",
                "share",
                "split",
                "discount",
                "tax",
                "taxes",
                "fee",
                "twice",
                "same",
                "half",
                "off",
                "free",
                "double",
                "successive",
                "previous",
                "less",
                "than",
                "remaining",
                "more",
                "million",
                "thousand",
                "times",
                "plus",
                "moins",
                "fois",
            ],
        )
        || has(
            q,
            &[
                "million", "millions", "thousand", "week", "month", "year", "hour", "day",
                "chaque", "again", "than",
            ],
        )
    {
        return None;
    }
    let reverse = match target {
        Target::Expense if stock == 0 && sales == 0 => false,
        Target::Remaining if stock > 0 && sales == 0 => false,
        Target::Shortfall if stock > 0 && sales == 0 => true,
        Target::Profit if stock == 0 && sales > 0 => false,
        Target::Start
            if stock >= 1 && (has(q, &["left", "reste"]) || has(p, &["left", "reste"])) =>
        {
            true
        }
        _ => return None,
    };
    let mut debit = N::ZERO;
    let mut credit = N::ZERO;
    let mut trace = String::new();
    for l in &lines {
        let h = &x.hits[l.money];
        let weight = l.count.map_or(N::ONE, |j| x.hits[j].n);
        let price = h.unit?.factor.mul(h.n)?;
        let value = price.mul(weight)?;
        let mut positive = l.kind != Kind::Cost;
        if target == Target::Expense {
            positive = true
        }
        if target == Target::Start
            && (ctx[l.money].after.starts_with("left") || ctx[l.money].after.starts_with("reste"))
        {
            positive = false
        }
        if positive {
            credit = credit.add(value)?
        } else {
            debit = debit.add(value)?
        }
        trace.push(if positive != reverse { '+' } else { '-' });
        trace.push_str(&format!("base(n{})", l.money + 1));
        if let Some(j) = l.count {
            trace.push_str(&format!("*n{}", j + 1))
        }
    }
    let balance = if reverse {
        debit.sub(credit)?
    } else {
        credit.sub(debit)?
    };
    let answer = balance.div(factor)?;
    let (total, spent) = if reverse {
        (debit, credit)
    } else {
        (credit, debit)
    };
    if spent.add(answer.mul(factor)?)? != total {
        return None;
    }
    Proof::new(
        answer,
        "transaction_balance",
        format!("({trace})/{}", factor.render()),
    )
}

// Do not silently pool different buyers' or sellers' transactions.
pub(super) fn single_account(x: &Problem) -> bool {
    let mut subjects = std::collections::BTreeSet::new();
    for s in [x.p, x.q] {
        let tokens = text::tokenize(s);
        for pair in tokens.windows(2) {
            if pair[0].capital
                && !matches!(
                    pair[0].lower.as_str(),
                    "he" | "she"
                        | "the"
                        | "le"
                        | "la"
                        | "les"
                        | "they"
                        | "it"
                        | "his"
                        | "her"
                        | "each"
                        | "every"
                        | "if"
                        | "what"
                        | "how"
                        | "il"
                        | "elle"
                        | "chaque"
                        | "combien"
                )
                && matches!(
                    pair[1].lower.as_str(),
                    "buy"
                        | "buys"
                        | "bought"
                        | "sold"
                        | "sell"
                        | "sells"
                        | "pays"
                        | "paid"
                        | "spends"
                        | "spend"
                        | "spent"
                        | "expenses"
                        | "earns"
                        | "makes"
                        | "has"
                        | "had"
                        | "have"
                        | "gagne"
                        | "paie"
                        | "achète"
                        | "vend"
                        | "dépense"
                        | "a"
                )
            {
                subjects.insert(pair[0].lower.clone());
            }
        }
    }
    subjects.len() <= 1
}

pub(super) fn solve(x: &Problem) -> Option<Proof> {
    let currency = x.hits.iter().find_map(|h| h.unit.filter(|u| u.money()))?;
    if x.hits.iter().any(|h| {
        h.percent
            || h.ratio
            || h.multiplier
            || h.unit.is_some_and(|u| u.kind != currency.kind)
            || (h.unit.is_none() && !h.n.whole())
    }) || x
        .query
        .split_whitespace()
        .filter_map(Unit::from)
        .any(|u| u.money() && u.kind != currency.kind)
    {
        return None;
    }
    if !single_account(x) {
        return None;
    }
    let unit = measure::requested(&x.query, currency.kind).map_or(N::ONE, |v| v.factor);
    let ctx = (0..x.hits.len())
        .map(|i| Context::new(x, i))
        .collect::<Vec<_>>();
    missing_price(x, &ctx, unit).or_else(|| accounts(x, &ctx, unit))
}

// A missing unit price can be found only if each *other* line has one
// unambiguous price, and one explicit total closes the ledger.
fn missing_price(x: &Problem, ctx: &[Context], factor: N) -> Option<Proof> {
    let q = &x.query;
    if !has(q, &["cost", "sell", "price", "coûte", "prix", "vendu"])
        || !has(q, &["each", "one", "a", "chaque", "un", "une"])
        || has(
            &x.body,
            &[
                "discount",
                "tax",
                "profit",
                "less",
                "more",
                "extra",
                "additional",
                "twice",
                "same",
            ],
        )
    {
        return None;
    }
    let counts = x
        .hits
        .iter()
        .enumerate()
        .filter(|(_, h)| h.unit.is_none())
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if counts.len() < 2 {
        return None;
    }
    let mut unknown = None;
    let mut assigned = vec![false; x.hits.len()];
    let mut total = None;
    let mut change = None;
    let mut subtotal = N::ZERO;
    let mut pairs = Vec::new();
    for (i, h) in x.hits.iter().enumerate() {
        let Some(u) = h.unit else { continue };
        let price = h.n.mul(u.factor)?;
        if ctx[i].each() {
            let possible = counts
                .iter()
                .filter(|&&j| ctx[i].mentions_item(&x.hits[j]))
                .copied()
                .collect::<Vec<_>>();
            let j = match possible.as_slice() {
                [j] => *j,
                [] if i > 0
                    && x.hits[i - 1].unit.is_none()
                    && ctx[i].after.starts_with("each")
                    && x.hits[i - 1].sid == h.sid =>
                {
                    i - 1
                }
                _ => return None,
            };
            if assigned[j] {
                return None;
            }
            assigned[j] = true;
            subtotal = subtotal.add(x.hits[j].n.mul(price)?)?;
            pairs.push((j + 1, i + 1));
        } else if has(&ctx[i].after, &["change", "back", "monnaie"]) {
            if change.replace(price).is_some() {
                return None;
            }
        } else if has(
            &ctx[i].before,
            &[
                "total",
                "paid",
                "spent",
                "hands",
                "cashier",
                "payé",
                "dépensé",
            ],
        ) || ctx[i].after.starts_with("in total")
        {
            if total.replace(price).is_some() {
                return None;
            }
        } else {
            return None;
        }
    }
    for j in counts {
        if !assigned[j] && unknown.replace(j).is_some() {
            return None;
        }
    }
    let j = unknown?;
    let noun = &x.hits[j].noun;
    let names = singulars(&x.hits[j]);
    if noun.len() < 2
        || !q.split_whitespace().any(|w| {
            text::lemma(w) == *noun
                || names
                    .as_ref()
                    .is_some_and(|forms| forms.iter().any(|s| s == w))
        })
    {
        return None;
    }
    let net = total?.sub(change.unwrap_or(N::ZERO))?;
    let value = net.sub(subtotal)?.div(x.hits[j].n)?;
    if value.mul(x.hits[j].n)?.add(subtotal)? != net {
        return None;
    }
    Proof::new(
        value.div(factor)?,
        "missing_unit_price",
        format!("(net-sum_products{pairs:?})/n{}/{}", j + 1, factor.render()),
    )
}
