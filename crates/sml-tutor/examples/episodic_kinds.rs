//! Lesson: compile noun kinds and a French to English word map.
//!
//! `episodic_kinds INDEX_NOUN DATA_NOUN CORPUS NEW_OUTPUT`. The first two
//! files are the WordNet noun files. `B` rows of the corpus are translated
//! sentence pairs; words are linked by mutual best association.
use sml_tutor::episodic::{
    kinds::{concept, Kinds},
    lexicon,
    text::{lemma, stop, tokenize},
};
use std::{collections::HashMap, error::Error, fs};

/// Synsets so general that membership says nothing.
const ABSTRACT: &[&str] = &[
    "entity",
    "object",
    "whole",
    "abstraction",
    "matter",
    "thing",
    "unit",
    "artifact",
    "attribute",
    "relation",
    "group",
    "causal_agent",
    "physical_entity",
    "psychological_feature",
    "instrumentality",
    "measure",
    "state",
    "act",
    "event",
    "living_thing",
    "organism",
    "content",
    "part",
    "substance",
    "cause",
    "agent",
    "being",
    "set",
    "point",
    "form",
    "body",
    "way",
    "end",
    "line",
];

fn main() -> Result<(), Box<dyn Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [index, data, corpus, output] = a.as_slice() else {
        return Err("INDEX_NOUN DATA_NOUN CORPUS NEW_OUTPUT".into());
    };
    let mut words: HashMap<u32, Vec<String>> = HashMap::new();
    let mut up: HashMap<u32, Vec<u32>> = HashMap::new();
    for l in fs::read_to_string(data)?
        .lines()
        .filter(|l| !l.starts_with(' '))
    {
        let f: Vec<&str> = l.split(" | ").next().unwrap_or(l).split(' ').collect();
        let id: u32 = f[0].parse()?;
        let n = usize::from_str_radix(f[3], 16)?;
        words.insert(id, (0..n).map(|i| f[4 + 2 * i].to_lowercase()).collect());
        let p = 4 + 2 * n;
        let m: usize = f[p].parse()?;
        for q in f[p + 1..]
            .chunks(4)
            .take(m)
            .filter(|q| q[0] == "@" || q[0] == "@i")
        {
            up.entry(id).or_default().push(q[1].parse()?);
        }
    }
    let mut pairs = Vec::new();
    for l in fs::read_to_string(index)?
        .lines()
        .filter(|l| !l.starts_with(' '))
    {
        let f: Vec<&str> = l.split_whitespace().collect();
        let word = f[0];
        if word.len() < 3 || word.contains(|c: char| !c.is_alphabetic()) {
            continue;
        }
        let n: usize = f[2].parse()?;
        // The most frequent sense. Rarer ones make a net a garment.
        let senses: Vec<u32> = f[f.len() - n..]
            .iter()
            .take(1)
            .filter_map(|v| v.parse().ok())
            .collect();
        let mut layer = senses;
        for _ in 0..7 {
            layer = layer
                .iter()
                .flat_map(|s| up.get(s).cloned().unwrap_or_default())
                .collect();
            layer.retain(|s| !words[s].iter().any(|w| ABSTRACT.contains(&w.as_str())));
            for w in layer
                .iter()
                .flat_map(|s| &words[s])
                .filter(|w| !w.contains(['_', '-']))
            {
                pairs.push((concept(word), concept(w)));
            }
        }
    }
    pairs.retain(|p| p.0 != p.1);

    let raw = fs::read_to_string(corpus)?;
    let mut id: HashMap<String, u32> = HashMap::new();
    let mut names: Vec<(String, u32)> = Vec::new();
    let mut read = |s: &str, side: &str| -> Vec<u32> {
        let mut v: Vec<u32> = tokenize(s)
            .iter()
            .filter(|t| !stop(&t.lower) && t.lower.len() > 2)
            .map(|t| {
                let k = format!("{side}{}", t.lower);
                *id.entry(k).or_insert_with(|| {
                    names.push((t.lower.clone(), 0));
                    names.len() as u32 - 1
                })
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        for &i in &v {
            names[i as usize].1 += 1;
        }
        v
    };
    let mut rows = Vec::new();
    for l in raw.lines().filter(|l| l.starts_with("B\t")) {
        let f: Vec<&str> = l.split('\t').collect();
        rows.push((read(f[1], "e:"), read(f[2], "f:")));
    }
    let mut cells: Vec<u64> = Vec::new();
    for (e, f) in rows.iter().filter(|r| r.0.len() < 25 && r.1.len() < 30) {
        for x in e.iter().filter(|x| names[**x as usize].1 > 3) {
            cells.extend(
                f.iter()
                    .filter(|y| names[**y as usize].1 > 3)
                    .map(|y| u64::from(*x) << 32 | u64::from(*y)),
            );
        }
    }
    cells.sort_unstable();
    let mut best: HashMap<u32, (f64, u32)> = HashMap::new();
    let mut i = 0;
    while i < cells.len() {
        let j = i + cells[i..].partition_point(|v| *v == cells[i]);
        let (x, y) = ((cells[i] >> 32) as u32, cells[i] as u32);
        let n = (j - i) as f64;
        if n >= 3. {
            let s = 2. * n / f64::from(names[x as usize].1 + names[y as usize].1);
            for (a, b) in [(x, y), (y, x)] {
                let v = best.entry(a).or_insert((0., b));
                if s > v.0 {
                    *v = (s, b);
                }
            }
        }
        i = j;
    }
    let mut links = Vec::new();
    for (&y, &(s, x)) in &best {
        let french = id_side(&names, &id, y);
        if french && s > 0.25 && best.get(&x).is_some_and(|v| v.1 == y || s > 0.5) {
            links.push((
                s,
                concept(&names[y as usize].0),
                names[x as usize].0.clone(),
            ));
            if [
                "voiture",
                "bijoux",
                "pompe",
                "collier",
                "vélo",
                "roulement",
                "panne",
            ]
            .contains(&names[y as usize].0.as_str())
            {
                println!("{} -> {} {s:.2}", names[y as usize].0, names[x as usize].0);
            }
        }
    }
    // The strongest association names the concept.
    links.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut seen = std::collections::HashSet::new();
    let known: std::collections::HashSet<u32> = id
        .iter()
        .filter(|(k, _)| k.starts_with("e:"))
        .filter(|(_, i)| names[**i as usize].1 > 200)
        .map(|(k, _)| concept(&k[2..]))
        .collect();
    let map: Vec<(u32, String)> = links
        .into_iter()
        .filter(|l| l.1 != concept(&l.2) && !known.contains(&l.1) && seen.insert(l.1))
        .map(|l| (l.1, lexicon::concept(&lemma(&l.2)).to_owned()))
        .collect();
    let k = Kinds::new(pairs, map.clone());
    let image = k.encode();
    println!(
        "pairs={} words={} bytes={} sha256={}",
        k.len(),
        map.len(),
        image.len(),
        sml_tutor::hash::Digest::of(&image).to_hex()
    );
    fs::write(output, image)?;
    Ok(())
}
fn id_side(names: &[(String, u32)], id: &HashMap<String, u32>, i: u32) -> bool {
    id.get(&format!("f:{}", names[i as usize].0)) == Some(&i)
}
