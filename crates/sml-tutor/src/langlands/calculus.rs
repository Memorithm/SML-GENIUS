//! Small, pinned TRAIN experiment. Abstract actual kernel applications to
//! typed schemas (their premise proofs become hypotheses), never the other
//! way round. A schema certificate is not a proof of the enclosing gln theorem.
use super::{
    gates::Gates,
    witness::{check, derive, features, proposals, statement, Goal, Prop, Step, Term},
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const CORE: &str = "57b499ea29ea1d21634ed7a080b6a407314c4a6a7ab12d9ef9f187f3891dba79";
const LEAN: &str = "8fadc3ed92cc9decb94c96ee9c0876e91e03a3a5e69138f32114f02789e2766c";

#[derive(Serialize)]
struct Example {
    source: String,
    goal: Goal,
    steps: Vec<Step>,
}

#[derive(Serialize)]
struct Transfer {
    source: &'static str,
    goal: Goal,
    proposals: usize,
    // One-based rank of the first checked proof under each ordering.
    original: Option<usize>,
    fixed: Option<usize>,
    linear: Option<usize>,
    learned: Option<usize>,
    winner: Option<Vec<Step>>,
}

#[derive(Serialize)]
pub struct Report {
    core_sha256: &'static str,
    lean_sha256: &'static str,
    train: Vec<Example>,
    distinct_training_schemas: usize,
    invalid_applications: usize,
    gates: Vec<u64>,
    internal_transfer: Vec<Transfer>,
    axioms: Vec<String>,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn pinned(path: &Path, digest: &str) -> Result<(), String> {
    let output = Command::new("sha256sum")
        .arg("--")
        .arg(path)
        .output()
        .map_err(error)?;
    if !output.status.success() || !output.stdout.starts_with(digest.as_bytes()) {
        return Err(format!("wrong digest of {}", path.display()));
    }
    Ok(())
}

fn example(source: &str, hypotheses: Vec<Prop>, target: Prop, last: Step) -> Example {
    let mut steps = (0..hypotheses.len()).map(Step::Hyp).collect::<Vec<_>>();
    steps.push(last);
    Example {
        source: source.into(),
        goal: Goal { hypotheses, target },
        steps,
    }
}

fn index(v: &Value) -> Result<usize, String> {
    v.as_u64()
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(|| "bad graph edge".into())
}

fn spine(nodes: &[Value], mut i: usize) -> Result<(usize, Vec<usize>), String> {
    let mut args = Vec::new();
    while nodes.get(i).ok_or("missing node")?[0] == "app" {
        args.push(index(&nodes[i][2])?);
        let next = index(&nodes[i][1])?;
        if next >= i {
            return Err("non-topological application".into());
        }
        i = next;
    }
    args.reverse();
    Ok((i, args))
}

// These five applications are reachable through lambdas and applications.
// No signature or binder domain is mined as an observation. Abstract each
// subterm locally, retaining equality of argument nodes in that scope.
fn mine(core: &str) -> Result<Vec<Example>, String> {
    use Prop::*;
    use Step::*;
    let mut result = Vec::new();
    for line in core.lines() {
        let doc: Value = serde_json::from_str(line).map_err(error)?;
        let graph = &doc["graph"];
        let name = graph["name"].as_str().ok_or("missing name")?;
        let nodes = graph["nodes"].as_array().ok_or("missing nodes")?;
        let mut todo = vec![index(&graph["proof"])?];
        let mut seen = BTreeSet::new();
        while let Some(i) = todo.pop() {
            if !seen.insert(i) {
                continue;
            }
            let n = nodes.get(i).ok_or("missing proof node")?;
            match n[0].as_str() {
                Some("lam") => {
                    todo.push(index(&n[4])?);
                    continue;
                }
                Some("app") => todo.extend([index(&n[1])?, index(&n[2])?]),
                _ => continue,
            }
            let (j, args) = spine(nodes, i)?;
            if nodes[j][0] != "const" {
                continue;
            }
            let op = nodes[j][1].as_str().ok_or("bad constant")?;
            let src = format!("{name}:{i}:{op}");
            let id = |k: &usize| args.iter().position(|v| v == k).expect("argument") as u16;
            let atom = |k: &usize| Atom(id(k));
            let eq = |x: &usize, y: &usize| Prop::eq_prop(atom(x), atom(y));
            let t = |k: &usize| Term { sort: 0, id: id(k) };
            let row = match (op, args.as_slice()) {
                ("Eq.symm", [_, a, b, _]) => {
                    example(&src, vec![Eq(t(a), t(b))], Eq(t(b), t(a)), Symm(0))
                }
                ("Eq.trans", [u, a, b, c, _, _])
                    if nodes[*u][0] == "sort" && nodes[*u][1] == "0" =>
                {
                    example(&src, vec![eq(a, b), eq(b, c)], eq(a, c), Trans(0, 1))
                }
                ("Eq.mpr", [a, b, _, child]) if nodes[j][2][0] == "0" => {
                    let (head, inner) = spine(nodes, *child)?;
                    if head == j {
                        let [x, c, _, _] = inner.as_slice() else {
                            return Err("partial transport".into());
                        };
                        if x != b || c == a || c == b || a == b {
                            return Err("unexpected transport chain".into());
                        }
                        // A real two-step composition, trace14:72 -> 71.
                        result.push(Example {
                            source: format!("{src}:{child}"),
                            goal: Goal {
                                hypotheses: vec![
                                    eq(a, b),
                                    Prop::eq_prop(atom(b), Atom(2)),
                                    Atom(2),
                                ],
                                target: atom(a),
                            },
                            steps: vec![Hyp(0), Hyp(1), Hyp(2), EqMpr(1, 2), EqMpr(0, 3)],
                        });
                    }
                    example(&src, vec![eq(a, b), atom(b)], atom(a), EqMpr(0, 1))
                }
                _ => continue,
            };
            result.push(row);
        }
    }
    if result.len() != 6 {
        return Err("unexpected gln application inventory".into());
    }
    Ok(result)
}

// Only closed, Rust-rendered terms and fixed rule names enter Lean.
// Never evaluate source strings from a JSON graph as Lean commands.
fn oracle(lean: &Path, proofs: &[(String, String)]) -> Result<Vec<String>, String> {
    let mut text = String::from("set_option autoImplicit false\nset_option warningAsError true\n");
    for (i, (ty, term)) in proofs.iter().enumerate() {
        text.push_str(&format!(
            "theorem lc{i} : {ty} := {term}\n#print axioms lc{i}\n"
        ));
    }
    let mut child = Command::new(lean)
        .args(["-t0", "-j1", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let sent = child
        .stdin
        .take()
        .ok_or("missing pipe")?
        .write_all(text.as_bytes());
    let out = child.wait_with_output().map_err(error)?;
    sent.map_err(error)?;
    let stdout = String::from_utf8(out.stdout).map_err(error)?;
    if !out.status.success() || !out.stderr.is_empty() {
        return Err(format!(
            "Lean rejected replay: {stdout} {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let lines: Vec<_> = stdout.lines().map(String::from).collect();
    if lines.len() != proofs.len() {
        return Err(format!("missing axiom reports: {stdout}"));
    }
    for (i, line) in lines.iter().enumerate() {
        let rest = line
            .strip_prefix(&format!("'lc{i}' "))
            .ok_or("foreign declaration")?;
        if rest != "does not depend on any axioms" && rest != "depends on axioms: [propext]" {
            return Err(format!("unexpected axiom report: {line}"));
        }
    }
    Ok(lines)
}

fn rank(
    source: &'static str,
    goal: Goal,
    fixed: &Gates,
    linear: &Gates,
    learned: &Gates,
) -> Result<Transfer, String> {
    // All orderings see the same candidates. Count every attempt, including
    // wrong-side applications. Do not select only the already valid proofs.
    let trials = proposals(&goal, 5, 256)?;
    let keys = trials
        .iter()
        .map(|p| features(&goal, p))
        .collect::<Result<Vec<_>, _>>()?;
    for &x in &keys {
        if learned.score(x).to_bits() != learned.reference_score(x).to_bits() {
            return Err("compiled readout disagreement".into());
        }
    }
    let first = |model: Option<&Gates>| {
        let mut order: Vec<_> = (0..trials.len()).collect();
        if let Some(m) = model {
            order.sort_by(|&a, &b| m.score(keys[b]).total_cmp(&m.score(keys[a])));
        }
        order
            .into_iter()
            .enumerate()
            .find(|&(_, i)| check(&goal, &trials[i]).is_ok())
            .map(|(r, i)| (r + 1, i))
    };
    let original = first(None);
    let fixed = first(Some(fixed));
    let linear = first(Some(linear));
    let learned = first(Some(learned));
    Ok(Transfer {
        source,
        goal,
        proposals: trials.len(),
        original: original.map(|p| p.0),
        fixed: fixed.map(|p| p.0),
        linear: linear.map(|p| p.0),
        learned: learned.map(|p| p.0),
        winner: learned.map(|(_, i)| trials[i].clone()),
    })
}

/// Internal diagnostic only. The input is the pinned gln TRAIN extract.
/// Four distinct Lean Init signatures are held out of this selector's fit.
/// Their search ranks are neither general theorem counts nor a benchmark.
pub fn run(lean: &Path, core: &Path) -> Result<Report, String> {
    use Prop::*;
    use Step::*;
    let lean = lean.canonicalize().map_err(error)?;
    pinned(&lean, LEAN)?;
    pinned(core, CORE)?;
    let mut train = mine(&fs::read_to_string(core).map_err(error)?)?;
    let iff = |a, b| Prop::iff(Atom(a), Atom(b));
    let eq = Prop::eq_prop(Atom(0), Atom(1));
    let x = Term { sort: 0, id: 0 };
    let y = Term { sort: 0, id: 1 };
    train.extend([
        example("Iff.mp", vec![iff(0, 1), Atom(0)], Atom(1), IffMp(0, 1)),
        example("Iff.of_eq", vec![eq.clone()], iff(0, 1), ToIff(0)),
        example(
            "Eq.subst",
            vec![Eq(x, y), Pred(0, x)],
            Pred(0, y),
            Subst(0, 1),
        ),
    ]);

    let mut proofs = Vec::new();
    for e in &train {
        proofs.push((statement(&e.goal)?, check(&e.goal, &e.steps)?));
    }
    let mut axioms = oracle(&lean, &proofs)?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for e in &train {
        if !seen.insert(statement(&e.goal)?) {
            continue;
        }
        rows.push((features(&e.goal, &e.steps)?, true));
        for p in proposals(&e.goal, 3, 256)? {
            // Do not mistake a valid intermediate fact for a negative.
            if derive(&e.goal, &p).is_err() {
                rows.push((features(&e.goal, &p)?, false));
            }
        }
    }
    let fixed = Gates::fit_fixed(&rows)?;
    let linear = Gates::fit_linear(&rows)?;
    let learned = Gates::fit(&rows)?;
    let mut internal_transfer = Vec::new();
    proofs.clear();
    for (source, hypotheses, target) in [
        ("Eq.mp", vec![eq, Atom(0)], Atom(1)),
        ("Iff.mpr", vec![iff(0, 1), Atom(1)], Atom(0)),
        ("Iff.symm", vec![iff(0, 1)], iff(1, 0)),
        ("Iff.trans", vec![iff(0, 1), iff(1, 2)], iff(0, 2)),
    ] {
        let goal = Goal { hypotheses, target };
        let ty = statement(&goal)?;
        if seen.contains(&ty) {
            return Err("duplicated transfer signature".into());
        }
        let event = rank(source, goal, &fixed, &linear, &learned)?;
        // Type-check both the source constant at that signature and the
        // independently searched winner. Only the latter is ranked.
        proofs.push((ty.clone(), format!("@{source}")));
        if let Some(path) = &event.winner {
            proofs.push((ty, check(&event.goal, path)?));
        }
        internal_transfer.push(event);
    }
    axioms.extend(oracle(&lean, &proofs)?);
    Ok(Report {
        core_sha256: CORE,
        lean_sha256: LEAN,
        train,
        distinct_training_schemas: seen.len(),
        invalid_applications: rows.len() - seen.len(),
        gates: learned.selected().to_vec(),
        internal_transfer,
        axioms,
    })
}
