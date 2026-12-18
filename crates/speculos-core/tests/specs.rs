//! The two checks on a spec: its structure, and the results of its scenarios.

// Rust guideline compliant 2026-07-18

use speculos_core::spec::{Files, Outcome, Report, Results};

const SPEC: &str = include_str!("fixtures/sample/spec.yaml");
const SCENARIOS: &str = include_str!("fixtures/sample/scenarios.feature");
/// What the `cucumber` crate wrote for these scenarios: one passes, one fails,
/// one has a step without code, and one runs for two examples.
const RESULTS: &str = include_str!("fixtures/results.json");

fn check(spec: &str, scenarios: &str, results: &str) -> Report {
    let files = Files {
        spec: spec.into(),
        scenarios: scenarios.into(),
    };
    Report::new("sample", &files, Some(&Results::parse(results).unwrap()))
}

#[test]
fn a_good_spec_the_code_follows_passes_both_checks() {
    let passing = RESULTS.replace("\"failed\"", "\"passed\"").replace("\"skipped\"", "\"passed\"");
    // Cucumber stops at the step that breaks; this run has no second step for R2.
    let scenarios = SCENARIOS.replace("    Then it breaks\n    And it works\n", "    Then it breaks\n");
    let r = check(SPEC, &scenarios, &passing);
    assert_eq!(r.blockers(), Vec::<String>::new());
    assert!(r.requirements.iter().all(|r| r.outcome == Outcome::Passed), "{r:#?}");
}

#[test]
fn a_broken_structure_is_refused_with_every_error_named() {
    let spec = SPEC
        .replace("owner: Mathias\n", "")
        .replace("A step that works must pass.", "Steps pass.")
        .replace("id: sample", "id: Sample");
    let errors = check(&spec, SCENARIOS, RESULTS).errors;
    for part in ["owner", "/requirements/0/text", "/id", "the folder is \"sample\""] {
        assert!(errors.iter().any(|e| e.contains(part)), "{part}: {errors:#?}");
    }
    assert_eq!(errors.len(), 4, "{errors:#?}");

    // Files that cannot be read at all are errors too, not empty specs.
    for (spec, scenarios) in [
        ("", SCENARIOS),
        ("id: [", SCENARIOS),
        ("just text", SCENARIOS),
        (SPEC, ""),
        (SPEC, "nonsense"),
    ] {
        assert!(!check(spec, scenarios, RESULTS).errors.is_empty(), "{spec:?} {scenarios:?}");
    }
}

#[test]
fn a_requirement_without_a_scenario_is_refused() {
    let r = check(SPEC, &SCENARIOS.replace("@R3", "@R2"), RESULTS);
    assert_eq!(r.errors, ["R3 has no scenario"]);
    assert!(!r.blockers().is_empty());
    // A feature file without scenarios says so for every requirement.
    assert_eq!(check(SPEC, "Feature: Sample\n", RESULTS).errors.len(), 4);
}

#[test]
fn a_failed_scenario_in_the_results_blocks_the_merge() {
    let r = check(SPEC, SCENARIOS, RESULTS);
    assert_eq!(r.errors, Vec::<String>::new());
    assert_eq!(r.blockers(), ["R2 \"Fails\" failed", "R3 \"No code\" failed"]);
    let outcomes: Vec<Outcome> = r.requirements.iter().map(|r| r.outcome).collect();
    assert_eq!(outcomes, [Outcome::Passed, Outcome::Failed, Outcome::Failed, Outcome::Passed]);
}

#[test]
fn a_scenario_missing_from_the_results_blocks_the_merge() {
    let missing = |results: &str| check(SPEC, SCENARIOS, results).blockers();
    assert!(missing("[]").iter().all(|b| b.ends_with("did not run")));
    assert_eq!(missing("[]").len(), 4);
    // The results of another spec with the same scenario names do not count.
    assert_eq!(missing(&RESULTS.replace("specs/sample", "specs/resample")).len(), 4);
    // One example of the outline is new since the run.
    let more = SCENARIOS.replace("      | 2 |\n", "      | 2 |\n      | 3 |\n");
    assert!(check(SPEC, &more, RESULTS)
        .blockers()
        .contains(&"R4 \"Counts\" did not run".to_string()));
    assert!(Results::parse("").is_err() && Results::parse("{}").is_err());
}
