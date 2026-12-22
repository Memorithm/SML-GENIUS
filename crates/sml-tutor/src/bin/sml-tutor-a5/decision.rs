// Compare options under explicit constraints. A local hypothetical budget
// replaces the saved budget for this computation only.
use super::*;
#[derive(Debug)]
struct OptionCost {
    name: String,
    cost: i64,
    time: i64,
}
fn get(m: &Memory, k: &str, end: &str, proof: &mut Proof) -> Option<(i64, String)> {
    let (date, vs) = m.facts.get(k)?.range(..=end.to_owned()).next_back()?;
    if vs.len() != 1 {
        return None;
    }
    let v = vs.first()?;
    let (n, u) = value(v)?;
    if n < 0 {
        return None;
    }
    let suffix = if date.is_empty() {
        String::new()
    } else {
        format!(" ({date})")
    };
    proof.add(format!("{k} = {v}{suffix}"));
    Some((n, u))
}
fn scenario(q: &str) -> Option<Option<(i64, String)>> {
    let s = q.to_lowercase();
    for hint in [
        "si mon budget passe à ",
        "si le budget passe à ",
        "si mon budget est de ",
        "si le budget est de ",
        "if my budget is ",
        "if the budget is ",
        "if my budget rises to ",
        "if my budget drops to ",
    ] {
        if let Some((_, tail)) = s.split_once(hint) {
            let literal = tail.split_once(", ").map_or(tail, |(v, _)| v);
            let (n, u) = value(clean(literal))?;
            return (n >= 0).then_some(Some((n, u)));
        }
    }
    if has(q, &["si", "if", "hypothèse", "suppose"])
        || (has(q, &["budget"]) && q.contains(['$', '€', '£']))
    {
        return None;
    }
    Some(None)
}
pub(super) fn relevant(m: &Memory, q: &str) -> bool {
    let query = format!(" {} ", field(q));
    m.facts
        .keys()
        .filter_map(|k| k.strip_prefix("cost "))
        .any(|label| query.contains(&format!(" {label} ")))
}
pub(super) fn choose(m: &Memory, q: &str, fr: bool, proof: &mut Proof) -> Option<String> {
    let end = until(q)?;
    let query = format!(" {} ", field(q));
    let names = m
        .facts
        .keys()
        .filter_map(|k| k.strip_prefix("cost "))
        .filter(|n| query.contains(&format!(" {n} ")))
        .collect::<Vec<_>>();
    if !(2..=6).contains(&names.len()) {
        return None;
    }
    let cond = scenario(q)?;
    let assumed = cond.is_some();
    let (money, currency) = if let Some((v, u)) = cond {
        proof.add(format!(
            "{} = {}",
            if fr { "hypothèse" } else { "hypothesis" },
            show(v, &u, fr)
        ));
        (v, u)
    } else {
        get(m, "budget", end, proof)?
    };
    let (time, unit) = get(m, "deadline", end, proof)?;
    if !matches!(unit.as_str(), "h" | "d") || !matches!(currency.as_str(), "€" | "$" | "£") {
        return None;
    }
    // Refuse to silently drop an unknown named alternative.
    for token in q
        .split_whitespace()
        .skip(1)
        .map(|t| t.trim_matches([',', '?', '.', '!', ';']))
    {
        if token.chars().next().is_some_and(char::is_uppercase)
            && !matches!(token, "USD" | "EUR" | "I" | "Compare")
            && !names
                .iter()
                .any(|label| words(label).any(|w| w == token.to_lowercase()))
        {
            return None;
        }
    }
    let mut options = vec![];
    for label in names {
        let (cost, denom) = get(m, &format!("cost {label}"), end, proof)?;
        let (duration, u) = get(m, &format!("duration {label}"), end, proof)?;
        if denom != currency || u != unit {
            return None;
        }
        options.push(OptionCost {
            name: q
                .split_whitespace()
                .map(|t| t.trim_matches([',', '?', '.', '!', ';']))
                .find(|t| t.to_lowercase() == label)
                .unwrap_or(label)
                .to_owned(),
            cost,
            time: duration,
        })
    }
    let money_fmt = |x| show(x, &currency, fr);
    let time_fmt = |x: i64| {
        let u = match (fr, unit.as_str(), x.unsigned_abs()) {
            (_, "h", _) => "h",
            (true, _, 100) => "jour",
            (true, _, _) => "jours",
            (false, _, 100) => "day",
            _ => "days",
        };
        show(x, u, fr)
    };
    let feasible = |o: &&OptionCost| o.cost <= money && o.time <= time;
    let priority_time = has(
        q,
        &[
            "rapide",
            "fastest",
            "quickest",
            "vitesse",
            "speed",
            "rapidité",
        ],
    );
    let priority_cost = has(
        q,
        &[
            "économique",
            "moins",
            "cheapest",
            "cheaper",
            "lowest",
            "économiser",
            "économie",
        ],
    );
    let valid = options.iter().filter(feasible).collect::<Vec<_>>();
    let mut winners = valid
        .iter()
        .copied()
        .filter(|o| {
            !valid.iter().any(|p| {
                if priority_time && !priority_cost {
                    (p.time, p.cost) < (o.time, o.cost)
                } else if priority_cost && !priority_time {
                    (p.cost, p.time) < (o.cost, o.time)
                } else {
                    p.cost <= o.cost && p.time <= o.time && (p.cost < o.cost || p.time < o.time)
                }
            })
        })
        .collect::<Vec<_>>();
    winners.sort_by_key(|x| &x.name);
    let mut sentences = vec![];
    let intro = match (fr, assumed) {
        (true, true) => "Avec le budget hypothétique de",
        (true, false) => "Avec un budget de",
        (false, true) => "With a hypothetical budget of",
        (false, false) => "With a budget of",
    };
    let limits = if fr {
        format!(
            "{intro} {} et un délai de {}",
            money_fmt(money),
            time_fmt(time)
        )
    } else {
        format!(
            "{intro} {} and a deadline of {}",
            money_fmt(money),
            time_fmt(time)
        )
    };
    let choice = match winners.as_slice() {
        [] => {
            if fr {
                "aucune option ne respecte les deux limites".to_owned()
            } else {
                "no option meets both limits".to_owned()
            }
        }
        [x] => {
            let why=match (fr,valid.len()==1,priority_time&&!priority_cost,priority_cost&&!priority_time){
           (true,true,_,_)=>"seule option qui respecte les deux limites",
           (false,true,_,_)=>"the only option meeting both limits",
           (true,_,true,_)=>"la priorité étant le délai",
           (false,_,true,_)=>"prioritizing delivery time",
           (true,_,_,true)=>"la priorité étant le prix",
           (false,_,_,true)=>"prioritizing price",
           (true,_,_,_)=>"sans surcoût ni délai supplémentaire par rapport aux autres options admissibles",
           _=>"with no extra cost or time over the other feasible options",
        };
            if fr {
                format!("je retiens {}, {why}", x.name)
            } else {
                format!("I recommend {}, {why}", x.name)
            }
        }
        _ => {
            let names = winners
                .iter()
                .map(|x| x.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if fr {
                format!("plusieurs options restent possibles ({names}). Aucun choix unique ne se dégage")
            } else {
                format!("several options remain ({names}). There is no unique winner")
            }
        }
    };
    sentences.push(format!("{limits}, {choice}."));
    for option in &options {
        let dm = money - option.cost;
        let dt = time - option.time;
        let cash = money_fmt(dm.abs());
        let slack = time_fmt(dt.abs());
        let money_text = match (fr, dm >= 0) {
            (true, true) => format!("une marge de {cash}"),
            (true, false) => format!("un dépassement de {cash}"),
            (false, true) => format!("{cash} left"),
            (false, false) => format!("{cash} over budget"),
        };
        let time_text = match (fr, dt >= 0) {
            (true, true) => format!("une réserve de {slack}"),
            (true, false) => format!("un retard de {slack}"),
            (false, true) => format!("{slack} to spare"),
            (false, false) => format!("{slack} late"),
        };
        sentences.push(if fr {
            format!(
                "Pour {}, je calcule {money_text} et {time_text}.",
                option.name
            )
        } else {
            format!("For {}, I get {money_text} and {time_text}.", option.name)
        });
    }
    Some(sentences.join(" "))
}

// The question often names only the alternatives. Read the corresponding
// fields independently of the lexical ranking, even after a restart. Never
// truncate a crowded posting list: that could suppress a conflicting limit.
pub(super) fn recall(x: &Index, ranked: &[u64]) -> Option<Vec<u64>> {
    const FIELDS: &[&str] = &[
        "budget", "deadline", "délai", "durée", "duration", "coût", "tarif", "prix", "cost",
        "price", "coûte", "costs", "prend", "takes", "dure", "lasts",
    ];
    let mut extra = BTreeSet::new();
    for postings in FIELDS.iter().filter_map(|&t| x.lists.get(t)) {
        for &id in postings.keys() {
            extra.insert(id);
            if extra.len() > 512 {
                return None;
            }
        }
    }
    let mut result = ranked.to_vec();
    result.extend(extra);
    Some(result)
}
