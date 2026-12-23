//! Match an action plus its arguments, allowing inflection and a small set
//! of bilingual paraphrases. Time and role are checked separately.
use super::*;

pub(super) fn term(w: &str) -> &str {
    match w {
        "purchase" | "purchases" | "purchased" | "purchasing" | "bought" | "buying" | "buy"
        | "acheter" | "acheté" | "achat" => "buy",
        "adopt" | "adopted" | "adopting" | "adoption" | "adopté" | "adopter" => "adopt",
        "pay" | "paid" | "paying" | "payment" | "payé" | "paiement" => "pay",
        "visit" | "visits" | "visiting" | "visited" | "visité" | "visiter" | "visite" | "passé"
        | "passée" | "went" | "go" | "going" | "allé" | "allée" => "visit",
        "travel" | "traveled" | "travelled" | "traveling" | "travelling" | "trip" | "voyage"
        | "voyagé" => "trip",
        "return" | "returned" | "returning" | "retour" | "rentré" => "return",
        "begin" | "began" | "beginning" | "start" | "started" | "starting" | "commencer"
        | "commencé" | "début" | "débuté" => "start",
        "completion" | "finish" | "finished" | "finishing" | "complete" | "completed"
        | "completing" | "terminé" | "fin" | "achevé" => "finish",
        "open" | "opened" | "opening" | "ouvert" | "ouverte" | "ouverture" => "open",
        "close" | "closed" | "closing" | "fermer" | "fermé" | "fermée" | "fermeture" => "close",
        "move" | "moved" | "moving" | "déménagé" | "déménagement" => "move",
        "send" | "sent" | "sending" | "envoi" | "envoyé" => "send",
        "application" | "apply" | "applied" | "applying" | "postulé" => "apply",
        "join" | "joined" | "joining" | "rejoint" => "join",
        "attend" | "attending" | "attended" | "attendance" | "participated" | "participer"
        | "participé" | "assisté" => "attend",
        "meeting" | "meet" | "met" | "rencontré" | "rencontre" => "meet",
        "receive" | "received" | "receiving" | "reçu" | "réception" => "receive",
        "order" | "ordered" | "ordering" | "commandé" | "commande" => "order",
        "deliver" | "delivered" | "delivery" | "livré" | "livraison" => "deliver",
        "cancelled" | "canceled" | "cancellation" | "cancel" | "annulé" | "annulation" => "cancel",
        "book" | "booked" | "booking" | "reservation" | "reserved" | "réservé" | "réservation" => {
            "book"
        }
        "install" | "installed" | "installation" | "installé" => "install",
        "sign" | "signed" | "signing" | "signature" | "signé" => "sign",
        "register" | "registered" | "registration" | "inscrit" | "inscription" => "register",
        "getting" | "got" | "get" => "get",
        "taking" | "took" | "take" | "pris" | "prise" => "take",
        "saw" | "see" | "seeing" | "vu" => "see",
        "made" | "making" | "make" | "fait" => "make",
        "bake" | "baked" | "baking" => "bake",
        "watch" | "watched" | "watching" | "regardé" => "watch",
        "plant" | "planted" | "planting" | "planté" => "plant",
        "harvest" | "harvested" | "harvesting" | "récolté" => "harvest",
        "win" | "won" | "winning" | "gagné" => "win",
        "lose" | "lost" | "losing" | "perdu" => "lose",
        "leave" | "left" | "leaving" | "quit" | "quitté" => "leave",
        "run" | "ran" | "running" | "couru" => "run",
        "ride" | "rode" | "riding" => "ride",
        "give" | "gave" | "giving" | "donné" => "give",
        "sell" | "sold" | "selling" | "vendu" => "sell",
        "find" | "found" | "finding" | "trouvé" => "find",
        "break" | "broke" | "breaking" | "cassé" => "break",
        "fix" | "fixed" | "fixing" | "repair" | "repaired" | "réparation" | "réparé" => "repair",
        "arrive" | "arrived" | "arrival" | "arriving" | "arrivé" | "arrivée" => "arrive",
        "launch" | "launched" | "launching" | "lancement" | "lancé" => "launch",
        "submit" | "submitted" | "submission" | "submitting" | "déposé" => "submit",
        "fly" | "flew" | "flight" | "flying" => "fly",
        "read" | "reading" | "lu" => "read",
        "call" | "called" | "calling" | "appel" | "appelé" => "call",
        "have" | "had" | "having" => "have",
        "do" | "did" | "doing" => "do",
        "write" | "wrote" | "writing" | "écrit" => "write",
        _ => w,
    }
}

pub(super) fn action(s: &str) -> bool {
    matches!(
        s,
        "buy"
            | "adopt"
            | "pay"
            | "visit"
            | "trip"
            | "return"
            | "start"
            | "finish"
            | "open"
            | "close"
            | "move"
            | "send"
            | "apply"
            | "join"
            | "attend"
            | "meet"
            | "receive"
            | "order"
            | "deliver"
            | "cancel"
            | "book"
            | "install"
            | "sign"
            | "register"
            | "get"
            | "take"
            | "see"
            | "make"
            | "bake"
            | "watch"
            | "plant"
            | "harvest"
            | "win"
            | "lose"
            | "leave"
            | "run"
            | "ride"
            | "give"
            | "sell"
            | "find"
            | "break"
            | "repair"
            | "arrive"
            | "launch"
            | "submit"
            | "fly"
            | "read"
            | "call"
            | "have"
            | "do"
            | "write"
    )
}

fn particle(s: &str) -> bool {
    matches!(
        s,
        "the"
            | "my"
            | "i"
            | "a"
            | "an"
            | "of"
            | "to"
            | "for"
            | "on"
            | "in"
            | "at"
            | "from"
            | "when"
            | "that"
            | "day"
            | "date"
            | "time"
            | "event"
            | "first"
            | "last"
            | "most"
            | "recent"
            | "by"
            | "me"
            | "with"
            | "was"
            | "it"
            | "is"
            | "am"
            | "up"
            | "out"
            | "back"
            | "into"
            | "just"
            | "s"
            | "as"
            | "la"
            | "le"
            | "les"
            | "au"
            | "aux"
            | "en"
            | "l"
            | "un"
            | "une"
            | "mon"
            | "ma"
            | "mes"
            | "du"
            | "de"
            | "des"
            | "d"
            | "je"
            | "j"
            | "ai"
            | "suis"
            | "à"
            | "où"
            | "jour"
            | "fois"
            | "pour"
            | "première"
            | "dernière"
            | "avec"
            | "sur"
            | "est"
            | "que"
            | "qu"
    )
}

fn related(s: &str, t: &str) -> bool {
    if s == t {
        return true;
    }
    // Regular English inflection only. Never match on an arbitrary prefix.
    if s.len() < 4
        || t.len() < 4
        || s.bytes().any(|b| b.is_ascii_digit())
        || t.bytes().any(|b| b.is_ascii_digit())
    {
        return false;
    }
    let inflect = |a: &str, b: &str| {
        a.strip_prefix(b)
            .is_some_and(|tail| matches!(tail, "ed" | "ing" | "s"))
    };
    inflect(s, t) || inflect(t, s)
}

#[derive(Clone)]
pub(super) struct Key {
    pub(super) content: Vec<String>,
    personal: bool,
}
impl Key {
    pub(super) fn new(label: &str) -> Option<Self> {
        if label.len() > 165 || label.contains(['[', ']', '?', '!']) {
            return None;
        }
        let tokens = words(label).collect::<Vec<_>>();
        if tokens.iter().any(|t| {
            matches!(
                t.as_str(),
                "or" | "ou"
                    | "and"
                    | "et"
                    | "not"
                    | "pas"
                    | "jamais"
                    | "never"
                    | "would"
                    | "might"
                    | "if"
                    | "si"
                    | "instead"
                    | "tomorrow"
                    | "demain"
            )
        }) {
            return None;
        }
        let mut content = Vec::new();
        for t in &tokens {
            if particle(t) {
                continue;
            }
            let v = term(t);
            if matches!(v, "do" | "have") && content.is_empty() {
                continue;
            }
            if !content.iter().any(|u| u == v) {
                content.push(v.to_string());
            }
        }
        if content.is_empty() || content.len() > 12 || content.iter().all(|w| action(w)) {
            return None;
        }
        let personal = tokens.iter().any(|t| {
            matches!(
                t.as_str(),
                "i" | "je" | "j" | "me" | "my" | "mon" | "ma" | "mes"
            )
        }) || action(&content[0]);
        Some(Self { content, personal })
    }

    // Screen the posting keys before looking inside any date-bearing sentence.
    pub(super) fn candidate(&self, doc: &Passage) -> bool {
        self.content
            .iter()
            .all(|key| doc.terms.iter().any(|t| related(term(t), key)))
    }
    pub(super) fn matches(&self, s: &str) -> bool {
        let raw = words(s).collect::<Vec<_>>();
        let tokens = raw.iter().map(|t| term(t)).collect::<Vec<_>>();
        let mut pos = Vec::new();
        for key in &self.content {
            let Some(i) = tokens.iter().position(|t| related(t, key)) else {
                return false;
            };
            pos.push(i);
        }
        let left = *pos.iter().min().unwrap();
        let right = *pos.iter().max().unwrap();
        if right - left > 22 {
            return false;
        }
        // Avoid identifying a shorter proper name inside a longer one,
        // or confusing a series with its numbered variant.
        let original = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>();
        let capitalized = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
        if original
            .get(right + 1)
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
            || pos.iter().any(|&p| {
                p > 0
                    && capitalized(original[p])
                    && capitalized(original[p - 1])
                    && !pos.contains(&(p - 1))
                    && !particle(&raw[p - 1])
                    && !action(tokens[p - 1])
            })
        {
            return false;
        }
        let owns = |w: &str| matches!(w, "i" | "je" | "j" | "my" | "ma" | "mon" | "mes" | "me");
        if self.personal && !raw[..=right].iter().any(|w| owns(w)) {
            return false;
        }
        if action(&self.content[0]) {
            let a = pos[0];
            let before = &raw[..a];
            if let Some(start) = before.iter().rposition(|w| owns(w)) {
                if matches!(before[start].as_str(), "my" | "ma" | "mon" | "mes") && start + 1 != a {
                    return false;
                }
                if before[start + 1..].iter().any(|w| {
                    matches!(
                        w.as_str(),
                        "brother"
                            | "sister"
                            | "mother"
                            | "father"
                            | "son"
                            | "daughter"
                            | "friend"
                            | "wife"
                            | "husband"
                            | "frère"
                            | "sœur"
                            | "ami"
                            | "amie"
                            | "père"
                            | "mère"
                            | "fils"
                            | "fille"
                            | "he"
                            | "she"
                            | "they"
                            | "il"
                            | "elle"
                    ) && !self.content.contains(w)
                }) {
                    return false;
                }
            } else if self.personal && !tokens[..a].iter().any(|t| matches!(*t, "when" | "after")) {
                return false;
            }
            // An event about someone else or a second verb cannot donate its date.
            if tokens.iter().any(|w| {
                matches!(
                    *w,
                    "and" | "et" | "then" | "puis" | "but" | "mais" | "while" | "when" | "quand"
                )
            }) || tokens[a + 1..right + 1]
                .iter()
                .any(|w| matches!(*w, "he" | "she" | "they" | "il" | "elle" | "then" | "puis"))
            {
                return false;
            }
        }
        if self.content.len() == 1
            && (self.content[0].len() < 4
                || !raw.iter().any(|v| action(term(v)) || v.ends_with("ed")))
        {
            return false;
        }
        if let Some(next) = original.get(right + 1) {
            if next.chars().next().is_some_and(char::is_uppercase)
                && reason16::month(&next.to_lowercase()).is_none()
                && !matches!(next.to_lowercase().as_str(), "yesterday" | "today" | "hier")
            {
                return false;
            }
        }
        true
    }
}
