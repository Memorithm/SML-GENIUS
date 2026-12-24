//! Conservative, opt-in checks on attribution. A topic that occurs elsewhere
//! in a session is not evidence that the cited setting belongs to it.
use super::{
    memory::{Memory, Statement},
    quantity::{self, Unit},
    reason::{Answer, BUDGET},
    text::{self, Token},
};
use std::collections::{BTreeMap, BTreeSet};

/// Small, auditable set of equipment equivalences. No distributional
/// similarity threshold for transferring a setting between objects.
fn equipment(word: &str) -> Option<&'static str> {
    Some(match word {
        "refrigerator" | "fridge" | "réfrigérateur" | "frigo" => "fridge",
        "freezer" | "congélateur" => "freezer",
        "chaudière" | "boiler" => "boiler",
        "press" | "presse" => "press",
        "moteur" | "motor" | "engine" => "motor",
        "pompe" | "pump" => "pump",
        "compressor" | "compresseur" => "compressor",
        "vanne" | "valve" => "valve",
        "capteur" | "sensor" => "sensor",
        "turbine" => "turbine",
        "dryer" | "séchoir" => "dryer",
        "bike" | "bicycle" | "vélo" | "bicyclette" => "bike",
        "lift" | "elevator" | "ascenseur" => "lift",
        "radiateur" | "radiator" => "radiator",
        "générateur" | "generator" => "generator",
        _ => return None,
    })
}
fn objects(t: &[Token]) -> BTreeSet<&'static str> {
    t.iter().filter_map(|t| equipment(&t.lower)).collect()
}
// An adjacent equipment identifier, if recorded, must also agree.
// Match raw spellings here, before the learned FR/EN bridge can rewrite them.
fn identified(text: &str, obj: &BTreeSet<&str>) -> BTreeSet<String> {
    let tokens = text::tokenize(text);
    let mut ids = BTreeSet::new();
    for pair in tokens.windows(2) {
        if !equipment(&pair[0].lower).is_some_and(|o| obj.contains(o)) {
            continue;
        }
        let code = &text[pair[1].lo..pair[1].hi];
        if code.chars().any(|c| c.is_ascii_digit())
            || (code.len() <= 3 && code.chars().all(|c| c.is_ascii_uppercase()))
        {
            ids.insert(pair[1].lower.clone());
        }
    }
    ids
}
fn any(t: &[Token], words: &[&str]) -> bool {
    t.iter().any(|x| words.contains(&x.lower.as_str()))
}
fn uncertain(s: &Statement) -> bool {
    s.question
        || s.intention
        || any(
            &s.tokens,
            &[
                "if", "would", "could", "should", "will", "never", "not", "no", "didn", "wasn",
                "si", "pas", "jamais", "aucun", "devrait", "sera", "serait", "prévu", "prévue",
                "demain", "tomorrow",
            ],
        )
}
fn speaker<'m>(m: &'m Memory<'_>, id: usize) -> Option<&'m str> {
    let s = &m.statements[m.turn(id).start];
    let word = s.tokens.first()?;
    (word.capital && word.lo == 0 && s.text[word.hi..].starts_with(':'))
        .then_some(word.lower.as_str())
}
fn subject<'m>(m: &'m Memory<'_>, q: &[Token]) -> Option<&'m str> {
    // Require a genuine dialogue convention, not a single heading.
    let mut speakers = BTreeMap::new();
    for i in 0..m.statements.len() {
        if m.turn(i).start == i {
            if let Some(name) = speaker(m, i) {
                *speakers.entry(name).or_insert(0usize) += 1;
            }
        }
    }
    speakers.retain(|_, n| *n >= 2);
    if speakers.len() < 2 {
        return None;
    }
    let mut found = speakers
        .into_keys()
        .filter(|name| q.iter().any(|w| w.lower == *name));
    let name = found.next()?;
    found.next().is_none().then_some(name)
}
/// None means the question is outside this operator. A recognized but
/// incomplete interval must abstain, including on repeated cycles.
pub(super) fn lifetime(m: &Memory<'_>, q: &str, now: Option<i32>) -> Option<Option<Answer>> {
    let t = text::tokenize(q);
    let obj = objects(&t);
    let fr = text::french(q);
    if obj.len() != 1
        || !(any(
            &t,
            &["last", "lasted", "tenu", "duré", "durer", "fonctionné"],
        ) && (q.to_lowercase().contains("how long")
            || q.to_lowercase().contains("combien de temps")))
    {
        return None;
    }
    let asked = identified(q, &obj);
    let mut events = Vec::new();
    for i in 0..m.statements.len() {
        let s = &m.statements[i];
        if !s.user
            || s.day.zip(now).is_some_and(|(d, n)| d > n)
            || objects(&text::tokenize(&s.text)) != obj
            || identified(&s.text, &obj) != asked
        {
            continue;
        }
        let begin = any(
            &s.tokens,
            &[
                "installed",
                "started",
                "commissioned",
                "fitted",
                "installé",
                "installée",
                "démarré",
                "démarrée",
                "monté",
                "montée",
            ],
        ) || s.text.to_lowercase().contains("en service");
        let end = any(
            &s.tokens,
            &[
                "failed",
                "broke",
                "stopped",
                "died",
                "panne",
                "lâché",
                "cassé",
                "arrêté",
                "arrêtée",
                "cessé",
            ],
        );
        if !begin && !end {
            continue;
        }
        if begin == end || uncertain(s) {
            return Some(None);
        }
        let date = match s.mentions().as_slice() {
            [] => s.day,
            [d] if d.grain == super::calendar::Grain::Day => Some(d.day),
            _ => None,
        };
        let Some(day) = date else { return Some(None) };
        if now.is_some_and(|n| day > n) {
            return Some(None);
        }
        events.push((begin, i, day));
    }
    events.sort_by_key(|e| e.2);
    let [(true, i, a), (false, j, b)] = events[..] else {
        return Some(None);
    };
    if a >= b || m.statements[i].text.len() + m.statements[j].text.len() > BUDGET {
        return Some(None);
    }
    Some(Some(Answer {
        text: quantity::render(i64::from(b - a) * 100, Unit::Day, fr),
        evidence: vec![i, j],
        operator: "lifetime",
    }))
}
/// Return false on a subject mismatch, even on an attempted fallback.
/// Check the cited statement itself, never a different machine in its session.
pub(super) fn supported(m: &Memory<'_>, q: &str, a: Option<&Answer>) -> bool {
    let t = text::tokenize(q);
    let obj = objects(&t);
    if !obj.is_empty()
        && any(
            &t,
            &[
                "setting",
                "set",
                "threshold",
                "temperature",
                "pressure",
                "alarm",
                "limit",
                "réglage",
                "réglé",
                "réglée",
                "température",
                "pression",
                "alarme",
                "seuil",
                "consigne",
                "tarage",
                "calibrage",
                "limite",
            ],
        )
    {
        let Some(answer) = a else { return false };
        if obj.len() != 1
            || answer.evidence.is_empty()
            || !answer.evidence.iter().all(|&id| {
                let s = &m.statements[id];
                objects(&text::tokenize(&s.text)) == obj
                    && identified(&s.text, &obj) == identified(q, &obj)
                    && !uncertain(s)
            })
        {
            return false;
        }
    }
    if let Some(name) = subject(m, &t) {
        return a.is_some_and(|v| {
            !v.evidence.is_empty() && v.evidence.iter().all(|&id| speaker(m, id) == Some(name))
        });
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    fn proof(id: usize) -> Answer {
        Answer {
            text: "6".into(),
            evidence: vec![id],
            operator: "span",
        }
    }
    #[test]
    fn settings_are_bound_to_the_actual_statement() {
        for (src, ok, bad) in [
            (
                "The refrigerator temperature is 6 degrees.",
                "What is the fridge temperature?",
                "What is the freezer temperature?",
            ),
            (
                "La pression de la presse est de 6 bar.",
                "Quelle est la pression de la presse ?",
                "Quelle est la pression de la chaudière ?",
            ),
            (
                "La température du frigo est de 6 degrés.",
                "Quelle est la température du réfrigérateur ?",
                "Quelle est la température de la chaudière ?",
            ),
        ] {
            let mut m = Memory::new(None);
            m.append(1, src);
            m.append(1, "The freezer and the boiler were inspected.");
            assert!(supported(&m, ok, Some(&proof(0))));
            assert!(!supported(&m, bad, Some(&proof(0))));
            assert!(!supported(&m, bad, None));
        }
    }
    #[test]
    fn two_pumps_are_not_the_same_observation() {
        let mut m = Memory::new(None);
        m.append(1, "The pump X4 pressure is 7 bar.");
        assert!(supported(
            &m,
            "What is the pressure of the pump X4?",
            Some(&proof(0))
        ));
        assert!(!supported(
            &m,
            "What is the pressure of the pump X5?",
            Some(&proof(0))
        ));
        assert!(!supported(
            &m,
            "What is the pump pressure?",
            Some(&proof(0))
        ));
    }
    #[test]
    fn require_named_author_across_turns_and_sentences() {
        let mut m = Memory::new(None);
        for x in [
            "Ana: Hello! I own a cat.",
            "Mira: I have a dog.",
            "Ana: Yes.",
            "Mira: Good.",
        ] {
            m.append(1, x)
        }
        assert!(supported(&m, "What pet does Ana own?", Some(&proof(1))));
        assert!(!supported(&m, "What pet does Mira own?", Some(&proof(1))));
        assert!(!supported(&m, "What pet does Ana own?", None));
    }
    #[test]
    fn dated_cycle_is_unique_and_bounded() {
        for (a, b, q, days) in [
            (
                "The motor was installed.",
                "The motor failed.",
                "How long did the motor last?",
                "6 days",
            ),
            (
                "Le moteur a été installé.",
                "Le moteur est tombé en panne.",
                "Combien de temps le moteur a-t-il tenu ?",
                "6 jours",
            ),
        ] {
            let mut m = Memory::new(None);
            m.append(8, &format!("2024/02/25 user {a}"));
            m.append(9, "2024/02/26 user The boiler failed.");
            assert_eq!(lifetime(&m, q, None), Some(None));
            m.append(10, &format!("2024/03/02 user {b}"));
            let ans = lifetime(&m, q, None).unwrap().unwrap();
            assert_eq!(ans.text, days);
            assert_eq!(ans.evidence, [0, 2]);
            m.append(11, &format!("2024/04/12 user {a}"));
            assert_eq!(lifetime(&m, q, None), Some(None));
        }
    }
}
