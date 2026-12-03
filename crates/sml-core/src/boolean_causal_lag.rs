//! SML-BCD/1: bounded joint lagged functional support.
//!
//! Inputs are packed observed channels. Targets are separate. A feature at
//! lag L reads only input[t-L] in the same episode, with L strictly positive.
//! This is an offline conditional-function fit, not a causal graph oracle.

use crate::boolean_causal_discovery::{
    BcdError, BooleanTransition, Influence, MAX_INPUTS,
};

pub const MAX_LAG: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LagFeature {
    pub channel: usize,
    pub lag: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Episode<'a> {
    pub inputs: &'a [u64],
    pub targets: &'a [bool],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LagError {
    Width,
    InvalidFeature { index: usize },
    DuplicateFeature { index: usize },
    EpisodeLength { index: usize },
    CountOverflow,
    Evidence(BcdError),
}

impl From<BcdError> for LagError {
    fn from(error: BcdError) -> Self {
        Self::Evidence(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LagCounts {
    pub eligible_rows: usize,
    pub discarded_prefix_rows: usize,
}

/// Frozen feature order determines the bit positions in the fitted table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaggedTransition {
    features: Vec<LagFeature>,
    table: BooleanTransition,
    counts: LagCounts,
}

fn validate_features(features: &[LagFeature]) -> Result<usize, LagError> {
    if features.is_empty() || features.len() > MAX_INPUTS {
        return Err(LagError::Width);
    }
    let mut max_lag = 0;
    for (index, feature) in features.iter().enumerate() {
        if feature.channel >= 64 || feature.lag == 0 || feature.lag > MAX_LAG {
            return Err(LagError::InvalidFeature { index });
        }
        if features[..index].contains(feature) {
            return Err(LagError::DuplicateFeature { index });
        }
        max_lag = max_lag.max(feature.lag);
    }
    Ok(max_lag)
}

fn count_rows(episodes: &[Episode<'_>], max_lag: usize) -> Result<LagCounts, LagError> {
    let mut counts = LagCounts {
        eligible_rows: 0,
        discarded_prefix_rows: 0,
    };
    for (index, episode) in episodes.iter().enumerate() {
        if episode.inputs.len() != episode.targets.len() {
            return Err(LagError::EpisodeLength { index });
        }
        let prefix = episode.inputs.len().min(max_lag);
        counts.discarded_prefix_rows = counts
            .discarded_prefix_rows
            .checked_add(prefix)
            .ok_or(LagError::CountOverflow)?;
        counts.eligible_rows = counts
            .eligible_rows
            .checked_add(episode.inputs.len() - prefix)
            .ok_or(LagError::CountOverflow)?;
    }
    Ok(counts)
}

fn address(features: &[LagFeature], inputs: &[u64], t: usize) -> usize {
    let mut result = 0;
    for (index, feature) in features.iter().enumerate() {
        let bit = (inputs[t - feature.lag] >> feature.channel) & 1;
        result |= (bit as usize) << index;
    }
    result
}

impl LaggedTransition {
    /// Fit a complete local function on TRAIN. Missing or contradictory
    /// combinations abstain with an explicit evidence error.
    pub fn fit(features: &[LagFeature], episodes: &[Episode<'_>]) -> Result<Self, LagError> {
        let max_lag = validate_features(features)?;
        let counts = count_rows(episodes, max_lag)?;
        let rows = episodes.iter().flat_map(|episode| {
            (max_lag..episode.inputs.len()).map(move |t| {
                (address(features, episode.inputs, t), episode.targets[t])
            })
        });
        let table = BooleanTransition::fit(features.len(), rows)?;
        Ok(Self {
            features: features.to_vec(),
            table,
            counts,
        })
    }

    /// Check a separate complete panel against the frozen function.
    /// The caller is responsible for independent episode provenance.
    pub fn confirm(&self, episodes: &[Episode<'_>]) -> Result<bool, LagError> {
        let other = Self::fit(&self.features, episodes)?;
        Ok(self.table == other.table)
    }

    #[must_use]
    pub fn features(&self) -> &[LagFeature] {
        &self.features
    }

    #[must_use]
    pub fn counts(&self) -> LagCounts {
        self.counts
    }

    #[must_use]
    pub fn table(&self) -> &BooleanTransition {
        &self.table
    }

    /// Enumerate essential features without a marginal screening stage.
    pub fn support(&self) -> Result<Vec<(LagFeature, Influence)>, LagError> {
        let mut support = Vec::new();
        for (index, feature) in self.features.iter().copied().enumerate() {
            let influence = self.table.influence(index)?;
            if influence.changed_pairs != 0 {
                support.push((feature, influence));
            }
        }
        Ok(support)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEATURES: [LagFeature; 3] = [
        LagFeature { channel: 0, lag: 2 },
        LagFeature { channel: 1, lag: 5 },
        LagFeature { channel: 2, lag: 1 },
    ];

    #[test]
    fn exact_joint_lagged_xor_support() {
        let mut inputs = [[0_u64; 6]; 8];
        let mut targets = [[false; 6]; 8];
        for i in 0..8 {
            inputs[i][3] = (i & 1) as u64;
            inputs[i][0] = (i & 2) as u64;
            inputs[i][4] = (i & 4) as u64;
            targets[i][5] = (i & 1 != 0) ^ (i & 2 != 0);
        }
        let episodes: Vec<_> = inputs
            .iter()
            .zip(&targets)
            .map(|(inputs, targets)| Episode { inputs, targets })
            .collect();
        let model = LaggedTransition::fit(&FEATURES, &episodes).unwrap();
        assert_eq!(model.table().anf_masks(), vec![1, 2]);
        assert_eq!(
            model.counts(),
            LagCounts {
                eligible_rows: 8,
                discarded_prefix_rows: 40,
            }
        );
        let support = model.support().unwrap();
        assert_eq!(support.len(), 2);
        assert_eq!(support[0].0, FEATURES[0]);
        assert_eq!(support[1].0, FEATURES[1]);
        assert_eq!(support[0].1.changed_pairs, 4);
        let mut reversed = episodes.clone();
        reversed.reverse();
        assert!(model.confirm(&reversed).unwrap());
        // Reordered fixture is a deterministic check, not independent data.
        let mut altered = targets;
        altered[0][5] = true;
        let different: Vec<_> = inputs
            .iter()
            .zip(&altered)
            .map(|(inputs, targets)| Episode { inputs, targets })
            .collect();
        assert!(!model.confirm(&different).unwrap());
    }

    #[test]
    fn rejects_cross_episode_and_missing_evidence() {
        let episode = Episode {
            inputs: &[0, 1, 0],
            targets: &[false, true, false],
        };
        let short = [episode; 4];
        assert_eq!(
            LaggedTransition::fit(&FEATURES, &short),
            Err(LagError::Evidence(BcdError::Missing { address: 0 }))
        );
    }

    #[test]
    fn rejects_invalid_features_and_episode_shape() {
        let zero = LagFeature { channel: 0, lag: 0 };
        assert_eq!(
            LaggedTransition::fit(&[zero], &[]),
            Err(LagError::InvalidFeature { index: 0 })
        );
        let invalid = LagFeature {
            channel: 64,
            lag: 1,
        };
        assert_eq!(
            LaggedTransition::fit(&[invalid], &[]),
            Err(LagError::InvalidFeature { index: 0 })
        );
        assert_eq!(
            LaggedTransition::fit(&[FEATURES[0]; 2], &[]),
            Err(LagError::DuplicateFeature { index: 1 })
        );
        let episode = Episode {
            inputs: &[0],
            targets: &[],
        };
        assert_eq!(
            LaggedTransition::fit(&FEATURES, &[episode]),
            Err(LagError::EpisodeLength { index: 0 })
        );
    }
}
