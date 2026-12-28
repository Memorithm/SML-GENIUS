//! Numeric research arm. A single plain passage then one integer question.
//! No hidden fallback, no deployment, no rewrite of an episodic lesson.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::plans::{PlanBank, IMAGE_CAP};
use sml_tutor::episodic::{
    operations::{extended::calculate, fit, fit_linked, NumericAnfExecutor, Selector},
    text,
};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    time::Instant,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn pinned(path: &OsString, pin: &OsString, cap: usize) -> Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err("regular input".into());
    }
    let expected = Digest::from_hex(pin.to_str().ok_or("pin")?).ok_or("pin")?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > cap || Digest::of(&bytes) != expected {
        return Err("numeric input identity".into());
    }
    Ok(bytes)
}
fn model(path: &OsString, pin: &OsString) -> Result<Selector> {
    let bytes = pinned(path, pin, 1 << 20)?;
    Selector::decode(&bytes, Digest::of(&bytes)).ok_or_else(|| "invalid numeric lesson".into())
}
fn load_bank(path: &OsString, pin: &OsString) -> Result<PlanBank> {
    let bytes = pinned(path, pin, IMAGE_CAP)?;
    PlanBank::decode(&bytes, Digest::of(&bytes)).ok_or_else(|| "invalid bank".into())
}
fn replay(
    sel: &Selector,
    mut stream: impl BufRead,
    native: bool,
    trace_ir: bool,
    extended: bool,
    bank: Option<&PlanBank>,
) -> Result<()> {
    if trace_ir && (!native || extended || bank.is_some()) {
        return Err("IR route incompatible".into());
    }
    let mut executor = if native {
        Some(NumericAnfExecutor::new()?)
    } else {
        None
    };
    let mut item = None;
    loop {
        let mut line = String::new();
        if Read::by_ref(&mut stream)
            .take(1 << 16)
            .read_line(&mut line)?
            == 0
        {
            break;
        }
        // Strip the transport delimiter only. trim_end would erase extra
        // tab-separated fields and silently admit malformed records.
        let row = line
            .strip_suffix('\n')
            .ok_or("incomplete or oversized row")?;
        let mut cols = row.strip_suffix('\r').unwrap_or(row).splitn(3, '\t');
        let (tag, key, body) = (
            cols.next(),
            cols.next(),
            cols.next().ok_or("numeric journal")?,
        );
        if body.trim().is_empty() || body.chars().any(char::is_control) {
            return Err("invalid content".into());
        }
        match (tag, key) {
            (Some("M"), Some(k)) if item.is_none() => {
                item = Some((k.parse::<u64>()?, body.to_owned()))
            }
            (Some("Q"), Some("-")) => {
                let (session, passage) = item.take().ok_or("missing passage")?;
                let at = Instant::now();
                let spans = text::sentences(&passage);
                let (a, receipt) = match &mut executor {
                    Some(x) if trace_ir => {
                        let prediction = sel.predict_anf_ir(body, &passage, x)?;
                        if let Some(audit) = prediction.audit {
                            eprintln!("SML_NUMERIC_IR session={session} graph_sha256={} result_sha256={} backend={} semantic_binding=false",
                                audit.graph_digest.to_hex(),audit.result_digest.to_hex(),audit.backend);
                        } else {
                            eprintln!("SML_NUMERIC_IR session={session} backend=abstain semantic_binding=false");
                        }
                        (prediction.answer, prediction.native)
                    }
                    Some(x) => sel.predict_anf(body, &passage, x)?,
                    None if bank.is_some() => {
                        let (predicted, formula) =
                            bank.ok_or("plan bank")?.predict(sel, body, &passage);
                        if let Some(program) = formula {
                            eprintln!("SML_NUMERIC_PLAN session={session} program={program}");
                        }
                        (predicted, None)
                    }
                    None if extended => (sel.predict_extended(body, &passage), None),
                    None => (sel.predict(body, &passage), None),
                };
                let (bytes, op, refs, answer) = match a {
                    Some(a) => {
                        let mut answer = a.text;
                        let mut refs = Vec::new();
                        let mut bytes = 0;
                        for id in a.evidence {
                            let (lo, hi) = spans[id];
                            bytes += hi - lo;
                            refs.push(format!("{id}:{session}:{id}"));
                            answer.push_str(&format!(" [#{id}]"));
                        }
                        (bytes, a.operator, refs.join(","), answer)
                    }
                    None => (0, "abstain", String::new(), "I don't know.".into()),
                };
                println!(
                    "{}\t{}\t{bytes}\t0\t{op}\t0\t{refs}\t{answer}",
                    at.elapsed().as_nanos(),
                    spans.len()
                );
                if native {
                    if let Some(r) = receipt {
                        eprintln!("SML_NUMERIC_ANF_REQUEST session={session} op={op} executed=true truth2_nodes={} wide_nodes={} no_fallback=true",r.truth2_nodes,r.wide_nodes);
                    } else {
                        eprintln!("SML_NUMERIC_ANF_REQUEST session={session} op={op} executed=false truth2_nodes=0 wide_nodes=0 no_fallback=true");
                    }
                }
            }
            _ => return Err("one plain passage followed by one numeric question required".into()),
        }
    }
    if item.is_some() {
        return Err("unfinished numeric question".into());
    }
    Ok(())
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    question: String,
    passage: String,
}

fn scoped(args: &[OsString]) -> Result<()> {
    use sml_tutor::episodic::operations::extended::ir::scoped::Model;
    let [cmd, lesson, pin, requests, request_pin, budget, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let trace = match tail {
        [] if cmd == "--numeric-scope-read" || cmd == "--numeric-scope-profile" => None,
        [path, digest] if cmd == "--numeric-scope-replay" => Some(pinned(path, digest, 128 << 20)?),
        _ => return Err(USAGE.into()),
    };
    let budget = budget.to_str().ok_or(USAGE)?.parse::<usize>()?;
    let roles = pinned(lesson, pin, 1 << 20)?;
    let model =
        Model::fit(std::str::from_utf8(&roles)?).map_err(|e| format!("role lesson {e:?}"))?;
    let bytes = pinned(requests, request_pin, 128 << 20)?;
    decisions(&bytes, trace, |doc| {
        let decision = model.read(&doc.question, &doc.passage, budget);
        if cmd == "--numeric-scope-profile" {
            eprintln!("{}", serde_json::to_string(&decision.timing)?);
        }
        Ok(serde_json::to_vec(&decision)?)
    })
}

fn bound_counts(args: &[OsString]) -> Result<()> {
    use sml_tutor::episodic::operations::extended::ir::characterization::comparison::binding::Model;
    let [cmd, lesson, lesson_pin, bindings, bindings_pin, docs, docs_pin, ops, ops_pin, bank, bank_pin, gates, policy, tail @ ..] =
        args
    else {
        return Err(USAGE.into());
    };
    let expected = match tail {
        [] if cmd == "--numeric-bindings" => None,
        [path, digest] if cmd == "--numeric-bindings-replay" => {
            Some(pinned(path, digest, 128 << 20)?)
        }
        _ => return Err(USAGE.into()),
    };
    let mode = serde_json::from_value(serde_json::Value::String(
        policy.to_str().ok_or(USAGE)?.into(),
    ))?;
    let limit = gates.to_str().ok_or(USAGE)?.parse::<usize>()?;
    let labels = pinned(lesson, lesson_pin, 1 << 20)?;
    let roles = pinned(bindings, bindings_pin, 1 << 20)?;
    let learner = Model::fit(std::str::from_utf8(&labels)?, std::str::from_utf8(&roles)?)
        .map_err(|e| format!("binding lessons {e:?}"))?;
    let sel = model(ops, ops_pin)?;
    let parent = load_bank(bank, bank_pin)?;
    let input = pinned(docs, docs_pin, 128 << 20)?;
    decisions(&input, expected, |doc| {
        Ok(serde_json::to_vec(&parent.predict_bound(
            &sel,
            &learner,
            &doc.question,
            &doc.passage,
            mode,
            limit,
        ))?)
    })
}

fn compare_counts(args: &[OsString]) -> Result<()> {
    use sml_tutor::episodic::operations::extended::ir::characterization::comparison::Model;
    let [cmd, lesson, lesson_pin, docs, docs_pin, ops, ops_pin, bank, bank_pin, gates, policy, tail @ ..] =
        args
    else {
        return Err(USAGE.into());
    };
    let expected = match tail {
        [] if cmd == "--numeric-comparisons" => None,
        [path, digest] if cmd == "--numeric-comparisons-replay" => {
            Some(pinned(path, digest, 128 << 20)?)
        }
        _ => return Err(USAGE.into()),
    };
    let mode = serde_json::from_value(serde_json::Value::String(
        policy.to_str().ok_or(USAGE)?.into(),
    ))?;
    let limit = gates.to_str().ok_or(USAGE)?.parse::<usize>()?;
    let labels = pinned(lesson, lesson_pin, 1 << 20)?;
    let learner = Model::fit(std::str::from_utf8(&labels)?)
        .map_err(|e| format!("comparison lessons {e:?}"))?;
    let sel = model(ops, ops_pin)?;
    let parent = load_bank(bank, bank_pin)?;
    let input = pinned(docs, docs_pin, 128 << 20)?;
    decisions(&input, expected, |doc| {
        Ok(serde_json::to_vec(&parent.predict_comparison(
            &sel,
            &learner,
            &doc.question,
            &doc.passage,
            mode,
            limit,
        ))?)
    })
}

fn characterize(args: &[OsString]) -> Result<()> {
    use sml_tutor::episodic::operations::extended::ir::characterization::{Mode, Model};
    let [cmd, lesson, pin, requests, request_pin, gates, mode, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let trace = match tail {
        [] if cmd == "--numeric-transfers"
            || cmd == "--numeric-characterize"
            || cmd == "--numeric-characterize-profile"
            || cmd == "--numeric-characterize-brief" =>
        {
            None
        }
        [path, digest]
            if cmd == "--numeric-characterize-replay" || cmd == "--numeric-transfers-replay" =>
        {
            Some(pinned(path, digest, 128 << 20)?)
        }
        _ => return Err(USAGE.into()),
    };
    enum Policy {
        Inventory(Mode),
        Transfers(sml_tutor::episodic::operations::extended::ir::characterization::transfer::Mode),
    }
    let raw = serde_json::Value::String(mode.to_str().ok_or(USAGE)?.into());
    let policy = if cmd == "--numeric-transfers" || cmd == "--numeric-transfers-replay" {
        Policy::Transfers(serde_json::from_value(raw)?)
    } else {
        Policy::Inventory(serde_json::from_value(raw)?)
    };
    let budget = gates.to_str().ok_or(USAGE)?.parse::<usize>()?;
    let training = pinned(lesson, pin, 1 << 20)?;
    let model = Model::fit(std::str::from_utf8(&training)?)
        .map_err(|e| format!("inventory lesson {e:?}"))?;
    let bytes = pinned(requests, request_pin, 128 << 20)?;
    decisions(&bytes, trace, |doc| {
        let d = match policy {
            Policy::Transfers(mode) => {
                return Ok(serde_json::to_vec(&model.transfers(
                    &doc.question,
                    &doc.passage,
                    mode,
                    budget,
                ))?)
            }
            Policy::Inventory(mode) => model.read(&doc.question, &doc.passage, budget, mode),
        };
        if cmd == "--numeric-characterize-profile" {
            eprintln!("{}", serde_json::to_string(&d.timing)?);
        }
        if cmd == "--numeric-characterize-brief" {
            return Ok(serde_json::to_vec(
                &serde_json::json!({"answer":d.answer,"refusal":d.refusal}),
            )?);
        }
        Ok(serde_json::to_vec(&d)?)
    })
}

fn decisions(
    bytes: &[u8],
    trace: Option<Vec<u8>>,
    mut decide: impl FnMut(Document) -> Result<Vec<u8>>,
) -> Result<()> {
    let mut expected = trace.map(std::io::Cursor::new);
    let mut out = std::io::stdout().lock();
    let mut count = 0usize;
    for (index, line) in std::str::from_utf8(bytes)?.lines().enumerate() {
        let doc: Document = serde_json::from_str(line)?;
        let mut row = decide(doc)?;
        row.push(b'\n');
        if let Some(t) = expected.as_mut() {
            let mut reference = vec![0; row.len()];
            t.read_exact(&mut reference)?;
            if reference != row {
                return Err(format!("numeric trace mismatch at {index}").into());
            }
        } else {
            out.write_all(&row)?;
        }
        count += 1;
    }
    if let Some(t) = expected {
        if t.position() != t.get_ref().len() as u64 {
            return Err("extra trace content".into());
        }
        writeln!(out, "verified={count} promotion=none")?;
    }
    Ok(())
}

fn bridge(args: &[OsString]) -> Result<()> {
    use sml_tutor::episodic::operations::extended::ir::characterization::bridge::{Mode, Model};
    let [cmd, labels, pin, docs, doc_pin, mode, limit, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    use sml_tutor::episodic::operations::extended::ir::characterization::dependencies;
    let (prior, rest) = match cmd.to_str() {
        Some(
            "--numeric-bridge"
            | "--numeric-bridge-replay"
            | "--numeric-bridge-audit"
            | "--numeric-bridge-audit-replay",
        ) => (None, rest),
        Some("--numeric-bridge-extend" | "--numeric-bridge-extend-replay") => {
            let [old, hash, tail @ ..] = rest else {
                return Err(USAGE.into());
            };
            let prior =
                dependencies::Model::fit(std::str::from_utf8(&pinned(old, hash, 1 << 20)?)?)
                    .map_err(|e| format!("prior lesson {e:?}"))?;
            (Some(prior), tail)
        }
        _ => return Err(USAGE.into()),
    };
    let trace = match (cmd.to_string_lossy().ends_with("-replay"), rest) {
        (false, []) => None,
        (true, [trace, key]) => Some(pinned(trace, key, 128 << 20)?),
        _ => return Err(USAGE.into()),
    };
    let m = Model::fit(std::str::from_utf8(&pinned(labels, pin, 4 << 20)?)?)
        .map_err(|e| format!("unit-flow lesson {e:?}"))?;
    let mode: Mode = serde_json::from_value(serde_json::Value::String(
        mode.to_str().ok_or(USAGE)?.into(),
    ))?;
    if matches!(
        cmd.to_str(),
        Some("--numeric-bridge-audit" | "--numeric-bridge-audit-replay")
    ) {
        let policy = serde_json::from_value(serde_json::Value::String(
            limit.to_str().ok_or(USAGE)?.into(),
        ))?;
        let requests = pinned(docs, doc_pin, 128 << 20)?;
        return decisions(&requests, trace, |d| {
            Ok(serde_json::to_vec(&m.audit(
                &d.question,
                &d.passage,
                mode,
                policy,
            ))?)
        });
    }
    let budget = limit.to_str().ok_or(USAGE)?.parse::<usize>()?;
    let requests = pinned(docs, doc_pin, 128 << 20)?;
    decisions(&requests, trace, |d| {
        if let Some(old) = &prior {
            return Ok(serde_json::to_vec(&m.extend(
                old,
                &d.question,
                &d.passage,
                mode,
                budget,
            ))?);
        }
        Ok(serde_json::to_vec(&m.solve(
            &d.question,
            &d.passage,
            mode,
            budget,
        ))?)
    })
}

#[path = "dependencies.rs"]
mod dependencies;
#[path = "necessity.rs"]
mod necessity;
const USAGE: &str = concat!(
    "--numeric-bridge[-extend][-replay] LABELS PIN DOCS PIN all|local|units|both GATES [PRIOR PIN] [TRACE PIN] | ",
    "--numeric-bridge-audit[-replay] LABELS PIN DOCS PIN all|local|units|both strict|isolate [TRACE PIN] | ",
    "--numeric-dependencies[-inventory|-guard][-replay] LABELS PIN DOCS PIN surface|references|factors|both [GATES | PRIOR PIN POLICY] [TRACE PIN] | ",
    "--numeric-necessity[-replay|-inventory|-shadow] LABELS PIN DOCS PIN all|local|links|joint [TRACE PIN | ROLES PIN GATES | OPS PIN BANK PIN] | ",
    "--numeric-bindings[-replay] LABELS PIN ROLES PIN DOCS PIN OPS PIN BANK PIN GATES prior|people|pairs|total|rate|all [TRACE PIN] | ",
    "--numeric-comparisons[-replay] LABELS PIN DOCS PIN OPS PIN BANK PIN GATES off|local|forward|both [TRACE PIN] | ",
    "--numeric-transfers[-replay] TRAIN PIN DOCS PIN GATES surface|time|group|both [TRACE PIN] | ",
    "--numeric-characterize[-profile|-brief|-replay] TRAIN PIN DOCS PIN GATES off|lexical|structure|fixed|learned [TRACE PIN] | ",
    "--numeric-scope-guard ROLES PIN CANDIDATE PIN PANEL PIN GATES | ",
    "--numeric-scope-read ROLES PIN DOCS PIN GATES | --numeric-scope-profile ROLES PIN DOCS PIN GATES | --numeric-scope-replay ROLES PIN DOCS PIN GATES TRACE PIN | ",
    "--numeric-fit TRAIN PIN NEW | --numeric-fit-linked TRAIN PIN NEW | ",
    "--numeric-eval OPS PIN EXAM PIN | --numeric-read OPS PIN JOURNAL | ",
    "--numeric-read-pinned OPS PIN JOURNAL PIN | --numeric-read-anf OPS PIN JOURNAL PIN | --numeric-read-ir OPS PIN JOURNAL PIN",
    " (optional final --checked-numbers for read/eval, --extended-numbers for scalar read/eval)",
    " | --numeric-calc EXPRESSION [fr|en] | --numeric-plan-fit TRAIN PIN NEW | --numeric-relation-fit TRAIN PIN NEW",
    " | --numeric-plan-read OPS PIN JOURNAL PIN BANK PIN | --numeric-plan-eval OPS PIN EXAM PIN BANK PIN",
    " | --numeric-plan-audit OPS PIN EXAM PIN BANK PIN",
    " | --numeric-skill-fit TRAIN PIN BASE PIN NEW",
    " | --numeric-constraint-bank BASE PIN MODE NEW",
    " | --numeric-witness-bank BASE PIN MODE NEW",
    " | --numeric-lesson-probes TRAIN PIN BANK PIN",
    " | --numeric-plan-guard OPS PIN EXAM PIN BASE PIN CANDIDATE PIN"
);

pub(super) fn run(args: &[OsString]) -> Result<()> {
    if args
        .first()
        .is_some_and(|s| s.to_string_lossy().starts_with("--numeric-bindings"))
    {
        return bound_counts(args);
    }
    if args
        .first()
        .is_some_and(|s| s.to_string_lossy().starts_with("--numeric-comparisons"))
    {
        return compare_counts(args);
    }
    if matches!(
        args.first().and_then(|c| c.to_str()),
        Some(
            "--numeric-bridge"
                | "--numeric-bridge-replay"
                | "--numeric-bridge-extend"
                | "--numeric-bridge-extend-replay"
                | "--numeric-bridge-audit"
                | "--numeric-bridge-audit-replay"
        )
    ) {
        return bridge(args);
    }
    if args
        .first()
        .is_some_and(|s| s.to_string_lossy().starts_with("--numeric-dependencies"))
    {
        return dependencies::run(args);
    }
    if args
        .first()
        .is_some_and(|s| s.to_string_lossy().starts_with("--numeric-necessity"))
    {
        return necessity::run(args);
    }
    if args.first().is_some_and(|s| {
        s.to_string_lossy().starts_with("--numeric-characterize")
            || s.to_string_lossy().starts_with("--numeric-transfers")
    }) {
        return characterize(args);
    }
    if let [cmd, old, old_pin, new, new_pin, cases, cases_pin, budget] = args {
        if cmd == "--numeric-scope-guard" {
            use sml_tutor::episodic::operations::extended::ir::scoped::Model;
            let fit = |path, pin| -> Result<Model> {
                let bytes = pinned(path, pin, 1 << 20)?;
                Model::fit(std::str::from_utf8(&bytes)?)
                    .map_err(|e| format!("role lesson {e:?}").into())
            };
            let before = fit(old, old_pin)?;
            let candidate = fit(new, new_pin)?;
            let panel = pinned(cases, cases_pin, 128 << 20)?;
            let gates = budget.to_str().ok_or(USAGE)?.parse::<usize>()?;
            let report = before.review(&candidate, std::str::from_utf8(&panel)?, gates)?;
            println!("{}", serde_json::to_string(&report)?);
            if !report.passes {
                return Err("scope retention failed or insufficient acquisition".into());
            }
            return Ok(());
        }
    }
    if args.first().is_some_and(|s| {
        s == "--numeric-scope-read"
            || s == "--numeric-scope-replay"
            || s == "--numeric-scope-profile"
    }) {
        return scoped(args);
    }

    if let [cmd, raw, lang @ ..] = args {
        if cmd == "--numeric-calc" {
            let fr = match lang {
                [] => false,
                [l] if l == "fr" => true,
                [l] if l == "en" => false,
                _ => return Err(USAGE.into()),
            };
            println!(
                "{}",
                calculate(raw.to_str().ok_or("expression")?, fr)
                    .ok_or("unsupported or undefined expression")?
            );
            return Ok(());
        }
    }
    match args {
        [cmd, train, pin, base, bank_pin] if cmd == "--numeric-lesson-probes" => {
            let bank = load_bank(base, bank_pin)?;
            let input = pinned(train, pin, 128 << 20)?;
            let probes = bank.lesson_probes(std::str::from_utf8(&input)?)?;
            let mut out = std::io::stdout().lock();
            for probe in &probes {
                serde_json::to_writer(&mut out, probe)?;
                writeln!(out)?;
            }
            eprintln!("probes={} promotion=none", probes.len());
            return Ok(());
        }
        [cmd, base, pin, mode, out]
            if cmd == "--numeric-constraint-bank" || cmd == "--numeric-witness-bank" =>
        {
            let parent = load_bank(base, pin)?;
            let mode = mode.to_str().ok_or(USAGE)?;
            let bank = if cmd == "--numeric-witness-bank" {
                parent.with_witnesses(mode)?
            } else {
                parent.with_constraints(mode)?
            };
            let bytes = bank.encode().ok_or("oversized bank")?;
            let mut file = File::create_new(out)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            println!(
                "bytes={} sha256={} promotion=none",
                bytes.len(),
                Digest::of(&bytes).to_hex()
            );
            return Ok(());
        }
        [cmd, src, pin, base, base_pin, out] if cmd == "--numeric-skill-fit" => {
            let parent = load_bank(base, base_pin)?;
            let input = pinned(src, pin, 128 << 20)?;
            let bank = parent.fit_skills(std::str::from_utf8(&input)?)?;
            let bytes = bank.encode().ok_or("oversized bank")?;
            let mut file = File::create_new(out)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            println!(
                "bytes={} sha256={} promotion=none",
                bytes.len(),
                Digest::of(&bytes).to_hex()
            );
            return Ok(());
        }
        [cmd, src, pin, out] if cmd == "--numeric-plan-fit" || cmd == "--numeric-relation-fit" => {
            let input = pinned(src, pin, 128 << 20)?;
            let data = std::str::from_utf8(&input)?;
            let bank = if cmd == "--numeric-plan-fit" {
                PlanBank::fit(data)
            } else {
                PlanBank::fit_relations(data)
            }?;
            let bytes = bank.encode().ok_or("oversized bank")?;
            let mut f = File::create_new(out)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            println!(
                "support={} bytes={} sha256={} promotion=none",
                bank.support(),
                bytes.len(),
                Digest::of(&bytes).to_hex()
            );
            return Ok(());
        }
        [cmd, ops, pin, input, digest, base, old_pin, candidate, new_pin]
            if cmd == "--numeric-plan-guard" =>
        {
            let sel = model(ops, pin)?;
            let baseline = load_bank(base, old_pin)?;
            let next = load_bank(candidate, new_pin)?;
            let data = pinned(input, digest, 128 << 20)?;
            let report = baseline.retention(&next, &sel, std::str::from_utf8(&data)?)?;
            println!("{}", serde_json::to_string(&report)?);
            if !report.preserved() {
                return Err("numeric retention failed or no baseline acquisition".into());
            }
            return Ok(());
        }
        [cmd, ops, pin, input, digest, path, bank_pin]
            if cmd == "--numeric-plan-read"
                || cmd == "--numeric-plan-eval"
                || cmd == "--numeric-plan-audit" =>
        {
            let sel = model(ops, pin)?;
            let bank = load_bank(path, bank_pin)?;
            let data = pinned(input, digest, 128 << 20)?;
            if cmd == "--numeric-plan-audit" {
                let score = bank.audit(&sel, std::str::from_utf8(&data)?, |d| {
                    println!(
                        "{}",
                        serde_json::to_string(&d).expect("serializable diagnostic")
                    )
                })?;
                eprintln!("{score:?}");
            } else if cmd == "--numeric-plan-eval" {
                println!("{:?}", bank.evaluate(&sel, std::str::from_utf8(&data)?)?);
            } else {
                replay(
                    &sel,
                    BufReader::new(data.as_slice()),
                    false,
                    false,
                    true,
                    Some(&bank),
                )?
            }
            return Ok(());
        }
        _ => (),
    }
    let extended = args.last().is_some_and(|x| x == "--extended-numbers");
    let (args, checked) = match args {
        [rest @ .., _] if extended => (rest, false),
        [rest @ .., flag] if flag == "--checked-numbers" => (rest, true),
        _ => (args, false),
    };
    let load = |path: &OsString, pin: &OsString| -> Result<Selector> {
        let sel = model(path, pin)?;
        Ok(if checked {
            sel.with_checked_numbers()
        } else {
            sel
        })
    };
    match args {
        [cmd, src, pin, out]
            if !extended
                && !checked
                && (cmd == "--numeric-fit" || cmd == "--numeric-fit-linked") =>
        {
            let data = pinned(src, pin, 128 << 20)?;
            let text = std::str::from_utf8(&data)?;
            let (selector, counts) = if cmd == "--numeric-fit-linked" {
                fit_linked(text)
            } else {
                fit(text)
            }?;
            let weights = selector.encode();
            let sha = Digest::of(&weights);
            let mut f = File::create_new(out)?;
            f.write_all(&weights)?;
            f.sync_all()?;
            println!(
                "unique={counts:?} bytes={} sha256={} promotion=none",
                weights.len(),
                sha.to_hex()
            );
        }
        [cmd, weights, pin, data, expected] if cmd == "--numeric-eval" => {
            let sel = load(weights, pin)?;
            let data = pinned(data, expected, 128 << 20)?;
            let input = std::str::from_utf8(&data)?;
            if extended {
                println!("{:?}", sel.evaluate_extended(input)?);
            } else {
                println!("{:?}", sel.evaluate(input)?);
            }
        }
        [cmd, weights, pin, file] if cmd == "--numeric-read" => {
            let journal = File::open(file)?;
            if !journal.metadata()?.is_file() {
                return Err("regular journal".into());
            }
            replay(
                &load(weights, pin)?,
                BufReader::new(journal),
                false,
                false,
                extended,
                None,
            )?;
        }
        [cmd, weights, pin, file, journal_pin]
            if cmd == "--numeric-read-pinned"
                || (!extended && (cmd == "--numeric-read-anf" || cmd == "--numeric-read-ir")) =>
        {
            let selector = load(weights, pin)?;
            let journal = pinned(file, journal_pin, 128 << 20)?;
            replay(
                &selector,
                BufReader::new(journal.as_slice()),
                cmd == "--numeric-read-anf" || cmd == "--numeric-read-ir",
                cmd == "--numeric-read-ir",
                extended,
                None,
            )?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_line_delimiters_are_removed() {
        let data = "count?\t5 books.\t5\nsum?\t5 books. 2 books.\t7\ngap?\t5 books. 2 books.\t3\n";
        let selector = fit(data).unwrap().0;
        for bad in [
            "M\t1\t7 things.\t\nQ\t-\tcount?\n",
            "M\t1\t7 items.\nQ\t-\t  \n",
            "M\t1\t7 things.\nQ\t-\tcount?\t\n",
            "M\t1\t7 items.\nQ\t-\tcount?",
        ] {
            assert!(replay(&selector, bad.as_bytes(), false, false, false, None).is_err());
        }
        assert!(replay(
            &selector,
            b"M\t1\t7 things.\r\nQ\t-\tcount?\r\n".as_slice(),
            false,
            false,
            false,
            None
        )
        .is_ok());
    }
}
