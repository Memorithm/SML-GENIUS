//! Who does what to whom, read from the directed tree, with the standing of
//! each clause: asserted, denied or left open by a condition, a doubt, an
//! attitude or an alternative. Comparing two sentences is a comparison of
//! such facts, so the same words in other roles are no longer the same claim.
use super::{
    kinds::{concept, Kinds},
    lexicon,
    signature::Signatures,
    syntax::{Node, Syntax},
    text::{self, Token},
};

/// Sentence with one reading per word. French words are read through the
/// bilingual map, so both languages share the comparison.
pub struct Parsed {
    pub nodes: Vec<Node>,
    pub lemma: Vec<String>,
    pub concept: Vec<u32>,
    children: Vec<Vec<usize>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Agent,
    Patient,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Asserted,
    Open,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub verb: usize,
    pub negative: bool,
    pub standing: Standing,
    /// Role and head word of each participant, circumstances included.
    pub parts: Vec<(Role, usize)>,
    /// True for the clause a sentence is about, false for a presupposed one.
    pub main: bool,
}

const OPEN_MARK: &[&str] = &["if", "unless", "whether", "lest", "si", "sinon", "or", "ou"];
/// Attitudes whose complement stays open. Any other verb with a clause
/// complement reports or presupposes it.
const ATTITUDE: &[&str] = &[
    "say",
    "think",
    "believe",
    "hope",
    "claim",
    "suspect",
    "assume",
    "suppose",
    "fear",
    "dread",
    "doubt",
    "state",
    "want",
    "wish",
    "expect",
    "try",
    "plan",
    "intend",
    "allege",
    "argue",
    "report",
    "announce",
    "guess",
    "imagine",
    "suggest",
    "tell",
    "hesitate",
    "refuse",
    "fail",
    "avoid",
    "prevent",
    "need",
    "like",
    "decide",
    "ask",
    "wonder",
    "seem",
    "appear",
    "deny",
    "pretend",
    "predict",
    "consider",
    "propose",
    "agree",
    "promise",
    "threaten",
    "repeat",
    "dire",
    "dis",
    "dit",
    "disent",
    "penser",
    "pense",
    "croire",
    "croit",
    "croient",
    "cru",
    "espérer",
    "espère",
    "espèrent",
    "affirmer",
    "affirme",
    "soupçonner",
    "soupçonne",
    "craindre",
    "craint",
    "craignent",
    "supposer",
    "suppose",
    "vouloir",
    "veut",
    "veulent",
    "voudrait",
    "essayer",
    "essaie",
    "tenter",
    "tente",
    "douter",
    "doute",
    "refuser",
    "refuse",
    "éviter",
    "évite",
    "empêcher",
    "empêche",
    "sembler",
    "semble",
    "pouvoir",
    "peut",
    "peuvent",
    "pourrait",
    "pourraient",
    "devoir",
    "doit",
    "doivent",
    "devrait",
    "devraient",
    "prétendre",
    "prétend",
    "annoncer",
    "annonce",
    "suggérer",
    "suggère",
    "estimer",
    "estime",
    "risquer",
    "risque",
    "imaginer",
    "imagine",
];
pub fn attitude(w: &str) -> bool {
    static STEMS: std::sync::LazyLock<std::collections::BTreeSet<String>> =
        std::sync::LazyLock::new(|| {
            ATTITUDE
                .iter()
                .flat_map(|w| [(*w).to_owned(), text::lemma(w)])
                .collect()
        });
    STEMS.contains(w)
}
const DOUBT: &[&str] = &[
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "supposedly",
    "allegedly",
    "hopefully",
    "reportedly",
    "potentially",
    "presumably",
    "apparently",
    "seemingly",
    "likely",
    "unlikely",
    "almost",
    "nearly",
    "peut-être",
    "probablement",
    "possiblement",
    "apparemment",
    "éventuellement",
    "vraisemblablement",
    "presque",
];
const MODAL: &[&str] = &[
    "may", "might", "could", "would", "should", "can", "must", "shall", "ca",
];
const NEGATIVE: &[&str] = &[
    "not", "n't", "never", "no", "nobody", "nothing", "none", "neither", "nor", "without",
    "hardly", "pas", "jamais", "aucun", "aucune", "personne", "rien", "sans", "nul", "nulle", "ni",
    "cannot",
];

/// A full sentence states something. When the tree of "The clerk paid in the
/// office." is a noun with a reduced relative, the verb becomes its clause.
fn assert_clause(nodes: &mut [Node]) {
    let label = |l: &str| {
        super::syntax::LABELS
            .iter()
            .position(|v| *v == l)
            .unwrap_or(0) as u8
    };
    let ends = nodes.last().is_some_and(|n| n.word.lower == ".");
    let Some(root) = (0..nodes.len()).find(|&i| nodes[i].head == i) else {
        return;
    };
    let child = |i: usize| nodes[i].head == root && i != root;
    let clause = (0..nodes.len())
        .any(|i| child(i) && matches!(nodes[i].label(), "nsubj" | "nsubj:pass" | "cop" | "expl"));
    if !ends || clause || !matches!(nodes[root].tag(), "NOUN" | "PROPN" | "PRON") {
        return;
    }
    let bare = |i: usize| {
        !(0..nodes.len()).any(|k| nodes[k].head == i && nodes[k].label().starts_with("aux"))
    };
    let Some(verb) = (root + 1..nodes.len()).find(|&i| {
        child(i) && nodes[i].label() == "acl" && nodes[i].tag() == "VERB.Ppart" && bare(i)
    }) else {
        return;
    };
    for n in nodes[verb + 1..].iter_mut().filter(|n| n.head == root) {
        n.head = verb;
    }
    (nodes[root].head, nodes[root].label) = (verb, label("nsubj"));
    (nodes[verb].head, nodes[verb].label) = (verb, label("root"));
}

impl Parsed {
    pub fn new(s: &str, french: bool, syntax: &Syntax, senses: &Signatures, kinds: &Kinds) -> Self {
        Self::from_nodes(syntax.parse(s, french, senses), french, syntax, kinds)
    }
    pub(super) fn from_nodes(
        mut nodes: Vec<Node>,
        french: bool,
        syntax: &Syntax,
        kinds: &Kinds,
    ) -> Self {
        assert_clause(&mut nodes);
        let mut t: Vec<Token> = nodes
            .iter()
            .map(|n| {
                let w = n.word.lower.trim_end_matches('\'');
                let lemma = text::lemma(syntax.base(w, n.tag(), french));
                Token {
                    lo: n.word.lo,
                    hi: n.word.hi,
                    lower: w.to_owned(),
                    lemma,
                    capital: false,
                }
            })
            .collect();
        if french {
            kinds.bridge(&mut t);
        }
        let mut children = vec![Vec::new(); nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            if n.head != i {
                children[n.head].push(i);
            }
        }
        let lemma: Vec<String> = t
            .into_iter()
            .map(|t| lexicon::concept(&t.lemma).to_owned())
            .collect();
        Self {
            concept: lemma.iter().map(|l| concept(l)).collect(),
            lemma,
            nodes,
            children,
        }
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    fn lower(&self, i: usize) -> &str {
        &self.nodes[i].word.lower
    }
    pub fn is(&self, i: usize, l: &[&str]) -> bool {
        l.contains(&self.nodes[i].label())
    }
    pub fn under<'a>(&'a self, i: usize, l: &'a [&'a str]) -> impl Iterator<Item = usize> + 'a {
        self.children[i]
            .iter()
            .copied()
            .filter(move |&k| self.is(k, l))
    }
    pub fn content(&self, i: usize) -> bool {
        matches!(
            self.nodes[i].tag(),
            "NOUN"
                | "PROPN"
                | "ADJ"
                | "NUM"
                | "VERB.Fin"
                | "VERB.Inf"
                | "VERB.Ppart"
                | "VERB.Ger"
                | "ADV"
                | "X"
        )
    }
    fn nominal(&self, i: usize) -> bool {
        matches!(
            self.nodes[i].tag(),
            "NOUN" | "PROPN" | "PRON" | "NUM" | "DET" | "ADJ" | "X" | "SYM"
        )
    }
    fn relative(&self, i: usize) -> bool {
        self.nodes[i].tag() == "PRON.Rel"
            || matches!(
                self.lower(i),
                "who" | "which" | "whom" | "that" | "qui" | "que" | "qu'" | "dont"
            )
    }
    /// Denial carried by the clause itself or by one of its participants, as
    /// in "no pump stopped" and "there is no pump that stopped".
    fn denied(&self, i: usize, parts: &[(Role, usize)]) -> bool {
        let none = |k: usize| {
            self.under(k, &["det", "advmod"])
                .any(|d| matches!(self.lower(d), "no" | "aucun" | "aucune" | "nul" | "nulle"))
        };
        let nobody = |k: usize| self.nobody(k);
        // "Il n'y a pas de pompe qui vibre": the verb of existence is denied.
        let mut no = self.negated(i)
            != (self.presented(i) && self.negated(self.nodes[self.nodes[i].head].head));
        if parts
            .iter()
            .any(|p| p.0 != Role::Other && (none(p.1) || nobody(p.1)))
        {
            no = !no
                || self.children[i]
                    .iter()
                    .any(|&k| matches!(self.lower(k), "ne" | "n'"));
        }
        no
    }
    fn nobody(&self, i: usize) -> bool {
        matches!(self.lower(i), "nobody" | "nothing" | "none" | "rien")
            || self.lower(i) == "personne" && self.under(i, &["det"]).next().is_none()
    }
    /// Family of the preposition of a phrase, zero when it does not matter.
    fn place(&self, i: usize) -> u8 {
        let family = |w: &str| match w {
            "in" | "into" | "inside" | "within" | "dans" | "en" | "intérieur" => 1,
            "on" | "onto" | "upon" | "atop" | "sur" => 2,
            "near" | "beside" | "close" | "next" | "près" | "côté" => 3,
            "off" | "out" | "outside" | "hors" | "extérieur" => 4,
            "under" | "below" | "beneath" | "underneath" | "sous" => 5,
            "over" | "above" | "dessus" => 6,
            "without" | "sans" => 7,
            "behind" | "derrière" => 8,
            "from" | "depuis" => 9,
            "before" | "avant" => 10,
            "after" | "après" => 11,
            _ => 0,
        };
        self.under(i, &["case"])
            .map(|k| family(self.lower(k)))
            .find(|v| *v > 0)
            .unwrap_or(0)
    }
    fn within(&self, mut i: usize, top: usize) -> bool {
        for _ in 0..self.len() {
            if i == top {
                return true;
            }
            i = self.nodes[i].head;
        }
        false
    }
    pub fn negated(&self, i: usize) -> bool {
        self.children[i].iter().any(|&k| {
            matches!(self.nodes[k].tag(), "PART.Neg" | "ADV.Neg")
                && !matches!(self.lower(k), "ne" | "n'")
                || NEGATIVE.contains(&self.lower(k))
                    && self.is(k, &["advmod", "det", "aux", "cc", "case", "mark"])
        })
    }
    fn alternative(&self, i: usize) -> bool {
        self.under(i, &["cc"])
            .any(|k| matches!(self.lower(k), "or" | "ou" | "nor" | "ni"))
    }
    /// A noun phrase and the phrases coordinated with it.
    fn group(&self, i: usize, out: &mut Vec<usize>) {
        out.push(i);
        for k in self.under(i, &["conj"]) {
            if self.nominal(k) {
                self.group(k, out);
            }
        }
    }
    fn predicate(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        n.tag().starts_with("VERB")
            && !self.is(
                i,
                &[
                    "amod", "case", "aux", "aux:pass", "mark", "det", "compound", "fixed",
                ],
            )
            || self.under(i, &["cop"]).next().is_some()
            || (n.head == i || self.is(i, &["ccomp", "advcl", "acl:relcl"]))
                && self.under(i, &["nsubj", "nsubj:pass"]).next().is_some()
    }
    /// The clause is presented as a fact by the sentence.
    fn standing(&self, i: usize, depth: usize) -> Standing {
        use Standing::{Asserted, Open};
        if depth > 12 {
            return Open;
        }
        let any = |l: &[&str], w: &[&str]| self.under(i, l).any(|k| w.contains(&self.lower(k)));
        if any(&["aux", "aux:pass", "cop"], MODAL)
            || any(&["advmod"], DOUBT)
            || any(&["mark", "advmod", "cc"], OPEN_MARK)
        {
            return Open;
        }
        // "in case", "sauf si", "à moins que", "au cas où".
        for k in self.under(i, &["mark", "case", "advmod"]) {
            let w = self.lower(k);
            let rest = self
                .under(k, &["fixed"])
                .any(|f| matches!(self.lower(f), "case" | "moins" | "cas" | "si"));
            if rest && matches!(w, "in" | "à" | "au" | "sauf" | "même") {
                return Open;
            }
        }
        // A condition or an alternative leaves its main clause open too.
        for k in self.under(i, &["advcl", "conj", "obl", "advmod"]) {
            if self.is(k, &["conj"]) && self.predicate(k) && self.alternative(k) {
                return Open;
            }
            if self.is(k, &["advcl", "obl", "advmod"]) {
                let mark =
                    |k: usize| matches!(self.lower(k), "if" | "unless" | "si" | "sauf" | "moins");
                if self.under(k, &["mark", "advmod", "case"]).any(mark) && self.predicate(k)
                    || k < i && mark(k)
                {
                    return Open;
                }
            }
        }
        let n = &self.nodes[i];
        if n.head == i {
            return Asserted;
        }
        let h = n.head;
        match n.label() {
            "conj" if self.alternative(i) => Open,
            "conj" | "xcomp" | "ccomp" | "csubj" | "parataxis" => {
                let attitude = attitude(&self.lemma[h]) || attitude(self.lower(h));
                if !self.is(i, &["conj"]) && self.predicate(h) && attitude {
                    Open
                } else if self.is(i, &["conj", "parataxis"]) && self.predicate(h) {
                    // The left doubt of a coordination covers both clauses.
                    self.standing(h, depth + 1)
                } else {
                    Asserted
                }
            }
            _ => Asserted,
        }
    }
    fn participants(&self, i: usize, depth: usize) -> Vec<(Role, usize)> {
        let mut out: Vec<(Role, usize)> = Vec::new();
        let mut group = Vec::new();
        let mut add = |r: Role, k: usize, out: &mut Vec<(Role, usize)>| {
            group.clear();
            self.group(k, &mut group);
            out.extend(group.iter().map(|&g| (r, g)));
        };
        let passive = self.under(i, &["aux:pass", "nsubj:pass"]).next().is_some();
        let n = &self.nodes[i];
        let clause = matches!(n.label(), "acl:relcl" | "acl") && n.head != i;
        let mut filled = false;
        for &k in &self.children[i] {
            let role = match self.nodes[k].label() {
                "advmod" if self.content(k) && !NEGATIVE.contains(&self.lower(k)) => Role::Other,
                "nsubj" | "csubj" if passive => Role::Patient,
                "nsubj" | "csubj" => Role::Agent,
                "nsubj:pass" | "obj" => Role::Patient,
                "obl:agent" => Role::Agent,
                "obl" | "iobj" => {
                    let by = self
                        .under(k, &["case"])
                        .any(|c| matches!(self.lower(c), "by" | "par"));
                    if by && passive {
                        Role::Agent
                    } else {
                        Role::Other
                    }
                }
                _ => continue,
            };
            if clause && self.relative(k) {
                add(role, n.head, &mut out);
                filled = true;
            } else {
                add(role, k, &mut out);
            }
        }
        if clause && !filled {
            // A reduced relative: "the valve repaired", "the valve he repaired".
            let own = out.iter().any(|p| p.0 == Role::Agent);
            let role = if own && !passive || n.tag() == "VERB.Ppart" {
                Role::Patient
            } else {
                Role::Agent
            };
            out.push((role, n.head));
        }
        // A coordinated or controlled verb shares the subject of its head.
        let role = if passive { Role::Patient } else { Role::Agent };
        if depth < 6
            && !clause
            && n.head != i
            && !out.iter().any(|p| p.0 == role)
            && self.is(i, &["conj", "xcomp", "advcl"])
            && self.predicate(n.head)
        {
            let mut up = self.participants(n.head, depth + 1);
            let object = self.is(i, &["xcomp"]) && up.iter().any(|p| p.0 == Role::Patient);
            let from = if object { Role::Patient } else { Role::Agent };
            if !up.iter().any(|p| p.0 == from) {
                up.iter_mut().for_each(|p| p.0 = from);
            }
            out.extend(up.into_iter().filter(|p| p.0 == from).map(|p| (role, p.1)));
        }
        out
    }
    /// "There is a man eating": the sentence is about the eating.
    fn presented(&self, i: usize) -> bool {
        let noun = self.nodes[i].head;
        let verb = self.nodes[noun].head;
        self.is(i, &["acl", "acl:relcl"])
            && self
                .under(verb, &["expl"])
                .any(|k| matches!(self.lower(k), "there" | "il"))
    }
    pub fn facts(&self) -> Vec<Fact> {
        let carried: Vec<usize> = (0..self.len())
            .filter(|&i| self.presented(i))
            .map(|i| self.nodes[self.nodes[i].head].head)
            .collect();
        (0..self.len())
            .filter(|&i| self.predicate(i))
            .map(|i| (i, self.participants(i, 0)))
            .map(|(i, parts)| Fact {
                verb: i,
                negative: self.denied(i, &parts),
                standing: self.standing(i, 0),
                parts,
                main: !carried.contains(&i)
                    && (!self.is(i, &["acl", "acl:relcl", "xcomp", "advcl"]) || self.presented(i)),
            })
            .collect()
    }
}

/// Lexical relation from a premise word to a hypothesis word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tie {
    None,
    Near,
    Wider,
    Same,
}
pub fn tie(p: &Parsed, i: usize, h: &Parsed, j: usize, senses: &Signatures, kinds: &Kinds) -> Tie {
    if p.lemma[i] == h.lemma[j] || p.lower(i) == h.lower(j) {
        return Tie::Same;
    }
    if p.content(i) && h.content(j) {
        if kinds.is_a(p.concept[i], h.concept[j]) {
            return Tie::Wider;
        }
        if senses.get(p.lower(i)).similarity(&senses.get(h.lower(j))) > 0.55 {
            return Tie::Near;
        }
    }
    Tie::None
}

/// What the premise says of one claim of the hypothesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Proof {
    /// No fact with this action.
    Silent,
    /// Same action, a participant is missing or different.
    Other,
    /// Same action and words, other roles.
    Swapped,
    /// Same action and roles, but conditional, doubted or attributed.
    Unsettled,
    /// Same action and roles, opposite polarity.
    Opposed,
    Proved,
}

/// Compare one claim with every fact of the premise and keep the best.
pub fn prove(
    p: &Parsed,
    facts: &[Fact],
    h: &Parsed,
    claim: &Fact,
    senses: &Signatures,
    kinds: &Kinds,
) -> Proof {
    let same = |i: usize, j: usize| tie(p, i, h, j, senses, kinds) >= Tie::Wider;
    // "someone" is filled by anyone, and "nobody" denies the claim of all.
    let anyone = |i: usize, j: usize| {
        matches!(
            h.lower(j),
            "someone" | "somebody" | "something" | "quelqu'un"
        ) || p.nobody(i)
    };
    let mut best = Proof::Silent;
    for f in facts {
        if !same(f.verb, claim.verb) {
            continue;
        }
        let mut proof = Proof::Proved;
        for &(role, j) in &claim.parts {
            if role == Role::Other {
                let at = |i: usize| (p.place(i), h.place(j));
                let near = |i: usize| {
                    p.within(i, f.verb)
                        && same(i, j)
                        && matches!(at(i), (a, b) if a == b || a == 0 || b == 0)
                };
                if !(0..p.len()).any(near) {
                    proof = proof.min(Proof::Other);
                }
                continue;
            }
            // "Jouer du piano": the object may come with an empty preposition.
            let object = |x: &&(Role, usize)| {
                x.0 == role || role == Role::Patient && x.0 == Role::Other && p.place(x.1) == 0
            };
            let mut held = f.parts.iter().filter(object);
            if held.clone().any(|&(_, i)| {
                anyone(i, j) || same(i, j) && modified(p, i, f.verb, h, j, claim.verb, &same)
            }) {
                continue;
            }
            // Somebody else is named in this role while the claimed word plays
            // another part: the same words, not the same claim.
            let taken = held.clone().next().is_some() && !held.any(|&(_, i)| same(i, j));
            proof = proof.min(if taken && (0..p.len()).any(|i| same(i, j)) {
                Proof::Swapped
            } else {
                Proof::Other
            });
        }
        if proof == Proof::Proved {
            proof = if f.standing == Standing::Open && claim.standing == Standing::Asserted {
                Proof::Unsettled
            } else if f.negative != claim.negative {
                Proof::Opposed
            } else {
                Proof::Proved
            };
        }
        best = best.max(proof);
    }
    best
}
/// Every modifier of the claimed phrase is present near the source phrase.
/// The claimed action itself, as in "there is a man eating", is no modifier.
fn modified(
    p: &Parsed,
    i: usize,
    verb: usize,
    h: &Parsed,
    j: usize,
    action: usize,
    same: &impl Fn(usize, usize) -> bool,
) -> bool {
    const M: &[&str] = &[
        "amod",
        "compound",
        "nummod",
        "nmod",
        "flat",
        "acl",
        "acl:relcl",
        "appos",
    ];
    let mut all = h.under(j, M).filter(|&m| m != action);
    all.all(|m| {
        (0..p.len()).any(|k| {
            same(k, m)
                && k != i
                && (p.within(k, i) || p.is(k, &["nmod", "obl"]) && p.within(k, verb))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodic::syntax::{Word, LABELS, TAGS};
    /// `form/TAG/head/label` with one-based heads, zero for the root.
    fn read(s: &str) -> Parsed {
        let mut at = 0;
        let nodes: Vec<Node> = s
            .split_whitespace()
            .enumerate()
            .map(|(i, w)| {
                let f: Vec<&str> = w.split('/').collect();
                let h: usize = f[2].parse().unwrap();
                at += f[0].len() + 1;
                Node {
                    word: Word {
                        lo: at - f[0].len() - 1,
                        hi: at - 1,
                        lower: f[0].into(),
                    },
                    tag: TAGS.iter().position(|t| *t == f[1]).unwrap() as u8,
                    head: if h == 0 { i } else { h - 1 },
                    label: LABELS.iter().position(|t| *t == f[3]).unwrap() as u8,
                }
            })
            .collect();
        let mut children = vec![Vec::new(); nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            if n.head != i {
                children[n.head].push(i);
            }
        }
        let lemma: Vec<String> = nodes.iter().map(|n| text::lemma(&n.word.lower)).collect();
        Parsed {
            concept: lemma.iter().map(|l| concept(l)).collect(),
            lemma,
            nodes,
            children,
        }
    }
    fn verdict(p: &str, h: &str) -> Proof {
        let (p, h) = (read(p), read(h));
        let (senses, kinds) = (Signatures::default(), Kinds::default());
        let f = p.facts();
        h.facts()
            .iter()
            .filter(|c| c.main)
            .map(|c| prove(&p, &f, &h, c, &senses, &kinds))
            .min()
            .unwrap()
    }
    #[test]
    fn roles_survive_the_passive_and_reject_the_swap() {
        let p = "pump/NOUN/3/nsubj:pass was/AUX.Fin/3/aux:pass repaired/VERB.Ppart/0/root by/ADP/5/case welder/NOUN/3/obl:agent";
        assert_eq!(
            verdict(
                p,
                "welder/NOUN/2/nsubj repaired/VERB.Fin/0/root pump/NOUN/2/obj"
            ),
            Proof::Proved
        );
        assert_eq!(
            verdict(
                p,
                "pump/NOUN/2/nsubj repaired/VERB.Fin/0/root welder/NOUN/2/obj"
            ),
            Proof::Swapped
        );
        assert_eq!(verdict(p, "welder/NOUN/4/nsubj did/AUX.Fin/4/aux not/PART.Neg/4/advmod repaired/VERB.Fin/0/root pump/NOUN/4/obj"), Proof::Opposed);
    }
    #[test]
    fn a_condition_is_not_a_fact() {
        let p = "if/SCONJ/3/mark valve/NOUN/3/nsubj closed/VERB.Fin/5/advcl pressure/NOUN/5/nsubj rises/VERB.Fin/0/root";
        assert_eq!(
            verdict(p, "valve/NOUN/2/nsubj closed/VERB.Fin/0/root"),
            Proof::Unsettled
        );
        assert_eq!(
            verdict(p, "pressure/NOUN/2/nsubj rises/VERB.Fin/0/root"),
            Proof::Unsettled
        );
        let q = p.replace("if/", "because/");
        assert_eq!(
            verdict(&q, "valve/NOUN/2/nsubj closed/VERB.Fin/0/root"),
            Proof::Proved
        );
    }
    #[test]
    fn a_relative_clause_gives_its_role_to_the_noun() {
        let p = "sensor/NOUN/5/nsubj that/PRON.Rel/3/nsubj watches/VERB.Fin/1/acl:relcl pump/NOUN/3/obj stopped/VERB.Fin/0/root";
        assert_eq!(
            verdict(
                p,
                "sensor/NOUN/2/nsubj watches/VERB.Fin/0/root pump/NOUN/2/obj"
            ),
            Proof::Proved
        );
        assert_eq!(
            verdict(p, "pump/NOUN/2/nsubj stopped/VERB.Fin/0/root"),
            Proof::Swapped
        );
    }
}
