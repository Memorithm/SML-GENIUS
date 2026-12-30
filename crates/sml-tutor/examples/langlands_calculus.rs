//! Replay the typed GLn abstractions and the independent Lean controls.
use sml_tutor::langlands::calculus;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 3 {
        return Err("expected LEAN CORE.jsonl".into());
    }
    let report = calculus::run(Path::new(&args[1]), Path::new(&args[2]))?;
    let json = serde_json::to_string(&report).map_err(|e| e.to_string())?;
    println!("{json}");
    Ok(())
}
