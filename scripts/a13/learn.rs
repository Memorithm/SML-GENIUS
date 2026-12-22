// Learn an intent-conditioned ordering and a role-conditioned trigram
// transducer from delexicalized bilingual examples. No dialogue data here.
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [src, out] = args.as_slice() else {
        return Err("examples NEW_FILE".into());
    };
    let mut counts = BTreeMap::<String, u32>::new();
    let mut train = |s: String, n: u32| *counts.entry(s).or_default() += n;
    let (mut plans, mut pairs) = (0, 0);
    let mut learned = BTreeSet::new();
    let mut roles = BTreeSet::new();
    for line in std::fs::read_to_string(src)?
        .lines()
        .filter(|s| !s.starts_with('#') && !s.trim().is_empty())
    {
        if line.contains(['\t', '\r']) {
            return Err("invalid control character".into());
        }
        match line.split('|').collect::<Vec<_>>().as_slice() {
            ["plan", lang, cues, outline] => {
                let mut prev = "^";
                let mut seen = BTreeSet::new();
                for (i, role) in outline.split_whitespace().enumerate() {
                    if !seen.insert(role) {
                        return Err("duplicate role".into());
                    }
                    roles.insert(format!("{lang} {role}"));
                    let reward = (8_usize.checked_sub(i).ok_or("too many roles")?) as u32;
                    train(format!("T\t{lang}\t{prev}\t{role}"), 1);
                    train(format!("R\t{lang}\t*\t{role}"), reward);
                    for cue in cues.split_whitespace() {
                        train(format!("R\t{lang}\t{cue}\t{role}"), reward)
                    }
                    prev = role;
                }
                plans += 1
            }
            ["pair", lang, role, input, output] => {
                learned.insert(format!("{lang} {role}"));
                for s in [input, output] {
                    if s.matches('@').count() != 1 || s.matches('$').count() != 1 {
                        return Err("invalid alignment".into());
                    }
                }
                if !input.ends_with('$') {
                    return Err("value must terminate a source".into());
                }
                train(format!("P\t{lang}\t{role}\t{input}"), 1);
                let (mut a, mut b) = ("^", "^");
                for token in output.split_whitespace().chain(["~"]) {
                    train(format!("W\t{lang}\t{role}\t{a}\t{b}\t{token}"), 1);
                    a = b;
                    b = token;
                }
                pairs += 1
            }
            _ => return Err("bad record".into()),
        }
    }
    if learned != roles || plans == 0 {
        return Err("roles and plans disagree".into());
    }
    println!(
        "plans {plans}, aligned phrases {pairs}, language/role pairs {}, features {}",
        roles.len(),
        counts.len()
    );
    let mut file = std::fs::File::create_new(out)?;
    writeln!(file, "SML13W01")?;
    for (key, n) in counts {
        writeln!(file, "{key}\t{n}")?
    }
    Ok(())
}
