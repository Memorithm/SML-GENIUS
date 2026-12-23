// Join only grounded propositions; group them by role instead of combining
// two reports as opaque strings. A missing counterpart is never inferred.
use super::{has, norm};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Plan<'a> {
    pub name: String,
    pub claims: Vec<(&'a str, String)>,
    pub spent: usize,
}
impl Plan<'_> {
    pub fn single(self) -> (String, usize) {
        (
            self.claims
                .into_iter()
                .map(|(_, text)| text)
                .collect::<Vec<_>>()
                .join(" "),
            self.spent,
        )
    }
}
pub(super) fn join(a: Plan<'_>, b: Plan<'_>, cap: usize) -> Option<(String, usize)> {
    let spent = a.spent.checked_add(b.spent)?;
    if spent > cap || norm(&a.name) == norm(&b.name) || a.claims.len() != b.claims.len() {
        return None;
    }
    let mut right = b.claims.into_iter().collect::<BTreeMap<_, _>>();
    let mut used = BTreeSet::new();
    let mut out = vec![];
    for (role, left) in a.claims {
        let other = right.remove(role)?;
        for (text, subject, foreign) in [(&left, &a.name, &b.name), (&other, &b.name, &a.name)] {
            let low = norm(text);
            if !has(&low, &[&subject.to_lowercase()]) || has(&low, &[&foreign.to_lowercase()]) {
                return None;
            }
            let (_, source) = text.rsplit_once(" [#")?;
            let id = source.strip_suffix(']')?.parse::<u64>().ok()?;
            if !used.insert(id) {
                return None;
            }
        }
        out.push(left);
        out.push(other);
    }
    if out.len() < 4 || !right.is_empty() {
        return None;
    }
    Some((out.join(" "), spent))
}
// Terms that invalidate an assertion before either an exact or a learned
// extraction path gets a chance to treat it as a new value.
pub(super) fn uncertain(text: &str, lang: &str, role: &str) -> bool {
    let s = norm(text);
    (lang == "en"
        && (has(&s, &["former", "don", "won"]) || (role != "block" && has(&s, &["delayed"]))))
        || has(
            &s,
            &[
                "remplacé",
                "remplacée",
                "remplace",
                "annule",
                "annulée",
                "retiré",
                "incertaine",
                "faux",
                "fausse",
                "dément",
                "abandonné",
                "abandonnée",
                "ancien",
                "ancienne",
                "démissionné",
                "quitte",
                "retirée",
                "révoqué",
                "renonce",
                "caduque",
                "rumeur",
                "semble",
                "aurait",
                "pourrait",
                "correction",
                "rectificatif",
                "erroné",
                "ignore",
                "oublie",
                "renoncé",
                "denied",
                "unknown",
                "possibly",
                "tentative",
                "apparently",
                "reportedly",
                "allegedly",
                "revoked",
                "canceled",
                "cancelled",
                "replaced",
                "retracted",
                "withdrawn",
                "rumor",
                "rumour",
                "resigned",
                "quit",
                "obsolete",
                "changed",
                "revised",
                "instead",
                "longer",
                "uncertain",
                "false",
                "never",
                "isn",
                "wasn",
                "doesn",
                "didn",
                "cannot",
                "couldn",
                "shouldn",
                "without",
            ],
        )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn example<'a>(who: &str, first: u64) -> Plan<'a> {
        Plan {
            name: who.into(),
            claims: vec![
                ("goal", format!("{who} vise à protéger la mer. [#{first}]")),
                ("lead", format!("Lou pilote {who}. [#{}]", first + 1)),
            ],
            spent: 128,
        }
    }
    #[test]
    fn delays_are_evidence_for_blocks_and_uncertainty_for_dates() {
        assert!(uncertain("The release is delayed.", "en", "date"));
        assert!(!uncertain(
            "The cause is a delayed shipment.",
            "en",
            "block"
        ));
        assert!(!uncertain(
            "Le projet vise à former six adultes.",
            "fr",
            "goal"
        ));
    }
    #[test]
    fn joins_by_role_with_one_budget() {
        let mut right = example("Deneb", 2);
        right.claims.reverse();
        let (text, n) = join(example("Vega", 0), right, 256).unwrap();
        assert_eq!(n, 256);
        let ordered = text
            .split(" [#")
            .skip(1)
            .map(|p| p.as_bytes()[0])
            .collect::<Vec<_>>();
        assert_eq!(ordered, b"0213");
        assert!(join(example("Vega", 0), example("Deneb", 2), 255).is_none());
    }
    #[test]
    fn no_join_when_subject_witness_or_role_is_ambiguous() {
        assert!(join(example("Vega", 0), example("Vega", 2), 512).is_none());
        assert!(join(example("Vega", 0), example("Deneb", 1), 512).is_none());
        let mut b = example("Deneb", 2);
        b.claims[1].0 = "date";
        assert!(join(example("Vega", 0), b, 512).is_none());
        assert!(uncertain("The lead has resigned.", "en", "lead"));
        assert!(uncertain("La date est caduque.", "fr", "date"));
    }
}
