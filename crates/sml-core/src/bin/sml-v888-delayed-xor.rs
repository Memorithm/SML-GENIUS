//! Delayed-XOR campaign on one V888-BOOL-0.2a source case (CSP / V888-BOOL).
//!
//! Usage: `sml-v888-delayed-xor CASE_DIR [ARM...]`
//!
//! `CASE_DIR` holds `nodes.tsv`, `ports.tsv` and `<arm>.edges.tsv` as produced
//! by the SciRust BOOL-0.2a subset/control qualification. The default arms are
//! the reference graph and its four matched controls. Results go to stdout as
//! TSV; `#` lines carry the protocol and input SHA-256 identities.
//!
//! No raw V888 data is read, nothing is trained beyond the bounded readouts,
//! and no topology-advantage verdict is computed here.

use sml_core::elastic_ngram_paged_sha::sha256;
use sml_core::v888_delayed_xor::{
    affine_span, evaluate, hex, parse_edges, parse_nodes, parse_original_ports,
    protocol_sha256_hex, Accounting, Rail, Source, XorGraph, XorScore, DELAYS, PROTOCOL_ID,
    READOUT_BITS,
};
use std::path::Path;

const DEFAULT_ARMS: [&str; 5] = [
    "reference",
    "edge_count",
    "degree",
    "degree_reciprocal",
    "degree_reciprocal_block",
];
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

fn read(path: &Path) -> Result<(String, String), Box<dyn std::error::Error>> {
    let size = std::fs::metadata(path)?.len();
    if size > MAX_FILE_BYTES {
        return Err(format!("{} exceeds input byte budget", path.display()).into());
    }
    let bytes = std::fs::read(path)?;
    let digest = hex(&sha256(&bytes));
    Ok((String::from_utf8(bytes)?, digest))
}

fn row(case: &str, arm: &str, s: &XorScore, a: &Accounting) -> String {
    format!(
        "{case}\t{arm}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.6}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        s.source.name(),
        s.readout.name(),
        s.delay,
        s.train_correct,
        s.train_total,
        s.test_correct,
        s.test_total,
        s.test_correct as f64 / s.test_total as f64,
        s.gf2_conflicts,
        s.gf2_rank,
        a.ticks,
        a.edge_visits,
        a.arriving_events,
        a.active_node_ticks,
        a.clipped,
        a.state_bytes,
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        return Err("usage: sml-v888-delayed-xor CASE_DIR [ARM...]".into());
    };
    let dir = Path::new(dir);
    let case = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("case directory needs a UTF-8 name")?;
    let arms: Vec<&str> = if args.len() > 1 {
        args[1..].iter().map(String::as_str).collect()
    } else {
        DEFAULT_ARMS.to_vec()
    };
    if arms
        .iter()
        .any(|a| a.is_empty() || !a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        return Err("arm names must be [A-Za-z0-9_]+".into());
    }

    let (nodes_text, nodes_sha) = read(&dir.join("nodes.tsv"))?;
    let (ports_text, ports_sha) = read(&dir.join("ports.tsv"))?;
    let ids = parse_nodes(&nodes_text)?;
    let ports = parse_original_ports(&ports_text, ids.len())?;

    println!("# schema={PROTOCOL_ID}");
    println!("# protocol_sha256={}", protocol_sha256_hex());
    println!(
        "# case={case} nodes={} ports={ports:?} readout_bits={READOUT_BITS}",
        ids.len()
    );
    println!("# sha256 nodes.tsv={nodes_sha}");
    println!("# sha256 ports.tsv={ports_sha}");
    println!("# claims: topology_advantage=false biological=false promotion=false");
    println!(
        "case\tarm\tsource\treadout\tdelay\ttrain_correct\ttrain_total\ttest_correct\ttest_total\t\
         test_accuracy\tgf2_conflicts\tgf2_rank\tticks\tedge_visits\tarriving_events\t\
         active_node_ticks\tclipped\tstate_bytes"
    );

    let mut controls_done = false;
    for arm in arms {
        let (edges_text, edges_sha) = read(&dir.join(format!("{arm}.edges.tsv")))?;
        let edges = parse_edges(&edges_text, ids.len())?;
        let graph = XorGraph::new(ids.clone(), &edges, ports)?;
        println!(
            "# sha256 {arm}.edges.tsv={edges_sha} edges={}",
            graph.edges()
        );
        if !controls_done {
            for source in [Source::ShiftRegister, Source::NoReservoir] {
                let (scores, acc) = evaluate(&graph, source)?;
                for s in &scores {
                    println!("{}", row(case, "-", s, &acc));
                }
            }
            controls_done = true;
        }
        // Exact GF(2) span diagnostic (affine rail): 1/1 = in span, 0/1 = not.
        let span = affine_span(&graph);
        let bit = |x: bool| usize::from(x);
        for (k, &(a_in, target_in)) in span.delays.iter().enumerate() {
            let d = DELAYS[k];
            for (name, value) in [
                ("span_target", target_in),
                ("span_a_delayed", a_in),
                ("span_b_now", span.b_now),
            ] {
                println!(
                    "{case}\t{arm}\tspan_affine\t{name}\t{d}\t0\t0\t{}\t1\t{}.000000\t0\t{}\t0\t0\t0\t0\t0\t0",
                    bit(value),
                    bit(value),
                    span.rank
                );
            }
        }
        for rail in Rail::ALL {
            let (scores, acc) = evaluate(&graph, Source::Reservoir(rail))?;
            for s in &scores {
                println!("{}", row(case, arm, s, &acc));
            }
        }
    }
    Ok(())
}
