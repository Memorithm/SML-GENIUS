#![forbid(unsafe_code)]

//! Public synthetic wiring test, not the independent Testtest or a model qualification.

use sml_core::anf::{AnfMonomial, AnfPolynomial};
use sml_core::ExecutionCounters;

const TICKS: usize = 18;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Observation {
    position: Option<i32>,
    // Observable geometry for the interval starting now, not a future outcome.
    support: Option<bool>,
}

#[derive(Clone)]
struct Episode {
    obs: [Observation; TICKS],
    // Only the scorer reads this channel.
    truth: [i32; TICKS],
}

fn scene(
    altitude: i32,
    release: usize,
    gravity: i32,
    mask: impl Fn(usize) -> bool,
    hide_support: impl Fn(usize) -> bool,
) -> Episode {
    let mut position = altitude;
    let mut velocity = 0;
    let mut truth = [0; TICKS];
    let obs = std::array::from_fn(|t| {
        truth[t] = position;
        let support = t < release;
        let output = Observation {
            position: (!mask(t)).then_some(position),
            support: (!hide_support(t)).then_some(support),
        };
        // This is the generator, not the predictor.
        if !support {
            velocity -= gravity;
        }
        position += velocity;
        output
    });
    Episode { obs, truth }
}

#[derive(Clone, Debug)]
struct Weights {
    // Fits a two-cell truth table per bit. The transform is exact for one
    // Boolean input: f(s) = f(0) XOR (f(0) XOR f(1))*s.
    bits: Vec<AnfPolynomial>,
}

fn fit<'a>(
    trajectories: impl IntoIterator<Item = &'a [Observation]>,
) -> Result<Weights, &'static str> {
    let mut sum = [0i64; 2];
    let mut count = [0i64; 2];
    for episode in trajectories {
        for window in episode.windows(3) {
            let triple = [window[0].position, window[1].position, window[2].position];
            if let ([Some(x), Some(y), Some(z)], Some(support)) = (triple, window[1].support) {
                let idx = usize::from(support);
                sum[idx] += i64::from(z) - 2 * i64::from(y) + i64::from(x);
                count[idx] += 1;
            }
        }
    }
    let mut learned = [0u16; 2];
    for (i, dst) in learned.iter_mut().enumerate() {
        if count[i] == 0 {
            return Err("unobserved support context");
        }
        *dst = (i16::try_from(sum[i] / count[i]).map_err(|_| "coefficient overflow")?) as u16;
    }
    let bits = (0..16)
        .map(|bit| {
            let off = (learned[0] >> bit) & 1 != 0;
            let on = (learned[1] >> bit) & 1 != 0;
            let terms = if off != on {
                vec![AnfMonomial::new(vec![0]).expect("canonical monomial")]
            } else {
                Vec::new()
            };
            AnfPolynomial::new(1, off, terms).expect("canonical polynomial")
        })
        .collect();
    Ok(Weights { bits })
}

impl Weights {
    fn transition(&self, support: bool) -> i32 {
        let mut counters = ExecutionCounters::default();
        let value = self.bits.iter().enumerate().fold(0u16, |n, (i, p)| {
            let bit = p.evaluate(&[support], &mut counters).expect("one input");
            n | (u16::from(bit) << i)
        });
        i32::from(value as i16)
    }
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Persistence,
    Velocity,
    Learned,
    OpenLoop,
}

struct Predictor<'a> {
    mode: Mode,
    weights: &'a Weights,
    expected: Option<i32>,
    last_visible: Option<i32>,
    velocity: i32,
}

impl<'a> Predictor<'a> {
    fn new(mode: Mode, weights: &'a Weights) -> Self {
        Self {
            mode,
            weights,
            expected: None,
            last_visible: None,
            velocity: 0,
        }
    }

    /// The current prediction is scored before this method sees the observation.
    /// The return value is the next prediction, not a corrected score at time t.
    fn observe(&mut self, o: Observation) -> Option<i32> {
        let mut current = self.expected;
        if let Some(position) = o.position {
            if current.is_none() || !matches!(self.mode, Mode::OpenLoop) {
                if let Some(previous) = self.last_visible {
                    self.velocity = position - previous;
                } else if current.is_none() {
                    self.velocity = 0;
                }
                current = Some(position);
            }
        }
        self.last_visible = o.position;
        match self.mode {
            Mode::Persistence => self.expected = current,
            Mode::Velocity => self.expected = current.map(|p| p + self.velocity),
            Mode::Learned | Mode::OpenLoop => {
                self.expected = current.zip(o.support).map(|(p, support)| {
                    self.velocity += self.weights.transition(support);
                    p + self.velocity
                });
            }
        }
        self.expected
    }
}

#[derive(Default, Debug)]
struct Scores {
    total: u32,
    issued: u32,
    exact: u32,
    absolute_error: u64,
}

impl Scores {
    fn mark(&mut self, prediction: Option<i32>, target: i32) {
        self.total += 1;
        if let Some(y) = prediction {
            self.issued += 1;
            self.exact += u32::from(y == target);
            self.absolute_error += u64::from(y.abs_diff(target));
        }
    }
}

fn predictions(episode: &Episode, mode: Mode, weights: &Weights) -> [Option<i32>; TICKS] {
    let mut predictor = Predictor::new(mode, weights);
    let mut next = None;
    std::array::from_fn(|t| {
        let before = next;
        next = predictor.observe(episode.obs[t]);
        before
    })
}

fn score(episodes: &[Episode], mode: Mode, weights: &Weights, start: usize) -> Scores {
    let mut scores = Scores::default();
    for episode in episodes {
        let outputs = predictions(episode, mode, weights);
        for (t, &prediction) in outputs.iter().enumerate().skip(start) {
            if episode.obs[t].position.is_none() {
                scores.mark(prediction, episode.truth[t]);
            }
        }
    }
    scores
}

fn train(gravity: i32) -> Weights {
    let episodes: Vec<_> = (0..32)
        .map(|i| {
            scene(
                200 + i,
                if i % 2 == 0 { 4 } else { TICKS },
                gravity,
                |_| false,
                |_| false,
            )
        })
        .collect();
    fit(episodes.iter().map(|e| e.obs.as_slice())).expect("all training contexts present")
}

fn smoke(release: usize) -> Vec<Episode> {
    (1000..1012)
        .flat_map(|altitude| {
            [2, 4, 6].map(move |gap| {
                scene(
                    altitude,
                    release,
                    1,
                    |t| (5..5 + gap).contains(&t),
                    |_| false,
                )
            })
        })
        .collect()
}

fn shifted() -> Vec<Episode> {
    (2000..2012)
        .map(|altitude| {
            scene(
                altitude,
                3,
                2,
                |t| (4..8).contains(&t) || (12..15).contains(&t),
                |_| false,
            )
        })
        .collect()
}

fn ambiguous() -> [Episode; 2] {
    [4, TICKS].map(|release| {
        scene(
            1500,
            release,
            1,
            |t| (4..10).contains(&t),
            |t| (4..10).contains(&t),
        )
    })
}

fn print_scores(name: &str, mode: Mode, scores: Scores) {
    println!(
        "WM01\t{name}\t{mode:?}\ttotal={}\tissued={}\texact={}\tabs_error_sum={}",
        scores.total, scores.issued, scores.exact, scores.absolute_error
    );
}

fn main() {
    let weights = train(1);
    println!("WM01\tPUBLIC_SMOKE\ttrain_episodes=32\tactual_sml_model=false\tprivate_testtest_opened=false");
    for (name, episodes, start) in [
        ("held", smoke(TICKS), 0),
        ("release", smoke(4), 0),
        ("hidden_cue", ambiguous().to_vec(), 5),
        ("shift_after_observation", shifted(), 12),
    ] {
        for mode in [
            Mode::Persistence,
            Mode::Velocity,
            Mode::Learned,
            Mode::OpenLoop,
        ] {
            print_scores(name, mode, score(&episodes, mode, &weights, start));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_anf_coefficients_come_from_samples() {
        assert_eq!(train(1).transition(false), -1);
        assert_eq!(train(3).transition(false), -3);
        assert_eq!(train(3).transition(true), 0);
        let all_supported = scene(500, TICKS, 1, |_| false, |_| false);
        assert!(fit([all_supported.obs.as_slice()]).is_err());
    }

    #[test]
    fn oracle_matches_closed_form_without_impact() {
        for release in [0, 4, TICKS] {
            for g in [1, 2, 3] {
                let ep = scene(1000, release, g, |_| false, |_| false);
                for (t, &y) in ep.truth.iter().enumerate() {
                    let k = t.saturating_sub(release) as i32;
                    assert_eq!(y, 1000 - g * k * (k + 1) / 2);
                }
            }
        }
    }

    #[test]
    fn held_and_released_are_not_the_same_occlusion() {
        let w = train(1);
        let held = score(&smoke(TICKS), Mode::Learned, &w, 0);
        let release = score(&smoke(4), Mode::Learned, &w, 0);
        let persistence = score(&smoke(4), Mode::Persistence, &w, 0);
        assert_eq!((held.total, held.exact), (144, 144));
        assert_eq!((release.total, release.exact), (144, 144));
        assert!(persistence.exact < release.exact);
    }

    #[test]
    fn ambiguity_is_not_guessed_after_missing_support() {
        let [a, b] = ambiguous();
        assert_eq!(&a.obs[..10], &b.obs[..10]);
        assert_ne!(&a.truth[5..10], &b.truth[5..10]);
        let w = train(1);
        let pa = predictions(&a, Mode::Learned, &w);
        let pb = predictions(&b, Mode::Learned, &w);
        assert_eq!(&pa[..=10], &pb[..=10]);
        assert!(pa[5..10].iter().all(Option::is_none));
    }

    #[test]
    fn changing_scoring_truth_does_not_change_any_prediction() {
        let w = train(1);
        let mut ep = smoke(4).remove(0);
        let prior = predictions(&ep, Mode::Learned, &w);
        ep.truth.fill(-31337);
        assert_eq!(predictions(&ep, Mode::Learned, &w), prior);
    }

    #[test]
    fn new_observations_can_correct_state_without_refitting() {
        let w = train(1);
        let closed = score(&shifted(), Mode::Learned, &w, 12);
        let open = score(&shifted(), Mode::OpenLoop, &w, 12);
        assert_eq!((closed.issued, open.issued), (36, 36));
        assert!(closed.absolute_error < open.absolute_error);
        assert!(closed.absolute_error > 0, "OOD is not qualified");
        assert_eq!(w.transition(false), -1);
    }
}
