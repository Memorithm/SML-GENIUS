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
        [mode, source, source_pin, root, lang,catalog,catalog_pin,evidence,out] if mode=="attach-single-language-residual" || mode=="attach-single-language-research" => {
            let lane=match lang.as_str(){"FR"=>image::ResidualLane::French,"EN"=>image::ResidualLane::English,_=>return Err("residual lane".into())};
            let assemble=if mode=="attach-single-language-research" {image::attach_single_language_research}else{image::attach_single_language_residual};
            let id=assemble(image::SingleLanguageUpdate{source:Path::new(source),source_pin:Digest::from_hex(source_pin).ok_or("source pin")?,root:Path::new(root),catalog:Path::new(catalog),catalog_pin:Digest::from_hex(catalog_pin).ok_or("catalog pin")?,source_evidence_pin:Digest::from_hex(evidence).ok_or("source evidence pin")?,lane,output:Path::new(out)})?;
            println!("single_residual_candidate={} lane={} promoted=false",id.to_hex(),lane.tag());
        }
        [mode, source, source_pin, root, fr, fr_pin, en, en_pin, evidence, out] if mode=="attach-language-residual" => {
            let id=image::attach_language_residual(image::LanguageUpdate {
                source:Path::new(source),source_pin:Digest::from_hex(source_pin).ok_or("source pin")?,root:Path::new(root),fr_catalog:Path::new(fr),fr_catalog_pin:Digest::from_hex(fr_pin).ok_or("FR catalog pin")?,en_catalog:Path::new(en),en_catalog_pin:Digest::from_hex(en_pin).ok_or("EN catalog pin")?,source_evidence_pin:Digest::from_hex(evidence).ok_or("evidence pin")?,output:Path::new(out),
            })?;
            println!("residual_candidate={} promoted=false",id.to_hex());
        }
        [mode, source, source_pin, root, fr, fr_pin, en, en_pin, evidence, out] if mode=="continue-language" => {
            let id=image::continue_language(image::LanguageUpdate {
                source:Path::new(source),source_pin:Digest::from_hex(source_pin).ok_or("source pin")?,root:Path::new(root),fr_catalog:Path::new(fr),fr_catalog_pin:Digest::from_hex(fr_pin).ok_or("FR catalog pin")?,en_catalog:Path::new(en),en_catalog_pin:Digest::from_hex(en_pin).ok_or("EN catalog pin")?,source_evidence_pin:Digest::from_hex(evidence).ok_or("evidence pin")?,output:Path::new(out),
            })?;
            println!("candidate={} promoted=false",id.to_hex());
        }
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
                "attach-language-residual A26 PIN ROOT FR_CATALOG FR_PIN EN_CATALOG EN_PIN EVIDENCE_PIN NEW_IMAGE | continue-language A26 PIN ROOT FR_CATALOG FR_PIN EN_CATALOG EN_PIN EVIDENCE_PIN NEW_IMAGE | upgrade-time A24 PIN NEW_IMAGE | upgrade-e8 A23 PIN NEW_IMAGE | pack LAB EXPERTS NEW_IMAGE | review IMAGE PIN TRAIN DEV NEW_CANDIDATE".into(),
            )
        }
    }
    Ok(())
}
