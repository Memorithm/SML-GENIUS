//! Optional independent reference for the numeric V4 reader. Compile in
//! a temporary directory beside the pinned SciRust solver (see V4 notes).
//! Emit question, passage and answer, with no learner or corpus input.
mod core {
    pub trait Reasoner {
        fn name(&self) -> &str;
    }
}
#[path = "csp.rs"]
mod csp;
use core::Reasoner;
use csp::CspSolver;

fn solve(delta: i32, shift: i32, total: i32) -> Option<(i32, i32)> {
    let mut solver = CspSolver::new();
    assert!(!solver.name().is_empty());
    solver.add_variable("a", (0..=100).collect());
    solver.add_variable("b", (0..=100).collect());
    solver.add_constraint(move |ages| ages["a"] - ages["b"] == delta);
    solver.add_constraint(move |ages| ages["a"] + shift + ages["b"] + shift == total);
    let point = solver.solve()?;
    let (a, b) = (point["a"], point["b"]);
    solver.add_constraint(move |ages| ages["a"] != a || ages["b"] != b);
    solver.solve().is_none().then_some((a, b))
}

fn main() {
    for i in 0..24 {
        let delta = 2 + i % 9;
        let shift = 2 + i % 5;
        let earlier = 2 + i % 7;
        let total = 2 * (18 + i + shift) + delta;
        assert!(solve(delta, shift, total + 1).is_none());
        let (a, b) = solve(delta, shift, total).expect("unique solution");
        let facts = [
            format!("Carla is {delta} years older than Malik."),
            format!("In {shift} years, the sum of their ages will be {total}."),
        ];
        let fr = [
            format!("Carla a {delta} ans de plus que Malik."),
            format!("Dans {shift} ans, la somme de leurs âges sera de {total} ans."),
        ];
        for (person, age) in [("Carla", a), ("Malik", b)] {
            let past = age - earlier;
            let future = age + earlier;
            println!(
                "How old was {person} {earlier} years ago?\t{}\t{past}",
                facts.join(" ")
            );
            println!(
                "How old will {person} be in {earlier} years?\t{}\t{future}",
                facts.join(" ")
            );
            println!(
                "Quel âge avait {person} il y a {earlier} ans ?\t{}\t{past}",
                fr.join(" ")
            );
            println!(
                "Quel âge aura {person} dans {earlier} ans ?\t{}\t{future}",
                fr.join(" ")
            );
        }
    }
}
