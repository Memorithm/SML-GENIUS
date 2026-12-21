//! Compare two pinned resident-trainer checkpoints, without writing or emitting weights.
use sml_core::{
    elastic_ngram_paged_sha::{hex, parse_hex},
    sparse_gradient_atlas::weight_audit::{compare, Probe},
};
use std::{error::Error, path::Path};

fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let [parent, parent_pin, child, child_pin, a, b, head] = args else {
        return Err("usage: sml-weight-audit PARENT PARENT_SHA CHILD CHILD_SHA A B HEAD (decimal bytes and head)".into());
    };
    let parse_pin = |pin: &str| {
        parse_hex(pin)
            .filter(|value| hex(value) == pin)
            .ok_or("expected canonical lowercase manifest SHA-256")
    };
    let parent_pin = parse_pin(parent_pin)?;
    let child_pin = parse_pin(child_pin)?;
    let receipt = compare(
        Path::new(parent),
        parent_pin,
        Path::new(child),
        child_pin,
        Probe {
            a: a.parse()?,
            b: b.parse()?,
            head: head.parse()?,
        },
    )?;
    println!("schema=sml.weight-audit/v1");
    println!("parent_sha256={}", hex(&parent_pin));
    println!("child_sha256={}", hex(&child_pin));
    println!(
        "parameters={} changed={} changed_pages={} new_touches={} previously_touched_changes={}",
        receipt.parameters,
        receipt.changed,
        receipt.changed_pages,
        receipt.new_touches,
        receipt.previously_touched_changes
    );
    println!("a={a} b={b} head={head} page={}", receipt.probe_page);
    for (feature, e) in receipt.probe_edges.into_iter().enumerate() {
        println!(
            "edge={feature} slot={} parent_touched={} child_touched={} changed={} probability_changes_when_zeroed={}",
            e.slot, e.parent_touched, e.child_touched, e.changed, e.probability_changes_when_zeroed
        );
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
}
