//! Admission for the full resident Rust TRAIN pack and its independently pinned order.
use crate::{
    elastic_ngram_paged_sha::{parse_hex, sha256},
    rust_train_resident_corpus::{ResidentRustTrainCorpus, TrainDocument},
};
use std::io::{self, Read};

const MAX_MANIFEST: usize = 96 * 1024 * 1024;
const MAX_ORDER: usize = 16 * 1024 * 1024;
const MAX_DOCS: usize = 1_000_000;
pub const MANIFEST: &str = "SML_RUST_TRAIN_PACK_V1";
pub const ORDER: &str = "SML_RUST_TUTOR_ORDER_V1";

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
fn decimal(i: &str) -> io::Result<usize> {
    let n = i
        .parse::<usize>()
        .map_err(|_| invalid("invalid decimal field"))?;
    if n.to_string() != i {
        return Err(invalid("noncanonical decimal"));
    }
    Ok(n)
}
fn bounded(content: &[u8], cap: usize, pin: [u8; 32]) -> io::Result<&str> {
    if content.is_empty()
        || content.len() > cap
        || sha256(content) != pin
        || !content.ends_with(b"\n")
    {
        return Err(invalid("unreviewed or oversized corpus metadata"));
    }
    let text = std::str::from_utf8(content).map_err(|_| invalid("non-UTF8 metadata"))?;
    if !text.is_ascii() || text.contains(['\r', '\0']) {
        return Err(invalid("invalid metadata text"));
    }
    Ok(text)
}
pub struct RustTrainPlan {
    docs: Vec<TrainDocument>,
    order: Vec<usize>,
    byte_count: usize,
}
impl RustTrainPlan {
    /// Pins come from the trusted admission side, never from the pack itself.
    /// The attribution ledger is validated upstream and bound to the exact
    /// pack manifest. This parser does not grant training permission by itself.
    pub fn from_reviewed(
        manifest: &[u8],
        manifest_pin: [u8; 32],
        expected_attribution: [u8; 32],
        order: &[u8],
        order_pin: [u8; 32],
    ) -> io::Result<Self> {
        Self::from_reviewed_scope(
            manifest,
            manifest_pin,
            expected_attribution,
            order,
            order_pin,
            (MANIFEST, ORDER),
        )
    }

    fn from_reviewed_scope(
        manifest: &[u8],
        manifest_pin: [u8; 32],
        expected_attribution: [u8; 32],
        order: &[u8],
        order_pin: [u8; 32],
        headers: (&str, &str),
    ) -> io::Result<Self> {
        let mut lines = bounded(manifest, MAX_MANIFEST, manifest_pin)?.lines();
        if lines.next() != Some(headers.0) || lines.next() != Some("TRAIN") {
            return Err(invalid("wrong corpus scope or non-TRAIN pack"));
        }
        let ledger = parse_hex(
            lines
                .next()
                .ok_or_else(|| invalid("missing attribution binding"))?,
        )
        .ok_or_else(|| invalid("invalid attribution binding"))?;
        if ledger != expected_attribution || ledger == [0; 32] {
            return Err(invalid("attribution binding mismatch"));
        }
        let size = decimal(lines.next().ok_or_else(|| invalid("missing byte count"))?)?;
        let n = decimal(lines.next().ok_or_else(|| invalid("missing file count"))?)?;
        if n == 0 || n > MAX_DOCS {
            return Err(invalid("Rust pack file count bound"));
        }
        let mut docs = Vec::new();
        docs.try_reserve_exact(n)
            .map_err(|_| invalid("cannot reserve Rust manifest index"))?;
        let mut total = 0usize;
        for l in lines {
            if docs.len() == n {
                return Err(invalid("extra Rust manifest documents"));
            }
            let (len, digest) = l
                .split_once('\t')
                .ok_or_else(|| invalid("invalid Rust document row"))?;
            let bytes = decimal(len)?;
            let digest =
                parse_hex(digest).ok_or_else(|| invalid("invalid Rust document digest"))?;
            if !(3..=262_144).contains(&bytes) || digest == [0; 32] {
                return Err(invalid("Rust document bound"));
            }
            total = total
                .checked_add(bytes)
                .ok_or_else(|| invalid("Rust corpus size overflow"))?;
            docs.push(TrainDocument { bytes, digest });
        }
        if docs.len() != n || total != size {
            return Err(invalid("Rust manifest counts disagree"));
        }
        let mut seq = bounded(order, MAX_ORDER, order_pin)?.lines();
        if seq.next() != Some(headers.1)
            || seq.next().and_then(parse_hex) != Some(manifest_pin)
            || seq.next() != Some("TRAIN")
        {
            return Err(invalid("Tutor order is not bound to this TRAIN pack"));
        }
        let mut position = Vec::new();
        position
            .try_reserve_exact(n)
            .map_err(|_| invalid("cannot reserve Tutor order"))?;
        let mut seen = vec![false; n];
        for l in seq {
            let i = decimal(l)?;
            let seen_i = seen
                .get_mut(i)
                .ok_or_else(|| invalid("Tutor index out of range"))?;
            if std::mem::replace(seen_i, true) {
                return Err(invalid("Tutor repeats a document"));
            }
            position.push(i);
        }
        if position.len() != n {
            return Err(invalid("Tutor omitted a document"));
        }
        Ok(Self {
            docs,
            order: position,
            byte_count: size,
        })
    }

    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
    pub fn document_count(&self) -> usize {
        self.docs.len()
    }
    pub fn byte_targets(&self) -> usize {
        // The parser requires at least three bytes per document.
        self.byte_count - 2 * self.docs.len()
    }
    pub fn order(&self) -> &[usize] {
        &self.order
    }
    pub fn load_serious(
        &self,
        reader: impl Read,
        budget: usize,
    ) -> io::Result<ResidentRustTrainCorpus> {
        ResidentRustTrainCorpus::load_serious(reader, &self.docs, budget)
    }
}

pub const FRENCH_MANIFEST: &str = "SML_FRENCH_TRAIN_PACK_V1";
pub const FRENCH_ORDER: &str = "SML_FRENCH_TUTOR_ORDER_V1";

/// Separately versioned byte-training input for a reviewed French corpus.
/// This does not certify source rights, language quality, or dispatch.
pub struct FrenchTrainPlan(RustTrainPlan);

impl FrenchTrainPlan {
    pub fn from_reviewed(
        manifest: &[u8],
        manifest_pin: [u8; 32],
        expected_attribution: [u8; 32],
        order: &[u8],
        order_pin: [u8; 32],
    ) -> io::Result<Self> {
        RustTrainPlan::from_reviewed_scope(
            manifest,
            manifest_pin,
            expected_attribution,
            order,
            order_pin,
            (FRENCH_MANIFEST, FRENCH_ORDER),
        )
        .map(Self)
    }

    pub fn byte_count(&self) -> usize {
        self.0.byte_count()
    }
    pub fn document_count(&self) -> usize {
        self.0.document_count()
    }
    pub fn byte_targets(&self) -> usize {
        self.0.byte_targets()
    }
    pub fn order(&self) -> &[usize] {
        self.0.order()
    }
    pub fn load_serious(
        &self,
        reader: impl Read,
        budget: usize,
    ) -> io::Result<ResidentRustTrainCorpus> {
        self.0.load_serious(reader, budget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elastic_ngram_paged_sha::hex;

    #[test]
    fn exact_pack_and_order_binding_and_no_mini_train() {
        let a = b"fn a() {}\n";
        let b = b"fn b() {}\n";
        let a_hash = hex(&sha256(a));
        let b_hash = hex(&sha256(b));
        let attribution = [5; 32];
        let m = format!(
            "{MANIFEST}\nTRAIN\n{}\n{}\n2\n{}\t{a_hash}\n{}\t{b_hash}\n",
            hex(&attribution),
            a.len() + b.len(),
            a.len(),
            b.len()
        );
        let mp = sha256(m.as_bytes());
        let o = format!("{ORDER}\n{}\nTRAIN\n1\n0\n", hex(&mp));
        let parse = |mm: &str, oo: &str| {
            RustTrainPlan::from_reviewed(
                mm.as_bytes(),
                sha256(mm.as_bytes()),
                attribution,
                oo.as_bytes(),
                sha256(oo.as_bytes()),
            )
        };
        let p = parse(&m, &o).unwrap();
        assert_eq!(p.byte_count(), a.len() + b.len());
        assert_eq!(p.order(), &[1, 0]);
        assert!(p
            .load_serious(
                [a.as_slice(), b.as_slice()].concat().as_slice(),
                2_000_000_000
            )
            .is_err());
        assert!(parse(&m, &o.replace("1\n0\n", "1\n1\n")).is_err());
        assert!(parse(&m, &o.replace("1\n0\n", "1\n")).is_err());
        assert!(parse(&m, &o.replace("1\n0\n", "1\n2\n")).is_err());
        assert!(parse(&m, &o.replace("TRAIN", "TEST")).is_err());
        assert!(parse(&m.replace("TRAIN", "DEV"), &o).is_err());
        assert!(parse(&m, &o.replace(&hex(&mp), &hex(&[3; 32]))).is_err());
        assert!(RustTrainPlan::from_reviewed(
            m.as_bytes(),
            mp,
            [4; 32],
            o.as_bytes(),
            sha256(o.as_bytes())
        )
        .is_err());
    }

    #[test]
    fn french_packs_cannot_cross_the_legacy_rust_entry_point() {
        let texts = ["Été à Orgeval.", "Données vérifiées."];
        let ledger = [9; 32];
        let n: usize = texts.iter().map(|t| t.len()).sum();
        let data = texts
            .iter()
            .map(|t| format!("{}\t{}\n", t.len(), hex(&sha256(t.as_bytes()))))
            .collect::<String>();
        let m = format!("{FRENCH_MANIFEST}\nTRAIN\n{}\n{n}\n2\n{data}", hex(&ledger));
        let m_pin = sha256(m.as_bytes());
        let o = format!("{FRENCH_ORDER}\n{}\nTRAIN\n1\n0\n", hex(&m_pin));
        let parse = |m: &str, o: &str, reviewed_ledger| {
            FrenchTrainPlan::from_reviewed(
                m.as_bytes(),
                sha256(m.as_bytes()),
                reviewed_ledger,
                o.as_bytes(),
                sha256(o.as_bytes()),
            )
        };
        let p = parse(&m, &o, ledger).unwrap();
        assert_eq!(
            (
                p.byte_count(),
                p.document_count(),
                p.byte_targets(),
                p.order()
            ),
            (n, 2, n - 4, &[1, 0][..])
        );
        assert!(p
            .load_serious(texts.join("").as_bytes(), 2_000_000_000)
            .is_err());
        assert!(RustTrainPlan::from_reviewed(
            m.as_bytes(),
            m_pin,
            ledger,
            o.as_bytes(),
            sha256(o.as_bytes())
        )
        .is_err());
        assert!(parse(&m, &o, [8; 32]).is_err());
        assert!(parse(&m, &o.replace(FRENCH_ORDER, ORDER), ledger).is_err());
        assert!(parse(&m, &o.replace("TRAIN", "DEV"), ledger).is_err());
        assert!(parse(&m, &o.replace("1\n0\n", "1\n1\n"), ledger).is_err());
        let changed = m.replace(FRENCH_MANIFEST, MANIFEST);
        let rebound = o.replace(&hex(&m_pin), &hex(&sha256(changed.as_bytes())));
        assert!(parse(&changed, &rebound, ledger).is_err());
    }
}
