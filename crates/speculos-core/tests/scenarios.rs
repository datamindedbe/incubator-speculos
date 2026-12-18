//! Runs every scenario in `speculos/specs` and writes the results to
//! `target/cucumber.json`, which `speculos check-specs` compares with the specs.

// Rust guideline compliant 2026-07-18

use cucumber::writer::{Basic, Json};
use cucumber::{given, then, when, World, WriterExt};
use serde_json::json;
use speculos_core::decision::Level;
use speculos_core::spec::{add_scenario, default_crew, gate, leave, new_scenarios, Crew, Files, Report, Requirement, Results, Spec};
use std::error::Error;
use std::fs::File;
use std::path::Path;

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// What a scenario builds up, step by step.
#[derive(Debug, World)]
#[world(init = Self::new)]
struct Room {
    spec: Spec,
    /// Lines added to `spec.yaml` by hand.
    extra: String,
    scenarios: String,
    results: Option<Results>,
    report: Option<Report>,
    level: Level,
    crew: Crew,
    has_spec: bool,
    open_decisions: usize,
    left: Option<Result<(), String>>,
}

impl Room {
    fn new() -> Self {
        let spec = Spec {
            id: "digest".into(),
            title: "Weekly digest".into(),
            owner: "Mathias".into(),
            why: "Leads want one overview.".into(),
            requirements: vec![Requirement {
                id: "R1".into(),
                text: "A digest must be sent on Monday.".into(),
            }],
        };
        let steps = ["Given it is Monday".to_string(), "Then the digest is sent".to_string()];
        Room {
            scenarios: add_scenario(&new_scenarios(&spec.title), "R1", "Monday morning", &steps).expect("these steps are Gherkin"),
            spec,
            extra: String::new(),
            results: None,
            report: None,
            level: Level::Idea,
            crew: Crew::new(),
            has_spec: true,
            open_decisions: 0,
            left: None,
        }
    }

    fn check(&self) -> Report {
        let files = Files {
            spec: self.spec.render() + &self.extra,
            scenarios: self.scenarios.clone(),
        };
        Report::new(&self.spec.id, &files, self.results.as_ref())
    }

    fn checked(&self) -> &Report {
        self.report.as_ref().expect("a step before this one checks the spec")
    }

    fn pass_gate(&mut self, reason: Option<&str>) {
        let specs = if self.has_spec { vec![self.check()] } else { vec![] };
        let checks = gate(self.level, &specs, &self.crew, self.open_decisions);
        self.left = Some(leave(self.level, &checks, reason));
    }
}

#[given("a good spec")]
fn good_spec(_room: &mut Room) {}

#[given("the spec has no owner")]
fn no_owner(room: &mut Room) {
    room.spec.owner.clear();
}

#[given("the spec has no why")]
fn no_why(room: &mut Room) {
    room.spec.why.clear();
}

#[given("the spec has no requirements")]
fn no_requirements(room: &mut Room) {
    room.spec.requirements.clear();
    room.scenarios = new_scenarios(&room.spec.title);
}

#[given(expr = "the spec has a field {string} that the schema does not know")]
fn unknown_field(room: &mut Room, field: String) {
    room.extra = format!("{field}: high\n");
}

#[given(expr = "requirement {string} reads {string}")]
fn requirement_reads(room: &mut Room, id: String, text: String) -> Result<(), String> {
    room.spec.require(Some(&id), &text).map(|_| ())
}

#[given(expr = "the spec also requires {string}")]
fn also_requires(room: &mut Room, text: String) -> Result<(), String> {
    room.spec.require(None, &text).map(|_| ())
}

#[given(expr = "a scenario {string} for requirement {string}")]
fn another_scenario(room: &mut Room, name: String, requirement: String) -> Result<(), String> {
    room.scenarios = add_scenario(&room.scenarios, &requirement, &name, &["Then the digest is sent".to_string()])?;
    Ok(())
}

#[given(expr = "a second scenario called {string} for requirement {string}")]
fn same_name(room: &mut Room, name: String, requirement: String) {
    // As somebody who edits the file would leave it.
    room.scenarios += &format!("\n  @{requirement}\n  Scenario: {name}\n    Then the digest is sent\n");
}

#[given(expr = "the step {string} now reads {string}")]
fn step_changes(room: &mut Room, old: String, new: String) {
    room.scenarios = room.scenarios.replace(&old, &new);
}

#[given(expr = "a test run where the last step is {string}")]
fn test_run(room: &mut Room, status: String) -> Result<(), String> {
    let run = json!([{"uri": "specs/digest/scenarios.feature", "elements": [{"type": "scenario", "name": "Monday morning", "steps": [
        {"name": "it is Monday", "result": {"status": "passed"}},
        {"name": "the digest is sent", "result": {"status": status}},
    ]}]}]);
    room.results = Some(Results::parse(&run.to_string())?);
    Ok(())
}

#[given("a test run without its scenarios")]
fn empty_run(room: &mut Room) -> Result<(), String> {
    room.results = Some(Results::parse("[]")?);
    Ok(())
}

#[when("the spec is checked")]
fn check_spec(room: &mut Room) {
    room.report = Some(room.check());
}

#[then(expr = "the check finds {int} error(s)")]
fn finds_errors(room: &mut Room, n: usize) {
    let errors = &room.checked().errors;
    assert_eq!(errors.len(), n, "{errors:#?}");
}

#[then(expr = "an error mentions {string}")]
fn error_mentions(room: &mut Room, text: String) {
    let errors = &room.checked().errors;
    assert!(errors.iter().any(|e| e.contains(&text)), "{errors:#?}");
}

#[then(expr = "the merge is blocked by {string}")]
fn merge_blocked(room: &mut Room, text: String) {
    let blockers = room.checked().blockers();
    assert!(blockers.iter().any(|b| b.ends_with(&text)), "{blockers:#?}");
}

#[then("the merge is not blocked")]
fn merge_open(room: &mut Room) {
    assert_eq!(room.checked().blockers(), Vec::<String>::new());
}

#[then(expr = "requirement {string} is shown as {string}")]
fn shown_as(room: &mut Room, id: String, outcome: String) {
    let r = room
        .checked()
        .requirements
        .iter()
        .find(|r| r.id == id)
        .expect("the requirement is in the spec");
    assert_eq!(json!(r.outcome), json!(outcome));
}

#[given(expr = "a settled {string} floor")]
fn settled_floor(room: &mut Room, name: String) {
    room.level = Level::ALL.into_iter().find(|l| l.name() == name).expect("a floor of the building");
    room.crew = default_crew(room.level, Some("Mathias"));
}

#[given(expr = "nobody has the {string} role")]
fn empty_role(room: &mut Room, role: String) {
    room.crew.remove(&role).expect("a role of this floor");
}

#[given(expr = "{int} proposed decision(s)")]
fn proposed(room: &mut Room, n: usize) {
    room.open_decisions = n;
}

#[given("the feature has no spec")]
fn no_spec(room: &mut Room) {
    room.has_spec = false;
}

#[when("the room tries to pass the gate")]
fn try_gate(room: &mut Room) {
    room.pass_gate(None);
}

#[when(expr = "the room tries to pass the gate because {string}")]
fn try_gate_because(room: &mut Room, reason: String) {
    room.pass_gate(Some(&reason));
}

#[then("the gate opens")]
fn gate_opens(room: &mut Room) {
    assert_eq!(room.left, Some(Ok(())));
}

#[then(expr = "the gate stays closed because of {string}")]
fn gate_closed(room: &mut Room, what: String) {
    let Some(Err(why)) = &room.left else { panic!("the gate opened") };
    assert!(why.ends_with(&format!("floor: {what}")), "{why}");
}

fn main() -> Result<(), Box<dyn Error>> {
    // A run that stops half way leaves a broken file, which the check refuses.
    let target = Path::new(REPO).join("target");
    std::fs::create_dir_all(&target)?;
    let json = File::create(target.join("cucumber.json"))?;
    let run = Room::cucumber()
        // `cargo test <name>` passes its arguments to every test target.
        .with_default_cli()
        .with_writer(Basic::stdout().summarized().tee::<Room, _>(Json::for_tee(json)).normalized())
        .fail_on_skipped()
        .run_and_exit(Path::new(REPO).join("speculos/specs"));
    futures::executor::block_on(run);
    Ok(())
}
