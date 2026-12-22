//! Constrained bilingual generation from scoped user statements. Never execute text.
use super::*;
type Records = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;
pub(super) fn compact(s: &str) -> Vec<String> {
    words(s)
        .filter(|w| {
            !matches!(
                w.as_str(),
                "le" | "la"
                    | "les"
                    | "de"
                    | "des"
                    | "du"
                    | "l"
                    | "d"
                    | "un"
                    | "une"
                    | "my"
                    | "mon"
                    | "ma"
                    | "mes"
                    | "the"
                    | "of"
                    | "a"
                    | "is"
                    | "est"
                    | "s"
                    | "your"
                    | "ton"
                    | "ta"
                    | "vos"
            )
        })
        .map(|w| match w.as_str() {
            "dirige" | "gère" => "responsable".to_owned(),
            "manages" | "leads" => "manager".to_owned(),
            _ => w,
        })
        .collect()
}
pub(super) fn value(s: &str) -> Option<(i64, String)> {
    let s = s.trim();
    let mut it = s.split_whitespace();
    let v = it.next()?;
    let prefix = v.starts_with(['€', '$', '£']);
    let suffix = v.ends_with(['€', '$', '£', '%']);
    let unit = if prefix {
        v.chars().next()?.to_string()
    } else if suffix {
        v.chars().last()?.to_string()
    } else {
        it.next().unwrap_or("").to_lowercase()
    };
    if it.next().is_some() || prefix && suffix {
        return None;
    }
    let v = v.trim_matches(['€', '$', '£', '%']).replace(',', ".");
    let (n, d) = v.split_once('.').unwrap_or((&v, ""));
    if d.len() > 2 || !d.bytes().all(|c| c.is_ascii_digit()) || n.is_empty() {
        return None;
    }
    let whole = n.parse::<i64>().ok()?.checked_mul(100)?;
    let part = format!("{d:0<2}").parse::<i64>().ok()?;
    let unit = match unit.as_str() {
        "eur" | "euro" | "euros" => "€",
        "dollar" | "dollars" | "usd" => "$",
        "heures" | "heure" | "hours" | "hour" => "h",
        "jour" | "jours" | "day" | "days" => "d",
        v => v,
    };
    Some((
        whole.checked_add(if n.starts_with('-') { -part } else { part })?,
        unit.to_string(),
    ))
}
pub(super) fn show(n: i64, unit: &str, fr: bool) -> String {
    let x = n.unsigned_abs();
    let mut out = format!("{}{}", if n < 0 { "-" } else { "" }, x / 100);
    if x % 100 != 0 {
        out.push(if fr { ',' } else { '.' });
        out.push_str(&format!("{:02}", x % 100))
    }
    if !unit.is_empty() {
        out.push(' ');
        out.push_str(unit)
    }
    out
}
pub(super) fn day(t: &str) -> Option<i64> {
    if !history::date(t) {
        return None;
    }
    let y = t[..4].parse::<i64>().ok()? - 1;
    let m = t[5..7].parse::<usize>().ok()?;
    let d = t[8..].parse::<i64>().ok()?;
    let leap = m > 2 && (y + 1) % 4 == 0 && ((y + 1) % 100 != 0 || (y + 1) % 400 == 0);
    Some(
        y * 365 + y / 4 - y / 100
            + y / 400
            + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m - 1]
            + i64::from(leap)
            + d,
    )
}
pub(super) fn parse_fact(s: &str) -> Option<(String, String, String)> {
    let mut body = s;
    let mut when = String::new();
    if let Some(first) = body.split_whitespace().next() {
        let date = first.replace('/', "-");
        if history::date(&date) {
            when = date;
            body = body[first.len()..].trim_start();
            if body.starts_with('(') {
                let mut fields = body.splitn(4, ' ');
                fields.next()?;
                fields.next()?;
                if fields.next()? != "user" {
                    return None;
                }
                body = fields.next()?;
            }
        }
    }
    // Indexed turns may be truncated before the final question mark.
    let first = words(body).next()?;
    if matches!(
        first.as_str(),
        "what"
            | "how"
            | "when"
            | "where"
            | "why"
            | "can"
            | "could"
            | "which"
            | "who"
            | "is"
            | "are"
            | "do"
            | "does"
            | "quelle"
            | "quel"
            | "quels"
            | "quelles"
            | "quand"
            | "qui"
            | "où"
            | "comment"
            | "combien"
            | "pourquoi"
            | "est"
    ) {
        return None;
    }
    let body = body.trim_end_matches(['.', ' ']);
    if body.contains(['?', '!', ';']) || body.contains(". ") || body.len() > 1024 {
        return None;
    }
    for sep in [
        "=", " est de ", " est ", " vaut ", " is ", " costs ", " coûte ",
    ] {
        if let Some((key, v)) = body.split_once(sep) {
            let k = key.trim().to_lowercase();
            if k.len() > 128
                || k.is_empty()
                || v.trim().is_empty()
                || v.len() > 160
                || v.contains('=')
                || matches!(k.as_str(), "it" | "c" | "ce" | "he" | "i" | "elle" | "il")
            {
                return None;
            }
            return Some((k, when, v.trim().to_owned()));
        }
    }
    None
}
#[derive(Clone)]
struct Fact<'a> {
    key: &'a str,
    date: &'a str,
    v: &'a str,
}
fn known<'a>(k: &'a str, d: &'a str, vs: &'a BTreeSet<String>) -> Option<Fact<'a>> {
    if vs.len() != 1 {
        return None;
    }
    Some(Fact {
        key: k,
        date: d,
        v: vs.first()?,
    })
}
fn proof(facts: &[Fact<'_>]) -> String {
    facts
        .iter()
        .map(|f| {
            if f.date.is_empty() {
                format!("{} = {}", f.key, f.v)
            } else {
                format!("{} = {} ({})", f.key, f.v, f.date)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
fn arithmetic(facts: &[Fact<'_>], fr: bool, op: &str) -> Option<String> {
    let data = facts
        .iter()
        .map(|f| value(f.v))
        .collect::<Option<Vec<_>>>()?;
    let unit = &data.first()?.1;
    if data.iter().any(|d| d.1 != *unit) || data.len() < 2 {
        return None;
    }
    let sum = data.iter().try_fold(0i64, |acc, v| acc.checked_add(v.0))?;
    let result = match op {
        "sum" => sum,
        "balance" => data[0].0.checked_sub(sum.checked_sub(data[0].0)?)?,
        "delta" if data.len() == 2 => data[1].0.checked_sub(data[0].0)?,
        "gap" if data.len() == 2 => data[1].0.checked_sub(data[0].0)?.checked_abs()?,
        _ => return None,
    };
    let rendered = show(result, unit, fr);
    let mut answer = match (op, fr) {
        ("balance", true) => format!("Le solde est de {rendered}."),
        ("balance", false) => format!("The balance is {rendered}."),
        ("sum", true) => format!("Le total est de {rendered}."),
        ("sum", false) => format!("The total is {rendered}."),
        ("gap", true) => format!("L’écart absolu est de {rendered}."),
        ("gap", false) => format!("The absolute difference is {rendered}."),
        (_, true) => format!("La variation est de {rendered}."),
        (_, false) => format!("The change is {rendered}."),
    };
    if op == "balance" {
        let subtotal = show(sum.checked_sub(data[0].0)?, unit, fr);
        answer.push_str(&if fr {
            format!(" Les déductions totalisent {subtotal}.")
        } else {
            format!(" Deductions total {subtotal}.")
        });
    }
    if op == "delta" && data[0].0 > 0 {
        let pct = i128::from(result) * 10000;
        let den = i128::from(data[0].0);
        let ratio = i64::try_from((pct + pct.signum() * (den / 2)) / den).ok()?;
        let p = show(ratio, "%", fr);
        answer.push_str(&if fr {
            format!(" Cela représente {p} par rapport à la valeur initiale.")
        } else {
            format!(" This is {p} relative to the starting value.")
        });
    }
    Some(answer)
}
fn solve(set: &Records, q: &str, cap: usize, used: &mut usize) -> Option<String> {
    let fr = french(q);
    let tokens = compact(q);
    let has = |opts: &[&str]| tokens.iter().any(|w| opts.contains(&w.as_str()));
    let missing = || {
        if fr {
            "Je ne sais pas."
        } else {
            "I don't know."
        }
        .to_owned()
    };
    let dates = q
        .split_whitespace()
        .map(|t| t.trim_matches(['?', ',', '.']))
        .filter(|s| history::date(s))
        .collect::<Vec<_>>();
    let until = dates.iter().max().copied().unwrap_or("9999-12-31");
    if q.split_whitespace()
        .map(|t| t.trim_matches(['?', ',', '.']))
        .any(|d| {
            d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' && !history::date(d)
        })
    {
        return Some(missing());
    }
    let mut keys = vec![];
    for (k, versions) in set {
        let parts = compact(k);
        if parts.is_empty() || parts.len() > tokens.len() {
            continue;
        }
        if let Some(pos) = tokens.windows(parts.len()).position(|slice| slice == parts) {
            keys.push((pos, parts.len(), k, versions));
        }
    }
    if keys.is_empty() {
        return None;
    }
    keys.sort_by_key(|r| (r.0, std::cmp::Reverse(r.1)));
    if keys
        .windows(2)
        .any(|p| p[0].0 == p[1].0 && p[0].1 == p[1].1)
    {
        return Some(missing());
    }
    let mut end = 0;
    keys.retain(|(pos, len, _, _)| {
        if *pos < end {
            return false;
        }
        end = pos + len;
        true
    });
    if keys.len() > 8 {
        return Some(missing());
    }
    let mut facts = vec![];
    for (_, _, k, versions) in &keys {
        let Some((t, vs)) = versions.range(..=until.to_owned()).next_back() else {
            return Some(missing());
        };
        let Some(f) = known(k, t, vs) else {
            return Some(format!(
                "{} [{k}, {t}]",
                if fr {
                    "Conflit non résolu."
                } else {
                    "Unresolved conflict."
                }
            ));
        };
        facts.push(f);
    }
    let interval =
        q.to_lowercase().contains("how long") || q.to_lowercase().contains("combien de temps");
    let relative = has(&["pourcentage", "percent", "percentage"]) || q.contains('%');
    let timeline = interval
        || relative
        || has(&[
            "baisse",
            "baissé",
            "progressé",
            "diminué",
            "augmentation",
            "hausse",
            "decrease",
            "decreased",
            "decline",
            "increased",
            "évolution",
            "évolué",
            "variation",
            "progression",
            "change",
            "changed",
            "increase",
            "évolue",
            "durée",
            "écoulés",
            "elapsed",
            "days",
            "jours",
            "différence",
            "difference",
            "écart",
            "entre",
            "between",
        ]);
    let mut history_pair = false;
    if timeline && keys.len() == 1 {
        let (_, _, k, versions) = keys[0];
        let first = if dates.len() >= 2 {
            versions
                .range(..=(*dates.iter().min()?).to_string())
                .next_back()
        } else {
            versions.first_key_value()
        };
        let Some((date, vs)) = first else {
            return Some(missing());
        };
        let Some(old) = known(k, date, vs) else {
            return Some(missing());
        };
        if old.date == facts[0].date || old.date.is_empty() {
            return Some(missing());
        }
        facts.insert(0, old);
        history_pair = true;
    }
    if facts.len() == 1 {
        // A unique relation can bind an intermediate entity to the next relation.
        for _ in 0..2 {
            let focus = compact(facts.last()?.v);
            if focus.is_empty() {
                break;
            }
            let mut choices = vec![];
            for (k, versions) in set {
                if facts.iter().any(|f| f.key == k) {
                    continue;
                }
                let key = compact(k);
                if key.len() <= focus.len() || !key.ends_with(&focus) {
                    continue;
                }
                if !key[..key.len() - focus.len()]
                    .iter()
                    .all(|w| tokens.contains(w))
                {
                    continue;
                }
                let Some((t, v)) = versions.range(..=until.to_string()).next_back() else {
                    continue;
                };
                choices.push(known(k, t, v));
            }
            if choices.len() > 1 {
                return Some(missing());
            }
            match choices.pop() {
                Some(Some(f)) => facts.push(f),
                Some(None) => return Some(missing()),
                None => break,
            }
        }
    }
    let details = proof(&facts);
    if details.len() > cap {
        return Some(missing());
    }
    let duration = interval || has(&["durée", "écoulés", "elapsed", "days", "jours"]);
    let mut answer = if duration && facts.len() == 2 {
        let pair = if history_pair {
            (facts[0].date, facts[1].date)
        } else {
            (facts[0].v, facts[1].v)
        };
        let (Some(a), Some(b)) = (day(pair.0), day(pair.1)) else {
            return Some(missing());
        };
        let d = (b - a).abs();
        if fr {
            format!("La durée est de {d} jours.")
        } else {
            format!("The interval is {d} days.")
        }
    } else {
        String::new()
    };
    let operation = if has(&[
        "reste",
        "restant",
        "reste-t-il",
        "solde",
        "remaining",
        "left",
        "balance",
    ]) {
        Some("balance")
    } else if has(&[
        "total",
        "somme",
        "ensemble",
        "combined",
        "sum",
        "altogether",
    ]) {
        Some("sum")
    } else if has(&["écart", "différence", "difference", "gap"]) {
        Some("gap")
    } else if history_pair
        && (!duration
            || relative
            || has(&["variation", "évolué", "évolution", "change", "changed"]))
    {
        Some("delta")
    } else {
        None
    };
    if relative && (operation != Some("delta") || value(facts[0].v).is_none_or(|(n, _)| n <= 0)) {
        return Some(missing());
    }
    if let Some(op) = operation {
        // A missing operand must not collapse a sum to the known subset.
        if !history_pair
            && tokens.iter().enumerate().any(|(i, w)| {
                !keys
                    .iter()
                    .any(|(pos, len, _, _)| (*pos..*pos + len).contains(&i))
                    && !matches!(
                        w.as_str(),
                        "what"
                            | "how"
                            | "much"
                            | "are"
                            | "do"
                            | "i"
                            | "have"
                            | "in"
                            | "from"
                            | "for"
                            | "after"
                            | "and"
                            | "plus"
                            | "between"
                            | "together"
                            | "combined"
                            | "left"
                            | "remaining"
                            | "balance"
                            | "sum"
                            | "total"
                            | "difference"
                            | "absolute"
                            | "gap"
                            | "altogether"
                            | "combien"
                            | "quel"
                            | "quelle"
                            | "font"
                            | "vaut"
                            | "coûtent"
                            | "reste"
                            | "restant"
                            | "t"
                            | "il"
                            | "sur"
                            | "pour"
                            | "après"
                            | "avec"
                            | "et"
                            | "entre"
                            | "somme"
                            | "solde"
                            | "écart"
                            | "différence"
                            | "ensemble"
                            | "absolu"
                            | "en"
                            | "tout"
                    )
            })
        {
            return Some(missing());
        }
        if op == "balance"
            && keys
                .iter()
                .skip(1)
                .any(|(_, _, k, _)| compact(k).iter().any(|w| w == "budget"))
        {
            return Some(missing());
        }
        let Some(result) = arithmetic(&facts, fr, op) else {
            return Some(missing());
        };
        if !answer.is_empty() {
            answer.push(' ')
        }
        answer.push_str(&result);
    }
    if answer.is_empty() {
        if (facts.len() == 1 && has(&["et", "and"]))
            || tokens.iter().any(|w| {
                matches!(
                    w.as_str(),
                    "pays" | "country" | "city" | "ville" | "responsable" | "manager"
                ) && !facts.iter().any(|f| compact(f.key).contains(w))
            })
        {
            return Some(missing());
        }
        let f = facts.last()?;
        if keys.len() == 1 && facts.len() > 1 {
            answer = if fr {
                format!("La réponse est {}.", f.v)
            } else {
                format!("The answer is {}.", f.v)
            };
        } else {
            answer = facts
                .iter()
                .map(|f| {
                    if fr {
                        format!("Pour « {} », je retiens {}.", f.key, f.v)
                    } else {
                        format!("For “{}”, I have {}.", f.key, f.v)
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    *used = details.len();
    Some(format!("{answer} [{details}]"))
}
pub(super) fn generate(
    x: &Index,
    h: Option<&history::History>,
    q: &str,
    ids: &[u64],
    cap: usize,
) -> Option<Answer> {
    let mut inputs = Records::new();
    for id in x
        .keys
        .values()
        .flatten()
        .chain(x.docs.keys().rev().take(128))
        .chain(ids)
    {
        let Some(doc) = x.docs.get(id) else { continue };
        if let Some((k, t, v)) = parse_fact(&doc.text) {
            inputs.entry(k).or_default().entry(t).or_default().insert(v);
        }
    }
    if let Some(h) = h {
        for (k, v) in &h.entries {
            inputs.insert(k.clone(), v.clone());
        }
    }
    let mut used = 0;
    let text = solve(&inputs, q, cap, &mut used)?;
    Some(Answer {
        text,
        used,
        evidence: vec![],
        kind: Kind::Computed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(facts: &[&str], question: &str, limit: usize) -> Answer {
        let mut x = Index::default();
        for f in facts {
            x.restore(frame(f, "OK", false)).unwrap()
        }
        generate(&x, None, question, &[], limit).unwrap()
    }
    #[test]
    fn exact_money_and_safe_units() {
        let notes = [
            "Le budget est de 1450,50 €.",
            "Le train coûte 120 €.",
            "Le logement coûte 430,25 €.",
        ];
        let q = "Combien reste-t-il du budget après le train et le logement ?";
        let a = ask(&notes, q, 256);
        assert!(a
            .text
            .starts_with("Le solde est de 900,25 €. Les déductions totalisent 550,25 €."));
        assert_eq!(a.used, a.text.split_once(" [").unwrap().1.len() - 1);
        assert_eq!(ask(&notes, q, a.used - 1).text, UNKNOWN);
        assert_eq!(ask(&notes, q, a.used).text, a.text);
        assert_eq!(
            ask(
                &notes,
                "Quel est le total du train, du repas et du logement ?",
                256
            )
            .text,
            UNKNOWN
        );
        assert_eq!(
            ask(&notes, "Quel est le solde du train et du budget ?", 256).text,
            UNKNOWN
        );
        assert_eq!(
            ask(
                &["fare=1 USD", "food=2 EUR"],
                "What is the total of fare and food?",
                512
            )
            .text,
            "I don't know."
        );
        assert!(value("9999999999999999999").is_none());
        assert!(value("0.001").is_none());
        assert_eq!(value("-0.05 USD"), Some((-5, "$".into())));
    }
    #[test]
    fn chain_needs_all_links() {
        let facts = [
            "responsable orion = Léa",
            "ville Léa = Rouen",
            "pays Rouen = France",
            "pays Rouen est Monaco",
        ];
        let q = "Dans quel pays se trouve la ville du responsable Orion ?";
        assert!(ask(&facts[..3], q, 256)
            .text
            .starts_with("La réponse est France."));
        assert_eq!(ask(&facts[..2], q, 256).text, UNKNOWN);
        assert_eq!(ask(&facts, q, 256).text, UNKNOWN);
    }
    #[test]
    fn calendar_and_updates() {
        let facts = [
            "2024-02-28 staff = 40",
            "2024-03-01 staff = 50",
            "2026-03-01 staff = 70",
        ];
        let q =
            "How has staff changed and how many days elapsed between 2024-02-28 and 2024-03-01?";
        assert!(ask(&facts, q, 256)
            .text
            .starts_with("The interval is 2 days. The change is 10. This is 25 %"));
        assert_eq!(day("1900-02-29"), None);
        assert!(day("2000-02-29").is_some());
        assert_eq!(
            ask(&facts, "What was staff on 2022-05-01?", 256).text,
            "I don't know."
        );
        assert!(ask(
            &["start=2024-02-28", "finish=2024-03-01"],
            "How many days between start and finish?",
            256
        )
        .text
        .starts_with("The interval is 2 days."));
    }
    #[test]
    fn relative_queries_need_a_positive_reference() {
        let q = "Quel est le pourcentage de baisse du nombre de billets ?";
        let before = ["2025-02-01 billets = 80", "2025-03-01 billets = 60"];
        assert!(ask(&before, q, 256).text.contains("-25 %"));
        assert_eq!(ask(&before[1..], q, 256).text, UNKNOWN);
        assert_eq!(
            ask(&["2025-02-01 billets = 0", before[1]], q, 256).text,
            UNKNOWN
        );
        assert!(
            ask(&["responsable Vega = Camille"], "Qui dirige Vega ?", 256)
                .text
                .contains("Camille")
        );
    }
    #[test]
    fn ignore_truncated_questions() {
        assert!(parse_fact("What is the next step").is_none());
        assert!(parse_fact("Comment est le ciel").is_none());
        assert!(parse_fact("2025/03/05 (Wed) 19:00 assistant The budget is 100.").is_none());
        assert_eq!(
            ask(&["stock = 50"], "Quel est le stock au 2023-02-29 ?", 256).text,
            UNKNOWN
        );
    }
    #[test]
    fn separated_evidence() {
        let mut x = Index::default();
        x.restore(frame("My budget is 100 USD.", "OK", false))
            .unwrap();
        for i in 0..140 {
            x.restore(frame(&format!("Note {i}"), "OK", false)).unwrap()
        }
        x.restore(frame("Dinner costs 32 USD.", "OK", false))
            .unwrap();
        let q = "How much is left from my budget after dinner?";
        assert!(generate(&x, None, q, &[0], 256)
            .unwrap()
            .text
            .starts_with("The balance is 68 $."));
        assert_eq!(prompt("What is my budget? How much is dinner?").len(), 2);
    }
    #[test]
    fn large_proof() {
        let mut x = Index::default();
        let mut keys = vec![];
        for i in 0..8 {
            let k =
                format!("composante expérimentale de mesure de la fréquence régionale numéro {i}");
            x.restore(frame(&format!("{k} = 20 €"), "OK", false))
                .unwrap();
            keys.push(k)
        }
        let q = format!("Quel est le total de {} ?", keys.join(" et "));
        for cap in [256, 512] {
            assert_eq!(generate(&x, None, &q, &[], cap).unwrap().text, UNKNOWN);
        }
        let a = generate(&x, None, &q, &[], 1024).unwrap();
        assert!(a.text.starts_with("Le total est de 160 €."));
        assert!((513..=1024).contains(&a.used));
    }
}
