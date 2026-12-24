//! Hash-consed Boolean DAG: the shared representation of every learned model.
//!
//! Nodes are constants, inputs, two-input `AND`/`XOR` and bounded multivariate
//! look-up gates. Structurally identical sub-expressions get the same id, so a
//! sub-circuit learned once is stored once and reused by every consumer. The
//! basis `{AND, XOR, 1}` is functionally complete; [`Net::two_input_gates`]
//! lowers a model to the native SML two-input gate format.

use std::collections::HashMap;

use crate::bits::Col;

/// Node identifier; children always have smaller ids (acyclic by construction).
pub type Id = u32;

/// Maximum fan-in of a look-up gate node.
pub const MAX_LUT_ARITY: usize = 8;

/// One DAG node.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Node {
    Zero,
    One,
    Var(u8),
    And(Id, Id),
    Xor(Id, Id),
    /// Truth table over `ins` (bit `i` of the table index is input `i`).
    Lut {
        ins: Vec<Id>,
        table: Vec<u64>,
    },
}

/// Exact cost of the sub-DAG reachable from one root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cost {
    /// Reachable gate nodes (excluding constants and inputs).
    pub gates: u64,
    pub and2: u64,
    pub xor2: u64,
    pub luts: u64,
    /// Two-input gate count after lowering every LUT through its ANF.
    pub ops2: u64,
    /// Longest input-to-root path, in gates (a LUT counts as one level).
    pub depth: u32,
    /// Distinct input variables read.
    pub support: u32,
    /// Learned logical bits: 4 truth-table bits per two-input gate, `2^k` per
    /// LUT, plus explicit wiring bits (`ceil(log2(signals))` per reference).
    pub logical_bits: u64,
    /// Bytes of the serialized checkpoint (real storage).
    pub bytes: u64,
}

/// Hash-consed DAG over `n` input variables.
#[derive(Debug, Clone, Default)]
pub struct Net {
    n: u8,
    nodes: Vec<Node>,
    index: HashMap<Node, Id>,
}

const MAGIC: &[u8; 8] = b"SMLCMP01";

/// Checkpoint decoding failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    BadMagic,
    Truncated,
    BadNode(usize),
    TooManyInputs(u8),
}

impl core::fmt::Display for NetError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadMagic => f.write_str("bad compose checkpoint magic"),
            Self::Truncated => f.write_str("truncated compose checkpoint"),
            Self::BadNode(i) => write!(f, "invalid node {i} in compose checkpoint"),
            Self::TooManyInputs(n) => write!(f, "{n} inputs exceed 64"),
        }
    }
}

impl std::error::Error for NetError {}

impl Net {
    /// Empty DAG over `n <= 64` inputs, with `Zero` = 0 and `One` = 1.
    #[must_use]
    pub fn new(n: u8) -> Self {
        assert!(n <= 64, "at most 64 inputs");
        let mut net = Self {
            n,
            nodes: Vec::new(),
            index: HashMap::new(),
        };
        net.intern(Node::Zero);
        net.intern(Node::One);
        net
    }

    pub const ZERO: Id = 0;
    pub const ONE: Id = 1;

    #[must_use]
    pub const fn inputs(&self) -> u8 {
        self.n
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn node(&self, id: Id) -> &Node {
        &self.nodes[id as usize]
    }

    fn intern(&mut self, node: Node) -> Id {
        if let Some(&id) = self.index.get(&node) {
            return id;
        }
        let id = self.nodes.len() as Id;
        self.nodes.push(node.clone());
        self.index.insert(node, id);
        id
    }

    pub fn var(&mut self, i: u8) -> Id {
        assert!(i < self.n, "variable out of range");
        self.intern(Node::Var(i))
    }

    pub fn and(&mut self, a: Id, b: Id) -> Id {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        match (a, b) {
            (Self::ZERO, _) => Self::ZERO,
            (Self::ONE, x) => x,
            (x, y) if x == y => x,
            _ => self.intern(Node::And(a, b)),
        }
    }

    pub fn xor(&mut self, a: Id, b: Id) -> Id {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        match (a, b) {
            (Self::ZERO, x) => x,
            (x, y) if x == y => Self::ZERO,
            _ => self.intern(Node::Xor(a, b)),
        }
    }

    pub fn not(&mut self, a: Id) -> Id {
        self.xor(Self::ONE, a)
    }

    /// Balanced XOR of several nodes (depth `ceil(log2 k)`).
    pub fn xor_many(&mut self, ids: &[Id]) -> Id {
        self.reduce_balanced(ids, Self::ZERO, Self::xor)
    }

    /// Balanced AND of several nodes.
    pub fn and_many(&mut self, ids: &[Id]) -> Id {
        self.reduce_balanced(ids, Self::ONE, Self::and)
    }

    fn reduce_balanced(&mut self, ids: &[Id], unit: Id, op: fn(&mut Self, Id, Id) -> Id) -> Id {
        match ids.len() {
            0 => unit,
            1 => ids[0],
            k => {
                let (l, r) = ids.split_at(k / 2);
                let a = self.reduce_balanced(l, unit, op);
                let b = self.reduce_balanced(r, unit, op);
                op(self, a, b)
            }
        }
    }

    /// Affine form: bit `i < n` of `v` selects `x_i`, bit `n` is the constant.
    /// Variables are XORed in a canonical balanced order so the same form is
    /// always the same node.
    pub fn affine(&mut self, v: u128) -> Id {
        let vars: Vec<Id> = (0..self.n)
            .filter(|&i| v >> i & 1 == 1)
            .map(|i| self.var(i))
            .collect();
        let lin = self.xor_many(&vars);
        if v >> self.n & 1 == 1 {
            self.not(lin)
        } else {
            lin
        }
    }

    /// Monomial `prod_{i in mask} x_i` as a left-deep chain over increasing
    /// variables, so monomials sharing a variable prefix share their nodes.
    pub fn monomial(&mut self, mask: u64) -> Id {
        let mut acc = Self::ONE;
        for i in 0..self.n {
            if mask >> i & 1 == 1 {
                let v = self.var(i);
                acc = self.and(acc, v);
            }
        }
        acc
    }

    /// Look-up gate; tables are validated, constant tables fold to constants.
    pub fn lut(&mut self, ins: Vec<Id>, table: Vec<u64>) -> Id {
        assert!(!ins.is_empty() && ins.len() <= MAX_LUT_ARITY);
        let cells = 1usize << ins.len();
        assert_eq!(table.len(), cells.div_ceil(64));
        let mut table = table;
        if cells < 64 {
            table[0] &= (1u64 << cells) - 1;
        }
        let ones: u32 = table.iter().map(|w| w.count_ones()).sum();
        if ones == 0 {
            return Self::ZERO;
        }
        if ones as usize == cells {
            return Self::ONE;
        }
        self.intern(Node::Lut { ins, table })
    }

    /// Value of `root` at one input point.
    #[must_use]
    pub fn eval(&self, root: Id, x: u64) -> bool {
        let order = self.reachable(root);
        let mut val: HashMap<Id, bool> = HashMap::with_capacity(order.len());
        for &id in &order {
            let v = match &self.nodes[id as usize] {
                Node::Zero => false,
                Node::One => true,
                Node::Var(i) => x >> i & 1 == 1,
                Node::And(a, b) => val[a] & val[b],
                Node::Xor(a, b) => val[a] ^ val[b],
                Node::Lut { ins, table } => {
                    let idx = ins
                        .iter()
                        .enumerate()
                        .fold(0usize, |acc, (k, c)| acc | (usize::from(val[c]) << k));
                    table[idx / 64] >> (idx % 64) & 1 == 1
                }
            };
            val.insert(id, v);
        }
        val[&root]
    }

    /// Bit-sliced evaluation of several roots on rows whose input columns are
    /// `vars` (one column per variable).
    #[must_use]
    pub fn eval_cols(&self, roots: &[Id], vars: &[Col]) -> Vec<Col> {
        let len = vars.first().map_or(0, Col::len);
        let mut order: Vec<Id> = roots.iter().flat_map(|&r| self.reachable(r)).collect();
        order.sort_unstable();
        order.dedup();
        let mut val: HashMap<Id, Col> = HashMap::with_capacity(order.len());
        for &id in &order {
            let c = match &self.nodes[id as usize] {
                Node::Zero => Col::zeros(len),
                Node::One => Col::ones(len),
                Node::Var(i) => vars[*i as usize].clone(),
                Node::And(a, b) => val[a].and(&val[b]),
                Node::Xor(a, b) => val[a].xor(&val[b]),
                Node::Lut { ins, table } => {
                    let mut out = Col::zeros(len);
                    for cell in 0..(1usize << ins.len()) {
                        if table[cell / 64] >> (cell % 64) & 1 == 0 {
                            continue;
                        }
                        let mut m = Col::ones(len);
                        for (k, c) in ins.iter().enumerate() {
                            m = if cell >> k & 1 == 1 {
                                m.and(&val[c])
                            } else {
                                m.and_not(&val[c])
                            };
                        }
                        out = out.xor(&m);
                    }
                    out
                }
            };
            val.insert(id, c);
        }
        roots.iter().map(|r| val[r].clone()).collect()
    }

    /// Reachable node ids from `root`, in increasing (topological) order.
    #[must_use]
    pub fn reachable(&self, root: Id) -> Vec<Id> {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if std::mem::replace(&mut seen[id as usize], true) {
                continue;
            }
            match &self.nodes[id as usize] {
                Node::And(a, b) | Node::Xor(a, b) => {
                    stack.push(*a);
                    stack.push(*b);
                }
                Node::Lut { ins, .. } => stack.extend(ins.iter().copied()),
                _ => {}
            }
        }
        (0..self.nodes.len() as Id)
            .filter(|&i| seen[i as usize])
            .collect()
    }

    /// Copies the sub-DAG of `root` into `dst` (hash-consing against what
    /// `dst` already holds) and returns the new root. This is how a learned
    /// sub-circuit is imported and reused by another model.
    pub fn import_into(&self, root: Id, dst: &mut Self) -> Id {
        assert!(self.n <= dst.n, "destination has fewer inputs");
        let mut map: HashMap<Id, Id> = HashMap::new();
        for id in self.reachable(root) {
            let new = match &self.nodes[id as usize] {
                Node::Zero => Self::ZERO,
                Node::One => Self::ONE,
                Node::Var(i) => dst.var(*i),
                Node::And(a, b) => dst.and(map[a], map[b]),
                Node::Xor(a, b) => dst.xor(map[a], map[b]),
                Node::Lut { ins, table } => {
                    dst.lut(ins.iter().map(|c| map[c]).collect(), table.clone())
                }
            };
            map.insert(id, new);
        }
        map[&root]
    }

    /// Compact copy holding only the sub-DAG of `root`.
    #[must_use]
    pub fn extract(&self, root: Id) -> (Self, Id) {
        let mut dst = Self::new(self.n);
        let r = self.import_into(root, &mut dst);
        (dst, r)
    }

    /// Replaces every LUT by its exact ANF (Möbius transform) over AND/XOR.
    #[must_use]
    pub fn lower_luts(&self, root: Id) -> (Self, Id) {
        let mut dst = Self::new(self.n);
        let mut map: HashMap<Id, Id> = HashMap::new();
        for id in self.reachable(root) {
            let new = match &self.nodes[id as usize] {
                Node::Zero => Self::ZERO,
                Node::One => Self::ONE,
                Node::Var(i) => dst.var(*i),
                Node::And(a, b) => dst.and(map[a], map[b]),
                Node::Xor(a, b) => dst.xor(map[a], map[b]),
                Node::Lut { ins, table } => {
                    let k = ins.len();
                    let mut coef: Vec<bool> = (0..1usize << k)
                        .map(|c| table[c / 64] >> (c % 64) & 1 == 1)
                        .collect();
                    for bit in 0..k {
                        for c in 0..coef.len() {
                            if c >> bit & 1 == 1 {
                                coef[c] ^= coef[c ^ (1 << bit)];
                            }
                        }
                    }
                    let mut terms = Vec::new();
                    for (c, &on) in coef.iter().enumerate() {
                        if on {
                            let mut acc = Self::ONE;
                            for (bit, child) in ins.iter().enumerate() {
                                if c >> bit & 1 == 1 {
                                    acc = dst.and(acc, map[child]);
                                }
                            }
                            terms.push(acc);
                        }
                    }
                    dst.xor_many(&terms)
                }
            };
            map.insert(id, new);
        }
        let r = map[&root];
        dst.extract(r)
    }

    /// Exact cost of the sub-DAG of `root`.
    #[must_use]
    pub fn cost(&self, root: Id) -> Cost {
        let order = self.reachable(root);
        let mut depth: HashMap<Id, u32> = HashMap::new();
        let mut c = Cost::default();
        let mut support = 0u64;
        let signals = order.len().max(2) as u64;
        let ref_bits = u64::from(64 - (signals - 1).leading_zeros());
        for &id in &order {
            let d = match &self.nodes[id as usize] {
                Node::Zero | Node::One => 0,
                Node::Var(i) => {
                    support |= 1u64 << i;
                    0
                }
                Node::And(a, b) | Node::Xor(a, b) => {
                    c.gates += 1;
                    c.ops2 += 1;
                    c.logical_bits += 4 + 2 * ref_bits;
                    if matches!(self.nodes[id as usize], Node::And(..)) {
                        c.and2 += 1;
                    } else {
                        c.xor2 += 1;
                    }
                    1 + depth[a].max(depth[b])
                }
                Node::Lut { ins, .. } => {
                    c.gates += 1;
                    c.luts += 1;
                    c.logical_bits += (1u64 << ins.len()) + ins.len() as u64 * ref_bits;
                    1 + ins.iter().map(|i| depth[i]).max().unwrap_or(0)
                }
            };
            depth.insert(id, d);
        }
        c.depth = depth[&root];
        c.support = support.count_ones();
        if c.luts > 0 {
            // Exact two-input gate count after lowering every LUT through its
            // ANF, with sharing and simplification (not a dense upper bound).
            let (low, lr) = self.lower_luts(root);
            c.ops2 = low
                .reachable(lr)
                .iter()
                .filter(|&&id| matches!(low.node(id), Node::And(..) | Node::Xor(..)))
                .count() as u64;
        }
        let (compact, r) = self.extract(root);
        c.bytes = compact.encode(r).len() as u64;
        c
    }

    /// Serialized checkpoint of the sub-DAG of `root` (compacted first).
    #[must_use]
    pub fn encode(&self, root: Id) -> Vec<u8> {
        let (net, r) = self.extract(root);
        let mut out = Vec::with_capacity(16 + net.nodes.len() * 9);
        out.extend_from_slice(MAGIC);
        out.push(net.n);
        out.extend_from_slice(&(net.nodes.len() as u32).to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
        for node in net.nodes.iter().skip(2) {
            match node {
                Node::Zero | Node::One => unreachable!("constants are implicit"),
                Node::Var(i) => out.extend_from_slice(&[0, *i]),
                Node::And(a, b) | Node::Xor(a, b) => {
                    out.push(if matches!(node, Node::And(..)) { 1 } else { 2 });
                    out.extend_from_slice(&a.to_le_bytes());
                    out.extend_from_slice(&b.to_le_bytes());
                }
                Node::Lut { ins, table } => {
                    out.push(3);
                    out.push(ins.len() as u8);
                    for i in ins {
                        out.extend_from_slice(&i.to_le_bytes());
                    }
                    let cells = 1usize << ins.len();
                    let bytes = cells.div_ceil(8);
                    for b in 0..bytes {
                        out.push((table[b / 8] >> (8 * (b % 8))) as u8);
                    }
                }
            }
        }
        out
    }

    /// Parses and validates a checkpoint; returns the DAG and its root.
    pub fn decode(bytes: &[u8]) -> Result<(Self, Id), NetError> {
        let take = |pos: &mut usize, k: usize| -> Result<&[u8], NetError> {
            let s = bytes.get(*pos..*pos + k).ok_or(NetError::Truncated)?;
            *pos += k;
            Ok(s)
        };
        let u32_at = |pos: &mut usize| -> Result<u32, NetError> {
            let s = take(pos, 4)?;
            Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        };
        let mut pos = 0usize;
        if take(&mut pos, 8)? != MAGIC {
            return Err(NetError::BadMagic);
        }
        let n = take(&mut pos, 1)?[0];
        if n > 64 {
            return Err(NetError::TooManyInputs(n));
        }
        let count = u32_at(&mut pos)? as usize;
        let root = u32_at(&mut pos)?;
        if count < 2 || root as usize >= count {
            return Err(NetError::BadNode(root as usize));
        }
        let mut net = Self::new(n);
        for idx in 2..count {
            let tag = take(&mut pos, 1)?[0];
            let child = |id: u32| -> Result<Id, NetError> {
                if (id as usize) < idx {
                    Ok(id)
                } else {
                    Err(NetError::BadNode(idx))
                }
            };
            let node = match tag {
                0 => {
                    let i = take(&mut pos, 1)?[0];
                    if i >= n {
                        return Err(NetError::BadNode(idx));
                    }
                    Node::Var(i)
                }
                1 | 2 => {
                    let a = child(u32_at(&mut pos)?)?;
                    let b = child(u32_at(&mut pos)?)?;
                    if tag == 1 {
                        Node::And(a, b)
                    } else {
                        Node::Xor(a, b)
                    }
                }
                3 => {
                    let k = take(&mut pos, 1)?[0] as usize;
                    if k == 0 || k > MAX_LUT_ARITY {
                        return Err(NetError::BadNode(idx));
                    }
                    let mut ins = Vec::with_capacity(k);
                    for _ in 0..k {
                        ins.push(child(u32_at(&mut pos)?)?);
                    }
                    let cells = 1usize << k;
                    let raw = take(&mut pos, cells.div_ceil(8))?;
                    let mut table = vec![0u64; cells.div_ceil(64)];
                    for (b, &byte) in raw.iter().enumerate() {
                        table[b / 8] |= u64::from(byte) << (8 * (b % 8));
                    }
                    Node::Lut { ins, table }
                }
                _ => return Err(NetError::BadNode(idx)),
            };
            if net.index.contains_key(&node) {
                return Err(NetError::BadNode(idx));
            }
            net.nodes.push(node.clone());
            net.index.insert(node, idx as Id);
        }
        if pos != bytes.len() {
            return Err(NetError::Truncated);
        }
        Ok((net, root))
    }

    /// Lowers `root` to native two-input gates in topological order:
    /// `(left, right, truth_table_code)` where a signal `< n` is an input and
    /// `n + g` is gate `g`. Codes follow `sml_core::train::TruthTable2`
    /// (bit `left | right << 1`): AND = 0b1000, XOR = 0b0110, TRUE = 0b1111,
    /// FALSE = 0. Returns the gates and the output signal.
    #[must_use]
    pub fn two_input_gates(&self, root: Id) -> (Vec<(u32, u32, u8)>, u32) {
        let (net, r) = self.lower_luts(root);
        let n = u32::from(net.n);
        let mut gates = Vec::new();
        let mut sig: HashMap<Id, u32> = HashMap::new();
        let constant = |gates: &mut Vec<(u32, u32, u8)>, code: u8| -> u32 {
            gates.push((0, 0, code));
            n + gates.len() as u32 - 1
        };
        for id in net.reachable(r) {
            let s = match net.node(id) {
                Node::Zero => constant(&mut gates, 0),
                Node::One => constant(&mut gates, 0b1111),
                Node::Var(i) => u32::from(*i),
                Node::And(a, b) | Node::Xor(a, b) => {
                    let code = if matches!(net.node(id), Node::And(..)) {
                        0b1000
                    } else {
                        0b0110
                    };
                    gates.push((sig[a], sig[b], code));
                    n + gates.len() as u32 - 1
                }
                Node::Lut { .. } => unreachable!("lowered"),
            };
            sig.insert(id, s);
        }
        (gates, sig[&r])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_consing_shares_and_simplifies() {
        let mut net = Net::new(4);
        let a = net.var(0);
        let b = net.var(1);
        let x1 = net.xor(a, b);
        let x2 = net.xor(b, a);
        assert_eq!(x1, x2);
        assert_eq!(net.xor(x1, x1), Net::ZERO);
        assert_eq!(net.and(x1, Net::ONE), x1);
        let m1 = net.monomial(0b0111);
        let m2 = net.monomial(0b1011);
        // Both chains share the x0*x1 prefix.
        let shared = net.and(a, b);
        assert!(net.reachable(m1).contains(&shared));
        assert!(net.reachable(m2).contains(&shared));
    }

    #[test]
    fn checkpoint_roundtrip_and_lowering_are_exact() {
        let mut net = Net::new(5);
        let f1 = net.affine(0b1_0011);
        let f2 = net.affine(0b0_1100);
        let p = net.and(f1, f2);
        let v4 = net.var(4);
        let ins = vec![p, v4, f1];
        let lut = net.lut(ins, vec![0b1001_0110]);
        let root = net.xor(lut, p);
        let bytes = net.encode(root);
        let (back, r) = Net::decode(&bytes).unwrap();
        let (low, lr) = net.lower_luts(root);
        let (gates, out) = net.two_input_gates(root);
        for x in 0..32u64 {
            let want = net.eval(root, x);
            assert_eq!(back.eval(r, x), want);
            assert_eq!(low.eval(lr, x), want);
            let mut s: Vec<bool> = (0..5).map(|i| x >> i & 1 == 1).collect();
            for &(l, rr, code) in &gates {
                let idx = usize::from(s[l as usize]) | usize::from(s[rr as usize]) << 1;
                s.push(code >> idx & 1 == 1);
            }
            assert_eq!(s[out as usize], want);
        }
        assert!(Net::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert_eq!(Net::decode(&bad).unwrap_err(), NetError::BadMagic);
        let c = net.cost(root);
        assert_eq!(c.bytes, bytes.len() as u64);
        assert_eq!(c.luts, 1);
        assert_eq!(c.support, 5);
        assert_eq!(c.ops2, gates.len() as u64);
        // An 8-input LUT that is really x0 AND x1 costs one lowered gate.
        let mut net = Net::new(8);
        let ins: Vec<Id> = (0..8).map(|i| net.var(i)).collect();
        let and = net.lut(ins, vec![0x8888_8888_8888_8888; 4]);
        assert_eq!(net.cost(and).ops2, 1);
    }
}
