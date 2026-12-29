//! Versioned retrieval projections. A sketch is never an identity or proof.
//! Callers must select an algorithm explicitly. No Witness conversion.
use crate::semantic::{
    bind, compose_relation, rotate_permute, SemanticBitField as Bits, SemanticPolarity as Polarity,
    SemanticRoleSet as Roles, SemanticState as State,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    Value(u64),
    Context(u64),
    Router(u64),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frames {
    pub v: Frame,
    pub m: Frame,
    pub a: Frame,
    pub r: Frame,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Frame,
    Rotation,
    InvalidRole,
    OutsideSlots,
    Schema,
    Scope,
}

// Derive the exact permutation from the public algebra. No copy of its hash.
fn rotation<const N: usize>(role: &Bits<N>) -> Result<usize, Error> {
    if role.count_ones() == 0 {
        return Err(Error::InvalidRole);
    }
    let unit = Bits::from_set_indices(&[0]).map_err(|_| Error::InvalidRole)?;
    let mut permuted = bind(role, &unit).map_err(|_| Error::InvalidRole)?;
    permuted.xor_assign(role);
    (0..N)
        .find(|&i| permuted.get(i) == Ok(true))
        .ok_or(Error::Rotation)
}

impl Frames {
    /// The frame allocator, not a role hash, supplies the destination id.
    pub fn transport<const N: usize>(
        &self,
        s: &State<N>,
        role: &Bits<N>,
        to: u64,
    ) -> Result<(Self, State<N>), Error> {
        let Frame::Value(from) = self.v else {
            return Err(Error::Frame);
        };
        if from == to {
            return Err(Error::Frame);
        }
        let shift = rotation(role)?;
        let move_field = |frame: Frame, field: &Bits<N>| match frame {
            Frame::Value(id) if id == from => Ok((
                Frame::Value(to),
                rotate_permute(field, shift).map_err(|_| Error::Frame)?,
            )),
            Frame::Value(_) => Err(Error::Frame),
            _ => Ok((frame, field.clone())),
        };
        let (m, meaning_mask) = move_field(self.m, &s.meaning_mask)?;
        let (a, ambiguity) = move_field(self.a, &s.ambiguity)?;
        let (r, routing) = move_field(self.r, &s.routing)?;
        let value = bind(role, &s.value).map_err(|_| Error::InvalidRole)?;
        Ok((
            Self {
                v: Frame::Value(to),
                m,
                a,
                r,
            },
            State {
                value,
                meaning_mask,
                ambiguity,
                routing,
            },
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    MajorityB16,
    XorV1,
    SlotsV1,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schema {
    pub revision: u32,
    pub role_set: u64,
    pub frames: Frames,
    pub layout: Layout,
}
/// Sidecar references to the reader's original occurrence, time and negation scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub source: u64,
    pub time: u64,
    pub negated_scope: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct SbgSketch<const N: usize> {
    schema: Schema,
    context: Context,
    content: Bits<N>,
    relation: Bits<N>,
    negated: bool,
}

impl<const N: usize> SbgSketch<N> {
    pub fn schema(&self) -> Schema {
        self.schema
    }
    pub fn context(&self) -> Context {
        self.context
    }
    pub fn content(&self) -> &Bits<N> {
        &self.content
    }
    pub fn relation(&self) -> &Bits<N> {
        &self.relation
    }
    pub fn logical_bits() -> u128 {
        2 * N as u128 + 1
    }
    /// Inline bytes and live packed words, excluding allocator metadata and
    /// any externally owned role dictionary or original relation.
    pub fn storage_bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(self.content.words()) + size_of_val(self.relation.words())
    }
    /// Contrast boundary, no exact equivalence claim. Source keys never
    /// rescue a collision. Temporal and scoped distinctions stay explicit.
    pub fn contrast(&self, other: &Self) -> Result<Contrast, Error> {
        if self.schema != other.schema {
            return Err(Error::Schema);
        }
        Ok(Contrast {
            content: self.content.xor_popcount(&other.content),
            relation: self.relation.xor_popcount(&other.relation),
            polarity: self.negated != other.negated,
            scope: self.context.negated_scope != other.context.negated_scope,
            time: self.context.time != other.context.time,
        })
    }

    pub fn project(
        schema: Schema,
        context: Context,
        roles: &Roles<N>,
        [s, a, o]: [&Bits<N>; 3],
    ) -> Result<Self, Error> {
        if schema.revision == 0 || schema.role_set == 0 {
            return Err(Error::Schema);
        }
        if context.negated_scope == Some(0) {
            return Err(Error::Scope);
        }
        let negated = context.negated_scope.is_some();
        let polarity = if negated {
            Polarity::Negated
        } else {
            Polarity::Affirmed
        };
        let native = compose_relation(roles, s, a, o, polarity).map_err(|_| Error::InvalidRole)?;
        let relation = match schema.layout {
            Layout::MajorityB16 => native.relational,
            Layout::XorV1 => {
                let mut delta = vec![];
                for role in [
                    &roles.subject,
                    &roles.action,
                    &roles.object,
                    &roles.negation,
                ] {
                    let shift = rotation(role)?;
                    if delta.iter().any(|&p: &usize| {
                        p == shift || (N.is_multiple_of(2) && p.abs_diff(shift) == N / 2)
                    }) {
                        return Err(Error::Rotation);
                    }
                    delta.push(shift);
                }
                let mut out = bind(&roles.subject, s).map_err(|_| Error::InvalidRole)?;
                for (key, value) in [(&roles.action, a), (&roles.object, o)] {
                    out.xor_assign(&bind(key, value).map_err(|_| Error::InvalidRole)?);
                }
                if negated {
                    out.xor_assign(&roles.negation);
                }
                out
            }
            Layout::SlotsV1 => {
                // Ordered interleaving is reversible only for this support.
                // Reject, never truncate, any coordinate outside floor(N/3).
                let mut out = Bits::zeroed().map_err(|_| Error::OutsideSlots)?;
                for (slot, x) in [s, a, o].into_iter().enumerate() {
                    for i in 0..N {
                        if x.get(i) == Ok(true) {
                            if i >= N / 3 {
                                return Err(Error::OutsideSlots);
                            }
                            out.set(i * 3 + slot, true)
                                .map_err(|_| Error::OutsideSlots)?;
                        }
                    }
                }
                out
            }
        };
        Ok(Self {
            schema,
            context,
            content: native.content,
            relation,
            negated,
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contrast {
    pub content: u64,
    pub relation: u64,
    pub polarity: bool,
    pub scope: bool,
    pub time: bool,
}

#[cfg(test)]
mod tests;
