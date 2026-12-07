//! QWL-07A6 software bench: frozen arms on synthetic dev or qual corpora.
//!
//! ```text
//! sml-qwl07a-bench --split dev|qual [--seeds 1,2,3] [--sizes 64,256,1024]
//! ```
//!
//! Output: three TSV sections (corpora, accuracy, costs) on stdout. The split
//! label is on every row. Software-only, no model in the loop.

use std::process::ExitCode;

use sml_qwl07::assoc::bench::{
    cost_row, run_arm, tsv_rows, ArmSpec, Corpus, Split, COST_HEADER, TSV_HEADER,
};

fn parse_list(value: &str) -> Result<Vec<u64>, String> {
    value
        .split(',')
        .map(|s| s.trim().parse::<u64>().map_err(|e| format!("{s}: {e}")))
        .collect()
}

fn main() -> ExitCode {
    let mut split = None;
    let mut seeds: Option<Vec<u64>> = None;
    let mut sizes = vec![64, 256, 1024];
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next();
        let result = match (arg.as_str(), value.as_deref()) {
            ("--split", Some("dev")) => {
                split = Some(Split::Development);
                Ok(())
            }
            ("--split", Some("qual")) => {
                split = Some(Split::Qualification);
                Ok(())
            }
            ("--seeds", Some(v)) => parse_list(v).map(|l| seeds = Some(l)),
            ("--sizes", Some(v)) => parse_list(v).map(|l| sizes = l),
            _ => Err(format!("unknown or incomplete argument {arg}")),
        };
        if let Err(e) = result {
            eprintln!(
                "{e}\nusage: sml-qwl07a-bench --split dev|qual [--seeds 1,2] [--sizes 64,256]"
            );
            return ExitCode::from(2);
        }
    }
    let Some(split) = split else {
        eprintln!("--split dev|qual is required");
        return ExitCode::from(2);
    };
    // Protocol v2 defaults. Qualification seeds 1,2,3 were consumed by the
    // v1 run (no payload check) and must not be reused as independent.
    let seeds = seeds.unwrap_or_else(|| match split {
        Split::Development => vec![1, 2, 3],
        Split::Qualification => vec![101, 102, 103],
    });
    println!("# protocol=qwl07a6-v2 (payload check); qual seeds 1-3 consumed by v1");
    println!(
        "# QWL-07A6 software bench; split={}; synthetic corpora; no model in the loop",
        split.label()
    );
    println!(
        "# arms (frozen): {}",
        ArmSpec::FROZEN.map(ArmSpec::label).join(",")
    );
    println!("## corpora\nsplit\tseed\tfacts\tops\tqueries\tsha256");
    let mut corpora = Vec::new();
    for &seed in &seeds {
        for &size in &sizes {
            let c = Corpus::generate(split, seed, size as usize);
            let fp: String = c.fingerprint().iter().map(|b| format!("{b:02x}")).collect();
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                split.label(),
                seed,
                c.facts,
                c.ops.len(),
                c.queries.len(),
                fp
            );
            corpora.push(c);
        }
    }
    let mut results = Vec::new();
    for c in &corpora {
        for spec in ArmSpec::FROZEN {
            match run_arm(spec, c) {
                Ok(r) => results.push(r),
                Err(e) => {
                    eprintln!("arm {} failed: {e}", spec.label());
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    println!("## accuracy\n{TSV_HEADER}");
    for r in &results {
        for row in tsv_rows(r) {
            println!("{row}");
        }
    }
    println!("## costs\n{COST_HEADER}");
    for r in &results {
        println!("{}", cost_row(r));
    }
    ExitCode::SUCCESS
}
