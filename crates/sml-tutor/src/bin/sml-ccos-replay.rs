//! Two synthetic tenants, colliding local page numbers, independent live grants.
//! Offline qualification only. No user text, real grants or service access.
use ccos_enterprise_qpages::{
    connections::{ProofPin, Scope},
    memory_facets::{self as f, Authority, Error, Query, RecallRequest, Snapshot},
    AdvancedQPageVariant::Episodic,
};
use ccos_enterprise_runtime::{Deployment, TenantState};
use ccos_enterprise_tenancy::TenantId;
use sml_core::tutor::hash::Digest;
use sml_tutor::ccos::{
    facets::{Layer, Refusal},
    image::Image,
};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{Read, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BODIES: [[&str; 2]; 2] = [["past alpha", "live alpha"], ["past bravo", "live bravo"]];

fn tenants() -> [TenantId; 2] {
    ["sml-replay-a", "sml-replay-b"].map(|s| TenantId::new(s).expect("constant test tenant"))
}

fn make(scope: Scope, names: [&str; 2]) -> Snapshot {
    let pages = names
        .into_iter()
        .zip(1..=2)
        .map(|(body, revision)| {
            let hash = Digest::of(body.as_bytes()).0;
            f::Page {
                reference: f::PageRef {
                    id: 1,
                    revision,
                    proof: ProofPin {
                        evidence: hash,
                        family: scope.tenant,
                    },
                    body_bytes: body.len() as u32,
                    body_sha256: hash,
                },
                recorded_at: 2 * u64::from(revision),
                valid_from: 1,
                valid_until: Some(12),
                episode: Some(f::Episode {
                    episode: 1,
                    occurred_at: 1,
                    ordinal: 0,
                    outcome: f::Outcome::Success,
                }),
                procedure: None,
                analogy: None,
            }
        })
        .collect();
    Snapshot {
        schema_version: 1,
        scope,
        pages,
    }
}

// Only exact, locally reconstructed fixtures are accepted. A snapshot never
// reinstates an old proof set. No authorities are read from this file.
fn recover(expected: &[Snapshot; 2], input: impl Read) -> Result<[Snapshot; 2]> {
    let bytes = serde_json::to_vec(expected)?;
    let mut buffer = vec![];
    input
        .take(bytes.len() as u64 + 1)
        .read_to_end(&mut buffer)?;
    if buffer != bytes {
        return Err("unrecognized checkpoint".into());
    }
    Ok(serde_json::from_slice(&buffer)?)
}

fn request() -> RecallRequest<'static> {
    RecallRequest {
        known_at: 6,
        valid_at: 6,
        limits: f::Limits {
            pages: 1,
            body_bytes: 10,
            candidates: 2,
        },
        queries: &[Query::Episode {
            episode: 1,
            start: 0,
            end: 9,
        }],
    }
}

fn probe(data: &[Snapshot; 2], withdrew_a: bool) {
    let ids = tenants();
    let mut deployment = Deployment::new();
    for t in &ids {
        assert!(deployment.add_tenant("sml", t.as_str(), TenantState::new(1024)));
        deployment
            .tenant_mut(t.as_str())
            .unwrap()
            .permit_variant(Episodic);
        deployment
            .activate_variant_governed(t, Episodic, None, 1)
            .unwrap();
    }
    for i in 0..2 {
        let here = &ids[i];
        let other = &ids[1 - i];
        let snapshot = &data[i];
        let scope = snapshot.scope;
        let old = snapshot.pages[0].reference;
        let latest = snapshot.pages[1].reference;
        assert!(matches!(
            Layer::open(&deployment, other, scope, snapshot.clone()),
            Err(Error::ScopeMismatch)
        ));
        assert!(matches!(
            Layer::open(&deployment, here, scope, data[1 - i].clone()),
            Err(Error::ScopeMismatch)
        ));
        let layer = Layer::open(&deployment, here, scope, snapshot.clone()).unwrap();
        let revoked = i == 0 && withdrew_a;
        let mut proofs = BTreeSet::from([old.proof]);
        if !revoked {
            proofs.insert(latest.proof);
        }
        let authority = Authority {
            scope,
            proofs: &proofs,
            now: 7,
        };
        let mut reads = 0;
        let ev = layer
            .read(&deployment, here, &authority, request(), |p| {
                assert_eq!(p, latest);
                reads += 1;
                Some(BODIES[i][1].to_owned())
            })
            .unwrap();
        assert_eq!(reads, usize::from(!revoked));
        if revoked {
            assert!(ev.passages.is_empty() && ev.plan.unique.is_empty());
        } else {
            assert_eq!(ev.passages, [(latest, BODIES[i][1].to_owned())]);
            assert_eq!(ev.plan.body_bytes, 10);
            assert!(matches!(
                layer.read(&deployment, here, &authority, request(), |_| Some(
                    BODIES[1 - i][1].to_owned()
                )),
                Err(Refusal::Changed)
            ));
        }
        let no_fetch = |_| -> Option<String> { panic!("unexpected fetch") };
        assert!(matches!(
            layer.read(&deployment, other, &authority, request(), no_fetch),
            Err(Refusal::Plan(Error::ScopeMismatch))
        ));
        let mut later = scope;
        later.provider_generation += 1;
        let stale = Authority {
            scope: later,
            ..authority
        };
        assert!(matches!(
            layer.read(&deployment, here, &stale, request(), no_fetch),
            Err(Refusal::Plan(Error::ScopeMismatch))
        ));
        let foreign = Authority {
            scope,
            proofs: &[data[1 - i].pages[1].reference.proof].into(),
            now: 7,
        };
        assert!(layer
            .read(&deployment, here, &foreign, request(), no_fetch)
            .unwrap()
            .passages
            .is_empty());
        // Remove the current pin while keeping the older revision. The
        // earlier revision must not silently become current again.
        let restricted = Authority {
            scope,
            proofs: &[old.proof].into(),
            now: 7,
        };
        assert!(layer
            .read(&deployment, here, &restricted, request(), no_fetch)
            .unwrap()
            .passages
            .is_empty());
        let mut historical = request();
        historical.known_at = 3;
        let past = layer
            .read(&deployment, here, &restricted, historical, |p| {
                assert_eq!(p, old);
                Some(BODIES[i][0].to_owned())
            })
            .unwrap();
        assert_eq!(past.passages, [(old, BODIES[i][0].to_owned())]);
        deployment
            .deactivate_variant_governed(here, Episodic)
            .unwrap();
        assert!(matches!(
            layer.read(&deployment, here, &authority, request(), no_fetch),
            Err(Refusal::Plan(Error::NotAdmitted))
        ));
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, model, pin, file] = args.as_slice() else {
        return Err("prepare|resume IMAGE SHA256 SYNTHETIC_CHECKPOINT".into());
    };
    if !matches!(mode.as_str(), "prepare" | "resume") {
        return Err("mode".into());
    }
    let image = Image::open(Path::new(model), Digest::from_hex(pin).ok_or("pin")?)?;
    if image.chronology.is_none() {
        return Err("A26 required".into());
    }
    let ids = tenants();
    let expected = std::array::from_fn(|i| {
        let scope =
            image
                .memory
                .facet_scope(&ids[i], Digest::of(BODIES[i].join("|").as_bytes()), 1);
        make(scope, BODIES[i])
    });
    if mode == "prepare" {
        probe(&expected, false);
        let mut new = File::create_new(file)?;
        new.write_all(&serde_json::to_vec(&expected)?)?;
        new.sync_all()?;
        println!("prepare tenants=2 current=2 withdrawn=0 history=2 cross_fetch=0");
    } else {
        let input = File::open(file)?;
        if !input.metadata()?.is_file() {
            return Err("expected regular file".into());
        }
        probe(&recover(&expected, input)?, true);
        println!("resume tenants=2 current=1 withdrawn=1 history=2 cross_fetch=0");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> [Snapshot; 2] {
        let ids = tenants();
        std::array::from_fn(|i| {
            make(
                Scope {
                    checkpoint: [1; 32],
                    projection: [2; 32],
                    provider_image: [3; 32],
                    provider_generation: 1,
                    expert_count: 25_000,
                    tenant: Deployment::connection_tenant_digest(&ids[i]),
                },
                BODIES[i],
            )
        })
    }
    #[test]
    fn current_access_is_rechecked_after_restore() {
        let pair = pair();
        probe(&pair, false);
        probe(
            &recover(&pair, serde_json::to_vec(&pair).unwrap().as_slice()).unwrap(),
            true,
        );
    }
    #[test]
    fn reject_swapped_truncated_or_extended_fixture() {
        let pair = pair();
        let mut swapped = pair.clone();
        swapped.swap(0, 1);
        let mut bytes = serde_json::to_vec(&pair).unwrap();
        assert!(recover(&swapped, bytes.as_slice()).is_err());
        assert!(recover(&pair, &bytes[..bytes.len() - 1]).is_err());
        bytes.push(b' ');
        assert!(recover(&pair, bytes.as_slice()).is_err());
    }
}
