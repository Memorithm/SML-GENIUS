//! Reproducible BCD-8 mechanism panel. No wall-clock claims.
use sml_core::boolean_causal_qualification::{run_panel, Arm};

fn main() {
    println!("seed,task,cap,arm,accepted,trials,gate_evaluations,test_errors,test_steps,baseline_errors,input_reads,coefficient_bits,coefficient_words,serving_parity");
    for trial in run_panel().expect("fixed qualification panel") {
        let arms: [(&str, &Arm); 3] = [
            ("bcd", &trial.bcd),
            ("unpruned", &trial.unpruned),
            ("shuffled", &trial.shuffled),
        ];
        for (name, arm) in arms {
            println!(
                "{},{:?},{},{},{},{},{},{},{},{},{},{},{},{}",
                trial.seed,
                trial.task,
                trial.cap,
                name,
                arm.accepted,
                arm.trials,
                arm.search_gate_evaluations,
                arm.test_errors,
                arm.test_steps,
                trial.baseline_test_errors,
                arm.serving.input_reads,
                arm.serving.coefficient_bits,
                arm.serving.coefficient_words,
                trial.serving_parity,
            );
        }
    }
}
