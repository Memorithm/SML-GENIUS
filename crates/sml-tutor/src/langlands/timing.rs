//! Equal-query CPU readout timing. These measurements do not measure proof quality.
use super::gates::Gates;
use std::hint::black_box;
use std::time::Instant;

fn sample(g: &Gates, fast: bool) -> (u128, u64) {
    let now = Instant::now();
    let mut checksum = 0u64;
    for x in 0..65536 {
        let q = black_box(x);
        let value = if fast {
            g.score(q)
        } else {
            g.reference_score(q)
        };
        checksum = checksum.rotate_left(7) ^ value.to_bits();
    }
    (now.elapsed().as_nanos(), black_box(checksum))
}

pub(super) fn compare(g: &Gates) -> Result<[u128; 2], String> {
    let mut times = [[0; 9]; 2];
    for trial in 0..9 {
        let (a, x) = sample(g, trial % 2 == 0);
        let (b, y) = sample(g, trial % 2 != 0);
        if x != y {
            return Err("readout disagreement".into());
        }
        times[trial % 2][trial] = a;
        times[1 - trial % 2][trial] = b;
    }
    Ok(times.map(|mut row| {
        row.sort_unstable();
        row[4]
    }))
}
