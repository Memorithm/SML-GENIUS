//! R7k: bounded epistemic state for a closed finite prediction domain.
//! Observations must be independently admitted by the caller. This module
//! does not authenticate labels or prove correctness outside the domain.
use std::collections::BTreeSet;

const MAX_DOMAIN: usize = 65_536;
const MAX_CANDIDATES: usize = 64;

/// Evidence state, not a calibrated probability or production certificate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceState {
    /// No candidate agrees with the selection observations.
    Missing,
    /// Multiple extensionally distinct candidates remain.
    Ambiguous { remaining: usize },
    /// A unique compatible hypothesis, not yet proved.
    Provisional {
        selection_observations: usize,
        verification_observations: usize,
        unobserved: usize,
    },
    /// A frozen nominee was falsified by a fresh verification observation.
    Contradicted,
    /// Every declared coordinate agrees with the frozen nominee, conditional
    /// on the correctness of the supplied observations.
    ExactOnDeclaredDomain,
}

/// Selection and verification are separate phases. Observations cannot be
/// counted twice. A failed verification cannot trigger reselection.
pub struct EvidenceSession<'a> {
    viable: BTreeSet<&'a [u8]>,
    seen: Vec<bool>,
    selection_observations: usize,
    verification_observations: usize,
    nominee: Option<&'a [u8]>,
    contradicted: bool,
}

impl<'a> EvidenceSession<'a> {
    /// Deduplicate predictions by exact semantics, not by program identity.
    pub fn new(
        domain: usize,
        candidates: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Self, &'static str> {
        if !(1..=MAX_DOMAIN).contains(&domain) {
            return Err("invalid declared domain");
        }
        let mut viable = BTreeSet::new();
        for (index, table) in candidates.into_iter().enumerate() {
            if index >= MAX_CANDIDATES || table.len() != domain {
                return Err("invalid candidate count or domain");
            }
            viable.insert(table);
        }
        Ok(Self {
            viable,
            seen: vec![false; domain],
            selection_observations: 0,
            verification_observations: 0,
            nominee: None,
            contradicted: false,
        })
    }

    fn admit_coordinate(&mut self, coordinate: usize) -> Result<(), &'static str> {
        let seen = self
            .seen
            .get_mut(coordinate)
            .ok_or("outside declared domain")?;
        if *seen {
            return Err("duplicate observation");
        }
        *seen = true;
        Ok(())
    }

    pub fn observe(&mut self, coordinate: usize, value: u8) -> Result<(), &'static str> {
        if self.nominee.is_some() {
            return Err("selection already frozen");
        }
        self.admit_coordinate(coordinate)?;
        self.selection_observations += 1;
        self.viable.retain(|table| table[coordinate] == value);
        Ok(())
    }

    /// Freeze exactly one hypothesis. No oracle or target identity is read.
    pub fn nominate(&mut self) -> Result<(), &'static str> {
        if self.nominee.is_some() || self.viable.len() != 1 {
            return Err("nomination requires a unique unfrozen hypothesis");
        }
        self.nominee = self.viable.first().copied();
        Ok(())
    }

    /// Only fresh coordinates may verify the immutable nominee.
    pub fn verify(&mut self, coordinate: usize, value: u8) -> Result<(), &'static str> {
        if self.contradicted {
            return Err("nominee already contradicted");
        }
        let nominee = self.nominee.ok_or("no frozen nominee")?;
        self.admit_coordinate(coordinate)?;
        self.verification_observations += 1;
        self.contradicted = nominee[coordinate] != value;
        Ok(())
    }

    pub fn state(&self) -> EvidenceState {
        if self.contradicted {
            return EvidenceState::Contradicted;
        }
        let unobserved =
            self.seen.len() - self.selection_observations - self.verification_observations;
        match self.viable.len() {
            0 => EvidenceState::Missing,
            1 if self.nominee.is_some() && unobserved == 0 => EvidenceState::ExactOnDeclaredDomain,
            1 => EvidenceState::Provisional {
                selection_observations: self.selection_observations,
                verification_observations: self.verification_observations,
                unobserved,
            },
            remaining => EvidenceState::Ambiguous { remaining },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_is_not_certified_and_fresh_evidence_is_required() {
        let a = [0, 1, 2, 3];
        let b = [0, 9, 2, 3];
        let mut session = EvidenceSession::new(4, [a.as_slice(), b.as_slice()]).unwrap();
        assert_eq!(session.state(), EvidenceState::Ambiguous { remaining: 2 });
        assert!(session.nominate().is_err());
        assert!(session.verify(0, 0).is_err());
        session.observe(1, 1).unwrap();
        session.nominate().unwrap();
        assert_eq!(
            session.state(),
            EvidenceState::Provisional {
                selection_observations: 1,
                verification_observations: 0,
                unobserved: 3,
            }
        );
        assert!(session.observe(0, 0).is_err());
        assert!(session.verify(1, 1).is_err());
        assert!(session.verify(4, 0).is_err());
        session.verify(0, 0).unwrap();
        session.verify(2, 2).unwrap();
        assert_eq!(
            session.state(),
            EvidenceState::Provisional {
                selection_observations: 1,
                verification_observations: 2,
                unobserved: 1,
            }
        );
        session.verify(3, 3).unwrap();
        assert_eq!(session.state(), EvidenceState::ExactOnDeclaredDomain);
    }

    #[test]
    fn contradiction_is_sticky_and_missing_does_not_invent_a_candidate() {
        let a = [0, 1, 2];
        let b = [0, 9, 2];
        let mut session = EvidenceSession::new(3, [a.as_slice(), b.as_slice()]).unwrap();
        session.observe(1, 1).unwrap();
        session.nominate().unwrap();
        session.verify(2, 7).unwrap();
        assert_eq!(session.state(), EvidenceState::Contradicted);
        assert!(session.verify(0, 0).is_err());
        assert!(session.nominate().is_err());
        assert_eq!(session.state(), EvidenceState::Contradicted);

        let mut missing = EvidenceSession::new(3, [a.as_slice(), b.as_slice()]).unwrap();
        missing.observe(1, 5).unwrap();
        assert_eq!(missing.state(), EvidenceState::Missing);
        assert!(missing.nominate().is_err());
    }

    #[test]
    fn semantic_duplicates_and_bounds_are_handled() {
        let a = [0, 1];
        let b = [0, 1];
        let mut session = EvidenceSession::new(2, [a.as_slice(), b.as_slice()]).unwrap();
        assert_eq!(
            session.state(),
            EvidenceState::Provisional {
                selection_observations: 0,
                verification_observations: 0,
                unobserved: 2,
            }
        );
        session.nominate().unwrap();
        session.verify(0, 0).unwrap();
        session.verify(1, 1).unwrap();
        assert_eq!(session.state(), EvidenceState::ExactOnDeclaredDomain);
        assert!(EvidenceSession::new(0, [a.as_slice()]).is_err());
        assert!(EvidenceSession::new(3, [a.as_slice()]).is_err());
        assert!(EvidenceSession::new(2, [a.as_slice(); 65]).is_err());
        assert_eq!(
            EvidenceSession::new(2, []).unwrap().state(),
            EvidenceState::Missing
        );
    }
}
