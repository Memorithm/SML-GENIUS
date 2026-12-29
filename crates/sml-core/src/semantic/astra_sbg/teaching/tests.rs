use super::*;
fn budget() -> Spent {
    Spent {
        cycles: 2,
        candidates: 2,
        expressions: 4,
        tree_ops: 1,
        exams: 2,
    }
}
fn arms(passed: [bool; 4]) -> [Arm; 4] {
    std::array::from_fn(|i| Arm {
        action: Action::Rebind,
        distinction: 42,
        features: [1, 2],
        enabled: [i & 1 != 0, i & 2 != 0],
        case: 1,
        source: 10,
        verifier: 23,
        inventory: 3,
        budget: budget(),
        passed: passed[i],
    })
}
fn case(id: u64, partition: Partition) -> Case {
    Case {
        id,
        family: id + 30,
        source: 9 + id,
        partition,
        skill: Skill::Direction,
    }
}
#[test]
fn synergy_differs_from_individual_gain_and_conditional_harm() {
    let joint = factorial(arms([false, false, false, true])).unwrap();
    assert_eq!(
        (joint.a_without_b, joint.b_without_a, joint.interaction),
        (0, 0, 1)
    );
    let conflict = factorial(arms([false, true, false, false])).unwrap();
    assert_eq!(
        (
            conflict.a_without_b,
            conflict.b_given_a,
            conflict.interaction
        ),
        (1, -1, -1)
    );
    let mut duplicated = arms([false, false, false, true]);
    duplicated[2] = duplicated[1];
    assert_eq!(factorial(duplicated), Err(Error::Unmatched));
    let mut unmatched = arms([false, false, false, true]);
    unmatched[3].budget.cycles += 1;
    assert_eq!(factorial(unmatched), Err(Error::Unmatched));
    unmatched[3].budget = budget();
    unmatched[2].source = 20;
    assert_eq!(factorial(unmatched), Err(Error::Unmatched));
}

#[test]
fn only_admitted_train_can_form_lessons_with_matched_exam() {
    let train = case(1, Partition::Train);
    let hold = case(2, Partition::Retention);
    let independent = case(3, Partition::Independent);
    let admitted = BTreeSet::from([1]);
    let inventory = Inventory::checked(3, &[train, hold, independent], &admitted).unwrap();
    let need = Need {
        skill: Skill::Direction,
        distinction: 42,
        remaining: budget(),
    };
    let c = factorial(arms([false, true, false, true])).unwrap();
    let ask = |id, e| inventory.lesson(id, need, Action::Rebind, e, Finding::Resolved, c);
    assert_eq!(ask(1, 23).unwrap().evidence().0, train);
    assert!(matches!(
        inventory.lesson(1, need, Action::Split, 23, Finding::Resolved, c),
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        inventory.lesson(
            1,
            Need {
                distinction: 43,
                ..need
            },
            Action::Rebind,
            23,
            Finding::Resolved,
            c
        ),
        Err(Error::Unauthorized)
    ));
    for (id, e) in [(2, 23), (3, 23), (1, 24), (1, 10)] {
        assert!(matches!(ask(id, e), Err(Error::Unauthorized)));
    }
    assert!(matches!(
        Inventory::checked(3, &[train, hold], &[1, 2].into()),
        Err(Error::Unauthorized)
    ));
    for other in [
        Case { source: 10, ..hold },
        Case {
            family: 31,
            ..independent
        },
    ] {
        assert!(matches!(
            Inventory::checked(3, &[train, other], &admitted),
            Err(Error::Leakage)
        ));
    }
}
#[test]
fn coverage_reload_and_regression_are_individual_vetoes() {
    let panel = Inventory::checked(
        3,
        &[
            case(2, Partition::Independent),
            case(3, Partition::Retention),
            case(4, Partition::Retention),
        ],
        &BTreeSet::new(),
    )
    .unwrap();
    let row = |id| Retest {
        case: id,
        baseline: true,
        candidate: true,
        reloaded: true,
        separated_before: true,
        separated_after: true,
    };
    assert_eq!(panel.audit(&[row(2)]), Err(Error::Missing));
    assert_eq!(
        panel.audit(&[row(2), row(3), row(3)]),
        Err(Error::Duplicate)
    );
    let mut rows = [row(2), row(3), row(4)];
    assert!(!panel.audit(&rows).unwrap()[&Skill::Direction].veto());
    rows[1].separated_after = false;
    assert!(panel.audit(&rows).unwrap()[&Skill::Direction].veto());
    rows[1].separated_after = true;
    rows[1].reloaded = false;
    rows[2].baseline = false;
    let counts = &panel.audit(&rows).unwrap()[&Skill::Direction];
    assert!(counts.veto());
    assert_eq!(
        (counts.lost, counts.reload_changes, counts.retained),
        (1, 1, 0)
    );
}
