//! Two named groups, an ordered multiplier chain and stock conservation.
use super::{has, sum, Hit, Proof, Task, N};

pub(super) fn solve(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if h.iter()
        .any(|a| a.percent || a.unit.is_some_and(|u| u.money() && u.factor != N::ONE))
    {
        return None;
    }
    if h.iter().any(|a| a.multiplier || a.ratio) {
        return chain(q, p, h).or_else(|| parts(q, p, h));
    }
    if has(p, &["than", "fewer", "moins", "que"]) || has(q, &["than", "fewer", "moins", "que"]) {
        return parts(q, p, h);
    }
    if h.iter().any(|a| a.unit != h[0].unit || !a.n.whole())
        || has(
            p,
            &[
                "each", "per", "par", "every", "chaque", "twice", "fois", "times", "more", "less",
                "double", "share", "equally",
            ],
        )
    {
        return None;
    }
    let (last, prior) = h.split_last()?;
    if prior.len() >= 2
        && has(
            q,
            &[
                "need",
                "needed",
                "needs",
                "short",
                "manque",
                "manquent",
                "nécessaires",
            ],
        )
        && (has(
            &last.before,
            &["goal", "target", "reach", "objectif", "wants", "needs"],
        ) || last.sid.is_none())
        && !has(
            p,
            &[
                "sold", "lost", "gave", "spent", "removed", "vend", "perd", "donne",
            ],
        )
        && prior
            .iter()
            .all(|a| a.sid.is_some() && (a.noun == last.noun || a.noun == prior[0].noun))
    {
        let acquired = sum(prior)?;
        return Proof::check(
            Task::Shortfall,
            "target_shortfall",
            last.n.sub(acquired)?,
            "goal-sum(acquired)",
            |x| x.add(acquired)?.sub(last.n),
        );
    }
    if !has(
        q,
        &[
            "left",
            "remain",
            "remains",
            "remaining",
            "kept",
            "keep",
            "reste",
            "restent",
            "garde",
            "now",
        ],
    ) || !h.iter().all(|a| a.sid.is_some())
        || h[0].noun.is_empty()
        || h[0].unit.is_some()
    {
        return None;
    }
    // A movement from a different owner is not a debit from this account.
    let mut initial = h[0].before.split_whitespace();
    let owner = initial.next()?;
    if !has(
        q,
        &[owner, "he", "she", "elle", "il", "they", "we", "nous", "i"],
    ) {
        return None;
    }
    let mut stock = h[0].n;
    let mut incoming = N::ZERO;
    let mut outgoing = N::ZERO;
    let mut expr = "n1".to_string();
    for (i, item) in h.iter().enumerate().skip(1) {
        let actor = item
            .before
            .split_whitespace()
            .find(|w| !matches!(*w, "then" | "puis" | "and" | "et" | "ensuite"))?;
        if actor != owner
            && !matches!(
                actor,
                "he" | "she" | "il" | "elle" | "they" | "we" | "nous" | "i"
            )
        {
            return None;
        }
        if item.noun != h[0].noun
            && !item.after.starts_with("of them")
            && !item.after.starts_with("of the ")
        {
            return None;
        }
        let verb = item
            .before
            .split_whitespace()
            .rev()
            .take(3)
            .find(|w| !matches!(*w, "another" | "also" | "encore" | "then" | "ensuite"))?;
        match verb {
            "gave" | "ate" | "lost" | "sold" | "removed" | "used" | "spent" | "donne" | "vend"
            | "perd" | "retire" | "mange" => {
                stock = stock.sub(item.n)?;
                outgoing = outgoing.add(item.n)?;
                expr.push_str(&format!("-n{}", i + 1));
            }
            "found" | "made" | "bought" | "added" | "received" | "got" | "gained" | "achète"
            | "gagne" | "ajoute" | "reçoit" => {
                stock = stock.add(item.n)?;
                incoming = incoming.add(item.n)?;
                expr.push_str(&format!("+n{}", i + 1));
            }
            _ => return None,
        }
        if stock < N::ZERO {
            return None;
        }
    }
    Proof::check(Task::Inventory, "stock_ledger", stock, expr, |x| {
        x.add(outgoing)?.sub(incoming)?.sub(h[0].n)
    })
}

fn chain(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    let (first, rest) = h.split_first()?;
    if first.ratio
        || first.multiplier
        || first.sid.is_none()
        || !rest
            .iter()
            .all(|a| a.multiplier && a.unit.is_none() && !a.percent)
        || has(
            p,
            &[
                "less", "fewer", "more", "than", "older", "younger", "moins", "plus", "each",
                "per", "every", "chaque",
            ],
        )
        || has(
            q,
            &[
                "difference",
                "less",
                "more",
                "than",
                "average",
                "left",
                "remaining",
                "reste",
                "moins",
                "plus",
                "per",
                "each",
            ],
        )
    {
        return None;
    }
    let total = has(
        q,
        &[
            "total",
            "combined",
            "altogether",
            "together",
            "ensemble",
            "tout",
            "sum",
        ],
    ) || q.contains("in all");
    if rest.len() == 1 && !total {
        return None;
    }
    let mut current = first.n;
    let mut cumulative = first.n;
    for h in rest {
        current = current.mul(h.n)?;
        cumulative = cumulative.add(current)?;
    }
    if total && rest.len() == 1 {
        return Proof::check(
            Task::Comparison,
            "combined_multiple",
            cumulative,
            "n1*(1+n2)",
            |x| x.sub(first.n)?.div(rest[0].n)?.sub(first.n),
        );
    }
    if !p.contains("as long as") && !p.contains("fois autant") && !p.contains("the previous") {
        return None;
    }
    if total || rest.len() < 2 || rest.iter().any(|a| a.sid.is_none()) {
        return None;
    }
    Proof::check(
        Task::Chain,
        "linked_multipliers",
        current,
        "product(factors)",
        |x| {
            rest.iter()
                .rev()
                .try_fold(x, |y, a| y.div(a.n))?
                .sub(first.n)
        },
    )
}

fn parts(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    let [a, b] = h else { return None };
    if q.contains("in total")
        || q.contains("au total")
        || q.contains("in all")
        || has(q, &["altogether", "combined"])
    {
        return None;
    }
    if !has(
        &format!("{p} {q}"),
        &[
            "total",
            "altogether",
            "combined",
            "together",
            "ensemble",
            "tout",
            "both",
            "sum",
        ],
    ) && !p.contains("in all")
    {
        return None;
    }
    let compare = |t: &Hit| t.multiplier || t.ratio || has(&t.after, &["than", "que"]);
    let (difference, total) = match (compare(a), compare(b)) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return None,
    };
    if has(p, &["perimeter", "area", "thrice", "equally"])
        || has(q, &["perimeter", "area", "thrice", "equally", "each"])
        || total.multiplier
        || total.ratio
        || !total.n.whole()
        || has(
            q,
            &[
                "more",
                "less",
                "difference",
                "altogether",
                "combined",
                "together",
                "ensemble",
            ],
        )
    {
        return None;
    }
    let after = difference.after.split_whitespace().collect::<Vec<_>>();
    let sep = after
        .iter()
        .rposition(|w| matches!(*w, "than" | "as" | "que" | "of" | "de"))?;
    let right = *after.get(sep + 1)?;
    if matches!(right, "the" | "his" | "her" | "their" | "there" | "what") {
        return None;
    }
    let skip = |w: &&str| {
        matches!(
            *w,
            "more"
                | "less"
                | "fewer"
                | "as"
                | "many"
                | "much"
                | "times"
                | "fois"
                | "plus"
                | "moins"
                | "de"
                | "d"
                | "the"
                | "number"
        )
    };
    let left = after[..sep].iter().find(|w| !skip(w)).copied();
    let subject = difference.before.split_whitespace().rev().find(|w| {
        !matches!(
            *w,
            "has" | "have" | "had" | "owns" | "is" | "a" | "there" | "are" | "saw" | "got"
        )
    });
    let mentions = |w: &str| q.split_whitespace().any(|x| x == w);
    let requested_left =
        subject.is_some_and(mentions) || (left.is_some_and(mentions) && !mentions(right));
    if requested_left == mentions(right) {
        return None;
    }
    let (factor, delta) = if difference.multiplier || difference.ratio {
        if has(&difference.after, &["fewer", "less", "moins"]) {
            return None;
        }
        (difference.n, N::ZERO)
    } else if has(&difference.after, &["fewer", "less", "moins"]) {
        (N::ONE, difference.n.neg())
    } else if has(&difference.after, &["more", "plus"]) {
        (N::ONE, difference.n)
    } else {
        return None;
    };
    let y = total.n.sub(delta)?.div(factor.add(N::ONE)?)?;
    let x = total.n.sub(y)?;
    if x < N::ZERO || y < N::ZERO || !x.whole() || !y.whole() {
        return None;
    }
    let (target, formula) = if requested_left {
        (x, "total-(total-offset)/(1+factor)")
    } else {
        (y, "(total-offset)/(1+factor)")
    };
    Proof::check(
        Task::Parts,
        "named_partition",
        target,
        formula,
        |proposed| {
            let other = total.n.sub(proposed)?;
            let (l, r) = if requested_left {
                (proposed, other)
            } else {
                (other, proposed)
            };
            l.sub(factor.mul(r)?)?.sub(delta)
        },
    )
}
