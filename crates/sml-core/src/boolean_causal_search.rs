//! SML-BCD/2: bounded exhaustive search of small joint lag supports.
//! All candidates see identical time positions. No marginal filter.
//! Completeness is relative to the declared pool, order and work budget.

use crate::boolean_causal_discovery::{BcdError, BooleanTransition};
use crate::boolean_causal_lag::{Episode, LagFeature, MAX_LAG};

pub const MAX_POOL: usize = 64;
pub const MAX_ORDER: usize = 3;
pub const MAX_ROWS: usize = 65_536;
pub const MAX_WORK: u64 = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchError {
    Configuration,
    Feature { index: usize },
    Episode { index: usize },
    RowLimit,
    NoRows,
    Evidence(BcdError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub features: Vec<LagFeature>,
    pub table: BooleanTransition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchReport {
    pub common_rows: usize,
    pub common_horizon: usize,
    pub attempted: u64,
    pub incomplete: u64,
    pub conflicting: u64,
    pub redundant: u64,
    pub work: u64,
    pub complete: bool,
    pub candidates: Vec<Candidate>,
}

/// Enumerate supports in increasing cardinality and lexicographic pool order.
/// A support is admitted only if its full deterministic table is observed and
/// every feature is essential. No claim of causal identification is made.
pub fn discover(
    pool: &[LagFeature],
    episodes: &[Episode<'_>],
    max_order: usize,
    budget: u64,
) -> Result<SearchReport, SearchError> {
    if pool.is_empty()
        || pool.len() > MAX_POOL
        || max_order == 0
        || max_order > MAX_ORDER
        || max_order > pool.len()
        || budget == 0
        || budget > MAX_WORK
    {
        return Err(SearchError::Configuration);
    }
    let mut horizon = 0;
    for (index, feature) in pool.iter().enumerate() {
        if feature.channel >= 64
            || feature.lag == 0
            || feature.lag > MAX_LAG
            || pool[..index].contains(feature)
        {
            return Err(SearchError::Feature { index });
        }
        horizon = horizon.max(feature.lag);
    }
    let mut rows = Vec::new();
    for (index, episode) in episodes.iter().enumerate() {
        if episode.inputs.len() != episode.targets.len() {
            return Err(SearchError::Episode { index });
        }
        for t in horizon..episode.inputs.len() {
            if rows.len() == MAX_ROWS {
                return Err(SearchError::RowLimit);
            }
            let mut packed = 0_u64;
            for (i, feature) in pool.iter().enumerate() {
                let bit = (episode.inputs[t - feature.lag] >> feature.channel) & 1;
                packed |= bit << i;
            }
            rows.push((packed, episode.targets[t]));
        }
    }
    if rows.is_empty() {
        return Err(SearchError::NoRows);
    }
    let mut report = SearchReport {
        common_rows: rows.len(),
        common_horizon: horizon,
        attempted: 0,
        incomplete: 0,
        conflicting: 0,
        redundant: 0,
        work: 0,
        complete: true,
        candidates: Vec::new(),
    };
    for order in 1..=max_order {
        let mut indices: Vec<_> = (0..order).collect();
        loop {
            // Reserve an abstract work charge for projection, table fitting
            // and influence scans before evaluating a set.
            let charge =
                rows.len() as u64 * (order as u64 + 1) + (1_u64 << order) * (order as u64 + 1);
            if charge > budget - report.work {
                report.complete = false;
                return Ok(report);
            }
            report.work += charge;
            report.attempted += 1;
            let projected = rows.iter().map(|&(packed, target)| {
                let mut address = 0;
                for (i, &source) in indices.iter().enumerate() {
                    address |= (((packed >> source) & 1) as usize) << i;
                }
                (address, target)
            });
            match BooleanTransition::fit(order, projected) {
                Ok(table) => {
                    let essential = (0..order).all(|i| {
                        table
                            .influence(i)
                            .is_ok_and(|value| value.changed_pairs != 0)
                    });
                    if essential {
                        report.candidates.push(Candidate {
                            features: indices.iter().map(|&i| pool[i]).collect(),
                            table,
                        });
                    } else {
                        report.redundant += 1;
                    }
                }
                Err(BcdError::Missing { .. }) => report.incomplete += 1,
                Err(BcdError::Conflict { .. }) => report.conflicting += 1,
                Err(_) => return Err(SearchError::Configuration),
            }
            let Some(pivot) = (0..order)
                .rev()
                .find(|&i| indices[i] < pool.len() - order + i)
            else {
                break;
            };
            indices[pivot] += 1;
            for i in pivot + 1..order {
                indices[i] = indices[i - 1] + 1;
            }
        }
    }
    Ok(report)
}

/// Confirm one frozen candidate on a separate complete panel at the original
/// search horizon. Caller must ensure that the episodes are independent.
pub fn confirm_candidate(
    candidate: &Candidate,
    horizon: usize,
    episodes: &[Episode<'_>],
) -> Result<bool, SearchError> {
    if candidate.features.is_empty()
        || candidate.features.len() > MAX_ORDER
        || horizon == 0
        || horizon > MAX_LAG
    {
        return Err(SearchError::Configuration);
    }
    for (index, feature) in candidate.features.iter().enumerate() {
        if feature.channel >= 64
            || feature.lag == 0
            || feature.lag > horizon
            || candidate.features[..index].contains(feature)
        {
            return Err(SearchError::Feature { index });
        }
    }
    let mut count = 0;
    for (index, episode) in episodes.iter().enumerate() {
        if episode.inputs.len() != episode.targets.len() {
            return Err(SearchError::Episode { index });
        }
        let eligible = episode.inputs.len().saturating_sub(horizon);
        if eligible > MAX_ROWS - count {
            return Err(SearchError::RowLimit);
        }
        count += eligible;
    }
    if count == 0 {
        return Err(SearchError::NoRows);
    }
    let rows = episodes.iter().flat_map(|episode| {
        (horizon..episode.inputs.len()).map(move |t| {
            let mut address = 0;
            for (i, feature) in candidate.features.iter().enumerate() {
                let bit = (episode.inputs[t - feature.lag] >> feature.channel) & 1;
                address |= (bit as usize) << i;
            }
            (address, episode.targets[t])
        })
    });
    let observed =
        BooleanTransition::fit(candidate.features.len(), rows).map_err(SearchError::Evidence)?;
    Ok(observed == candidate.table)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> [LagFeature; 3] {
        [
            LagFeature { channel: 0, lag: 1 },
            LagFeature { channel: 1, lag: 1 },
            LagFeature { channel: 2, lag: 1 },
        ]
    }

    #[test]
    fn xor_pair_survives_failed_singletons() {
        let inputs: Vec<u64> = (0..8).chain([0]).collect();
        let targets: Vec<_> = std::iter::once(false)
            .chain((0..8).map(|x| (x & 1 != 0) ^ (x & 2 != 0)))
            .collect();
        let episodes = [Episode {
            inputs: &inputs,
            targets: &targets,
        }];
        let report = discover(&pool(), &episodes, 3, MAX_WORK).unwrap();
        assert!(report.complete);
        assert_eq!(report.common_rows, 8);
        assert_eq!(report.attempted, 7);
        assert_eq!(report.conflicting, 5);
        assert_eq!(report.redundant, 1);
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].features, pool()[..2]);
        assert_eq!(report.candidates[0].table.anf_masks(), vec![1, 2]);
    }

    #[test]
    fn frozen_confirmation_uses_common_horizon() {
        let candidate = Candidate {
            features: vec![pool()[0]],
            table: BooleanTransition::fit(1, [(0, false), (1, true)]).unwrap(),
        };
        let episode = Episode {
            inputs: &[0, 0, 1, 0, 0],
            targets: &[false, true, true, true, false],
        };
        assert!(confirm_candidate(&candidate, 3, &[episode]).unwrap());
        assert_eq!(
            confirm_candidate(&candidate, 1, &[episode]),
            Err(SearchError::Evidence(BcdError::Conflict { address: 0 }))
        );
        let other = Episode {
            inputs: episode.inputs,
            targets: &[false, false, false, false, true],
        };
        assert!(!confirm_candidate(&candidate, 3, &[other]).unwrap());
    }

    #[test]
    fn triple_parity_and_budget_abstention() {
        let inputs: Vec<u64> = (0..8).chain([0]).collect();
        let targets: Vec<_> = std::iter::once(false)
            .chain((0_u64..8).map(|x| x.count_ones() % 2 == 1))
            .collect();
        let episodes = [Episode {
            inputs: &inputs,
            targets: &targets,
        }];
        let short = discover(&pool(), &episodes, 3, 1).unwrap();
        assert!(!short.complete);
        assert_eq!(short.attempted, 0);
        let full = discover(&pool(), &episodes, 3, MAX_WORK).unwrap();
        assert!(full.complete);
        assert_eq!(full.conflicting, 6);
        assert_eq!(full.candidates.len(), 1);
        assert_eq!(full.candidates[0].table.anf_masks(), vec![1, 2, 4]);
    }

    #[test]
    fn common_horizon_and_no_cross_episode_rows() {
        let features = [pool()[0], LagFeature { channel: 1, lag: 3 }];
        let short = Episode {
            inputs: &[0, 1],
            targets: &[false, true],
        };
        assert_eq!(
            discover(&features, &[short; 3], 2, MAX_WORK),
            Err(SearchError::NoRows)
        );
        let long = Episode {
            inputs: &[0, 1, 0, 1],
            targets: &[false, true, false, true],
        };
        let report = discover(&features, &[short, long], 2, MAX_WORK).unwrap();
        assert_eq!(report.common_rows, 1);
        assert_eq!(report.incomplete, 3);
        assert!(report.candidates.is_empty());
    }
}
