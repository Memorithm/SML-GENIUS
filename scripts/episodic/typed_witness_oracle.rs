//! Independent counterfactuals for SMLPLAN05. Place the unmodified csp.rs
//! from Memorithm/scirust dca85566757b298f5dc6ddfa1dcc39e516ae70c6
//! (scirust-neuro-symbolic/src/constraint) beside this file in a scratch
//! directory. Compile with rustc --edition 2021 typed_witness_oracle.rs.
//! Standard output is TSV. No teacher answer is sent to the reader.
mod core {
    pub trait Reasoner {
        fn name(&self) -> &str;
    }
}
#[path = "csp.rs"]
mod csp;
use core::Reasoner;
use csp::CspSolver;

fn unique(check: impl Fn(i32) -> bool + 'static) -> i32 {
    let mut system = CspSolver::new();
    assert!(!system.name().is_empty());
    system.add_variable("answer", (0..=2000).collect());
    system.add_constraint(move |v| check(v["answer"]));
    let answer = system.solve().expect("no admissible answer")["answer"];
    system.add_constraint(move |v| v["answer"] != answer);
    assert!(system.solve().is_none(), "multiple admissible answers");
    answer
}

fn main() {
    // For each family, ask an English question and a French one.
    // Reversing the groups must not change a weighted total. Changing
    // who arrives must change the numerator, even for equal head counts.
    for n in 3..=18 {
        let a = n + 21;
        let b = a + 15;
        let k = 2 * n;
        let j = 3 * n;
        let mean = unique(move |x| k * (x - a) == j * (b - x));
        println!("What is the average weight in grams?\t{k} parts have an average weight of {a} grams. {j} parts have an average weight of {b} grams.\t{mean}");
        println!("Quel est le poids moyen en grammes ?\t{j} pièces ont une moyenne de {b} grammes. {k} pièces ont une moyenne de {a} grammes.\t{mean}");

        let size = n * 12;
        let girls = size / 4;
        let join = 8 * n;
        let old = unique(move |x| (size + join) * x == girls * 100);
        let new = unique(move |x| (size + join) * x == (girls + join) * 100);
        assert!(old < new);
        println!("If {join} boys join the team, what percentage of members are girls?\tThe team has {size} members. 25% are girls.\t{old}");
        println!("Si {join} filles arrivent dans le groupe, quel pourcentage des membres sont des filles ?\tLe groupe a {size} membres. 25 % sont des filles.\t{new}");

        let fast = n * 6 + 30;
        let slow = fast - 12;
        let v = unique(move |x| 60 * x == 20 * fast + 40 * slow);
        println!("What was the average speed in kilometers per hour?\tA bus drives at {fast} kilometers per hour for 20 minutes then at {slow} kilometers per hour for 40 minutes.\t{v}");
        println!("Quelle est la vitesse moyenne en kilomètres par heure ?\tLe bus roule à {slow} kilomètres par heure pendant 40 minutes puis à {fast} kilomètres par heure pendant 20 minutes.\t{v}");

        let fee = n + 8;
        let days = n % 5 + 2;
        let cost = unique(move |x| x / fee == days * 3 && x % fee == 0);
        println!("How much did he spend in 3 weeks?\tHe buys lunch for ${fee} on {days} days a week.\t{cost}");
        println!("Combien a-t-il dépensé en 3 semaines ?\tIl achète son repas à {fee} euros pendant {days} jours par semaine.\t{cost}");

        let mass = n * 32;
        let final_mass = unique(move |x| (0..4).fold(x, |previous, _| 2 * previous) == mass);
        println!("How many grams are left after 4 days?\tA block weighs {mass} grams. Each day its mass decreases by 50%.\t{final_mass}");
        println!("Combien de grammes reste-t-il après 4 jours ?\tLe bloc pèse {mass} grammes. Chaque jour sa masse diminue de 50 %.\t{final_mass}");
    }
}
