//! Tokens with source offsets, sentence bounds and a small bilingual lemmatizer.
//! Nothing here knows a corpus, a question identifier or an expected answer.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub lo: usize,
    pub hi: usize,
    pub lower: String,
    pub lemma: String,
    /// Initial capital or any digit/upper mix. A cue for names, never a proof.
    pub capital: bool,
}

/// Alphanumeric runs. Digits keep an inner `,`, `.` or `:` so that `1,200`,
/// `3.5` and `10:30` remain single observations.
pub fn tokenize(s: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() {
            let c = chars[i].1;
            let joins = matches!(c, ',' | '.' | ':')
                && i > start
                && chars[i - 1].1.is_ascii_digit()
                && chars.get(i + 1).is_some_and(|n| n.1.is_ascii_digit());
            if !c.is_alphanumeric() && !joins {
                break;
            }
            i += 1;
        }
        let lo = chars[start].0;
        let hi = chars.get(i).map_or(s.len(), |v| v.0);
        let raw = &s[lo..hi];
        let lower = raw.to_lowercase();
        out.push(Token {
            lo,
            hi,
            lemma: lemma(&lower),
            lower,
            capital: raw.chars().next().is_some_and(char::is_uppercase),
        });
    }
    out
}

/// Group digits only across a single thousands space. Source offsets
/// remain in the original UTF-8 sentence, including all separators.
pub(super) fn digit_group_end(t: &[Token], i: usize, s: &str) -> usize {
    let digits = |v: &Token| v.lower.bytes().all(|b| b.is_ascii_digit());
    let mut end = i + 1;
    if digits(&t[i]) {
        while let Some(next) = t.get(end) {
            let head = next.lower.split([',', '.']).next().unwrap_or_default();
            if head.len() != 3
                || !head.bytes().all(|b| b.is_ascii_digit())
                || !matches!(
                    &s[t[end - 1].hi..next.lo],
                    " " | "\u{a0}" | "\u{202f}" | "\u{2009}"
                )
            {
                break;
            }
            end += 1;
            if !digits(next) {
                break;
            }
        }
    }
    end
}

/// Reject a magnitude detached from a sign, date, range or fraction.
/// A hyphen followed by a word (e.g. 5-day) does not start a range.
pub(super) fn numeric_fragment(s: &str, lo: usize, hi: usize) -> bool {
    let left = s[..lo]
        .trim_end()
        .trim_end_matches(['$', '£', '€'])
        .trim_end();
    let right = s[hi..].trim_start();
    let edge = ['-', '−', '–', '—', '/', '⁄', '∕'];
    left.ends_with(edge)
        || s[..lo].ends_with(['.', ','])
        || right
            .strip_prefix(edge)
            .is_some_and(|tail| tail.trim_start().starts_with(|c: char| c.is_ascii_digit()))
}

/// Sentence ranges. A period after an initial or a usual title does not split.
pub fn sentences(s: &str) -> Vec<(usize, usize)> {
    sentence_ranges(s, true)
}

/// Explicit prose only. A clause-final count followed by a period and
/// a capitalized subject is not a flattened list marker in this mode.
pub(crate) fn prose_sentences(s: &str) -> Vec<(usize, usize)> {
    sentence_ranges(s, false)
}

fn sentence_ranges(s: &str, list_markers: bool) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut lo = 0;
    // Flattened lists: an item starts at its number, never after it.
    let mut item = 0u32;
    let mut marker = 0;
    for (i, c) in s.char_indices() {
        if list_markers && c.is_ascii_digit() && (i == 0 || b[i - 1].is_ascii_whitespace()) {
            let n = b[i..].iter().take_while(|v| v.is_ascii_digit()).count();
            let tail = &b[i + n..];
            let head = tail
                .get(2)
                .is_some_and(|v| v.is_ascii_uppercase() || matches!(v, b'*' | b'"' | b'['));
            if n <= 2 && matches!(tail, [b'.' | b')', b' ', ..]) && head {
                let k: u32 = s[i..i + n].parse().unwrap_or(0);
                if k == 1 || k == item + 1 {
                    push(s, lo, i, &mut out);
                    (item, lo, marker) = (k, i, i + n);
                }
            }
        }
        if c == '*' && b[i..].starts_with(b"* ") && i > lo && b[i - 1] == b' ' {
            push(s, lo, i, &mut out);
            lo = i + 1;
        }
        if i == marker && i > 0 {
            continue;
        }
        if !matches!(c, '.' | '!' | '?' | '\n') {
            continue;
        }
        let end = i + 1;
        let boundary = b
            .get(end)
            .is_none_or(|n| n.is_ascii_whitespace() || *n == b'"');
        if !boundary {
            continue;
        }
        if c == '.' {
            let word = s[lo..i].rsplit(|c: char| !c.is_alphanumeric()).next();
            let word = word.unwrap_or("");
            if matches!(
                word,
                "Dr" | "Mr" | "Mrs" | "Ms" | "St" | "vs" | "Prof" | "Jr" | "Mme" | "M" | "etc"
            ) || (word.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase()) && word != "I")
            {
                continue;
            }
        }
        push(s, lo, end, &mut out);
        lo = end;
    }
    push(s, lo, s.len(), &mut out);
    out
}
fn push(s: &str, lo: usize, hi: usize, out: &mut Vec<(usize, usize)>) {
    let part = &s[lo..hi];
    let t = part.trim();
    if t.chars().any(char::is_alphanumeric) {
        let a = lo + (part.len() - part.trim_start().len());
        out.push((a, a + t.len()));
    }
}

const IRREGULAR: &[(&str, &str)] = &[
    ("bought", "buy"),
    ("got", "get"),
    ("gotten", "get"),
    ("went", "go"),
    ("gone", "go"),
    ("was", "be"),
    ("were", "be"),
    ("been", "be"),
    ("is", "be"),
    ("are", "be"),
    ("am", "be"),
    ("had", "have"),
    ("has", "have"),
    ("did", "do"),
    ("done", "do"),
    ("does", "do"),
    ("made", "make"),
    ("took", "take"),
    ("taken", "take"),
    ("gave", "give"),
    ("given", "give"),
    ("saw", "see"),
    ("seen", "see"),
    ("read", "read"),
    ("wrote", "write"),
    ("written", "write"),
    ("ran", "run"),
    ("met", "meet"),
    ("began", "begin"),
    ("begun", "begin"),
    ("spent", "spend"),
    ("sold", "sell"),
    ("paid", "pay"),
    ("sent", "send"),
    ("lost", "lose"),
    ("left", "leave"),
    ("found", "find"),
    ("built", "build"),
    ("caught", "catch"),
    ("came", "come"),
    ("won", "win"),
    ("wore", "wear"),
    ("worn", "wear"),
    ("drove", "drive"),
    ("driven", "drive"),
    ("flew", "fly"),
    ("ate", "eat"),
    ("eaten", "eat"),
    ("led", "lead"),
    ("held", "hold"),
    ("heard", "hear"),
    ("felt", "feel"),
    ("kept", "keep"),
    ("told", "tell"),
    ("said", "say"),
    ("thought", "think"),
    ("taught", "teach"),
    ("brought", "bring"),
    ("fed", "feed"),
    ("chose", "choose"),
    ("broke", "break"),
    ("broken", "break"),
    ("grew", "grow"),
    ("grown", "grow"),
    ("swam", "swim"),
    ("sang", "sing"),
    ("drew", "draw"),
    ("rode", "ride"),
    ("woke", "wake"),
    ("slept", "sleep"),
    ("stood", "stand"),
    ("understood", "understand"),
    ("lent", "lend"),
    ("overtook", "overtake"),
    ("overtaken", "overtake"),
    ("forgot", "forget"),
    ("forgotten", "forget"),
    ("stole", "steal"),
    ("stolen", "steal"),
    ("spoke", "speak"),
    ("spoken", "speak"),
    ("froze", "freeze"),
    ("frozen", "freeze"),
    ("threw", "throw"),
    ("thrown", "throw"),
    ("knew", "know"),
    ("known", "know"),
    ("blew", "blow"),
    ("blown", "blow"),
    ("fell", "fall"),
    ("fallen", "fall"),
    ("hid", "hide"),
    ("hidden", "hide"),
    ("bit", "bite"),
    ("bitten", "bite"),
    ("shook", "shake"),
    ("shaken", "shake"),
    ("mistook", "mistake"),
    ("mistaken", "mistake"),
    ("rose", "rise"),
    ("risen", "rise"),
    ("woken", "wake"),
    ("tore", "tear"),
    ("torn", "tear"),
    ("swore", "swear"),
    ("sworn", "swear"),
    ("bore", "bear"),
    ("beat", "beat"),
    ("beaten", "beat"),
    ("bound", "bind"),
    ("bent", "bend"),
    ("bled", "bleed"),
    ("bred", "breed"),
    ("dealt", "deal"),
    ("dug", "dig"),
    ("fought", "fight"),
    ("fled", "flee"),
    ("hung", "hang"),
    ("laid", "lay"),
    ("lain", "lie"),
    ("lit", "light"),
    ("meant", "mean"),
    ("rang", "ring"),
    ("rung", "ring"),
    ("sank", "sink"),
    ("sunk", "sink"),
    ("sought", "seek"),
    ("shot", "shoot"),
    ("shone", "shine"),
    ("slid", "slide"),
    ("sprang", "spring"),
    ("stuck", "stick"),
    ("stung", "sting"),
    ("struck", "strike"),
    ("swept", "sweep"),
    ("swung", "swing"),
    ("withdrew", "withdraw"),
    ("withdrawn", "withdraw"),
    ("undertook", "undertake"),
    ("undertaken", "undertake"),
    ("became", "become"),
    ("sung", "sing"),
    ("swum", "swim"),
    ("ridden", "ride"),
    ("drawn", "draw"),
    ("chosen", "choose"),
    ("shown", "show"),
    ("sewn", "sew"),
    ("ground", "grind"),
    ("children", "child"),
    ("people", "person"),
    ("men", "man"),
    ("women", "woman"),
    ("knives", "knife"),
    ("shelves", "shelf"),
    ("hooves", "hoof"),
    ("feet", "foot"),
    ("teeth", "tooth"),
    ("mice", "mouse"),
    ("wives", "wife"),
    ("lives", "live"),
    ("ai", "avoir"),
    ("avons", "avoir"),
    ("avait", "avoir"),
    ("suis", "etre"),
    ("est", "etre"),
    ("sont", "etre"),
    ("etait", "etre"),
    ("était", "etre"),
    ("étais", "etre"),
    ("reçu", "recevoir"),
    ("reçue", "recevoir"),
    ("vendu", "vendre"),
    ("vendue", "vendre"),
    ("lu", "lire"),
    ("lue", "lire"),
    ("vu", "voir"),
    ("vue", "voir"),
    ("pris", "prendre"),
    ("prise", "prendre"),
    ("mis", "mettre"),
    ("mise", "mettre"),
    ("ouvert", "ouvrir"),
    ("ouverte", "ouvrir"),
    ("fait", "faire"),
    ("faite", "faire"),
    ("allé", "aller"),
    ("allée", "aller"),
    ("parti", "partir"),
    ("partie", "partir"),
    ("fini", "finir"),
    ("finie", "finir"),
    ("reçus", "recevoir"),
    ("reçues", "recevoir"),
    ("rendu", "rendre"),
    ("perdu", "perdre"),
    ("perdue", "perdre"),
    ("suivi", "suivre"),
    ("suivie", "suivre"),
    ("peint", "peindre"),
    ("peinte", "peindre"),
    ("repeint", "repeindre"),
    ("repeinte", "repeindre"),
    ("éteint", "éteindre"),
    ("éteinte", "éteindre"),
    ("conduit", "conduire"),
    ("conduite", "conduire"),
    ("construit", "construire"),
    ("construite", "construire"),
    ("détruit", "détruire"),
    ("écrit", "écrire"),
    ("écrite", "écrire"),
    ("inscrit", "inscrire"),
    ("inscrite", "inscrire"),
    ("couru", "courir"),
    ("venu", "venir"),
    ("venue", "venir"),
    ("devenu", "devenir"),
    ("tenu", "tenir"),
    ("obtenu", "obtenir"),
    ("obtenue", "obtenir"),
    ("battu", "battre"),
    ("résolu", "résoudre"),
    ("connu", "connaître"),
    ("reconnu", "reconnaître"),
    ("appris", "apprendre"),
    ("compris", "comprendre"),
    ("repris", "reprendre"),
    ("remis", "remettre"),
    ("remise", "remettre"),
    ("promis", "promettre"),
    ("transmis", "transmettre"),
    ("offert", "offrir"),
    ("offerte", "offrir"),
    ("découvert", "découvrir"),
    ("couvert", "couvrir"),
    ("rompu", "rompre"),
    ("attendu", "attendre"),
    ("entendu", "entendre"),
    ("répondu", "répondre"),
    ("descendu", "descendre"),
    ("fondu", "fondre"),
    ("tondu", "tondre"),
    ("tondue", "tondre"),
    ("vendus", "vendre"),
    ("vendues", "vendre"),
    ("rendue", "rendre"),
    ("perdus", "perdre"),
    ("travaux", "travail"),
    ("journaux", "journal"),
    ("chevaux", "cheval"),
];

/// A reversible approximation is not required. The same reduction applies to a
/// question and to an observation; an unknown form simply stays itself.
pub fn lemma(w: &str) -> String {
    match LEMMAS.get(w) {
        Some(l) => l.clone(),
        None => regular(w),
    }
}
fn regular(w: &str) -> String {
    let n = w.chars().count();
    if n < 4 || w.bytes().any(|b| b.is_ascii_digit()) {
        return w.to_owned();
    }
    let undouble = |s: &str| -> String {
        let b = s.as_bytes();
        let k = b.len();
        if k > 3 && b[k - 1] == b[k - 2] && !matches!(b[k - 1], b's' | b'l' | b'e' | b'z') {
            s[..k - 1].to_owned()
        } else {
            s.to_owned()
        }
    };
    let mut v = w.to_owned();
    if let Some(s) = v.strip_suffix("ies").filter(|s| s.len() > 2) {
        v = format!("{s}y");
    } else if let Some(s) = ["sses", "shes", "ches", "xes", "zes"]
        .iter()
        .find_map(|e| v.ends_with(e).then(|| v[..v.len() - 2].to_owned()))
    {
        v = s;
    } else if v.ends_with('s') && !v.ends_with("ss") && !v.ends_with("us") && !v.ends_with("is") {
        v.pop();
    }
    for end in ["ing", "ed"] {
        if let Some(s) = v.strip_suffix(end) {
            if s.len() >= 3 && s.bytes().any(|c| b"aeiouy".contains(&c)) {
                // `moved` comes from `move`, `fixed` from `fix`.
                let vowel = |c: u8| b"aeiouy".contains(&c);
                v = match s.as_bytes() {
                    [a, b, c] if !vowel(*a) && vowel(*b) && !vowel(*c) && !b"wx".contains(c) => {
                        format!("{s}e")
                    }
                    _ => undouble(s),
                };
                break;
            }
        }
    }
    // The French infinitive and participle share a stem. An English noun in
    // -er is shortened the same way on both sides of a comparison.
    for end in ["ées", "ée", "és", "é", "er"] {
        if let Some(s) = v.strip_suffix(end) {
            if s.chars().count() >= if end == "er" { 4 } else { 3 } {
                v = s.to_owned();
                break;
            }
        }
    }
    if v.len() > 4 && v.ends_with('e') {
        v.pop();
    }
    v
}
/// `drove` meets `drive` after the regular reduction of the second one.
static LEMMAS: LazyLock<BTreeMap<&'static str, String>> = LazyLock::new(|| {
    let row = |p: &(&'static str, &str)| (p.0, regular(p.1));
    IRREGULAR.iter().map(row).collect()
});

/// Function words of both languages. They never support a retrieval decision.
pub fn stop(w: &str) -> bool {
    static STOP: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
        "a an the i me my mine myself we us our you your he him his she her it its they them \
             their this that these those there here who whom whose which what when where why how \
             and or but nor so if then than as of at by for from in into on onto to with without \
             about over under between through during before after since until while up down out off \
             be is am are was were been being have has had do does did done will would can could \
             shall should may might must not no yes too very just also only own same such more most \
             some any each every all both few other another much many ago once s t d ll ve re m don \
             didn wasn isn doesn t let get got gotten recently currently actually really still \
             already ever never again back day days week weeks month months year years hour hours \
             minute minutes total totale totaux number amount time times last next first past long passed take took \
             le la les l un une des du de d au aux je j tu il elle on nous vous ils elles me m te se \
             s mon ma mes ton ta tes son sa ses notre nos votre vos leur leurs ce cet cette ces c \
             qui que qu quoi dont où quand comment combien pourquoi quel quelle quels quelles et ou \
             mais donc or ni car si ne n pas plus moins à a en y dans par pour sur sous avec sans \
             entre depuis pendant avant après vers chez est suis es sommes êtes sont été était ai as \
             avons avez ont avait fait t jour jours semaine semaines mois an ans année années heure \
             heures minute minutes total nombre montant temps fois dernier dernière premier première \
             lors jusqu lorsque alors aussi très bien encore déjà"
                .split_whitespace()
                .collect()
    });
    STOP.contains(w)
}

/// Is a sentence rather French than English? Function words decide, an accent
/// counts for one word.
pub fn french(s: &str) -> bool {
    french_tokens(s, &tokenize(s))
}

/// Reuse original token spellings before any language bridge or rewriting.
pub(super) fn french_tokens(s: &str, t: &[Token]) -> bool {
    let (fr, en) = language_counts(s, t);
    fr > en
}

/// The same original-spelling evidence as `french`, retaining both counts
/// so a bilingual pair can guard against uncertain language assignments.
pub(super) fn language_evidence(s: &str) -> (usize, usize) {
    language_counts(s, &tokenize(s))
}

fn language_counts(s: &str, t: &[Token]) -> (usize, usize) {
    const FR: &str = "a le la les l un une de des du au aux et est sont ont ai je j il elle ils \
        elles nous vous mon ma mes son sa ses notre votre leur ce cet cette ces quand combien quel \
        quelle où qui que qu dans pour avec par sur sans entre depuis après avant pas ne jours été";
    const EN: &str = "a an the is are was were be been has had have did do does i he she it we they \
        you my your his her our their this that of and or to in on at by from for with than between \
        how what when where which who if but not will days";
    static F: LazyLock<BTreeSet<&str>> = LazyLock::new(|| FR.split_ascii_whitespace().collect());
    static E: LazyLock<BTreeSet<&str>> = LazyLock::new(|| EN.split_ascii_whitespace().collect());
    let count = |l: &BTreeSet<&str>| t.iter().filter(|w| l.contains(w.lower.as_str())).count();
    let accent = s.chars().any(|c| "àâçèéêëîïôùûœ".contains(c));
    (count(&F) + usize::from(accent), count(&E))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_offsets_survive() {
        let s = "J’ai payé 1,200 € à 10:30.";
        let t = tokenize(s);
        assert!(t.iter().any(|w| w.lower == "1,200"));
        assert!(t.iter().any(|w| w.lower == "10:30"));
        assert!(t.iter().all(|w| s[w.lo..w.hi].to_lowercase() == w.lower));
    }
    #[test]
    fn titles_do_not_end_a_sentence() {
        let s = "I saw Dr. Smith today. It went well! Any tips?";
        let p: Vec<_> = sentences(s).into_iter().map(|(a, b)| &s[a..b]).collect();
        assert_eq!(p, ["I saw Dr. Smith today.", "It went well!", "Any tips?"]);
    }
    #[test]
    fn flattened_lists_keep_their_items() {
        let s = "Try these: 1. Blue Room 2. **Old Mill**: great food. 3. Pier 9 Enjoy your 2 days.";
        let p: Vec<_> = sentences(s).into_iter().map(|(a, b)| &s[a..b]).collect();
        assert_eq!(
            p,
            [
                "Try these:",
                "1. Blue Room",
                "2. **Old Mill**: great food.",
                "3. Pier 9 Enjoy your 2 days."
            ]
        );
    }
    #[test]
    fn inflections_meet() {
        for (a, b) in [
            ("bought", "buy"),
            ("planted", "planting"),
            ("visits", "visited"),
            ("stories", "story"),
            ("envoyé", "envoyer"),
            ("achetée", "acheté"),
            ("classes", "class"),
            ("finished", "finishing"),
            ("drove", "drives"),
            ("left", "leaving"),
            ("moved", "move"),
            ("fixed", "fix"),
            ("planned", "plan"),
            ("repeint", "repeindre"),
            ("vendue", "vendre"),
        ] {
            assert_eq!(lemma(a), lemma(b), "{a} {b}");
        }
    }
}
