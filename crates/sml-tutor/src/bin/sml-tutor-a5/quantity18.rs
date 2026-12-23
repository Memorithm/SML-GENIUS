//! Optional A18. The learned operation must agree with the requested unit.
//! A copied operand cannot stand in for the result of a two-observation plan.
use super::super::plan18::{Plan, Planner};
use super::*;
#[path = "receipt19.rs"]
mod receipt19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Number,
    Dozen,
    Kilo,
    Days,
    Minutes,
    Points,
    Currency(char),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Value(i64, Unit);

fn words_in(q: &str, terms: &str) -> bool {
    q.split_whitespace()
        .any(|w| terms.split_whitespace().any(|t| t == w))
}
fn stem(w: &str) -> &str {
    if w.chars().count() >= 4 && !w.ends_with("ss") {
        w.strip_suffix('s').unwrap_or(w)
    } else {
        w
    }
}
fn subjects(s: &str) -> BTreeSet<String> {
    const STOP: &str = "nous miss short require requires chez currently encore doit peux serait quel état tiré été resté
        buying achetant réalisé voici made make vouloir week month year today this these those here dernier
        dernière semaine mois aujourd when what who where does was were which how their from have did that
        about had has will many much for and the with some total spend spent bought purchase purchased cost
        price costs paid pay save saved saving discount reduced regular original each every unit single item
        earn earned selling sell sold revenue sale sales per only left missing more points point redeem need
        still goal target above minutes minute exceed exceeded time over slower last open days day hours long
        duration closed count give tell achieved finish finished took cette quels quelle quelles que qui pour
        quand combien avoir coûté couté prix chaque payé achat dépensé économisé économie remise réduction
        vente ventes rapporté vendant vendu gagné recette revenu sur dans mes des une les par aux mon seul
        seule est était sont elle manque manquent reste gagner obtenir faut récompense atteindre objectif
        cible temps dépassé jours jour duré durée ouvert tard retard demandé pouvez vous moi plus moins";
    words(s)
        .filter(|w| {
            w.chars().count() >= 3 && w.chars().all(char::is_alphabetic) && !words_in(w, STOP)
        })
        .map(|w| stem(&w).to_owned())
        .collect()
}
fn matches_plan(p: Plan, q: &str) -> bool {
    let cue = |w| words_in(q, w);
    match p {
        Plan::Other => false,
        Plan::Unit => {
            cue("each per single unitaire chaque par seul seule")
                && cue("cost pay paid spend spent price much prix payé coûté dépensé")
        }
        Plan::Sales => {
            cue("sold selling sales vente ventes vendu vendant")
                && cue("much made make revenue earn earned sales gagné rapporté recette revenu")
        }
        Plan::Remaining => {
            cue("point points")
                && cue(
                    "left earn still need short more manque manquent reste obtenir encore séparent",
                )
        }
        Plan::Overtime => {
            cue("minutes minute")
                && cue("target goal objectif cible")
                && cue("slower over exceed exceeded miss dépassé retard dessus")
        }
        Plan::Duration => {
            cue("days jours")
                && cue("open running opened last lasted duration long duré ouvert durée ouverte")
        }
        Plan::Saving => {
            cue("save saved saving discount économisé économie réduction remise")
                && cue("much what combien quelle")
        }
    }
}
fn single_number(s: &str) -> Option<i64> {
    if s.as_bytes()
        .windows(2)
        .any(|p| p[1].is_ascii_digit() && b"+-.,/".contains(&p[0]))
        || s.contains(['−', '%'])
    {
        return None;
    }
    let mut nums = s
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()));
    let n = nums
        .next()?
        .trim_end_matches(['.', ',', '!'])
        .parse()
        .ok()?;
    (nums.next().is_none() && (1..=1_000_000).contains(&n)).then_some(n)
}
fn money(s: &str) -> Option<Value> {
    let (n, c) = reason16::amount(s)?;
    let u = c.chars().next()?;
    (n > 0 && matches!(u, '€' | '$' | '£')).then_some(Value(n, Unit::Currency(u)))
}
fn group(t: &str) -> Unit {
    if words_in(t, "dozen dozens douzaine douzaines") {
        Unit::Dozen
    } else if words_in(t, "kilo kilos kilogram kilograms kilogramme kilogrammes kg") {
        Unit::Kilo
    } else {
        Unit::Number
    }
}
fn minutes(s: &str) -> Option<i64> {
    if s.contains(['-', '+', '−', '/'])
        || s.as_bytes()
            .windows(2)
            .any(|p| b".,".contains(&p[0]) && p[1].is_ascii_digit())
    {
        return None;
    }
    let mut buf = String::new();
    for c in s.chars() {
        if c.is_alphabetic() && buf.ends_with(|c: char| c.is_ascii_digit()) {
            buf.push(' ');
        }
        if c.is_ascii_digit() && buf.ends_with(char::is_alphabetic) {
            buf.push(' ');
        }
        buf.push(c)
    }
    let tokens = words(&buf).collect::<Vec<_>>();
    let mut h = None;
    let mut m = None;
    for (i, w) in tokens.iter().enumerate() {
        if let Ok(n) = w.parse::<i64>() {
            match tokens.get(i + 1)?.as_str() {
                "h" | "hour" | "hours" | "heure" | "heures" if n <= 999 && h.is_none() => {
                    h = Some(n)
                }
                "min" | "mins" | "minute" | "minutes" if n <= 59999 && m.is_none() => m = Some(n),
                _ => return None,
            }
        }
    }
    if h.is_some() && m.unwrap_or(0) >= 60 {
        return None;
    }
    let n = h.unwrap_or(0) * 60 + m.unwrap_or(0);
    (n > 0).then_some(n)
}
fn point_total(s: &str) -> Option<i64> {
    let t = s.split_whitespace().collect::<Vec<_>>();
    let pairs = t
        .windows(2)
        .filter_map(|a| {
            if !matches!(a[1], "point" | "points") {
                return None;
            }
            a[0].parse::<i64>().ok()
        })
        .collect::<Vec<_>>();
    let n = *pairs.last()?;
    (n > 0
        && n <= 1_000_000
        && (pairs.len() == 1 || pairs.len() == 2 && s.contains("bringing my total to")))
    .then_some(n)
}
const PURCHASE: &str =
    "bought ordered purchased paid spent cost acheté achetés commandé payé dépensé coûté";
const SELL: &str = "sell sold selling sales vend vends vendu vendues vente ventes";
const LIST:&str="normally originally original regular initially list habituel initial normalement origine départ";
const TARGET: &str = "target goal aiming objectif cible visé";
const FINISH: &str = "ran finished completed took actual couru terminé bouclé réalisé chrono";
const START_DATE: &str = "opened started began commenced inauguré ouvert ouverte commencé débuté";
const END_DATE: &str = "closed ended finished terminé fermée fermé achevé fini";
const REQUIREMENT: &str =
    "requires require needed need goal target reach objectif faut nécessite requis nécessaires";
const BALANCE: &str = "have balance current currently total solde cumulé possède accumulé atteint";

// A recognisable assertion is different from an unrelated mention.
// Once an operand has been asserted, failing to parse it must invalidate the
// calculation, regardless of encounter order. Never reuse an earlier value.
fn asserts_operand(p: Plan, q: &str) -> bool {
    let has = |words| words_in(q, words);
    match p {
        Plan::Unit => has(PURCHASE),
        Plan::Sales => has(SELL),
        Plan::Saving => has(PURCHASE) || has(LIST),
        Plan::Remaining => {
            has("point points")
                && (has(REQUIREMENT)
                    || has(BALANCE)
                    || has("now changed update désormais maintenant"))
        }
        Plan::Overtime => has(TARGET) || has(FINISH),
        Plan::Duration => has(START_DATE) || has(END_DATE),
        Plan::Other => false,
    }
}
fn role(p: Plan, line: Line<'_>) -> Option<(usize, Value, Unit)> {
    let s = line.text;
    let q = norm(s);
    let has = |words| words_in(&q, words);
    // A package count is not an item count. Only kilos and dozens have a scale.
    if matches!(p,Plan::Unit|Plan::Sales) && has("pack packs pairs pair cartons carton box boxes bundles bundle batch batches paquets paquet lot lots boîtes boîte paires paire pourcentage percent"){
        return None
    }
    let purchase = has(PURCHASE);
    let rate = has("each per chaque par unitaire")
        || [" a dozen", " a kilo", " la douzaine", " le kilo"]
            .iter()
            .any(|m| q.contains(m));
    let g = group(&q);
    match p {
        Plan::Unit if purchase && g == Unit::Number => {
            if let Some(price) = money(s) {
                (!rate).then_some((0, price, g))
            } else {
                Some((1, Value(single_number(s)?, Unit::Number), g))
            }
        }
        Plan::Sales if has(SELL) => {
            if rate {
                Some((0, money(s)?, g))
            } else {
                Some((1, Value(single_number(s)?, g), g))
            }
        }
        Plan::Saving if !rate => {
            let list = has(LIST);
            if list == purchase {
                return None;
            }
            Some((usize::from(purchase), money(s)?, g))
        }
        Plan::Remaining if has("points point") => {
            if s.contains(['−', '%'])
                || s.as_bytes()
                    .windows(2)
                    .any(|p| b"-,.+".contains(&p[0]) && p[1].is_ascii_digit())
            {
                return None;
            }
            let target = has(REQUIREMENT);
            if !target
                && (!has(BALANCE)
                    || has("earn earned gagné") && !q.contains("bringing my total to"))
            {
                return None;
            }
            Some((
                usize::from(!target),
                Value(point_total(&q)?, Unit::Points),
                Unit::Points,
            ))
        }
        Plan::Overtime => {
            let target = has(TARGET);
            let elapsed = has(FINISH);
            if target == elapsed {
                return None;
            }
            Some((
                usize::from(target),
                Value(minutes(s)?, Unit::Minutes),
                Unit::Minutes,
            ))
        }
        Plan::Duration => {
            let start = has(START_DATE);
            let end = has(END_DATE);
            if start == end {
                return None;
            }
            Some((
                usize::from(start),
                Value(reason16::event(s, line.date)?, Unit::Days),
                Unit::Days,
            ))
        }
        _ => None,
    }
}
fn compute(p: Plan, a: Value, b: Value, fr: bool) -> Option<String> {
    let Value(x, u) = a;
    let Value(y, v) = b;
    let n = match p {
        Plan::Unit if v == Unit::Number && y > 0 && x % y == 0 => x / y,
        Plan::Sales if matches!(v, Unit::Number | Unit::Dozen | Unit::Kilo) => x.checked_mul(y)?,
        Plan::Saving | Plan::Remaining | Plan::Overtime | Plan::Duration if u == v && x >= y => {
            x.checked_sub(y)?
        }
        _ => return None,
    };
    let (singular, plural) = match u {
        Unit::Currency(c) => {
            return Some(if fr {
                show(n, &c.to_string(), true)
            } else {
                format!("{c}{}", show(n, "", false))
            })
        }
        Unit::Days if fr => ("jour", "jours"),
        Unit::Days => ("day", "days"),
        Unit::Minutes => ("minute", "minutes"),
        Unit::Points => return Some(n.to_string()),
        _ => return None,
    };
    Some(format!("{n} {}", if n == 1 { singular } else { plural }))
}
type Operand<'a> = (Line<'a>, Value, Unit);
impl Lookup<'_> {
    fn calculate18(&self, p: Plan, cap: usize, fr: bool, mode: Mode) -> Option<Answer17> {
        let request = norm(self.question);
        let mut target = if p == Plan::Unit {
            [" each ", " per ", " chaque ", " par "]
                .iter()
                .find_map(|separator| request.split_once(separator))
                .map(|(_, tail)| {
                    subjects(
                        tail.split_whitespace()
                            .take_while(|w| {
                                !matches!(
                                    *w,
                                    "for"
                                        | "pour"
                                        | "at"
                                        | "from"
                                        | "chez"
                                        | "in"
                                        | "on"
                                        | "did"
                                        | "en"
                                        | "au"
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                            .as_str(),
                    )
                })
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| subjects(self.question))
        } else {
            subjects(self.question)
        };
        if p == Plan::Remaining {
            // Generic reward nouns qualify the goal, not its issuer. Do
            // not erase those same words when the request is about a price.
            target.retain(|term| !words_in(term, "reward gift cadeau voucher pass entrée billet"));
        }
        let receipts = p == Plan::Unit && mode.receipts();
        let aliases = receipts && mode != Mode::A19Recap;
        if aliases {
            target = receipt19::canonical(target);
        }
        if target.is_empty() || target.len() > 12 {
            return None;
        }
        // The interface has no clock. Use the most recent journal month
        // in a bounded window, never a hidden reference date.
        let current_month = if request.contains("this month") || request.contains("ce mois") {
            Some(
                self.x
                    .docs
                    .values()
                    .rev()
                    .take(64)
                    .filter(|d| d.first && body(&d.text).1.is_some())
                    .filter_map(|d| d.text.get(..7))
                    .max()?,
            )
        } else {
            None
        };
        // A loyalty balance names the issuer, while the threshold can
        // additionally name a particular reward. Require all subject terms
        // on both sides for every other operation.
        let issuer = if p == Plan::Remaining {
            [" at ", " chez "]
                .iter()
                .filter_map(|split| request.rsplit_once(split))
                .map(|(_, s)| subjects(s))
                .find(|v| !v.is_empty())
        } else {
            None
        };
        let mut slots: [Option<Operand<'_>>; 2] = [None, None];
        let mut ledger = receipt19::Ledger::default();
        for line in self.lines() {
            let mut terms = subjects(line.text);
            if aliases {
                terms = receipt19::canonical(terms);
            }
            let q = norm(line.text);
            let required = if p == Plan::Remaining && !words_in(&q, REQUIREMENT) {
                issuer.as_ref().unwrap_or(&target)
            } else {
                &target
            };
            if !required.is_subset(&terms) {
                continue;
            }
            if receipts {
                if let Some(month) = current_month {
                    if line.date.is_none()
                        || self.x.docs[&line.id].text.get(..7) != Some(month)
                        || words_in(&q, "previous last dernier précédente précédent")
                    {
                        return None;
                    }
                }
                ledger.observe(line, &q, required, mode, self.tagged)?;
                continue;
            }
            // Unrelated conversation about the same topic is not an operand.
            // Corrections of a chosen topic still block a stale calculation.
            if words_in(&q,"correction corrected incorrect wrong cancelled canceled retourné annulé erreur rectification"){return None}
            if !asserts_operand(p, &q) {
                continue;
            }
            let (i, value, unit) = role(p, line)?;
            if let Some(month) = current_month {
                if line.date.is_none()
                    || self.x.docs[&line.id].text.get(..7) != Some(month)
                    || words_in(&q, "previous last dernier précédente précédent")
                {
                    return None;
                }
            }
            if uncertain(line.text)
                || words_in(
                    &q,
                    "approximately about around roughly environ almost possible ni versus instead",
                )
            {
                return None;
            }
            if matches!(p, Plan::Sales | Plan::Unit)
                && !words_in(&q, "i we je j nous my our mon ma mes nos")
            {
                return None;
            }
            if matches!(p, Plan::Unit | Plan::Sales) && i == 1 {
                // A count must modify an item from the request. An
                // incidental year or a price in a second currency is not a count.
                if line.text.contains(['$', '€', '£'])
                    || words_in(&q, "usd eur euros dollars pounds")
                {
                    return None;
                }
                let near = words(line.text)
                    .skip_while(|w| w.parse::<i64>().is_err())
                    .skip(1)
                    .take(4)
                    .any(|w| required.contains(stem(&w)));
                if !near {
                    return None;
                }
            }
            if let Some((_, prior, scale)) = &slots[i] {
                if *prior != value || *scale != unit {
                    return None;
                }
            } else {
                slots[i] = Some((line, value, unit));
            }
        }
        if receipts {
            return ledger.answer(cap, fr);
        }
        let [a, b] = slots;
        let (first, x, unit) = a?;
        let (second, y, mult) = b?;
        if unit != mult || first.id == second.id {
            return None;
        }
        let answer = compute(p, x, y, fr)?;
        proof(answer, first, second, cap)
    }
    pub(in super::super) fn quantity(
        &self,
        planner: &Planner,
        cap: usize,
        fr: bool,
        mode: Mode,
        previous: &str,
    ) -> Option<Answer17> {
        let q = norm(self.question);
        let refused = || Some((missing_text(fr).to_owned(), 0));
        let p = planner.predict(self.question);
        let receipt = mode.receipts() && p == Plan::Unit && matches_plan(p, &q);
        if self.question.len() > 400
            || self.question.matches('?').count() > 1
            || self.question.contains(['[', ']'])
            || (!receipt && (previous.matches("[#").count() > 1 || previous.contains(" • ")))
            || (!self.tagged && self.docs.len() > 24)
        {
            return None;
        }
        let cue = |w| words_in(&q, w);
        if binary(&q)
            && relation(&q).is_some()
            && cue("travaille works work habite lives live réside")
            && cue("my ma mon")
            && !cue("where où")
            && !abstain(previous)
            && !matches!(
                norm(previous).split_whitespace().next(),
                Some("oui" | "non" | "yes" | "no")
            )
        {
            return refused();
        }
        // A directly reported discount or rate need not be derived from
        // two messages. Preserve that existing path for simple lookups.
        if (p == Plan::Saving && !cue("save saved saving économisé économie"))
            || (p == Plan::Unit && cue("listed quoted unit unitaire") && !abstain(previous))
        {
            return None;
        }
        // A literal rate is never a substitute for sales revenue, even
        // when the learned choice falls back to the reader.
        if p != Plan::Sales
            && matches_plan(Plan::Sales, &q)
            && words_in(&norm(previous), "each per chaque unitaire")
        {
            return refused();
        }
        if !matches_plan(p, &q) {
            return None;
        }
        if mode==Mode::Guard18||cue("weeks week yesterday today hier semaine année last previously previous before earlier après avant if si hypothetical not never pas sans except hors excluding instead percent discounting average moyenne or ou combining combined both together"){
            return refused();
        }
        self.calculate18(p, cap, fr, mode).or_else(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::plan18::{DIM, KIND, N, SIZE};
    use super::super::tests::{fixture, idf};
    use super::*;
    fn ask(
        p: Plan,
        q: &str,
        items: &[&str],
        cap: usize,
        guard: bool,
        prior: &str,
    ) -> Option<Answer17> {
        let mut x = Index::default();
        for row in items {
            x.restore(frame(row, "OK", false)).unwrap()
        }
        let mut m = Planner(vec![[0; N]; DIM]);
        m.0[0][p as usize] = 32;
        Lookup::new(&x, q, &[], &fixture(0), &idf()).quantity(
            &m,
            cap,
            language(q),
            if guard { Mode::Guard18 } else { Mode::A18 },
            prior,
        )
    }
    const UNIT: &str = "How much did I pay per vase?";
    #[test]
    fn route_is_causal_and_needs_two_observations() {
        let notes = ["I paid $30 for the vases.", "I bought 6 vases."];
        let run = |p, guard, cap| ask(p, UNIT, &notes, cap, guard, "$30 [#0]");
        assert_eq!(run(Plan::Unit, false, 1024).unwrap().0, "$5 [#0] [#1]");
        assert!(run(Plan::Other, false, 1024).is_none());
        assert_eq!(run(Plan::Unit, true, 1024).unwrap().1, 0);
        assert_eq!(run(Plan::Unit, false, 20).unwrap().1, 0);
        for rows in [
            &notes[..1],
            &notes[1..],
            &["I bought 6 vases. I paid $30 for the vases."][..],
        ] {
            assert_eq!(
                ask(Plan::Unit, UNIT, rows, 1024, false, "$30 [#0]")
                    .unwrap()
                    .1,
                0
            );
        }
    }
    #[test]
    fn mixed_subjects_wrong_speaker_and_unsettled_values_are_refused() {
        for n in [
            "I bought 6 plates.",
            "I might have bought 6 vases.",
            "I bought 7 vases.",
            "Alice bought 5 vases.",
            "I bought 0 vases.",
        ] {
            assert_eq!(
                ask(
                    Plan::Unit,
                    UNIT,
                    &["I paid $30 for the vases.", n],
                    1024,
                    false,
                    ""
                )
                .unwrap()
                .1,
                0
            );
        }
        let notes = [
            "2026/01/03 (Sat) 10:00 user I bought 6 vases.",
            "2026/01/04 (Sun) 12:00 assistant I paid $30 for the vases.",
        ];
        assert_eq!(ask(Plan::Unit, UNIT, &notes, 1024, false, "").unwrap().1, 0);
        let notes = [
            "I bought 6 vases.",
            "I paid $30 for the vases.",
            "I paid $18 for the vases.",
        ];
        assert_eq!(ask(Plan::Unit, UNIT, &notes, 1024, false, "").unwrap().1, 0);
        let notes = ["I bought 6 blue vases.", "I paid $30 for the red vases."];
        assert_eq!(
            ask(
                Plan::Unit,
                "How much did I pay per red vase?",
                &notes,
                1024,
                false,
                ""
            )
            .unwrap()
            .1,
            0
        );
    }
    #[test]
    fn exact_money_scales_and_ordered_differences() {
        let rev = "How much have I made from selling peaches?";
        let notes = [
            "I sold 8 dozen peaches.",
            "I sell peaches for $2.50 a dozen.",
        ];
        assert_eq!(
            ask(Plan::Sales, rev, &notes, 1024, false, "").unwrap().0,
            "$20 [#1] [#0]"
        );
        assert_eq!(
            ask(
                Plan::Sales,
                rev,
                &["I sold 8 kilos of peaches.", notes[1]],
                1024,
                false,
                ""
            )
            .unwrap()
            .1,
            0
        );
        let q = "How much did I save on the coat?";
        for bad in ["I paid €12 for the coat.", "I paid $61 for the coat."] {
            assert_eq!(
                ask(
                    Plan::Saving,
                    q,
                    &["The regular price of the coat was $60.", bad],
                    1024,
                    false,
                    ""
                )
                .unwrap()
                .1,
                0
            );
        }
        assert_eq!(
            ask(
                Plan::Saving,
                q,
                &[
                    "I paid $40 for the coat.",
                    "The regular price of the coat was $60."
                ],
                1024,
                false,
                ""
            )
            .unwrap()
            .0,
            "$20 [#1] [#0]"
        );
        assert!(compute(
            Plan::Sales,
            Value(i64::MAX, Unit::Currency('$')),
            Value(2, Unit::Dozen),
            false
        )
        .is_none());
    }
    #[test]
    fn periods_packages_and_negative_point_balances_are_not_guessed() {
        let q = "How much have I earned selling peaches this month?";
        let notes = [
            "2026/01/03 (Sat) 10:00 user I sold 6 peaches.",
            "2026/02/04 (Wed) 10:00 user I sell peaches for $3 each.",
        ];
        assert_eq!(ask(Plan::Sales, q, &notes, 1024, false, "").unwrap().1, 0);
        let same = ["2026/02/03 (Tue) 10:00 user I sold 6 peaches.", notes[1]];
        assert_eq!(
            ask(Plan::Sales, q, &same, 1024, false, "").unwrap().0,
            "$18 [#1] [#0]"
        );
        assert_eq!(
            ask(
                Plan::Unit,
                UNIT,
                &["I bought 4 boxes of vases.", "I paid $40 for the vases."],
                1024,
                false,
                ""
            )
            .unwrap()
            .1,
            0
        );
        let pts = [
            "I have -35 points at Nova.",
            "The Nova reward requires 85 points.",
        ];
        assert_eq!(
            ask(
                Plan::Remaining,
                "How many points do I still need for Nova?",
                &pts,
                1024,
                false,
                ""
            )
            .unwrap()
            .1,
            0
        );
    }
    #[test]
    fn minutes_calendar_and_points_are_not_copied() {
        let race = "How many minutes did I exceed my race target by?";
        let time = [
            "My race target was 1 hour and 59 minutes.",
            "I completed the race in 2h 12min.",
        ];
        assert_eq!(
            ask(Plan::Overtime, race, &time, 1024, false, "").unwrap().0,
            "13 minutes [#1] [#0]"
        );
        assert!(minutes("My time was 2h 61min.").is_none());
        let d = "How many days was the library open?";
        let dates = [
            "The library opened on 2024-02-28.",
            "The library closed on 2024-03-01.",
        ];
        assert_eq!(
            ask(Plan::Duration, d, &dates, 1024, false, "").unwrap().0,
            "2 days [#1] [#0]"
        );
        assert_eq!(
            ask(
                Plan::Duration,
                d,
                &dates[..1],
                1024,
                false,
                "2024-02-28 [#0]"
            )
            .unwrap()
            .1,
            0
        );
        let points = [
            "Mon solde Nova est de 72 points.",
            "Il faut 91 points pour le cadeau Nova.",
        ];
        assert_eq!(
            ask(
                Plan::Remaining,
                "Combien de points me manque-t-il pour Nova ?",
                &points,
                1024,
                false,
                ""
            )
            .unwrap()
            .0,
            "19 [#1] [#0]"
        );
    }
    #[test]
    fn old_identity_cannot_answer_a_binary_location_question() {
        let q = "Est-ce à Nice que travaille ma responsable ?";
        assert_eq!(
            ask(
                Plan::Other,
                q,
                &["Ma responsable est Anna."],
                1024,
                false,
                "Anna [#0]"
            )
            .unwrap()
            .1,
            0
        );
        assert!(ask(Plan::Other, q, &[], 1024, false, "oui [#0] [#1]").is_none());
    }
    #[test]
    fn malformed_update_never_restores_a_stale_operand() {
        let q = "How many points do I still need for Nova?";
        let notes = [
            "I have 35 points at Nova.",
            "The Nova reward requires 85 points.",
            "I now have -10 points at Nova.",
        ];
        for order in [notes, [notes[2], notes[0], notes[1]]] {
            assert_eq!(
                ask(Plan::Remaining, q, &order, 1024, false, "").unwrap().1,
                0
            );
        }
        let other = [
            "I have 35 points at Nova.",
            "The Nova reward requires 85 points.",
            "I now have -10 points at Jade.",
        ];
        assert_eq!(
            ask(Plan::Remaining, q, &other, 1024, false, "").unwrap().0,
            "50 [#1] [#0]"
        );
        let prices = [
            "I bought 4 vases.",
            "I paid $40 for the vases.",
            "I paid $-3 for the vases.",
        ];
        assert_eq!(
            ask(Plan::Unit, UNIT, &prices, 1024, false, "").unwrap().1,
            0
        );
    }
    #[test]
    fn every_operand_agrees_with_the_requested_subject() {
        assert_eq!(
            ask(
                Plan::Unit,
                "Combien ai-je payé par billet ?",
                &["J’ai acheté 4 billets.", "J’ai payé 48 € pour les billets."],
                1024,
                false,
                ""
            )
            .unwrap()
            .0,
            "12 € [#1] [#0]"
        );
        let q = "How much did I save on the red coat?";
        let notes = [
            "I paid $40 for the blue coat.",
            "The regular price of the red coat was $60.",
            "I paid $42 for the red coat.",
        ];
        assert_eq!(
            ask(Plan::Saving, q, &notes[..2], 1024, false, "")
                .unwrap()
                .1,
            0
        );
        assert_eq!(
            ask(Plan::Saving, q, &notes, 1024, false, "").unwrap().0,
            "$18 [#1] [#2]"
        );
        for (p, q, notes) in [
            (
                Plan::Sales,
                "How much have I made from selling red apples?",
                ["I sold 4 green apples.", "I sell red apples for $6 each."],
            ),
            (
                Plan::Duration,
                "How long was the north gallery open in days?",
                [
                    "The south gallery opened on 2025-01-03.",
                    "The north gallery closed on 2025-01-05.",
                ],
            ),
            (
                Plan::Overtime,
                "How many minutes did I exceed my winter race goal by?",
                [
                    "My winter race goal was 25 minutes.",
                    "I completed the summer race in 30 minutes.",
                ],
            ),
            (
                Plan::Remaining,
                "How many points do I need to earn for a red coat at Nova?",
                [
                    "I have 25 points at Nova.",
                    "The blue coat at Nova requires 120 points.",
                ],
            ),
        ] {
            assert_eq!(ask(p, q, &notes, 1024, false, "").unwrap().1, 0, "{q}");
        }
    }
    #[test]
    fn a_rate_is_not_revenue_on_reader_fallback() {
        let q = "What did I earn from selling posters?";
        assert_eq!(
            ask(
                Plan::Other,
                q,
                &["I sell posters for $2 each."],
                1024,
                false,
                "2 each [#0]"
            )
            .unwrap()
            .1,
            0
        );
    }
    #[test]
    fn learning_artifact_size_tag_and_margin() {
        let mut bytes = vec![0; SIZE];
        assert!(Planner::decode(&bytes).is_none());
        bytes[..8].copy_from_slice(&KIND);
        assert_eq!(Planner::decode(&bytes).unwrap().predict(UNIT), Plan::Other);
        assert!(Planner::decode(&bytes[..SIZE - 1]).is_none());
        bytes.push(0);
        assert!(Planner::decode(&bytes).is_none());
    }
}
