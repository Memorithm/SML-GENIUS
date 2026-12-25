//! Inspect staged families and their immutable lesson IDs. This example
//! cannot open a store, fit weights, create an exam or dispatch a job.
use sml_tutor::engine::{compositional_curriculum, AnfFamily, AnfLearnerMode};
use std::collections::BTreeSet;

fn main() -> Result<(), &'static str> {
    if std::env::args_os().len() != 1 {
        return Err("dry plan only, no arguments");
    }
    let families = [
        AnfFamily::ProductOfParities {
            factors: 2,
            width: 3,
        },
        AnfFamily::MaskedInnerProduct { pairs: 2, width: 3 },
        AnfFamily::MajorityOfParities { width: 3 },
        AnfFamily::ProductOfParities {
            factors: 4,
            width: 3,
        },
    ];
    let lessons = compositional_curriculum(&families, 12, 64, 512, true, 0xA270_0001);
    if AnfLearnerMode::default() != AnfLearnerMode::Compose
        || lessons.specs.len() != families.len()
        || lessons.params.len() != families.len()
    {
        return Err("incomplete curriculum or changed default");
    }
    let mut ids = BTreeSet::new();
    let mut plan = vec![];
    for (i, lesson) in lessons.specs.iter().enumerate() {
        let id = lesson.id();
        let p = lessons.params.get(&id).ok_or("missing parameters")?;
        if !ids.insert(id)
            || p.family != families[i]
            || lesson.prerequisites.len() != usize::from(i > 0)
            || (i > 0 && lesson.prerequisites[0] != lessons.specs[i - 1].id())
            || p.max_train + p.dev + p.test + p.testtest > 1usize << p.inputs
        {
            return Err("identity, dependency or budget drift");
        }
        plan.push(serde_json::json!({
            "lesson": id.to_hex(), "skill": lesson.skill, "source": lesson.source.name,
            "license":lesson.source.license, "payload_sha256":lesson.payload.to_hex(),
            "prerequisites":lesson.prerequisites.iter().map(|x|x.to_hex()).collect::<Vec<_>>(),
            "inputs":p.inputs, "first_train":p.base_train,"max_train":p.max_train,
            "internal_partitions":[p.dev,p.test,p.testtest]
        }));
    }
    println!(
        "{}",
        serde_json::json!({
            "schema":"sml-tutor.a27-curriculum-preview.v1", "training_authorized":false,
            "external_exam_sealed":false, "anf": plan,
            "language":{"factorization":"MsbTree","parent":null, "manifest":null,
                        "plan":null,"admitted_bytes":0}
        })
    );
    Ok(())
}
