//! NIR-02: which implementation may run an operation, and why it was chosen.
//!
//! The caller names a target. The registry never replaces it: a GPU request
//! without a qualified GPU candidate is refused, with one reason per
//! candidate. Qualification is not a declaration: the registry runs a panel on
//! the candidate and compares every output byte itself.

use std::collections::BTreeMap;
use std::fmt;

use sml_core::tutor::hash::{Canonical, Digest};

use super::plan::BackendClass;

/// Where an operation has to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Cpu,
    /// A physical GPU. Software adapters are refused.
    Gpu,
    /// Any adapter behind the GPU interface, including one that runs on the
    /// CPU. For correctness tests only: it proves nothing about a GPU.
    GpuInterface,
}

impl Target {
    #[must_use]
    pub const fn class(self) -> BackendClass {
        match self {
            Self::Cpu => BackendClass::Cpu,
            Self::Gpu | Self::GpuInterface => BackendClass::Gpu,
        }
    }
}

/// What executes an implementation, as reported by its driver.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Device {
    Cpu,
    Adapter {
        identity: String,
        /// False for a software, virtual or unknown adapter.
        physical: bool,
    },
}

impl Device {
    #[must_use]
    pub const fn class(&self) -> BackendClass {
        match self {
            Self::Cpu => BackendClass::Cpu,
            Self::Adapter { .. } => BackendClass::Gpu,
        }
    }
}

/// Static declaration of one implementation of one semantic operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: &'static str,
    /// Changes whenever the code changes in a way that voids measurements.
    pub revision: u32,
    /// Same name as [`super::OperatorId::name`].
    pub operator: &'static str,
    pub class: BackendClass,
    /// Width of the physical words it computes on. Inputs and outputs are
    /// always little-endian `u64` words without alignment requirement.
    pub word_bits: u32,
    pub max_inputs: u64,
    pub max_blocks: u64,
}

/// Bytes one execution needs in addition to its output reservation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resources {
    pub host_bytes: u64,
    pub device_bytes: u64,
}

/// Cases with the complete expected outputs, computed without the candidate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub expected: Vec<Vec<u8>>,
}

impl Panel {
    #[must_use]
    pub fn digest(&self) -> Digest {
        let mut c = Canonical::new("SML_NIR_PANEL_V1");
        c.u64(self.expected.len() as u64);
        for case in &self.expected {
            c.digest(&Digest::of(case));
        }
        c.finish()
    }
}

/// Outcome of the qualification of one candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Qualified {
        device: Device,
        panel: Digest,
    },
    /// Present, but its device could not be opened.
    Unavailable(String),
    /// It ran, or claimed to, and did not give the expected bytes twice.
    Unqualified(String),
}

/// Why a candidate was not eligible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejection {
    OtherTarget,
    Unavailable(String),
    Unqualified(String),
    /// A physical GPU was required.
    NotPhysical(String),
    TooManyInputs {
        max: u64,
    },
    TooManyBlocks {
        max: u64,
    },
    /// The implementation cannot express this operation.
    Unsupported(String),
    HostBytes {
        needed: u64,
    },
    DeviceBytes {
        needed: u64,
    },
}

/// Target and hard bounds of one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub target: Target,
    /// Working memory on the host, outputs excluded.
    pub max_host_bytes: u64,
    pub max_device_bytes: u64,
}

/// One operation to place. Every limit is a hard bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
    pub operator: &'static str,
    pub target: Target,
    pub inputs: u64,
    pub blocks: u64,
    /// Gates or records: the third coordinate of the workload class.
    pub size: u64,
    pub max_host_bytes: u64,
    pub max_device_bytes: u64,
}

/// Workloads that share a measurement: same number of significant bits in
/// each coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkloadClass {
    pub inputs: u32,
    pub blocks: u32,
    pub size: u32,
}

impl Need {
    #[must_use]
    pub const fn class(&self) -> WorkloadClass {
        const fn bits(n: u64) -> u32 {
            u64::BITS - n.leading_zeros()
        }
        WorkloadClass {
            inputs: bits(self.inputs),
            blocks: bits(self.blocks),
            size: bits(self.size),
        }
    }
}

/// One earlier measurement, valid for this device and workload class only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cost {
    pub implementation: &'static str,
    pub revision: u32,
    pub device: Device,
    pub class: WorkloadClass,
    pub nanos: u64,
}

/// The table already has a measurement for the same coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepeatedCost;

type CostKey = (&'static str, u32, Device, WorkloadClass);

/// Frozen measurements. It cannot be changed once built, and its digest is
/// part of every selection that used it. This repository ships none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostTable {
    rows: BTreeMap<CostKey, u64>,
    digest: Digest,
}

impl CostTable {
    pub fn freeze(costs: Vec<Cost>) -> Result<Self, RepeatedCost> {
        let mut rows = BTreeMap::new();
        for c in costs {
            let key = (c.implementation, c.revision, c.device, c.class);
            if rows.insert(key, c.nanos).is_some() {
                return Err(RepeatedCost);
            }
        }
        let mut c = Canonical::new("SML_NIR_COSTS_V1");
        c.u64(rows.len() as u64);
        for ((name, revision, device, class), nanos) in &rows {
            c.str(name).u64(u64::from(*revision));
            match device {
                Device::Cpu => c.str("cpu"),
                Device::Adapter { identity, physical } => {
                    c.str("adapter").str(identity).u64(u64::from(*physical))
                }
            };
            c.u64(u64::from(class.inputs))
                .u64(u64::from(class.blocks))
                .u64(u64::from(class.size))
                .u64(*nanos);
        }
        let digest = c.finish();
        Ok(Self { rows, digest })
    }

    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    fn get(&self, d: &Descriptor, device: &Device, class: WorkloadClass) -> Option<u64> {
        let key = (d.name, d.revision, device.clone(), class);
        self.rows.get(&key).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Lowest frozen cost. Equal costs are settled by registration order.
    Measured { nanos: u64, costs: Digest },
    /// No eligible candidate has a cost here: first in registration order.
    FirstRegistered,
}

/// The choice and everything needed to explain it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub implementation: Descriptor,
    pub device: Device,
    /// Panel on which the implementation was qualified.
    pub panel: Digest,
    pub resources: Resources,
    pub reason: Reason,
    /// Candidates of the operator that were not eligible, in order.
    pub rejected: Vec<(&'static str, Rejection)>,
}

/// No candidate is eligible. Nothing else is tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoImplementation {
    pub operator: &'static str,
    pub target: Target,
    pub rejected: Vec<(&'static str, Rejection)>,
}

impl fmt::Display for NoImplementation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no implementation of {} for {:?}: {:?}",
            self.operator, self.target, self.rejected
        )
    }
}

impl std::error::Error for NoImplementation {}

/// An implementation with this name is already registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicateImplementation(pub &'static str);

/// Candidates in registration order. Put the control of each class first.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: Vec<(Descriptor, Status)>,
}

impl Registry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs every panel case twice on the candidate, then records the outcome.
    /// A candidate that fails stays listed, so that refusals can name it.
    pub fn register(
        &mut self,
        descriptor: Descriptor,
        device: Result<Device, String>,
        panel: &Panel,
        mut run: impl FnMut(usize) -> Result<Vec<u8>, String>,
    ) -> Result<&Status, DuplicateImplementation> {
        if self.entries.iter().any(|(d, _)| d.name == descriptor.name) {
            return Err(DuplicateImplementation(descriptor.name));
        }
        let status = match device {
            Err(reason) => Status::Unavailable(reason),
            Ok(device) if device.class() != descriptor.class => Status::Unqualified(format!(
                "declared {:?}, runs on {device:?}",
                descriptor.class
            )),
            Ok(_) if panel.expected.is_empty() => Status::Unqualified("empty panel".into()),
            Ok(device) => {
                let failure = (0..2).find_map(|_| {
                    panel
                        .expected
                        .iter()
                        .enumerate()
                        .find_map(|(i, expected)| match run(i) {
                            Ok(got) if got == *expected => None,
                            Ok(_) => Some(format!("case {i}: wrong output")),
                            Err(e) => Some(format!("case {i}: {e}")),
                        })
                });
                match failure {
                    Some(reason) => Status::Unqualified(reason),
                    None => Status::Qualified {
                        device,
                        panel: panel.digest(),
                    },
                }
            }
        };
        self.entries.push((descriptor, status));
        Ok(&self.entries[self.entries.len() - 1].1)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&Descriptor, &Status)> {
        self.entries.iter().map(|(d, s)| (d, s))
    }

    /// Excludes, then bounds, then compares costs. `resources` tells what one
    /// implementation needs for this operation, or why it cannot run it.
    pub fn select(
        &self,
        need: &Need,
        costs: Option<&CostTable>,
        mut resources: impl FnMut(&Descriptor) -> Result<Resources, String>,
    ) -> Result<Selection, NoImplementation> {
        let mut rejected = Vec::new();
        let mut best: Option<(Option<u64>, Selection)> = None;
        for (d, status) in &self.entries {
            if d.operator != need.operator {
                continue;
            }
            let (device, panel, resources) = match eligible(d, status, need, &mut resources) {
                Ok(found) => found,
                Err(reason) => {
                    rejected.push((d.name, reason));
                    continue;
                }
            };
            let cost = costs.and_then(|t| t.get(d, device, need.class()));
            let better = match &best {
                None => true,
                Some((None, _)) => cost.is_some(),
                Some((Some(old), _)) => cost.is_some_and(|new| new < *old),
            };
            if better {
                let reason = match (cost, costs) {
                    (Some(nanos), Some(t)) => Reason::Measured {
                        nanos,
                        costs: t.digest(),
                    },
                    _ => Reason::FirstRegistered,
                };
                let selection = Selection {
                    implementation: *d,
                    device: device.clone(),
                    panel,
                    resources,
                    reason,
                    rejected: Vec::new(),
                };
                best = Some((cost, selection));
            }
        }
        match best {
            Some((_, selection)) => Ok(Selection {
                rejected,
                ..selection
            }),
            None => Err(NoImplementation {
                operator: need.operator,
                target: need.target,
                rejected,
            }),
        }
    }
}

fn eligible<'a>(
    d: &Descriptor,
    status: &'a Status,
    need: &Need,
    resources: &mut impl FnMut(&Descriptor) -> Result<Resources, String>,
) -> Result<(&'a Device, Digest, Resources), Rejection> {
    if d.class != need.target.class() {
        return Err(Rejection::OtherTarget);
    }
    let (device, panel) = match status {
        Status::Qualified { device, panel } => (device, *panel),
        Status::Unavailable(r) => return Err(Rejection::Unavailable(r.clone())),
        Status::Unqualified(r) => return Err(Rejection::Unqualified(r.clone())),
    };
    if let (Target::Gpu, Device::Adapter { identity, physical }) = (need.target, device) {
        if !physical {
            return Err(Rejection::NotPhysical(identity.clone()));
        }
    }
    if need.inputs > d.max_inputs {
        return Err(Rejection::TooManyInputs { max: d.max_inputs });
    }
    if need.blocks > d.max_blocks {
        return Err(Rejection::TooManyBlocks { max: d.max_blocks });
    }
    let r = resources(d).map_err(Rejection::Unsupported)?;
    if r.host_bytes > need.max_host_bytes {
        return Err(Rejection::HostBytes {
            needed: r.host_bytes,
        });
    }
    if r.device_bytes > need.max_device_bytes {
        return Err(Rejection::DeviceBytes {
            needed: r.device_bytes,
        });
    }
    Ok((device, panel, r))
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
