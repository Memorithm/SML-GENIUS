//! SML-Genius native POSIT Boolean G25 execution.
//! Dense quadratic map over GF(2). Coefficients are ordered as the constant,
//! the 256 singletons and the 32,640 lexicographic pairs. Data integrity,
//! supervision and scientific admission are separate from this arithmetic.
pub const ROWS: u32 = 32_897;
pub const DENSE_BYTES: usize = ROWS as usize * 32;
pub type Vector = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Format,
    Budget,
}

fn xor(dst: &mut Vector, src: &Vector) {
    for (a, b) in dst.iter_mut().zip(src) {
        *a ^= *b;
    }
}

fn pair_index(i: u8, j: u8) -> usize {
    let i = usize::from(i);
    let j = usize::from(j);
    257 + i * (511 - i) / 2 + j - i - 1
}

pub fn active_bits(input: &Vector, indices: &mut [u8; 256]) -> usize {
    let mut count = 0;
    for (byte_index, &byte) in input.iter().enumerate() {
        let mut remaining = byte;
        while remaining != 0 {
            indices[count] = (byte_index * 8 + remaining.trailing_zeros() as usize) as u8;
            count += 1;
            remaining &= remaining - 1;
        }
    }
    count
}

#[derive(Debug, Eq, PartialEq)]
pub struct Posit256 {
    coefficients: Vec<Vector>,
}

impl Posit256 {
    /// Admit a complete row-major bank, with the same cap as restoration.
    pub fn from_coefficients(coefficients: Vec<Vector>, byte_cap: usize) -> Result<Self, Error> {
        if coefficients.len() != ROWS as usize {
            return Err(Error::Format);
        }
        if coefficients.capacity() > byte_cap / 32 {
            return Err(Error::Budget);
        }
        Ok(Self { coefficients })
    }

    /// No teacher, no table of responses. Only active terms are evaluated.
    /// The work cap counts vector XORs, including the constant.
    pub fn evaluate(&self, input: Vector, xor_cap: usize) -> Result<Vector, Error> {
        let mut bits = [0; 256];
        let count = active_bits(&input, &mut bits);
        let terms = 1 + count + count * count.saturating_sub(1) / 2;
        if terms > xor_cap {
            return Err(Error::Budget);
        }
        let mut value = [0; 32];
        xor(&mut value, &self.coefficients[0]);
        for (i, &a) in bits[..count].iter().enumerate() {
            xor(&mut value, &self.coefficients[1 + usize::from(a)]);
            for &b in &bits[i + 1..count] {
                xor(&mut value, &self.coefficients[pair_index(a, b)]);
            }
        }
        Ok(value)
    }

    /// Raw canonical dense payload; identity and digest belong to the manifest.
    pub fn checkpoint(&self, byte_cap: usize) -> Result<Vec<u8>, Error> {
        if byte_cap < DENSE_BYTES {
            return Err(Error::Budget);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(DENSE_BYTES)
            .map_err(|_| Error::Budget)?;
        if bytes.capacity() > byte_cap {
            return Err(Error::Budget);
        }
        for coefficient in &self.coefficients {
            bytes.extend_from_slice(coefficient);
        }
        Ok(bytes)
    }

    /// Structural restoration only; the engine store checks content identity
    /// and the independent examiner checks behavior before certification.
    pub fn restore(bytes: &[u8], byte_cap: usize) -> Result<Self, Error> {
        if bytes.len() != DENSE_BYTES {
            return Err(Error::Format);
        }
        if byte_cap < DENSE_BYTES {
            return Err(Error::Budget);
        }
        let mut coefficients = Vec::new();
        coefficients
            .try_reserve_exact(ROWS as usize)
            .map_err(|_| Error::Budget)?;
        if coefficients.capacity() > byte_cap / 32 {
            return Err(Error::Budget);
        }
        for row in bytes.chunks_exact(32) {
            coefficients.push(Vector::try_from(row).map_err(|_| Error::Format)?);
        }
        Ok(Self { coefficients })
    }
}

pub mod coupled;
pub mod nli;
/// Canonical query: zero, 256 single bits, then lexicographic pairs.
/// The pair index is inverted by a bounded binary search, not a domain scan.
pub(crate) fn query_mask(index: u32) -> Option<Vector> {
    if index >= ROWS {
        return None;
    }
    let mut x = [0; 32];
    let mut set = |i: u32| x[(i / 8) as usize] |= 1_u8 << (i % 8);
    if index == 0 {
        return Some(x);
    }
    if index <= 256 {
        set(index - 1);
    } else {
        let rank = index - 257;
        let prefix = |i: u32| i * (511 - i) / 2;
        let (mut lo, mut hi) = (0, 255);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if prefix(mid) <= rank {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        set(lo);
        set(lo + 1 + rank - prefix(lo));
    }
    Some(x)
}
