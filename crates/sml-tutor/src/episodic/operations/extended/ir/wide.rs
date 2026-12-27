//! Wide whole-number admission on the existing typed graph. Conversion is
//! explicit I/O; no scalar arithmetic result may replace native execution.
use super::{
    literal_dimension, source_bounds, whole_numeric_span, IrError, Node, NumericIrGraph, Operator,
    Profile, Role, N,
};
use sml_core::anf_integer::Words;
use std::cmp::Ordering;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WideNativePlan {
    pub left: Words,
    pub right: Words,
    pub operator: Operator,
    pub dimension: Vec<(String, i8)>,
    /// Independent, decimal-digit arithmetic used only as a parity oracle.
    pub reference_value: String,
}

/// Convert a complete decimal token, refusing out-of-range values before
/// any circuit invocation. Do not silently truncate or strip sign/exponent.
fn parse_word(s: &str) -> Result<Words, IrError> {
    if s.is_empty() || s.len() > 155 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IrError::Source);
    }
    let mut words = [0u64; 8];
    for digit in s.bytes() {
        let mut carry = u128::from(digit - b'0');
        for word in &mut words {
            let x = u128::from(*word) * 10 + carry;
            *word = x as u64;
            carry = x >> 64;
        }
        if carry != 0 {
            return Err(IrError::Arithmetic);
        }
    }
    Ok(words)
}

/// Format the selected native output limbs and its explicit widened carry.
/// The 513th bit is never discarded. This is radix conversion, not a
/// recomputation of the underlying arithmetic expression.
pub fn render_native_wide(words: Words, widened: bool) -> String {
    let mut all = [0u64; 9];
    all[..8].copy_from_slice(&words);
    all[8] = u64::from(widened);
    let mut digits = Vec::with_capacity(155);
    while all.iter().any(|&x| x != 0) {
        let mut rem = 0u128;
        for word in all.iter_mut().rev() {
            let value = (rem << 64) | u128::from(*word);
            *word = (value / 10) as u64;
            rem = value % 10;
        }
        digits.push(char::from(b'0' + rem as u8));
    }
    if digits.is_empty() {
        return "0".into();
    }
    digits.into_iter().rev().collect()
}
fn normal(s: &str) -> &str {
    let s = s.trim_start_matches('0');
    if s.is_empty() {
        "0"
    } else {
        s
    }
}
fn cmp(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}
fn add(a: &str, b: &str) -> String {
    let (mut aa, mut bb) = (a.bytes().rev(), b.bytes().rev());
    let mut carry = 0u8;
    let mut digits = Vec::new();
    loop {
        let (x, y) = (aa.next(), bb.next());
        if x.is_none() && y.is_none() && carry == 0 {
            break;
        }
        let v = x.map_or(0, |x| x - b'0') + y.map_or(0, |y| y - b'0') + carry;
        digits.push(char::from(b'0' + v % 10));
        carry = v / 10;
    }
    digits.into_iter().rev().collect()
}
fn sub(a: &str, b: &str) -> String {
    let mut bb = b.bytes().rev();
    let mut borrow = 0i16;
    let mut digits = Vec::new();
    for i in a.bytes().rev() {
        let v = i16::from(i - b'0') - i16::from(bb.next().map_or(0, |x| x - b'0')) - borrow;
        let (d, c) = if v < 0 { (v + 10, 1) } else { (v, 0) };
        digits.push(char::from(b'0' + d as u8));
        borrow = c;
    }
    debug_assert_eq!(borrow, 0);
    while digits.len() > 1 && digits.last() == Some(&'0') {
        digits.pop();
    }
    digits.into_iter().rev().collect()
}

impl NumericIrGraph {
    /// A restricted exact first slice: two complete source literals with
    /// explicit matching base dimensions, and ADD/SUB/absolute gap. We
    /// deliberately refuse unimplemented conversions, multi-step graphs and
    /// ambiguous role claims rather than routing back to bounded `N`.
    pub fn native_wide_plan(&self, q: &str, p: &str) -> Result<WideNativePlan, IrError> {
        source_bounds(q, p)?;
        if self.profile != Profile::TypedWideUnsigned {
            return Err(IrError::UnsupportedNative);
        }
        let [Node::Quantity(a), Node::Quantity(b), Node::Binary {
            op,
            left: 0,
            right: 1,
        }] = self.nodes.as_slice()
        else {
            return Err(IrError::Shape);
        };
        if self.root != 2 || !matches!(op, Operator::Add | Operator::Sub | Operator::AbsGap) {
            return Err(IrError::UnsupportedNative);
        }
        if a.role != Role::Measure
            || b.role != Role::Measure
            || a.owner.is_some()
            || b.owner.is_some()
        {
            return Err(IrError::Role);
        }
        if a.number.source == b.number.source
            && a.number.start < b.number.end
            && b.number.start < a.number.end
        {
            return Err(IrError::Source);
        }
        let (da, fa) = literal_dimension(a, q, p)?;
        let (db, fb) = literal_dimension(b, q, p)?;
        if da != db {
            return Err(IrError::Dimension);
        }
        if fa != N::ONE || fb != N::ONE {
            return Err(IrError::UnsupportedNative);
        }
        let ar = whole_numeric_span(a.number, q, p)?;
        let br = whole_numeric_span(b.number, q, p)?;
        let left = parse_word(ar)?;
        let right = parse_word(br)?;
        let (x, y) = (normal(ar), normal(br));
        let reference_value = if *op == Operator::Add {
            add(x, y)
        } else if cmp(x, y).is_lt() {
            let mag = sub(y, x);
            if *op == Operator::Sub {
                format!("-{mag}")
            } else {
                mag
            }
        } else {
            sub(x, y)
        };
        Ok(WideNativePlan {
            left,
            right,
            operator: *op,
            dimension: da.display(),
            reference_value,
        })
    }
}
