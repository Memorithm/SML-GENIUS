//! Two closed-book, question-only arms on the immutable PRM800K TEST projection.
//! Both get a single call to Tutor R215. This is a reader experiment, not A26.
//! See docs/research/LANGLANDS-ANF-03-MATH.md before opening the test split.
use serde::Deserialize;
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use sml_tutor::episodic::operations::extended::ir::characterization::symbolic_expression;
use std::io::{self, Read};

const PANEL: &str = "8e8f3be9aa8ccd4cad38ae5cd1103e19f35f965478ff7622b4282326439af996";
const BYTES: usize = 108_398;
const N: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    problem: String,
}

fn panel(raw: &[u8]) -> Result<Vec<Prompt>, &'static str> {
    if raw.len() != BYTES || hex(&sha256(raw)) != PANEL {
        return Err("unrecognized projection");
    }
    let text = std::str::from_utf8(raw).map_err(|_| "encoding")?;
    let prompts = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Prompt>, _>>()
        .map_err(|_| "invalid prompt")?;
    if prompts.len() != N || prompts.iter().any(|q| q.problem.trim().is_empty()) {
        return Err("incomplete panel");
    }
    Ok(prompts)
}

// Consume a complete TeX expression. Preserve grouping, refuse unrecognized
// tokens and never take an expression out of an unparsed word problem.
fn delimited(s: &str) -> Option<&str> {
    [("$$", "$$"), ("$", "$"), (r"\(", r"\)"), (r"\[", r"\]")]
        .into_iter()
        .find_map(|(a, b)| s.trim().strip_prefix(a)?.strip_suffix(b))
}

fn group(input: &mut &str, depth: usize, var: Option<(char, &str)>) -> Option<String> {
    *input = input.trim_start().strip_prefix('{')?;
    lower(input, depth + 1, var)
}

fn lower(input: &mut &str, depth: usize, var: Option<(char, &str)>) -> Option<String> {
    if depth > 16 {
        return None;
    }
    let mut out = String::new();
    let mut parens = 0usize;
    while let Some(c) = input.chars().next() {
        *input = &input[c.len_utf8()..];
        match c {
            '}' if depth > 0 && parens == 0 && !out.trim().is_empty() => return Some(out),
            '0'..='9' | '.' | '+' | '-' | '−' | '*' | '/' | '!' => out.push(c),
            '(' => {
                parens += 1;
                out.push(c);
            }
            ')' => {
                parens = parens.checked_sub(1)?;
                out.push(c);
            }
            ' ' | '\n' | '\t' | '\r' => out.push(' '),
            '^' => {
                *input = input.trim_start();
                if input.starts_with('{') {
                    let v = group(input, depth, var)?;
                    out.push_str(&format!("^({v})"));
                } else {
                    let digit = input.chars().next().filter(char::is_ascii_digit)?;
                    *input = &input[1..];
                    if input.starts_with(|x: char| x.is_ascii_digit() || x == '.') {
                        return None;
                    }
                    out.push('^');
                    out.push(digit);
                }
                if input.trim_start().starts_with('^') {
                    return None;
                }
            }
            '\\' => {
                let end = input
                    .find(|x: char| !x.is_ascii_alphabetic())
                    .unwrap_or(input.len());
                let (command, rest) = input.split_at(end);
                *input = rest;
                match command {
                    "frac" | "tfrac" | "dfrac" => {
                        let top = group(input, depth, var)?;
                        let bottom = group(input, depth, var)?;
                        out.push_str(&format!("(({top})/({bottom}))"));
                    }
                    "times" => out.push('×'),
                    "cdot" => out.push('*'),
                    "div" => out.push('÷'),
                    _ => return None,
                }
            }
            letter if var.is_some_and(|(x, _)| x == letter) => {
                let (_, value) = var?;
                if out.ends_with(|x: char| x.is_ascii_digit()) {
                    // Juxtaposition is only supported for a literal coefficient.
                    if out
                        .rsplit_once('^')
                        .is_some_and(|(_, tail)| tail.bytes().all(|v| v.is_ascii_digit()))
                        || out.contains(['/', '÷'])
                    {
                        return None;
                    }
                    out.push('*');
                }
                out.push_str(&format!("({value})"));
            }
            _ => return None,
        }
        if out.len() > 2048 {
            return None;
        }
    }
    (depth == 0 && parens == 0 && !out.trim().is_empty()).then_some(out)
}

fn instruction<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let (a, b) = s.split_at_checked(prefix.len())?;
    a.eq_ignore_ascii_case(prefix).then_some(b)
}

fn request(s: &str) -> Option<&str> {
    let prefixes = [
        "compute ",
        "evaluate ",
        "calculate ",
        "simplify ",
        "what is ",
        "find the value of ",
        "what is the value of ",
    ];
    prefixes
        .into_iter()
        .find_map(|p| delimited(instruction(s, p)?))
        .or_else(|| delimited(s))
}

fn adapt(q: &str) -> Option<String> {
    if q.len() > 2048 {
        return None;
    }
    let s = q.trim();
    let s = s.strip_suffix(['?', '.']).unwrap_or(s);
    if let Some(condition) = instruction(s, "if ").or_else(|| instruction(s, "given ")) {
        let (eq, goal) = condition.split_once(',')?;
        let (name, value) = delimited(eq)?.split_once('=')?;
        let name = name.trim();
        let symbol = name.chars().next()?;
        if name.len() != 1 || !symbol.is_ascii_lowercase() {
            return None;
        }
        // Literal binding only. This avoids ignoring a domain error, a second
        // variable or an unsupported condition when the variable is unused.
        let value = value.trim();
        let magnitude = value.strip_prefix(['+', '-']).unwrap_or(value);
        if magnitude.is_empty() || !magnitude.bytes().all(|x| x.is_ascii_digit()) {
            return None;
        }
        let mut goal = request(goal.trim())?;
        if !goal.contains(symbol) {
            return None;
        }
        return lower(&mut goal, 0, Some((symbol, value)));
    }
    let mut goal = request(s)?;
    lower(&mut goal, 0, None)
}

fn predict(q: &str, rewrite: bool) -> Option<String> {
    let lowered = if rewrite { adapt(q) } else { None };
    let input = lowered.as_deref().unwrap_or(q);
    symbolic_expression::read(input, "")
        .ok()
        .map(|cert| cert.value)
}

fn check() {
    assert!(panel(&[]).is_err());
    assert!(serde_json::from_str::<Prompt>(r#"{"problem":"1+2","answer":"3"}"#).is_err());
    for (q, expected) in [
        ("Calculate 2+3.", "5"),
        (r"Compute $\frac{1}{3} + \frac{2}{5}$.", "11/15"),
        (r"Evaluate \(\frac{1}{\frac{3}{2}}\times 4\).", "8/3"),
        (r"If $x=-4$, what is $2x+x^{2}$?", "8"),
        (r"Given $t=3$, evaluate $-t^{2}+1$.", "-8"),
    ] {
        let base = predict(q, false);
        assert!(base.is_none() || base.as_deref() == Some(expected));
        assert_eq!(predict(q, true).as_deref(), Some(expected));
    }
    for q in [
        r"Compute $\frac{1}{0}$.",
        r"Compute $\frac{1}{2$.",
        r"Compute $1+2$ except on Tuesday.",
        r"If $x=3$, evaluate $y+4$.",
        r"If $x=3$, evaluate $X+4$.",
        r"Compute $\frac{(2}{3)}$.",
        r"Compute $\FRAC{2}{3}$.",
        r"Given $t=3$, evaluate $2/t$ and round to tenths.",
        r"If $x=3$, evaluate $1/2x$.",
        r"If $x=1/0$, evaluate $x+3$.",
        r"Evaluate $2^34$.",
        r"Compute $\foo{3}+4$.",
    ] {
        assert_eq!(predict(q, true), None);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--check"] {
        check();
        return Ok(());
    }
    if args != ["--test"] {
        return Err("expected --check or --test on a pinned prompt-only stream".into());
    }
    let mut raw = Vec::new();
    io::stdin().take(BYTES as u64 + 1).read_to_end(&mut raw)?;
    for prompt in panel(&raw)? {
        let q = &prompt.problem;
        let a = predict(q, false);
        let b = predict(q, true);
        println!("{}", serde_json::to_string(&(a, b))?);
    }
    Ok(())
}
