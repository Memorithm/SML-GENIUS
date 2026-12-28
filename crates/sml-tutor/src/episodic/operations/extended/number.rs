//! Reduced rationals. A binary operation on two bounded inputs, including
//! cross-products and their sum, fits in i128 before reduction.
use std::cmp::Ordering;
const LIMIT: i128 = 1_000_000_000_000_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct N(i128, i128);

impl Ord for N {
    fn cmp(&self, b: &Self) -> Ordering {
        (self.0 * b.1).cmp(&(b.0 * self.1))
    }
}
impl PartialOrd for N {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}

impl N {
    pub const ZERO: Self = Self(0, 1);
    pub const ONE: Self = Self(1, 1);
    pub fn int(x: i64) -> Self {
        Self(i128::from(x), 1)
    }
    pub fn new(mut a: i128, mut b: i128) -> Option<Self> {
        if b == 0 {
            return None;
        }
        if b < 0 {
            a = a.checked_neg()?;
            b = b.checked_neg()?;
        }
        let (mut x, mut y) = (a.checked_abs()?, b);
        while y != 0 {
            (x, y) = (y, x % y);
        }
        let n = Self(a / x, b / x);
        (n.0.abs() <= LIMIT && n.1 <= LIMIT).then_some(n)
    }
    pub fn add(self, r: Self) -> Option<Self> {
        Self::new(self.0 * r.1 + r.0 * self.1, self.1 * r.1)
    }
    pub fn neg(self) -> Self {
        Self(-self.0, self.1)
    }
    pub fn sub(self, r: Self) -> Option<Self> {
        self.add(r.neg())
    }
    pub fn abs(self) -> Self {
        Self(self.0.abs(), self.1)
    }
    pub fn mul(self, r: Self) -> Option<Self> {
        Self::new(self.0 * r.0, self.1 * r.1)
    }
    pub fn div(self, r: Self) -> Option<Self> {
        Self::new(self.0 * r.1, self.1 * r.0)
    }
    pub fn floor(self) -> Self {
        Self(self.0.div_euclid(self.1), 1)
    }
    pub fn ceil(self) -> Self {
        self.neg().floor().neg()
    }
    pub fn whole(self) -> bool {
        self.1 == 1
    }
    pub fn pow(self, r: Self) -> Option<Self> {
        if !r.whole() || r.0.abs() > 32 || (self == Self::ZERO && r.0 == 0) {
            return None;
        }
        let mut v = Self::ONE;
        for _ in 0..r.0.abs() {
            v = v.mul(self)?;
        }
        if r.0 < 0 {
            Self::ONE.div(v)
        } else {
            Some(v)
        }
    }
    pub fn sqrt(self) -> Option<Self> {
        if self.0 < 0 {
            return None;
        }
        let (u, v) = (self.0.isqrt(), self.1.isqrt());
        (u * u == self.0 && v * v == self.1).then_some(Self(u, v))
    }
    pub fn round(self, digits: Self) -> Option<Self> {
        if !digits.whole() || !(0..=12).contains(&digits.0) {
            return None;
        }
        let scale = 10i128.pow(digits.0 as u32);
        let rounded = (self.0.abs() * scale + self.1 / 2) / self.1;
        Self::new(rounded * self.0.signum(), scale)
    }
    pub fn gcd(self, b: Self) -> Option<Self> {
        if !self.whole() || !b.whole() {
            return None;
        }
        let (mut x, mut y) = (self.0.abs(), b.0.abs());
        while y != 0 {
            (x, y) = (y, x % y);
        }
        (x != 0).then_some(Self(x, 1))
    }
    pub(super) fn rational_pair(self) -> (i128, i128) {
        (self.0, self.1)
    }
    pub fn render(self) -> String {
        let a = self.0.abs();
        let mut rem = a % self.1;
        let mut s = format!("{}{}", if self.0 < 0 { "-" } else { "" }, a / self.1);
        if rem == 0 {
            return s;
        }
        s.push('.');
        // Print an exact finite expansion or the reduced fraction.
        for _ in 0..60 {
            rem *= 10;
            s.push((b'0' + (rem / self.1) as u8) as char);
            rem %= self.1;
            if rem == 0 {
                return s;
            }
        }
        format!("{}/{}", self.0, self.1)
    }
    pub fn parse(raw: &str, fr: bool) -> Option<Self> {
        let s = raw.trim();
        if let Some((a, b)) = s.split_once('/') {
            if b.contains('/') || a.trim().is_empty() {
                return None;
            }
            return decimal(a.trim(), fr)?.div(decimal(b.trim(), fr)?);
        }
        decimal(s, fr)
    }
}

fn decimal(s: &str, fr: bool) -> Option<N> {
    if s.len() > 96 || s.is_empty() {
        return None;
    }
    let sign = if s.starts_with(['-', '−']) { -1 } else { 1 };
    let raw = s.strip_prefix(['+', '-', '−']).unwrap_or(s);
    let (body, e) = if let Some((m, p)) = raw.split_once(['e', 'E']) {
        let exp = p.parse::<i32>().ok()?;
        if !(-18..=18).contains(&exp) {
            return None;
        }
        (m, exp)
    } else {
        (raw, 0)
    };
    let body = body.replace(['\u{202f}', '\u{a0}', '\u{2009}'], " ");
    let commas = body.matches(',').count();
    let dots = body.matches('.').count();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let separator = match (commas, dots) {
        (0, 0) => None,
        (1, 0)
            if !fr
                && body
                    .split_once(',')
                    .is_some_and(|(a, b)| b.len() == 3 && a != "0" && a.len() <= 3) =>
        {
            None
        }
        (1, 0) => Some(','),
        (0, 1) => Some('.'),
        (0, _) | (_, 0) => None,
        _ => Some(if body.rfind(',') > body.rfind('.') {
            ','
        } else {
            '.'
        }),
    };
    let (whole, tail) = match separator {
        None => (body.as_str(), ""),
        Some(c) => {
            let (w, t) = body.split_once(c)?;
            if !digits(t) || t.len() > 18 {
                return None;
            }
            (w, t)
        }
    };
    let mut integer = whole.to_string();
    if let Some(sep) = whole.chars().find(|c| !c.is_ascii_digit()) {
        if !matches!(sep, ',' | '.' | ' ') || separator == Some(sep) {
            return None;
        }
        let mut groups = whole.split(sep);
        let head = groups.next()?;
        if !digits(head)
            || head.len() > 3
            || head.starts_with('0')
            || groups.any(|g| g.len() != 3 || !digits(g))
        {
            return None;
        }
        integer = whole.replace(sep, "");
    }
    if integer.is_empty() && !tail.is_empty() {
        integer.push('0');
    }
    if !digits(&integer) {
        return None;
    }
    integer.push_str(tail);
    let m = integer.parse::<i128>().ok()?.checked_mul(sign)?;
    let scale = tail.len() as i32 - e;
    N::new(
        m.checked_mul(10i128.pow((-scale).max(0) as u32))?,
        10i128.pow(scale.max(0) as u32),
    )
}
