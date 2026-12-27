//! Independent, optional reference for the two-population tests. The
//! upstream solver file is compiled unchanged with the sole trait it uses.
//! Copy the pinned csp.rs beside this file in a temporary directory, as documented.
mod core {
    pub trait Reasoner {
        fn name(&self) -> &str;
    }
}
#[path = "csp.rs"]
mod csp;
use core::Reasoner;
use csp::CspSolver;

fn solution(n: i32, a: i32, b: i32, total: i32) -> Option<(i32, i32)> {
    let mut solver = CspSolver::new();
    assert!(!solver.name().is_empty());
    solver.add_variable("left", (0..=n).collect());
    solver.add_variable("right", (0..=n).collect());
    solver.add_constraint(move |v| v["left"] + v["right"] == n);
    solver.add_constraint(move |v| a * v["left"] + b * v["right"] == total);
    let first = solver.solve()?;
    let (x, y) = (first["left"], first["right"]);
    solver.add_constraint(move |v| v["left"] != x || v["right"] != y);
    solver.solve().is_none().then_some((x, y))
}

fn main() {
    for n in 5..=28 {
        let (a, b) = (2 + n % 3, 6 + n % 5);
        let x = (n * 7 + 1) % 11 % n;
        let y = n - x;
        for (u, v, total) in [(a, b, x * a + y * b), (a, a, n * a), (a, b, n * b + 1)] {
            let unique = solution(n, u, v, total);
            let value = |left| {
                unique
                    .map(|(i, j)| if left { i } else { j })
                    .map(|z| z.to_string())
                    .unwrap_or("I don't know.".into())
            };
            println!("A company has {n} vans and cars in total. Each van carries {u} crates. Each car carries {v} crates. The fleet carries {total} crates altogether.\tHow many vans does the company have?\t{}",value(true));
            println!("Le parc compte {n} camions et voitures en tout. Chaque voiture transporte {v} colis. Chaque camion transporte {u} colis. Le parc transporte {total} colis au total.\tCombien de voitures compte le parc ?\t{}",value(false));
        }
    }
}
