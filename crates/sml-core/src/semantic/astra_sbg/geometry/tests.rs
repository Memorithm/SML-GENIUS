use super::*;
use crate::semantic::masked_hamming_distance as distance;
use std::collections::{BTreeMap, BTreeSet};

type B = Bits<128>;
type S = SbgSketch<128>;
fn concept(i: usize, k: usize) -> B {
    B::from_set_indices(&(0..k).map(|j| (i + j) % 42).collect::<Vec<_>>()).unwrap()
}
fn bit(i: usize) -> B {
    B::from_set_indices(&[i]).unwrap()
}
fn keys() -> Roles<128> {
    Roles::new(bit(64), bit(65), bit(66), bit(67)).unwrap()
}
fn frames() -> Frames {
    Frames {
        v: Frame::Value(1),
        m: Frame::Value(1),
        a: Frame::Context(2),
        r: Frame::Router(3),
    }
}
fn schema(layout: Layout) -> Schema {
    Schema {
        revision: 1,
        role_set: 7,
        frames: frames(),
        layout,
    }
}
fn ctx() -> Context {
    Context {
        source: 1,
        time: 2,
        negated_scope: None,
    }
}
fn pack(b: &B) -> u128 {
    u128::from(b.words()[0]) | (u128::from(b.words()[1]) << 64)
}
fn project(layout: Layout, v: [&B; 3]) -> S {
    S::project(schema(layout), ctx(), &keys(), v).unwrap()
}
fn pair(s: &S) -> (u128, u128) {
    (pack(s.content()), pack(s.relation()))
}
fn pairs<K: Ord>(keys: impl Iterator<Item = K>) -> u64 {
    let mut groups = BTreeMap::new();
    let mut total = 0;
    for key in keys {
        let n = groups.entry(key).or_insert(0_u64);
        total += *n;
        *n += 1;
    }
    total
}

#[test]
fn transport_preserves_masked_distance_and_respects_fixed_fields() {
    let role = bit(64);
    let s = State {
        value: bit(1),
        meaning_mask: bit(1),
        ambiguity: bit(10),
        routing: bit(11),
    };
    let mut t = s.clone();
    t.value = bit(4);
    let (f, x) = frames().transport(&s, &role, 8).unwrap();
    let (_, y) = frames().transport(&t, &role, 8).unwrap();
    assert_eq!(f.m, Frame::Value(8));
    assert_eq!((&x.ambiguity, &x.routing), (&s.ambiguity, &s.routing));
    assert_eq!(
        distance(&x.value, &y.value, &x.meaning_mask),
        distance(&s.value, &t.value, &s.meaning_mask)
    );
    assert_eq!(distance(&x.value, &y.value, &s.meaning_mask), Ok(0));
    assert_eq!(distance(&x.value, &y.value, &x.meaning_mask), Ok(1));
    let mut fixed = frames();
    fixed.m = Frame::Context(2);
    fixed.a = fixed.v;
    let (_, z) = fixed.transport(&s, &role, 8).unwrap();
    assert_eq!(z.meaning_mask, s.meaning_mask);
    assert_ne!(z.ambiguity, s.ambiguity);
    fixed.a = Frame::Value(3);
    assert_eq!(fixed.transport(&s, &role, 8), Err(Error::Frame));
}

#[test]
fn guard_and_periodic_counterexamples() {
    let mut k = keys();
    assert_eq!(
        [&k.subject, &k.action, &k.object, &k.negation].map(|b| rotation(b).unwrap()),
        [53, 8, 45, 119]
    );
    let x = bit(3);
    let act = bit(32);
    for period in [1, 2, 4, 8, 16, 32, 64] {
        let delta = B::from_set_indices(&(0..128).step_by(period).collect::<Vec<_>>()).unwrap();
        let mut y = x.clone();
        y.xor_assign(&delta);
        let a = project(Layout::XorV1, [&x, &act, &y]);
        let b = project(Layout::XorV1, [&y, &act, &x]);
        assert_eq!(pair(&a) == pair(&b), period <= 8);
        assert!(matches!(
            S::project(schema(Layout::SlotsV1), ctx(), &k, [&x, &act, &y]),
            Err(Error::OutsideSlots)
        ));
    }
    for target in [53, 117] {
        k.object = (0..128)
            .filter(|&i| i != 64)
            .map(bit)
            .find(|b| rotation(b) == Ok(target))
            .or_else(|| {
                (0..128)
                    .map(|i| {
                        let mut b = bit(i);
                        b.or_assign(&bit(9));
                        b
                    })
                    .find(|b| rotation(b) == Ok(target))
            })
            .unwrap();
        assert_ne!(k.subject, k.object);
        assert!(matches!(
            S::project(schema(Layout::XorV1), ctx(), &k, [&x, &act, &x]),
            Err(Error::Rotation)
        ));
    }
}

#[test]
fn repetition_action_object_time_and_scoped_negation() {
    let k = keys();
    let (x, y) = (bit(0), bit(1));
    let p = |v, c| S::project(schema(Layout::SlotsV1), c, &k, v).unwrap();
    let a = p([&x, &x, &y], ctx());
    let b = p([&x, &y, &x], ctx());
    assert_ne!(pair(&a), pair(&b));
    let c = p([&x, &x, &y], Context { time: 3, ..ctx() });
    assert_eq!(pair(&a), pair(&c));
    assert!(a.contrast(&c).unwrap().time);
    let neg = |id| {
        p(
            [&x, &x, &y],
            Context {
                negated_scope: Some(id),
                ..ctx()
            },
        )
    };
    assert!(a.contrast(&neg(2)).unwrap().polarity);
    assert!(neg(2).contrast(&neg(3)).unwrap().scope);
    assert_eq!(
        a.contrast(&project(Layout::XorV1, [&x, &x, &y])),
        Err(Error::Schema)
    );
    let mut f = schema(Layout::SlotsV1);
    f.frames.r = Frame::Router(17);
    assert_eq!(
        a.contrast(&S::project(f, ctx(), &k, [&x, &x, &y]).unwrap()),
        Err(Error::Schema)
    );
}

#[test]
fn same_payload_controls_and_pairwise_regression_accounting() {
    assert_eq!(S::logical_bits(), 257);
    for active in [1, 12] {
        let mut rows = vec![];
        let mut reversed = [0; 3];
        let mut exact = BTreeSet::new();
        let mut unordered = BTreeSet::new();
        let mut contents = BTreeSet::new();
        let mut collapsed_negations = 0;
        for i in 0..32 {
            for j in 0..32 {
                if i == j {
                    continue;
                }
                for a in [32, 33] {
                    let [s, v, o] = [i, a, j].map(|t| concept(t, active));
                    let fields = [&s, &v, &o];
                    let views = [Layout::MajorityB16, Layout::XorV1, Layout::SlotsV1]
                        .map(|layout| project(layout, fields));
                    let signatures = views.each_ref().map(pair);
                    let mut raw = fields.map(pack);
                    // Independent fixed-width ordered concatenation in 126 bits.
                    assert!(raw.iter().all(|x| *x < (1u128 << 42)));
                    assert!(
                        exact.insert((signatures[0].0, raw[0] | (raw[1] << 42) | (raw[2] << 84)))
                    );
                    raw.sort();
                    unordered.insert(raw);
                    contents.insert(signatures[0].0);
                    for (n, item) in views.iter().enumerate() {
                        assert_eq!(signatures[n].0, signatures[0].0);
                        let other = project(item.schema.layout, [&o, &v, &s]);
                        reversed[n] += usize::from(signatures[n] == pair(&other));
                    }
                    let neg = S::project(
                        schema(Layout::MajorityB16),
                        Context {
                            negated_scope: Some(2),
                            ..ctx()
                        },
                        &keys(),
                        fields,
                    )
                    .unwrap();
                    collapsed_negations += usize::from(neg.relation == bit(67));
                    rows.push(signatures);
                }
            }
        }
        let unique = [0, 1, 2].map(|n| rows.iter().map(|x| x[n]).collect::<BTreeSet<_>>().len());
        let lost = pairs(rows.iter().map(|x| x[1]));
        let base = pairs(rows.iter().map(|x| x[0]));
        let both = pairs(rows.iter().map(|x| (x[0], x[1])));
        println!("active={active} n={} reversed={reversed:?} unique={unique:?} exact={} content={}/{} neg_key={} B16_pairs={base} XOR_pairs={lost} shared={both} new={} repaired={}",
            rows.len(),exact.len(),contents.len(),unordered.len(),collapsed_negations,lost-both,base-both);
        assert_eq!(rows.len(), 1984);
        assert_eq!(unique[2], exact.len());
        assert_eq!(reversed, if active == 1 { [1452, 0, 0] } else { [0, 0, 0] });
        assert_eq!(
            unique,
            if active == 1 {
                [28, 1418, 1984]
            } else {
                [1226, 1984, 1984]
            }
        );
        if active == 1 {
            assert_eq!(lost - both, 632);
            assert_eq!(base - both, 1_463_932);
            assert_eq!(collapsed_negations, 1706);
        }
    }
    let b = bit(0);
    let s = project(Layout::SlotsV1, [&b, &b, &b]);
    println!(
        "bytes sketch={} inline={} schema={} context={} packed_fields={} external_roles_packed=64",
        s.storage_bytes(),
        size_of::<S>(),
        size_of::<Schema>(),
        size_of::<Context>(),
        2 * size_of_val(b.words())
    );
}
