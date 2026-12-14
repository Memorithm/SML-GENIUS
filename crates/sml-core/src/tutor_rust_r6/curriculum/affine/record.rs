//! Portable routing only. An imported rule is a hypothesis, never a skill.
use super::*;
use crate::elastic_ngram_paged_sha::sha256;

impl Predicate {
    /// Versioned little-endian record. The checksum detects corruption,
    /// not authorship. No output tables, leaf indices or cached routes.
    pub fn to_record(self) -> [u8; 57] {
        let mut bytes = [0; 57];
        bytes[..4].copy_from_slice(b"R7V1");
        bytes[4..6].copy_from_slice(&self.guard.bit.to_le_bytes());
        bytes[6] = u8::from(self.guard.set);
        bytes[7..9].copy_from_slice(&self.product.to_le_bytes());
        bytes[9..25].copy_from_slice(&self.weights.to_le_bytes());
        let hash = sha256(&bytes[..25]);
        bytes[25..].copy_from_slice(&hash);
        bytes
    }
    /// Decode a canonical candidate. Rebuild routes locally and use
    /// Bank::rebind for fresh selection and a full independent exam.
    pub fn from_record(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 57 || &bytes[..4] != b"R7V1" || bytes[25..] != sha256(&bytes[..25]) {
            return Err("invalid R7v record".into());
        }
        let bit = u16::from_le_bytes([bytes[4], bytes[5]]);
        let product = u16::from_le_bytes([bytes[7], bytes[8]]);
        let weights = u128::from_le_bytes(bytes[9..25].try_into().unwrap());
        if !bit.is_power_of_two()
            || bytes[6] > 1
            || product & bit != 0
            || weights & u128::from(bit) != 0
            || weights >> QUADRATIC != 0
            || match product.count_ones() {
                0 => false,
                1 | 2 => true,
                3 => weights >> LINEAR != 0,
                _ => weights != 0,
            }
        {
            return Err("noncanonical R7v predicate".into());
        }
        Ok(Self {
            guard: Guard {
                bit,
                set: bytes[6] == 1,
            },
            product,
            weights,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{branches, verified_fixture};
    use super::*;
    #[test]
    fn disk_reload_transfer_and_corruption() {
        let bank = verified_fixture();
        let mut targets = branches(|a, _| a & 15 == 15, |_, b| b & 1 != 0).into_iter();
        let bytes = {
            let t = targets.next().unwrap();
            let Outcome::Exact(skill) = bank.learn_conjunction(&t).unwrap().outcome else {
                panic!()
            };
            skill.predicate().to_record()
        };
        let path = std::env::temp_dir().join(format!(
            "sml-r7v-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            use std::io::Write;
            std::fs::File::create_new(&path)
                .unwrap()
                .write_all(&bytes)
                .unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let route = Predicate::from_record(&raw).unwrap().prepare();
        let mut labels = 0;
        for t in targets {
            let r = bank.rebind(&route, &t).unwrap();
            labels += r.counts.labels;
            assert_eq!(r.counts.cached_exam_routes, DOMAIN);
            assert!(matches!(r.outcome, Outcome::Exact(_)));
        }
        println!("rebind labels {labels}");
        assert!(Predicate::from_record(&raw[..56]).is_err());
        for i in 0..bytes.len() * 8 {
            let mut bad = bytes;
            bad[i / 8] ^= 1 << (i % 8);
            assert!(Predicate::from_record(&bad).is_err());
        }
        for (index, value) in [(0, 0), (4, 3), (6, 2), (7, 1), (9, 2), (24, 255)] {
            let mut bad = bytes;
            bad[index] = value;
            let hash = sha256(&bad[..25]);
            bad[25..].copy_from_slice(&hash);
            assert!(Predicate::from_record(&bad).is_err());
        }
    }

    #[test]
    fn previous_degrees_roundtrip() {
        let guard = Guard { bit: 4, set: false };
        for (product, weights) in [
            (0, BIAS | 1),
            (0, (1u128 << (QUADRATIC - 1)) | 2),
            (0x70, BIAS | 8),
        ] {
            let predicate = Predicate {
                guard,
                product,
                weights,
            };
            assert_eq!(
                Predicate::from_record(&predicate.to_record()).unwrap(),
                predicate
            );
        }
    }
}
