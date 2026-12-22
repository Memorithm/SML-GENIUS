//! Closed-loop experiment. Retrieve a year from an unlabelled TRAIN sentence,
//! mask it in a new question and verify the teacher's answer against the span.
//! Only correctly reconstructed facts are eligible for a second, harder view.
#![allow(dead_code)]
mod reader {
    include!("../../crates/sml-tutor/src/bin/sml-tutor-a5/reader.rs");
    use std::io::Write;
    include!("updates.rs");
}
use reader::Pointer;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn norm(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [pointer, qa, fr, en, output] = args.as_slice() else {
        return Err("teacher TRAIN_DEV.tsv FR.train EN.train new_directory".into());
    };
    let out = Path::new(output);
    fs::create_dir(out)?;
    let teacher = Pointer::load(Path::new(pointer))?;
    let mut student = Pointer::load(Path::new(pointer))?;
    let mut sums = vec![0.; student.weights.len()];
    let mut steps = 0u32;
    let mut seen = std::collections::BTreeSet::new();
    let mut dev = vec![];
    let corpus = fs::read_to_string(qa)?;
    for line in corpus.lines() {
        let row = line.split('\t').collect::<Vec<_>>();
        if row.len() != 5 || !matches!(row[0], "fr" | "en") || !matches!(row[1], "T" | "D") {
            return Err("only TRAIN and DEV accepted".into());
        }
        if row[1] == "D" {
            dev.push(row)
        }
    }
    for (lang, path) in [("fr", fr), ("en", en)] {
        let mut generated = 0;
        let mut accepted = 0;
        let mut previous = String::new();
        for line in BufReader::new(fs::File::open(path)?).lines() {
            let line = line?;
            for sentence in line
                .split(['.', '?', '!'])
                .map(str::trim)
                .filter(|s| (70..=260).contains(&s.len()))
                .take(12)
            {
                let mut years = sentence.split(|c: char| !c.is_alphanumeric()).filter(|s| {
                    s.len() == 4 && s.parse::<u32>().is_ok_and(|y| (1500..=2026).contains(&y))
                });
                let Some(year) = years.next() else { continue };
                if years.next().is_some()
                    || sentence.matches(year).count() != 1
                    || sentence.contains(['[', ']', '@', '{', '}'])
                {
                    continue;
                }
                let stem = sentence.replace(year, "___");
                if !seen.insert(norm(&stem)) {
                    continue;
                }
                let q = if lang == "fr" {
                    format!("Quelle année manque dans « {stem} » ?")
                } else {
                    format!("Which year is missing in “{stem}”?")
                };
                generated += 1;
                if teacher
                    .predict(&q, sentence)
                    .is_some_and(|p| &sentence[p.lo..p.hi] == year && p.margin >= 1.)
                    && !previous.contains(year)
                {
                    let hard = if steps % 2 == 0 {
                        format!("{previous}. {sentence}.")
                    } else {
                        format!("{sentence}. {previous}.")
                    };
                    if student.update(&q, &hard, year, steps, &mut sums) {
                        steps += 1;
                        accepted += 1
                    }
                }
                previous = sentence.to_string();
                break;
            }
        }
        println!("{lang} generated {generated} verified {accepted}");
    }
    if steps == 0 {
        return Err("no verified lessons".into());
    }
    for (i, w) in student.weights.iter_mut().enumerate() {
        *w -= (sums[i] / f64::from(steps)) as f32
    }
    let mut wins = 0;
    let mut losses = 0;
    let mut counts = [0usize; 2];
    for r in dev {
        counts[usize::from(r[0] == "en")] += 1;
        let ok = |model: &Pointer| {
            model
                .predict(r[2], r[3])
                .is_some_and(|p| norm(&r[3][p.lo..p.hi]) == norm(r[4]))
        };
        match (ok(&teacher), ok(&student)) {
            (true, false) => losses += 1,
            (false, true) => wins += 1,
            _ => {}
        }
    }
    if counts.contains(&0) {
        return Err("missing dev cohort".into());
    }
    let approved = losses == 0 && wins > 0;
    println!("dev {counts:?} gains {wins} losses {losses} accepted {approved}");
    if approved {
        student.save(&out.join("candidate.bin"))?;
    }
    Ok(())
}
