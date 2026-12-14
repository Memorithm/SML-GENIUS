//! Independent research oracle for posit8, es=2 (Posit Standard 2022).
//!
//! The result is the exact integer `x * 2^24`; NaR is `None`. The parser
//! reads the original signed fields. It neither normalizes a negative code
//! to its magnitude nor invokes any production decoder or lookup table.

pub fn decode_units(code: u8) -> Option<i128> {
    match code {
        0 => return Some(0),
        0x80 => return None,
        _ => {}
    }
    let sign = i32::from(code >> 7);
    let payload: Vec<i32> = (0..7)
        .rev()
        .map(|bit| i32::from((code >> bit) & 1))
        .collect();
    let repeated = payload.iter().take_while(|&&bit| bit == payload[0]).count();
    let regime = if payload[0] == 1 {
        repeated as i32 - 1
    } else {
        -(repeated as i32)
    };
    let tail = &payload[(repeated + 1).min(7)..];
    // Missing exponent bits are trailing zero bits, including a one-bit
    // exponent at a truncated regime boundary.
    let exponent = 2 * tail.first().copied().unwrap_or(0) + tail.get(1).copied().unwrap_or(0);
    let fraction_bits = &tail[tail.len().min(2)..];
    let fraction = fraction_bits
        .iter()
        .fold(0_i128, |value, &bit| 2 * value + i128::from(bit));
    let m = fraction_bits.len() as i32;
    let coefficient = i128::from(1 - 3 * sign) * (1_i128 << m) + fraction;
    let shift = 24 + (1 - 2 * sign) * (4 * regime + exponent + sign) - m;
    let value = if shift >= 0 {
        coefficient * (1_i128 << shift)
    } else {
        let divisor = 1_i128 << -shift;
        assert_eq!(coefficient % divisor, 0, "scaled posit must be integral");
        coefficient / divisor
    };
    Some(value)
}
