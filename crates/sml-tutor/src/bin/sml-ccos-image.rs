//! Model assembly and private TRAIN-only supervised re-examination.
use sml_core::tutor::hash::Digest;
use sml_tutor::ccos::{
    image,
    lesson::{rehearse, Case},
};
use std::{fs, io::Write, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn rows(raw: &str) -> Result<Vec<Case<'_>>> {
    raw.lines()
        .map(|line| {
            let v: Vec<_> = line.split('\t').collect();
            let [lang, p, h, y] = v.as_slice() else {
                return Err("lesson columns".into());
            };
            Ok(Case {
                language: lang.parse()?,
                premise: p,
                hypothesis: h,
                label: y.parse()?,
            })
        })
        .collect()
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode,source,pin,out] if mode=="upgrade-time"=>{
            let id=image::upgrade_time(Path::new(source),Digest::from_hex(pin).ok_or("source pin")?,Path::new(out))?;
            println!("{}",id.to_hex());
        }
        [mode,source,pin,out] if mode=="upgrade-e8"=>{
            let id=image::upgrade(Path::new(source),Digest::from_hex(pin).ok_or("source pin")?,Path::new(out))?;
            println!("{}",id.to_hex());
        }
        [mode, lab, weights, out] if mode == "pack" => {
            let pin = image::pack(Path::new(lab), Path::new(weights), Path::new(out))?;
            println!("{}", pin.to_hex());
        }
        [mode, path, pin, train, controls, new] if mode == "review" => {
            let model =
                image::Image::open(Path::new(path), Digest::from_hex(pin).ok_or("model pin")?)?;
            let a = fs::read_to_string(train)?;
            let b = fs::read_to_string(controls)?;
            let trial = rehearse(&model.experts, &rows(&a)?, &rows(&b)?)?;
            println!(
                "train_errors={} control={:?} retained={} promoted=false",
                trial.mistakes,
                trial.review,
                trial.candidate.is_some()
            );
            if let Some(bytes) = trial.candidate {
                let mut out = fs::File::create_new(new)?;
                out.write_all(&bytes)?;
                out.sync_all()?;
                println!("candidate={}", Digest::of(&bytes).to_hex());
            }
        }
        _ => {
            return Err(
                "upgrade-time A24 PIN NEW_IMAGE | upgrade-e8 A23 PIN NEW_IMAGE | pack LAB EXPERTS NEW_IMAGE | review IMAGE PIN TRAIN DEV NEW_CANDIDATE".into(),
            )
        }
    }
    Ok(())
}
