//! `episodic_image READER SYNTAX JUDGE NEW_IMAGE` joins the lessons into the
//! single file that `sml-tutor-a5 --episodic-read` verifies, and prints its pin.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{engine::Engine, inference::Judge, reader::Reader, syntax::Syntax};
use std::{error::Error, fs, io::Write};

fn main() -> Result<(), Box<dyn Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [reader, syntax, judge, out] = a.as_slice() else {
        return Err("READER SYNTAX JUDGE NEW_IMAGE".into());
    };
    let engine = Engine {
        reader: Reader::decode(&fs::read(reader)?).ok_or("reader")?,
        syntax: Syntax::decode(&fs::read(syntax)?).ok_or("syntax")?,
        judge: Judge::decode(&fs::read(judge)?).ok_or("judge")?,
    };
    let b = engine.encode();
    Engine::decode(&b).ok_or("the image does not read back")?;
    fs::File::create_new(out)?.write_all(&b)?;
    println!("{} {}", Digest::of(&b).to_hex(), b.len());
    Ok(())
}
