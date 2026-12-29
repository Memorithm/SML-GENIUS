//! Offline contrast panel. No model weights, output admission, or historical data.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::semantic_transform::{
    Pair, Tutor,
};
use std::io::{self, BufRead, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    family: u64,
    before: String,
    after: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut train = Vec::new();
    for (x, y) in [("Ada", "Bea"), ("Bea", "Ada"), ("Ada", "Clara")] {
        for received in [false, true] {
            for n in [3, 4] {
                for i in ["rings", "books"] {
                    let after = if received {
                        format!("{x} received {n} {i} from {y}.")
                    } else {
                        format!("{x} gave {n} {i} to {y}.")
                    };
                    for present in [false, true] {
                        let after = if present {
                            after
                                .replace("received", "receives")
                                .replace("gave", "gives")
                        } else {
                            after.clone()
                        };
                        train.push(Pair {
                            family: 1,
                            before: "Ada gave 3 rings to Bea.".into(),
                            after,
                        });
                    }
                }
            }
        }
    }
    let tutor = Tutor::fit(&train).ok_or("training rejected")?;
    let mut input = io::stdin().lock();
    for row in 0..=128 {
        let mut line = Vec::new();
        let count = (&mut input).take(4097).read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        if row == 128 || count > 4096 {
            return Err("diagnostic input exceeds bound".into());
        }
        let i: Input = serde_json::from_slice(&line)?;
        let result = tutor.examine(&Pair {
            family: i.family,
            before: i.before,
            after: i.after,
        });
        println!("{}", serde_json::to_string(&result)?);
    }
    Ok(())
}
