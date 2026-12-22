// Directed explanations. A reported cause is evidence, an implication is
// conditional. Only an observed or recursively proven premise can fire a rule.
use super::*;
#[derive(Clone)]
struct Edge {
    conclusion: String,
    conditions: Vec<String>,
    source: String,
    id: u64,
    explicit: bool,
}
#[derive(Default)]
pub(super) struct Graph {
    edges: BTreeMap<String, Vec<Edge>>,
    seen: BTreeMap<String, (String, u64)>,
}
fn literal(s: &str) -> String {
    words(s)
        .filter(|w| {
            !matches!(
                w.as_str(),
                "le" | "la"
                    | "les"
                    | "des"
                    | "un"
                    | "une"
                    | "the"
                    | "a"
                    | "an"
                    | "l"
                    | "il"
                    | "elle"
                    | "t"
                    | "est"
                    | "is"
                    | "are"
                    | "sont"
                    | "was"
                    | "has"
                    | "été"
                    | "aura"
                    | "been"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn sentence(s: &str) -> String {
    let mut it = s.chars();
    let Some(c) = it.next() else {
        return String::new();
    };
    format!("{}{}.", c.to_uppercase(), it.as_str())
}
fn subject(q: &str) -> String {
    literal(
        &words(q)
            .filter(|w| {
                !matches!(
                    w.as_str(),
                    "why"
                        | "pourquoi"
                        | "explain"
                        | "explique"
                        | "comment"
                        | "how"
                        | "that"
                        | "que"
                        | "qu"
                        | "peut"
                        | "on"
                        | "déduire"
                        | "can"
                        | "we"
                        | "infer"
                        | "does"
                        | "do"
                        | "cause"
                        | "causes"
                        | "what"
                        | "quelle"
                        | "quelles"
                        | "de"
                        | "du"
                        | "of"
                        | "moi"
                )
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}
fn polarity(s: &str) -> (String, bool) {
    let mut neg = false;
    let mut core = Vec::new();
    for w in words(s) {
        match w.as_str() {
            "pas" | "not" | "jamais" | "never" | "no" => neg = true,
            "ne" | "n" => {}
            _ => core.push(w),
        }
    }
    (core.join(" "), neg)
}
impl Graph {
    pub(super) fn observe(&mut self, line: &str, id: u64) {
        if line.len() > 480 || line.contains(['?', '!', '=']) {
            return;
        }
        let lower = line.to_lowercase();
        let rule = lower
            .strip_prefix("si ")
            .and_then(|s| s.split_once(" alors "))
            .map(|(a, b)| (b, a, " et "))
            .or_else(|| {
                lower
                    .strip_prefix("if ")
                    .and_then(|s| s.split_once(" then "))
                    .map(|(a, b)| (b, a, " and "))
            });
        let (a, b, sep, explicit) = if let Some((a, b, sep)) = rule {
            (a, b, sep, false)
        } else if let Some((a, b)) = lower
            .split_once(" parce que ")
            .or_else(|| lower.split_once(" car "))
            .or_else(|| lower.split_once(" because "))
        {
            (a, b, "", true)
        } else {
            if !lower.starts_with("si ") && !lower.starts_with("if ") {
                self.seen.insert(literal(line), (line.into(), id));
            }
            return;
        };
        let a = a.trim_matches([' ', ',']);
        let b = b.trim_matches([' ', ',']);
        let name = literal(a);
        if name.is_empty() || literal(b).is_empty() {
            return;
        }
        let conditions = if explicit {
            vec![b.to_owned()]
        } else {
            b.split(sep).map(|p| p.trim().to_owned()).collect()
        };
        if conditions.len() > 4 || conditions.iter().any(|c| literal(c).is_empty()) {
            return;
        }
        let edges = self.edges.entry(name).or_default();
        if !edges
            .iter()
            .any(|e| e.conditions == conditions && e.explicit == explicit)
        {
            edges.push(Edge {
                conclusion: a.into(),
                conditions,
                source: line.into(),
                id,
                explicit,
            });
        }
    }
    pub(super) fn relevant(&self, q: &str) -> bool {
        let target = subject(q);
        self.edges.contains_key(&target)
            || self
                .edges
                .keys()
                .any(|key| words(key).any(|w| words(&target).any(|t| t == w)))
    }
    fn prove(
        &self,
        goal: &str,
        active: &mut BTreeSet<String>,
        steps: &mut Vec<String>,
        proof: &mut Proof,
        fr: bool,
    ) -> Option<()> {
        let k = literal(goal);
        let (core, negative) = polarity(&k);
        if self.seen.keys().chain(self.edges.keys()).any(|other| {
            let (name, neg) = polarity(other);
            core == name && negative != neg
        }) {
            return None;
        }
        if active.len() >= 6 || steps.len() >= 10 || !active.insert(k.clone()) {
            return None;
        }
        let Some(edges) = self.edges.get(&k) else {
            let (fact, id) = self.seen.get(&k)?;
            proof.add(format!("#{id} {fact}"));
            let statement = sentence(fact);
            if !steps.contains(&statement) {
                steps.push(statement)
            }
            active.remove(&k);
            return Some(());
        };
        if edges.len() != 1 {
            return None;
        }
        let edge = &edges[0];
        for c in &edge.conditions {
            if !edge.explicit || self.edges.contains_key(&literal(c)) {
                self.prove(c, active, steps, proof, fr)?;
            } else {
                let (core, neg) = polarity(&literal(c));
                if self
                    .seen
                    .keys()
                    .any(|other| polarity(other) == (core.clone(), !neg))
                {
                    return None;
                }
                steps.push(sentence(c));
            }
        }
        proof.add(format!("#{} {}", edge.id, edge.source));
        let connector = match (fr, edge.explicit, active.len(), steps.len()) {
            (true, true, 1, _) => "C’est pourquoi",
            (true, true, _, 1) => "Par conséquent,",
            (true, true, _, _) => "Cela explique pourquoi",
            (false, true, 1, _) => "That is why",
            (false, true, _, 1) => "As a result,",
            (false, true, _, _) => "This explains why",
            (true, false, 1, _) => "On peut donc en déduire que",
            (false, false, 1, _) => "It follows that",
            (true, false, _, _) => "D’après la règle mémorisée,",
            (false, false, _, _) => "Under the recorded rule,",
        };
        let line = format!("{connector} {}.", edge.conclusion);
        if !steps.contains(&line) {
            steps.push(line)
        }
        active.remove(&k);
        Some(())
    }
    pub(super) fn explain(&self, q: &str, fr: bool, proof: &mut Proof) -> Option<String> {
        let target = subject(q);
        let edges = self.edges.get(&target)?;
        let mut steps = vec![];
        self.prove(
            &edges.first()?.conclusion,
            &mut BTreeSet::new(),
            &mut steps,
            proof,
            fr,
        )?;
        Some(steps.join(" "))
    }
}
