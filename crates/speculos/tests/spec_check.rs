//! `speculos check-specs`, as CI runs it.

// Rust guideline compliant 2026-07-18

use std::path::Path;
use std::process::Command;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../speculos-core/tests/fixtures");

/// Runs the check on a model folder; returns whether it passed, and what it printed.
fn check(model: &Path, results: Option<&Path>) -> (bool, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_speculos"));
    cmd.arg("-f").arg(model).arg("--offline").arg("check-specs");
    if let Some(r) = results {
        cmd.arg("--results").arg(r);
    }
    let out = cmd.output().expect("the binary was just built");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

#[test]
fn the_command_fails_when_a_check_fails() {
    let root = std::env::temp_dir().join(format!("speculos-check-specs-{}", std::process::id()));
    let model = root.join("speculos");
    let spec = model.join("specs/sample");
    std::fs::create_dir_all(&model).unwrap();
    let (ok, text) = check(&model, None);
    assert!(ok && text.contains("no specs"), "{text}");

    std::fs::create_dir_all(&spec).unwrap();
    for file in ["spec.yaml", "scenarios.feature"] {
        std::fs::copy(format!("{FIXTURES}/sample/{file}"), spec.join(file)).unwrap();
    }
    // Specs without a test run prove nothing.
    let (ok, text) = check(&model, None);
    assert!(!ok && text.contains("run the tests first"), "{text}");

    let failed = format!("{FIXTURES}/results.json");
    let (ok, text) = check(&model, Some(Path::new(&failed)));
    assert!(!ok && text.contains("R2 \"Fails\" failed") && !text.contains("R1"), "{text}");

    // The default place, next to the model.
    let passed = std::fs::read_to_string(&failed)
        .unwrap()
        .replace("\"failed\"", "\"passed\"")
        .replace("\"skipped\"", "\"passed\"");
    let scenarios = std::fs::read_to_string(spec.join("scenarios.feature")).unwrap();
    std::fs::write(
        spec.join("scenarios.feature"),
        scenarios.replace("Then it breaks\n    And it works", "Then it breaks"),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("target")).unwrap();
    std::fs::write(root.join("target/cucumber.json"), &passed).unwrap();
    let (ok, text) = check(&model, None);
    assert!(ok && text.contains("ok    sample"), "{text}");

    std::fs::write(root.join("target/cucumber.json"), &passed[..passed.len() / 2]).unwrap();
    assert!(!check(&model, None).0, "half a file is no result");
    std::fs::remove_dir_all(&root).unwrap();
}
