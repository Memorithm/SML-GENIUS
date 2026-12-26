//! Standalone Boolean POSIT sources live outside the Cargo workspace.
//! Audit literal workflow paths even when a path-filtered job did not run.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn sources(workflow: &str) -> BTreeSet<String> {
    workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(|line| line.split(|c: char| !c.is_ascii_alphanumeric() && !"_./-\\".contains(c)))
        .map(|s| s.replace('\\', "/"))
        .filter(|s| s.starts_with("research/boolean-posit/") && s.ends_with(".rs"))
        .collect()
}

fn missing(root: &Path, workflow: &str) -> Vec<String> {
    sources(workflow)
        .into_iter()
        .filter(|item| {
            let path = root.join(item);
            !path.is_file() || fs::read_to_string(path).map_or(true, |s| s.trim().is_empty())
        })
        .collect()
}

#[test]
fn workflow_sources_resolve_from_the_checkout() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut referenced = BTreeSet::new();
    for entry in fs::read_dir(root.join(".github/workflows")).unwrap() {
        let path = entry.unwrap().path();
        if !matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("yml" | "yaml")
        ) {
            continue;
        }
        let workflow = fs::read_to_string(&path).unwrap();
        let failures = missing(&root, &workflow);
        assert!(failures.is_empty(), "{}: {failures:?}", path.display());
        referenced.extend(sources(&workflow));
    }
    assert!(referenced.contains("research/boolean-posit/bpb0.rs"));
    println!("{} Boolean POSIT source paths checked", referenced.len());
}

#[test]
fn separators_agree_and_an_absent_source_fails() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let native = r"rustc --test research\boolean-posit\bpb0.rs";
    let posix = "rustc --test 'research/boolean-posit/bpb0.rs'";
    assert_eq!(sources(native), sources(posix));
    assert!(missing(&root, native).is_empty());
    let fake = "research/boolean-posit/missing-ci-negative-control.rs";
    assert_eq!(
        missing(&root, &format!("{posix}\nrustc --test {fake}")),
        [fake]
    );
}
