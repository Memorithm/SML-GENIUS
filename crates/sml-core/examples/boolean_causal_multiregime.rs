//! Reproduce the offline BCD-18 selector audit from the BCD-17 raw panel.
use sml_core::boolean_causal_multiregime::{audit, Case, Shape};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};

const HEADER: &str = "family,width,fan_in,horizon,sources,repeat,position,backend,elapsed_ns,logical_gates,scalar_calls,word_calls,edge_visits,buffer_entries,changed_coordinates,possible_coordinates";
const FAMILIES: [&str; 4] = ["Local", "Modular", "Dispersed", "Hub"];
const BACKENDS: [&str; 4] = ["scalar", "packed", "sparse", "hybrid"];
const REPEATS: usize = 8;
const ROWS: usize = 7168;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: boolean_causal_multiregime PANEL.csv");
    let file = BufReader::new(File::open(path).expect("open BCD17 panel"));
    let mut lines = file.lines();
    assert_eq!(lines.next().expect("header").expect("read header"), HEADER);
    let mut groups = BTreeMap::<(u64, Shape), [[Option<u64>; REPEATS]; 4]>::new();
    let mut count = 0;
    for line in lines {
        count += 1;
        assert!(count <= ROWS, "unexpected extra rows");
        let line = line.expect("read panel row");
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields.len(), 16);
        let family = FAMILIES
            .iter()
            .position(|&x| x == fields[0])
            .expect("family");
        let number = |i: usize| fields[i].parse::<usize>().expect("integer dimension");
        let shape = Shape {
            width: number(1),
            fan_in: number(2),
            horizon: number(3),
            sources: number(4),
        };
        let repeat = number(5);
        let position = number(6);
        let backend = BACKENDS
            .iter()
            .position(|&x| x == fields[7])
            .expect("backend");
        assert!(repeat < REPEATS && position < 4);
        let offset = if repeat < 4 { position } else { 3 - position };
        assert_eq!(backend, (repeat + offset) % 4);
        let elapsed = fields[8].parse::<u64>().expect("nanoseconds");
        assert!(elapsed > 0);
        let slot = &mut groups.entry((family as u64, shape)).or_default()[backend][repeat];
        assert!(slot.replace(elapsed).is_none(), "duplicate observation");
    }
    assert_eq!(count, ROWS);
    assert_eq!(groups.len(), 224);
    let mut cases = Vec::with_capacity(groups.len());
    for ((family, shape), samples) in groups {
        let times = samples.map(|values| {
            let mut values = values.map(|x| x.expect("complete eight-repeat panel"));
            values.sort_unstable();
            values[3].checked_add(values[4]).expect("median overflow")
        });
        cases.push(Case {
            family,
            shape,
            times,
        });
    }
    let report = audit(&cases).expect("valid offline audit");
    assert_eq!(report.len(), 4);
    println!("family,cases,scalar,packed,sparse,hybrid,slower_than_packed,margin_failures,packed_twice_ns,selected_twice_ns,oracle_twice_ns");
    for fold in report {
        assert_eq!(fold.cases, 56);
        println!(
            "{},{},{},{},{},{},{},{},{},{},{}",
            FAMILIES[fold.family as usize],
            fold.cases,
            fold.choices[0],
            fold.choices[1],
            fold.choices[2],
            fold.choices[3],
            fold.slower_than_packed,
            fold.margin_failures,
            fold.packed_time,
            fold.selected_time,
            fold.oracle_time,
        );
    }
}
