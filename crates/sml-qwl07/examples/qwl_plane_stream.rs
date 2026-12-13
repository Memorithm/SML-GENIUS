//! Synthetic batch-vs-incremental check. No access to Qwen weights or captures.
use sml_qwl07::boolean::dense_memory::{
    calibrated::planes::{infer, stream::PlaneSession, PlanePrediction},
    Episode, WIDTH,
};
use std::hint::black_box;
use std::time::Instant;

fn fixtures() -> Vec<Episode> {
    let mut state = 0x4751_4c45_0000_0001_u64;
    let mut noise = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ((state >> 40) as f32 - 8388608.0) / 8388608.0
    };
    (1..=16)
        .map(|id| {
            let mut row: Vec<f32> = (0..WIDTH).map(|_| noise()).collect();
            let mut rows = Vec::new();
            for q in 0..49 {
                for x in &mut row {
                    *x = 0.75 * *x + 0.25 * noise();
                }
                if q % 9 == 0 {
                    row[63] = -3.0;
                }
                row[0] = -0.0;
                rows.push(row.clone());
            }
            Episode { id, rows }
        })
        .collect()
}

fn step<const B: usize>(e: &Episode, mut visit: impl FnMut(usize, PlanePrediction)) {
    let mut session = PlaneSession::<B>::new(e.id, true).unwrap();
    for (q, h) in e.rows.iter().enumerate() {
        visit(q, session.push(e.id, q, h).unwrap());
    }
}

fn measure<const B: usize>(data: &[Episode], incremental: bool) -> f64 {
    let start = Instant::now();
    for e in black_box(data) {
        if incremental {
            step::<B>(e, |_, p| drop(black_box(p)));
        } else {
            drop(black_box(infer::<B>(e, true).unwrap()));
        }
    }
    start.elapsed().as_secs_f64()
}

fn compare<const B: usize>(data: &[Episode]) {
    let mut checked = 0;
    for e in data {
        let expected = infer::<B>(e, true).unwrap();
        assert_eq!(expected.len(), e.rows.len());
        step::<B>(e, |q, p| {
            assert_eq!(p.weights.len(), q + 1);
            assert_eq!(p.output.len(), WIDTH);
            assert_eq!(p.weights.len(), expected[q].weights.len());
            assert_eq!(p.output.len(), expected[q].output.len());
            assert!(p
                .weights
                .iter()
                .zip(&expected[q].weights)
                .all(|(x, y)| x.to_bits() == y.to_bits()));
            assert!(p
                .output
                .iter()
                .zip(&expected[q].output)
                .all(|(x, y)| x.to_bits() == y.to_bits()));
            checked += 1;
        });
    }
    assert_eq!(checked, 16 * 49);
    for stream in [false, true] {
        measure::<B>(data, stream);
    }
    let mut times = [[0.0; 6]; 2];
    for round in 0..6 {
        let first = round % 2 == 1;
        for stream in [first, !first] {
            times[usize::from(stream)][round] = measure::<B>(data, stream);
        }
    }
    let [batch, stream] = times;
    println!(
        r#"{{"bits":{B},"verified":{checked},"batch_seconds":{batch:?},"stream_seconds":{stream:?}}}"#
    );
}

fn main() {
    let data = fixtures();
    compare::<2>(&data);
    compare::<4>(&data);
    compare::<6>(&data);
    compare::<8>(&data);
}
