//! Reviewed bilingual groups of interchangeable actions and kinship or object
//! nouns, applied after lemmatization. They align a question with an
//! observation that uses another verb or another language. A group is a
//! retrieval hint: the operators still check values, dates and polarity.

const GROUPS: &[&str] = &[
    "buy purchase acquire order acheter achet achat commander command",
    "receive arrive deliver recevoir réception arriver livrer livr",
    "begin start commencer commenc début launch lancer lanc",
    "finish complete completion end finir terminer termin achever",
    "attend visit participate assister assist visiter visit participer",
    "sell vendre vente",
    "repair fix service réparer répar",
    "lose perdre misplace",
    "send ship envoyer envoy envoi expédier",
    "submit submission déposer dépos dépôt soumettre",
    "plant sow",
    "receive gift offrir",
    "house home apartment flat maison appartement",
    "movie film",
    "bike bicycle vélo",
    "car automobile voiture",
    "physician doctor médecin docteur",
    "shop store boutique magasin",
    "trip travel journey voyage vacation",
    "meal dinner lunch repas",
    "job occupation position role poste emploi",
    "cost price prix fare",
    "photo picture photograph",
    "letter lettre",
    "parcel package colis paquet",
    "contract contrat agreement",
    "lease bail",
    "invoice facture bill",
    "book livre",
    "mother mom mum mère",
    "father dad père",
    "brother frère",
    "sister sœur",
    "friend ami amie",
    "coworker colleague collègue",
    "malfunction break breakdown fail panne",
    "teacher instructor professeur",
    "expensive pricey cher",
    "sign signer signature",
    "open ouvrir ouverture opening",
    "close fermer ferm fermeture closing",
    "adopt adopter adoption",
    "harvest récolter récolt",
    "learn apprendre",
    "speak parler parl talk",
    "dog chien",
    "cat chat",
    "school école",
    "wedding mariage",
    "birthday anniversaire",
];

/// A verb and its particle act as one verb: "hand in" is to submit.
const PHRASAL: &[(&str, &str, &str)] = &[
    ("give", "back", "return"),
    ("bring", "back", "return"),
    ("send", "back", "return"),
    ("go", "back", "return"),
    ("come", "back", "return"),
    ("hand", "in", "submit"),
    ("turn", "in", "submit"),
    ("take", "off", "remove"),
    ("take", "apart", "dismantle"),
    ("put", "off", "postpone"),
    ("call", "off", "cancel"),
    ("pick", "up", "collect"),
    ("set", "up", "install"),
    ("throw", "away", "discard"),
    ("throw", "out", "discard"),
    ("fill", "in", "complete"),
    ("fill", "out", "complete"),
    ("carry", "out", "perform"),
    ("find", "out", "discover"),
    ("sign", "up", "register"),
    ("drop", "off", "deliver"),
    ("pay", "back", "repay"),
    ("break", "down", "fail"),
    ("shut", "down", "close"),
    ("start", "up", "start"),
    ("finish", "up", "finish"),
    ("wrap", "up", "finish"),
];
/// Give phrasal verbs their single meaning. The particle follows the verb, or
/// a short object: "handed it in", "gave the keys back".
pub fn phrasal(t: &mut [super::text::Token]) {
    for i in 0..t.len() {
        for &(verb, end, one) in PHRASAL {
            if t[i].lemma != verb {
                continue;
            }
            let near = t.iter().skip(i + 1).take(3).position(|w| w.lower == end);
            if near.is_none() {
                continue;
            }
            // "go in the back", "came with his back".
            let own = near.and_then(|k| t.get(i + k));
            if near != Some(0)
                && own.is_some_and(|w| matches!(w.lower.as_str(), "the" | "his" | "her" | "my"))
            {
                continue;
            }
            t[i].lemma = super::text::lemma(one);
            if super::text::stop(&t[i].lower) {
                t[i].lower = one.to_owned();
            }
            break;
        }
    }
}

fn table() -> &'static std::collections::BTreeMap<String, String> {
    static T: std::sync::LazyLock<std::collections::BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            let mut m = std::collections::BTreeMap::new();
            for g in GROUPS {
                let head = super::text::lemma(g.split(' ').next().unwrap_or(g));
                for w in g.split(' ') {
                    m.entry(super::text::lemma(w))
                        .or_insert_with(|| head.clone());
                }
            }
            m
        });
    &T
}
pub fn concept(lemma: &str) -> &str {
    table().get(lemma).map_or(lemma, String::as_str)
}
/// Words that shape a question but do not name what is requested.
pub fn empty(lemma: &str) -> bool {
    matches!(
        lemma,
        "event"
            | "moment"
            | "obtien"
            | "obtient"
            | "obtenir"
            | "happen"
            | "narrator"
            | "mention"
            | "remind"
            | "remember"
            | "previous"
            | "conversation"
            | "chat"
            | "discuss"
            | "tell"
            | "many"
            | "include"
            | "currently"
            | "order"
            | "earli"
            | "amount"
            | "spend"
            | "spent"
            | "different"
            | "typ"
            | "type"
            | "kind"
            | "name"
            | "initial"
            | "initially"
            | "usually"
            | "new"
            | "own"
            | "pass"
            | "écoul"
            | "elapse"
            | "go"
            | "make"
            | "us"
            | "use"
            | "wonder"
            | "recall"
            | "confirm"
            | "provid"
            | "follow"
            | "check"
            | "try"
            | "refer"
            | "suggest"
            | "recommend"
            | "say"
            | "want"
            | "need"
            | "rappell"
            | "look"
            | "remain"
            | "current"
            | "actuel"
            | "actuellement"
            | "désormais"
            | "maintenant"
            | "habituellement"
    )
}

#[cfg(test)]
mod tests {
    use super::super::text::lemma;
    use super::*;
    #[test]
    fn languages_and_forms_share_a_concept() {
        for (a, b) in [
            ("purchased", "bought"),
            ("envoyé", "sent"),
            ("reçu", "received"),
            ("signature", "signed"),
            ("colis", "package"),
        ] {
            assert_eq!(concept(&lemma(a)), concept(&lemma(b)), "{a} {b}");
        }
        assert_ne!(concept(&lemma("sold")), concept(&lemma("bought")));
    }
}
