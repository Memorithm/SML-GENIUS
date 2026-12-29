//! Source-only antecedent ranking. Fit receives explicit individual
//! mention annotations; held requests have no labels or answers.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::learned_antecedent::{
    Learner, Lesson,
};
use std::io::{BufRead, Read};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    document: usize,
    text: String,
    reference: [usize; 2],
    #[serde(default)]
    antecedents: Option<Vec<[usize; 2]>>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut reqs = vec![];
    let mut input = std::io::stdin().lock();
    for _ in 0..257 {
        let mut line = String::new();
        let n = (&mut input).take(131_073).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 131_072 || reqs.len() >= 256 {
            return Err("bounded input".into());
        }
        reqs.push(serde_json::from_str::<Request>(&line)?);
    }
    let mut seen = std::collections::BTreeSet::new();
    if reqs.iter().any(|r| !seen.insert(r.document)) {
        return Err("duplicate document".into());
    }
    let fit: Vec<_> = reqs
        .iter()
        .filter_map(|r| {
            r.antecedents.as_deref().map(|a| Lesson {
                document: r.document,
                source: &r.text,
                reference: r.reference,
                antecedents: a,
            })
        })
        .collect();
    let m = Learner::fit(&fit)?;
    eprintln!("{}", serde_json::to_string(&m.fit)?);
    for r in reqs.iter().filter(|r| r.antecedents.is_none()) {
        let x = m.rank(&r.text, r.reference)?;
        assert!(!x.admissible);
        println!("{}", serde_json::json!({"index":r.document,"report":x}));
    }
    Ok(())
}
