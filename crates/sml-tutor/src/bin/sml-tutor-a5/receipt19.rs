//! Optional A19 receipt reconciliation. A list can corroborate an independent
//! observation, never create one. Only an explicit, matching revision can
//! replace it. Keep the original passage IDs and costs throughout.
use super::*;

type Terms = BTreeSet<String>;

pub(super) fn canonical(terms: Terms) -> Terms {
    terms
        .into_iter()
        .map(|w| {
            // The common noun stemmer already removed the final 's'.
            match w.as_str() {
                "scarve" => "scarf".to_owned(),
                "shelve" => "shelf".to_owned(),
                "knive" => "knife".to_owned(),
                "loave" => "loaf".to_owned(),
                _ if w.ends_with("eaux") || matches!(w.as_str(), "jeux" | "cheveux" | "feux") => {
                    w[..w.len() - 1].to_owned()
                }
                _ => w,
            }
        })
        .collect()
}

fn label(s: &str, aliases: bool) -> Option<Terms> {
    let noun = s.trim();
    if noun.is_empty() || noun.split_whitespace().count() > 14
        || !noun.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '\'' | '-'))
        || words_in(&norm(noun), "or ou and et per each chaque par unitaire instead sans plus less except excepté hors discount total refund tax paid spent cost acheté payé environ approximately instead another additional extra other autre")
    {
        return None;
    }
    let mut t = subjects(noun);
    t.retain(|w| !words_in(w, "some the my our les des nos"));
    if aliases {
        t = canonical(t)
    }
    (!t.is_empty()).then_some(t)
}

fn amount(text: &str) -> Option<Value> {
    let s = text.trim();
    if s.matches(['€', '$', '£']).count() != 1
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '€' | '$' | '£' | '.' | ',' | ' '))
    {
        return None;
    }
    let n = s.trim_matches(['€', '$', '£']).trim();
    if !n.starts_with(|c: char| c.is_ascii_digit()) || !n.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (price, unit) = compose::value(s)?;
    let c = unit.chars().next()?;
    (price > 0 && matches!(c, '€' | '$' | '£')).then_some(Value(price, Unit::Currency(c)))
}

fn price_item(s: &str, aliases: bool) -> Option<(Value, Terms)> {
    let (prefix, rest) = [" for ", " on ", " pour "]
        .iter()
        .filter_map(|sep| s.split_once(sep))
        .min_by_key(|(prefix, _)| prefix.len())?;
    let part = [
        " for my ",
        " for our ",
        " pour mes ",
        " pour mon ",
        " pour ma ",
    ]
    .iter()
    .filter_map(|sep| rest.split_once(sep))
    .min_by_key(|(item, _)| item.len());
    let item = if let Some((noun, beneficiary)) = part {
        // A trailing beneficiary can qualify a gift. Never discard an amount,
        // a negation, or a further predicate in that tail.
        if beneficiary.is_empty()
            || beneficiary.split_whitespace().count() > 5
            || !beneficiary
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, ' ' | '\'' | '-'))
            || uncertain(beneficiary)
            || words_in(&norm(beneficiary), PURCHASE)
        {
            return None;
        }
        noun
    } else {
        rest
    };
    Some((amount(prefix)?, label(item, aliases)?))
}

fn headed(s: &str) -> Option<&str> {
    ["i paid ", "i spent ", "j'ai payé ", "j'ai dépensé "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
}

// Bounded, explicit amount-item pairs only. Do not divide a basket total,
// turn a rate into a purchase, or let two fragments jointly identify an item.
fn recap(s: &str, target: &Terms, aliases: bool) -> Option<Value> {
    let s = ["okay, ", "ok, ", "alors, "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    let s = s.strip_prefix("so ").unwrap_or(s);
    let entries = headed(s)
        .or_else(|| {
            [
                "my receipt shows ",
                "my expenses were ",
                "mon ticket indique ",
                "mon reçu indique ",
            ]
            .iter()
            .find_map(|prefix| s.strip_prefix(prefix))
        })?
        .replace(", and ", ", ")
        .replace(", et ", ", ")
        .replace(" and ", ", ")
        .replace(" et ", ", ");
    let mut found = None;
    let mut count = 0;
    for entry in entries.split(", ") {
        count += 1;
        if count > 8 || entry.trim().is_empty() {
            return None;
        }
        let (price, items) = price_item(entry, aliases)?;
        if target.is_subset(&items) {
            if &items != target || found.replace(price).is_some() {
                return None;
            }
        } else if !target.is_disjoint(&items) {
            return None;
        }
    }
    if count < 2 {
        return None;
    }
    found
}

fn count_token(token: &str) -> Option<Value> {
    if token.is_empty() || !token.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(Value(single_number(token)?, Unit::Number))
}

// Treat an amendment as a directed edge from an attested old value to the
// new one. An unparseable amendment invalidates the answer.
fn revision(s: &str, target: &Terms) -> Option<(usize, Value, Value)> {
    let (prefix, body) = s.split_once(':')?;
    if !matches!(prefix.trim(), "correction" | "rectification") {
        return None;
    }
    let (new, old) = body
        .trim()
        .split_once(" instead of ")
        .or_else(|| body.trim().split_once(" au lieu de "))?;
    if uncertain(new) || words_in(&norm(new), "approximately about around roughly environ almost possible ni versus per each chaque par unitaire")
        || [" for my "," for our "," pour mes "," pour mon "," pour ma "].iter().any(|t|new.contains(t)) {
        return None;
    }
    if let Some(price) = headed(new) {
        let (current, item) = price_item(price, true)?;
        let prior = amount(old)?;
        if &item == target && prior.1 == current.1 && current != prior {
            return Some((0, prior, current));
        }
        return None;
    }
    let count = ["i bought ", "i purchased ", "j'ai acheté "]
        .iter()
        .find_map(|p| new.strip_prefix(p))?;
    let (current, item) = count.split_once(' ')?;
    let (current, prior) = (count_token(current)?, count_token(old)?);
    (label(item, true)? == *target && current != prior).then_some((1, prior, current))
}

#[derive(Default)]
pub(super) struct Ledger<'a> {
    values: [Option<(Line<'a>, Value)>; 2],
    // A recap may precede the matching receipt, in which case that receipt
    // must still be observed before any amendment or final answer.
    pending: Option<Value>,
    // Retain order even when a duplicate was not chosen for citation.
    latest: Option<(u64, Option<i64>)>,
}

impl<'a> Ledger<'a> {
    pub(super) fn observe(
        &mut self,
        line: Line<'a>,
        q: &str,
        target: &Terms,
        mode: Mode,
        tagged: bool,
    ) -> Option<()> {
        let s = line.text.to_lowercase().replace('’', "'");
        let s = s.trim().trim_end_matches(['.', '!']).trim();
        let aliases = mode != Mode::A19Recap;
        // A named correction is a barrier even when this particular
        // sentence has no purchase verb or number. Never reconnect an
        // unscoped amount from the next sentence to an earlier purchase.
        let amend = words_in(q, "correction rectification");
        const REVOKE: &str = "corrected correcting incorrect wrong mistaken mistake amend amended
            rectify rectified revise revised revision update updated changed replaced replace actual
            cancelled canceled refund refunded withdraw withdrawn retract retracted disregard
            retourne retourné retournée annule annulé annulée erreur erroné erronée corrige corrigé
            corrigée rectifie rectifié rectifiée rectifier révise révisé révisée retire retiré
            remplace remplacé remplacée remboursé remboursée désormais réalité change changé changée
            nouveau nouvelle modifie modifié modifiée";
        let currencies = s.matches(['€', '$', '£']).count();
        if !amend
            && !asserts_operand(Plan::Unit, q)
            && !words_in(q, "déboursé")
            && currencies == 0
            && !words_in(q, "usd eur euros dollars pounds")
            && !words_in(q, REVOKE)
        {
            return Some(());
        }
        if let Some((id, date)) = self.latest {
            if amend && (id >= line.id || tagged && date? >= line.date?) {
                return None;
            }
            if tagged && date? > line.date? {
                return None;
            }
        }
        self.latest = Some((line.id, line.date));
        if amend {
            if mode != Mode::A19 {
                return None;
            }
            let (index, prior, current) = revision(s, target)?;
            let (_, observed) = self.values[index]?;
            if observed != prior {
                return None;
            }
            self.values[index] = Some((line, current));
            return Some(());
        }
        // A distribution after an explicit count ("one for each guest")
        // does not turn the count into a rate. Price lines stay strict.
        let distribution = [", one for each ", ", un pour chaque ", ", une pour chaque "]
            .iter()
            .find_map(|sep| s.split_once(sep));
        let rate_context = if currencies == 0 {
            if let Some((description, recipient)) = distribution {
                if recipient.is_empty()
                    || recipient.split_whitespace().count() > 5
                    || !recipient.chars().all(|c| c.is_alphabetic() || c == ' ')
                    || words_in(recipient, PURCHASE)
                {
                    return None;
                }
                norm(description)
            } else {
                q.to_owned()
            }
        } else {
            q.to_owned()
        };
        if words_in(q,REVOKE) || uncertain(line.text)
            || words_in(q,"approximately about around roughly environ almost possible ni versus instead")
            || words_in(&rate_context,"per each chaque par unitaire")
            || group(q)!=Unit::Number
            || words_in(q,"pack packs pair pairs carton cartons box boxes batch batches bundles bundle paquet paquets lots lot boîtes boîte paires paire") {
            return None;
        }
        if currencies > 1 {
            let item = recap(s, target, aliases)?;
            if self.values[0].is_some_and(|(_, v)| v != item)
                || self.pending.is_some_and(|v| v != item)
            {
                return None;
            }
            if self.values[0].is_none() {
                self.pending = Some(item)
            }
            return Some(());
        }
        let (idx, value, _) = if s.starts_with("j'ai déboursé ") {
            (0, money(s)?, Unit::Number)
        } else {
            role(Plan::Unit, line)?
        };
        if idx == 0 {
            if self.pending.take().is_some_and(|v| v != value) {
                return None;
            }
            let actor = [
                "i paid ",
                "i spent ",
                "i once spent ",
                "j'ai payé ",
                "j'ai dépensé ",
                "j'ai déboursé ",
            ]
            .iter()
            .filter_map(|prefix| {
                s.strip_prefix(prefix)
                    .or_else(|| s.split_once(&format!(" {prefix}")).map(|(_, tail)| tail))
            })
            .next()?;
            let simple = actor.split_once(", ").map_or(actor, |(v, _)| v);
            let (quoted, items) = price_item(simple, aliases)?;
            if items != *target || quoted != value {
                return None;
            }
        } else {
            if s.contains(['$', '€', '£']) || words_in(q, "usd eur euros dollars pounds") {
                return None;
            }
            let (count, rest) = [
                "i bought ",
                "i purchased ",
                "i ordered ",
                "j'ai acheté ",
                "j'ai commandé ",
            ]
            .iter()
            .filter_map(|prefix| {
                s.strip_prefix(prefix)
                    .or_else(|| s.split_once(&format!(" {prefix}")).map(|(_, tail)| tail))
            })
            .next()?
            .split_once(' ')?;
            // The sentence-wide number may describe an attribute after the
            // object. Require the same quantity directly after the verb.
            if count_token(count)? != value {
                return None;
            }
            let item = if distribution.is_some() {
                rest.split_once(", ")?.0
            } else {
                rest
            };
            let item = item.split_once(" with ").map_or(item, |(v, _)| v);
            if label(item, aliases)? != *target {
                return None;
            }
        }
        if let Some((_, previous)) = self.values[idx] {
            if previous != value {
                return None;
            }
        } else {
            self.values[idx] = Some((line, value));
        }
        Some(())
    }
    pub(super) fn answer(self, cap: usize, fr: bool) -> Option<Answer17> {
        let [(price, x), (count, y)] = [self.values[0]?, self.values[1]?];
        if self.pending.is_some() || !matches!(x.1, Unit::Currency(_)) {
            return None;
        }
        proof(compute(Plan::Unit, x, y, fr)?, price, count, cap)
    }
}
#[cfg(test)]
mod tests {
    use super::super::super::super::plan18::{DIM, N};
    use super::super::super::tests::{fixture, idf};
    use super::*;

    const Q: &str = "How much did I pay per vase?";
    const A: &str = "I paid $40 for the vases.";
    const B: &str = "I bought 4 vases.";
    const LIST_OK: &str = "I paid $40 for the vases and $22 for the books.";
    const REV: &str = "Correction: I paid $48 for the vases instead of $40.";

    fn run(mode: Mode, q: &str, items: &[&str], cap: usize) -> Answer17 {
        let mut x = Index::default();
        for row in items {
            x.restore(frame(row, "OK", false)).unwrap()
        }
        let mut planner = Planner(vec![[0; N]; DIM]);
        planner.0[0][Plan::Unit as usize] = 32;
        Lookup::new(&x, q, &[], &fixture(0), &idf())
            .quantity(&planner, cap, language(q), mode, "$40 [#0]")
            .unwrap()
    }
    fn check(q: &str, items: &[&str]) -> String {
        run(Mode::A19, q, items, 1024).0
    }

    #[test]
    fn one_original_price_is_required_and_order_of_a_recap_does_not_change_it() {
        assert_eq!(run(Mode::A18, Q, &[A, B, LIST_OK], 1024).1, 0);
        for mode in [Mode::A19Recap, Mode::A19Forms, Mode::A19] {
            for (notes, expected) in [
                ([A, B, LIST_OK], "$10 [#0] [#1]"),
                ([B, LIST_OK, A], "$10 [#2] [#0]"),
                ([LIST_OK, A, B], "$10 [#1] [#2]"),
            ] {
                assert_eq!(run(mode, Q, &notes, 1024).0, expected);
            }
            for notes in [[A, LIST_OK], [B, LIST_OK], [LIST_OK, B]] {
                assert_eq!(run(mode, Q, &notes, 1024).1, 0);
            }
        }
    }

    #[test]
    fn itemized_amounts_must_agree_in_cents_currency_and_scope() {
        for claim in [
            "I paid $48 for the vases and $22 for the books.",
            "I paid £40 for the vases and $22 for the books.",
            "I paid $40 for the vases and $40 for the vases.",
            "I paid $40 for the vases and the frames and $22 for the books.",
            "I paid $40 for the vases and $20 for the red vases.",
            "I paid $40 per vase and $22 for books.",
            "I paid $40 for the vases and €-5 for books.",
            "I paid $40 for the vases and maybe $9 for books.",
            "I did not pay $40 for the vases and I spent $15 on books.",
            "I paid $40 for the vases and Zoe paid $15 for the books.",
            "Correction: I paid $40 for the vases and $23 for books.",
        ] {
            for notes in [[A, B, claim], [claim, B, A]] {
                assert_eq!(run(Mode::A19, Q, &notes, 1024).1, 0, "{claim}");
            }
        }
        let notes = [
            "I paid $10.50 for the vases.",
            "I bought 3 vases.",
            "I spent $9 on pens, $10.50 on the vases, and $72 on a chair.",
        ];
        assert_eq!(check(Q, &notes), "$3.50 [#0] [#1]");
    }

    #[test]
    fn french_decimal_and_inflection_controls_do_not_modify_the_classifier() {
        let q = "Combien ai-je payé par panneau ?";
        let notes = [
            "J’ai payé 42,75 € pour les panneaux.",
            "J’ai acheté 3 panneaux.",
            "J’ai payé 7,25 € pour les livres et 42,75 € pour les panneaux.",
        ];
        assert_eq!(run(Mode::A19Recap, q, &notes, 1024).1, 0);
        assert_eq!(run(Mode::A19Forms, q, &notes, 1024).0, "14,25 € [#0] [#1]");
        assert_eq!(
            check(
                "How much did I pay per scarf?",
                &["I paid £64 for the scarves.", "I ordered 4 scarves."]
            ),
            "£16 [#0] [#1]"
        );
        assert_eq!(
            check(
                "How much did I pay per blue scarf?",
                &[
                    "I paid £64 for the red scarves.",
                    "I ordered 4 blue scarves."
                ]
            ),
            "I don't know."
        );
    }

    #[test]
    fn a_revision_must_name_the_previous_value_and_the_same_object() {
        let q = "Combien ai-je payé par affiche ?";
        let notes = [
            "J’ai acheté 6 affiches.",
            "J’ai payé 42 € pour les affiches.",
            "Rectification : j’ai payé 51 € pour les affiches au lieu de 42 €.",
        ];
        assert_eq!(check(q, &notes), "8,50 € [#2] [#0]");
        assert_eq!(run(Mode::A19Forms, Q, &[A, B, REV], 1024).1, 0);
        assert_eq!(check(Q, &[A, B, REV]), "$12 [#2] [#1]");
        assert_eq!(
            check(
                Q,
                &[A, B, REV, "Correction: I bought 6 vases instead of 4."]
            ),
            "$8 [#2] [#3]"
        );
        assert_eq!(
            check(
                Q,
                &[
                    A,
                    B,
                    "Correction: I paid $91 for the chairs instead of $75."
                ]
            ),
            "$10 [#0] [#1]"
        );
        for notes in [
            [REV, A, B],
            [B, REV, A],
            [A, B, "I paid $48 for the vases."],
            [A, B, "Correction: I paid $48 for the vases instead of $20."],
            [A, B, "Correction: I paid £48 for the vases instead of $40."],
            [
                A,
                B,
                "Correction: I paid $48 for the vases instead of $40 per item.",
            ],
            [
                A,
                B,
                "Correction: I paid $48 for the vases instead of $40 yesterday.",
            ],
            [
                A,
                B,
                "Correction: I paid $48 for the vases instead of $40. I paid $9 for the vases.",
            ],
            [A, B, "Correction: I bought 0 vases instead of 4."],
            [
                A,
                B,
                "Correction: the amount I paid for the vases is wrong.",
            ],
        ] {
            assert_eq!(run(Mode::A19, Q, &notes, 1024).1, 0, "{notes:?}");
        }
        assert_eq!(run(Mode::A19, Q, &[B, REV], 1024).1, 0);
        assert_eq!(run(Mode::A19, Q, &[A, B, REV, LIST_OK], 1024).1, 0);
    }

    #[test]
    fn no_replacement_from_an_assistant_or_from_an_older_day() {
        let price = "2026/04/12 (Sun) 12:00 user I paid $40 for the vases.";
        let count = "2026/04/12 (Sun) 12:10 user I bought 4 vases.";
        let older =
            "2026/04/10 (Fri) 11:00 user Correction: I paid $48 for the vases instead of $40.";
        let later =
            "2026/04/13 (Mon) 11:00 user Correction: I paid $48 for the vases instead of $40.";
        let assistant =
            "2026/04/13 (Mon) 11:00 assistant Correction: I paid $48 for the vases instead of $40.";
        assert_eq!(check(Q, &[price, count, older]), "I don't know.");
        assert_eq!(check(Q, &[price, count, later]), "$12 [#2] [#1]");
        assert_eq!(check(Q, &[price, count, assistant]), "$10 [#0] [#1]");
    }

    #[test]
    fn ambiguous_revisions_cannot_replace_or_reuse_a_price() {
        for update in [
            "The actual total for the vases is $47.",
            "Updated price for the vases: unknown.",
            "Correction: I paid $48 for the vases for my shop instead of $40.",
            "Correction: I paid $48 for the vases instead of $-40.",
            "Correction: I paid $48 for the vases instead of $40.00. Correction: I paid $38 for the vases instead of $48.",
        ]{
            assert_eq!(run(Mode::A19,Q,&[A,B,update],1024).1,0,"{update}");
        }
        let notes = [
            "2026/01/03 (Sat) 10:00 user I paid $40 for the vases.",
            "2026/01/03 (Sat) 10:05 user I bought 4 vases.",
            "2026/01/06 (Tue) 10:00 user I paid $40 for the vases.",
            "2026/01/05 (Mon) 10:00 user Correction: I paid $48 for the vases instead of $40.",
        ];
        assert_eq!(run(Mode::A19, Q, &notes, 1024).1, 0);
    }

    #[test]
    fn a_number_in_a_description_is_not_the_purchased_count() {
        for mode in [Mode::A19Recap, Mode::A19Forms, Mode::A19] {
            for n in [
                "I bought the vases with 4 handles.",
                "I ordered some vases with 4 decorations.",
                "I purchased my vases with 4 friends.",
                "I bought vases with 4 handles.",
                "I bought 4 vases with 2 handles.",
                "I bought 4, vases with handles.",
                "I bought 4.5 vases with handles.",
            ] {
                assert_eq!(run(mode, Q, &[A, n], 1024).1, 0, "{n}");
            }
            for n in ["I bought 4 vases with handles.", "I ordered 4 vases."] {
                assert_eq!(run(mode, Q, &[A, n], 1024).0, "$10 [#0] [#1]", "{n}");
            }
            let question = "Combien ai-je payé par vase ?";
            let paid = "J’ai payé 40 € pour les vases.";
            let details = "J’ai acheté les vases avec 4 anses.";
            assert_eq!(run(mode, question, &[paid, details], 1024).1, 0);
            let qty = "J’ai acheté 4 vases.";
            assert_eq!(run(mode, question, &[paid, qty], 1024).0, "10 € [#0] [#1]");
        }
    }

    #[test]
    fn allocation_qualifies_a_count_but_cannot_discount_a_rate() {
        for n in [
            "I bought 4 vases, one for each visitor.",
            "I bought 4 vases with handles, one for each guest.",
        ] {
            assert_eq!(check(Q, &[n, A, LIST_OK]), "$10 [#1] [#0]");
        }
        for n in [
            "I bought 4 vases per shelf.",
            "I bought 4 vases, one for each group of 5.",
            "I bought 4 vases, one for each guest at $5.",
        ] {
            assert_eq!(run(Mode::A19, Q, &[A, n], 1024).1, 0, "{n}");
        }
        assert_eq!(
            run(
                Mode::A19,
                Q,
                &[B, "I paid $40 for the vases, one for each student."],
                1024
            )
            .1,
            0
        );
    }

    #[test]
    fn amounts_on_a_receipt_without_a_purchase_verb_cannot_bypass_consistency() {
        let ok = "My receipt shows $40 for vases and $22 for books.";
        assert_eq!(check(Q, &[A, B, ok]), "$10 [#0] [#1]");
        assert_eq!(run(Mode::A19, Q, &[B, ok], 1024).1, 0);
        for claim in [
            "My receipt shows $35 for vases and $22 for books.",
            "My receipt shows $58 for the vases.",
            "The vases now total 75 dollars.",
        ] {
            assert_eq!(run(Mode::A19, Q, &[A, B, claim], 1024).1, 0, "{claim}");
        }
    }

    #[test]
    fn a_named_retraction_without_a_number_invalidates_the_prior_purchase() {
        for signal in [
            "I revise the amount for the vases. I paid $60 in total.",
            "I retract my statement about the vases.",
            "The number of vases changed.",
        ] {
            assert_eq!(run(Mode::A19, Q, &[A, B, signal], 1024).1, 0, "{signal}");
        }
        let q = "Combien ai-je payé par carnet ?";
        let price = "J’ai payé 42 € pour les carnets.";
        let count = "J’ai acheté 6 carnets.";
        let update = "Pour les carnets, je rectifie le prix d’achat. J’ai payé 36 € en tout.";
        assert_eq!(run(Mode::A19, q, &[price, count, update], 1024).1, 0);
        assert_eq!(
            check(q, &[price, count, "Je rectifie le prix des lampes."]),
            "7 € [#0] [#1]"
        );
    }

    #[test]
    fn same_passage_and_excess_cost_do_not_establish_a_pair() {
        let combined = "I paid $40 for the vases. I bought 4 vases.";
        assert_eq!(run(Mode::A19, Q, &[combined, LIST_OK], 1024).1, 0);
        let ok = run(Mode::A19, Q, &[A, B, REV], 1024);
        assert!(ok.1 > 0);
        assert_eq!(run(Mode::A19, Q, &[A, B, REV], ok.1), ok);
        assert_eq!(run(Mode::A19, Q, &[A, B, REV], ok.1 - 1).1, 0);
    }
}
