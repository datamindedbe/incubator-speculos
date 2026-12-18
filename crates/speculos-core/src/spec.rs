//! Specs: what a capability must do, and whether the code does it.
//!
//! A spec is a folder named after its id, with `spec.yaml` (checked against
//! `spec.schema.json`) and `scenarios.feature` (Gherkin, where the tag `@R1`
//! links a scenario to requirement R1). The specs of the product are in
//! `speculos/specs/`; an open feature keeps its drafts in its own folder until
//! it ships. A feature takes its specs down the floors: each floor's gate
//! checks what must be in them by then.
//!
//! A test runner runs the scenarios and writes Cucumber JSON; [`Report`]
//! compares that file with the spec.

// Rust guideline compliant 2026-07-18

use crate::decision::Level;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// The file with a spec's id, title, owner, why and requirements.
pub const SPEC_FILE: &str = "spec.yaml";
/// The file with a spec's Gherkin scenarios.
pub const SCENARIOS_FILE: &str = "scenarios.feature";

static SCHEMA: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let schema = serde_json::from_str(include_str!("spec.schema.json")).expect("the schema in this crate is JSON");
    jsonschema::validator_for(&schema).expect("the schema in this crate is valid")
});

/// A role a floor needs, and who fills it when nobody chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    pub name: &'static str,
    /// The agent id that fills it by default, or `""` when a person must.
    pub default: &'static str,
}

/// The crew a floor needs.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    pub level: Level,
    /// Roles that must be filled, by a person, a proxy or an agent.
    pub roles: &'static [Role],
}

/// The feature's owner: one per feature, named on the first floor.
const OWNER: Role = Role {
    name: "Owner",
    default: "",
};
const FACILITATOR: Role = Role {
    name: "Facilitator",
    default: "moderator",
};

const TEMPLATES: [Template; 6] = [
    Template {
        level: Level::Idea,
        roles: &[
            OWNER,
            Role {
                name: "Product",
                default: "product",
            },
            FACILITATOR,
        ],
    },
    Template {
        level: Level::Domain,
        roles: &[
            Role {
                name: "Domain expert",
                default: "domain-expert",
            },
            FACILITATOR,
        ],
    },
    Template {
        level: Level::Context,
        roles: &[
            Role {
                name: "Architect",
                default: "architect",
            },
            FACILITATOR,
        ],
    },
    Template {
        level: Level::Container,
        roles: &[
            Role {
                name: "Architect",
                default: "architect",
            },
            Role {
                name: "Ops",
                default: "operations",
            },
            FACILITATOR,
        ],
    },
    Template {
        level: Level::Component,
        roles: &[
            Role {
                name: "Specifier",
                default: "specifier",
            },
            FACILITATOR,
        ],
    },
    Template {
        level: Level::Code,
        roles: &[
            Role {
                name: "Implementer",
                default: "implementer",
            },
            Role {
                name: "Tester",
                default: "tester",
            },
            Role {
                name: "Reviewer",
                default: "reviewer",
            },
            FACILITATOR,
        ],
    },
];

/// The template of a floor.
pub fn template(level: Level) -> &'static Template {
    TEMPLATES.iter().find(|t| t.level == level).expect("every level has a template")
}

/// Who fills each role on one floor: role name to a person's name, `proxy:Name`
/// for a person's proxy agent, or an agent id.
pub type Crew = BTreeMap<String, String>;

/// The default crew of a floor: agents where a template names one, the owner
/// where given.
pub fn default_crew(level: Level, owner: Option<&str>) -> Crew {
    template(level)
        .roles
        .iter()
        .filter_map(|r| {
            let who = if r.default.is_empty() { owner? } else { r.default };
            Some((r.name.to_string(), who.to_string()))
        })
        .collect()
}

/// What a capability must do, as `spec.yaml` holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    /// The name of the spec's folder.
    pub id: String,
    pub title: String,
    pub owner: String,
    pub why: String,
    pub requirements: Vec<Requirement>,
}

/// One thing a capability must do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Requirement {
    /// `R1`, `R2`: the tag its scenarios carry.
    pub id: String,
    pub text: String,
}

impl Spec {
    /// Reads `spec.yaml`, also when it is not complete yet.
    ///
    /// # Errors
    ///
    /// Fails when the text is not YAML or a field has the wrong type.
    pub fn parse(yaml: &str) -> Result<Spec, String> {
        serde_yaml::from_str(yaml).map_err(|e| format!("{SPEC_FILE}: {e}"))
    }

    /// The spec as `spec.yaml`.
    pub fn render(&self) -> String {
        serde_yaml::to_string(self).expect("strings and lists always fit in YAML")
    }

    /// Adds a requirement, or rewrites the one with this id; returns its id.
    /// A requirement that is there already is not added again.
    ///
    /// # Errors
    ///
    /// Fails when the spec has no requirement with the id that was given.
    pub fn require(&mut self, id: Option<&str>, text: &str) -> Result<String, String> {
        let text = text.trim().to_string();
        if let Some(id) = id {
            let r = self
                .requirements
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or_else(|| format!("no requirement {id}"))?;
            r.text = text;
            return Ok(id.to_string());
        }
        if let Some(r) = self.requirements.iter().find(|r| r.text == text) {
            return Ok(r.id.clone());
        }
        let last = self
            .requirements
            .iter()
            .filter_map(|r| r.id.strip_prefix('R')?.parse::<u32>().ok())
            .max();
        let id = format!("R{}", last.unwrap_or(0) + 1);
        self.requirements.push(Requirement { id: id.clone(), text });
        Ok(id)
    }
}

/// The text of a new `scenarios.feature`.
pub fn new_scenarios(title: &str) -> String {
    format!("Feature: {}\n", title.trim())
}

/// The Gherkin `text` with one scenario more, tagged with its requirement.
///
/// # Errors
///
/// Fails when the result is not Gherkin, the name is taken, or a step has no
/// `Given`, `When` or `Then`.
pub fn add_scenario(text: &str, requirement: &str, name: &str, steps: &[String]) -> Result<String, String> {
    // Line breaks would let a step add lines of its own.
    let line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = format!("{}\n\n  @{requirement}\n  Scenario: {}\n", text.trim_end(), line(name));
    for s in steps {
        out += &format!("    {}\n", line(s));
    }
    // A line without a keyword is a description to Gherkin, not an error.
    let all = read_scenarios(&out)?;
    if all.iter().filter(|s| s.name == line(name)).count() > 1 {
        return Err(format!("there is a scenario \"{}\" already", line(name)));
    }
    match all.last() {
        Some(last) if last.steps.len() == steps.len() => Ok(out),
        _ => Err(format!("start every step of \"{}\" with Given, When, Then, And or But", line(name))),
    }
}

/// A spec's two files as they are on disk; empty when a file is missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Files {
    pub spec: String,
    pub scenarios: String,
}

/// How a requirement or a scenario did in the last test run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Passed,
    /// A step failed, or no code runs it.
    Failed,
    /// Not in the results, or changed since they were written.
    NotRun,
}

/// A scenario and how it did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Scenario {
    pub name: String,
    /// The steps with their keywords: `Given a closed gate`.
    pub steps: Vec<String>,
    pub outcome: Outcome,
}

/// A requirement with its scenarios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tested {
    pub id: String,
    pub text: String,
    pub outcome: Outcome,
    pub scenarios: Vec<Scenario>,
}

/// A spec after both checks: its structure, and its scenarios against a test run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// The spec's folder.
    pub id: String,
    pub title: String,
    pub owner: String,
    pub why: String,
    /// Everything wrong with the structure.
    pub errors: Vec<String>,
    pub requirements: Vec<Tested>,
}

impl Report {
    /// Checks the spec in `folder`, against `results` when there was a test run.
    pub fn new(folder: &str, files: &Files, results: Option<&Results>) -> Report {
        let mut errors = schema_errors(&files.spec);
        let spec = Spec::parse(&files.spec).unwrap_or_default();
        if !spec.id.is_empty() && spec.id != folder {
            errors.push(format!("the id is \"{}\", but the folder is \"{folder}\"", spec.id));
        }
        let scenarios = read_scenarios(&files.scenarios).unwrap_or_else(|e| {
            errors.push(e);
            vec![]
        });

        let mut ids = BTreeSet::new();
        for r in &spec.requirements {
            if !ids.insert(r.id.as_str()) {
                errors.push(format!("{} is there twice", r.id));
            } else if !scenarios.iter().any(|s| s.tags.contains(&r.id)) {
                errors.push(format!("{} has no scenario", r.id));
            }
        }
        let mut names = BTreeSet::new();
        for s in &scenarios {
            let name = &s.name;
            if !names.insert(name) {
                errors.push(format!("two scenarios are called \"{name}\""));
            }
            if s.steps.is_empty() {
                errors.push(format!("\"{name}\" has no steps"));
            }
            if s.runs == 0 {
                errors.push(format!("\"{name}\" has no examples"));
            }
            // The runner fills the placeholders in, so the name would not be found back.
            if s.outline && name.contains('<') {
                errors.push(format!("\"{name}\" has a placeholder in its name"));
            }
            let (known, unknown): (Vec<_>, Vec<_>) = s.tags.iter().partition(|t| ids.contains(t.as_str()));
            if known.is_empty() && unknown.is_empty() {
                errors.push(format!("\"{name}\" names no requirement"));
            }
            errors.extend(
                unknown
                    .iter()
                    .map(|t| format!("\"{name}\" is tagged @{t}, which is not a requirement")),
            );
        }

        let requirements = spec
            .requirements
            .iter()
            .map(|r| {
                let scenarios: Vec<Scenario> = scenarios
                    .iter()
                    .filter(|s| s.tags.contains(&r.id))
                    .map(|s| Scenario {
                        name: s.name.clone(),
                        steps: s.steps.iter().map(|(keyword, text)| format!("{keyword} {text}")).collect(),
                        outcome: results.map_or(Outcome::NotRun, |x| x.outcome(folder, s)),
                    })
                    .collect();
                Tested {
                    id: r.id.clone(),
                    text: r.text.clone(),
                    outcome: overall(&scenarios),
                    scenarios,
                }
            })
            .collect();
        Report {
            id: folder.to_string(),
            title: spec.title,
            owner: spec.owner,
            why: spec.why,
            errors,
            requirements,
        }
    }

    /// Everything that keeps the change from merging; empty when the code follows the spec.
    pub fn blockers(&self) -> Vec<String> {
        let mut out = self.errors.clone();
        for r in &self.requirements {
            for s in &r.scenarios {
                match s.outcome {
                    Outcome::Passed => {}
                    Outcome::Failed => out.push(format!("{} \"{}\" failed", r.id, s.name)),
                    Outcome::NotRun => out.push(format!("{} \"{}\" did not run", r.id, s.name)),
                }
            }
        }
        out
    }
}

/// A requirement passes when it has scenarios and all of them pass.
fn overall(scenarios: &[Scenario]) -> Outcome {
    if scenarios.iter().any(|s| s.outcome == Outcome::Failed) {
        Outcome::Failed
    } else if scenarios.is_empty() || scenarios.iter().any(|s| s.outcome == Outcome::NotRun) {
        Outcome::NotRun
    } else {
        Outcome::Passed
    }
}

fn schema_errors(yaml: &str) -> Vec<String> {
    if yaml.trim().is_empty() {
        return vec![format!("{SPEC_FILE} is missing or empty")];
    }
    let value: Value = match serde_yaml::from_str(yaml) {
        Ok(v) => v,
        Err(e) => return vec![format!("{SPEC_FILE}: {e}")],
    };
    SCHEMA
        .iter_errors(&value)
        .map(|e| match e.instance_path().to_string() {
            path if path.is_empty() => e.to_string(),
            path => format!("{path}: {e}"),
        })
        .collect()
}

/// A scenario as the Gherkin file has it.
struct Written {
    /// With the rule's name in front when it is inside a rule, as runners report it.
    name: String,
    /// The requirements it is tagged with; other tags are left out.
    tags: Vec<String>,
    /// Keyword and text.
    steps: Vec<(String, String)>,
    outline: bool,
    /// How often the runner runs it: once, or once per example.
    runs: usize,
}

/// `R1`, `R2`: a tag that names a requirement.
fn is_requirement(tag: &str) -> bool {
    tag.strip_prefix('R')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn read_scenarios(text: &str) -> Result<Vec<Written>, String> {
    if text.trim().is_empty() {
        return Err(format!("{SCENARIOS_FILE} is missing or empty"));
    }
    let feature = gherkin::Feature::parse(text, gherkin::GherkinEnv::default()).map_err(|e| format!("{SCENARIOS_FILE}: {e}"))?;
    let read = |rule: Option<&gherkin::Rule>, s: &gherkin::Scenario| {
        let outline = !s.examples.is_empty() || s.keyword.contains("Outline") || s.keyword.contains("Template");
        Written {
            name: rule.map_or_else(|| s.name.clone(), |r| format!("{} {}", r.name, s.name)),
            tags: s.tags.iter().filter(|t| is_requirement(t)).cloned().collect(),
            steps: s.steps.iter().map(|x| (x.keyword.trim().to_string(), x.value.clone())).collect(),
            outline,
            // The first row of a table is its heading.
            runs: if outline {
                s.examples
                    .iter()
                    .filter_map(|e| e.table.as_ref())
                    .map(|t| t.rows.len().saturating_sub(1))
                    .sum()
            } else {
                1
            },
        }
    };
    let top = feature.scenarios.iter().map(|s| read(None, s));
    let ruled = feature.rules.iter().flat_map(|r| r.scenarios.iter().map(move |s| read(Some(r), s)));
    Ok(top.chain(ruled).collect())
}

/// The results of a test run, as Cucumber JSON.
#[derive(Debug, Clone)]
pub struct Results(Vec<RunFile>);

#[derive(Debug, Clone, Deserialize)]
struct RunFile {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    elements: Vec<Element>,
}

/// One run of a scenario, or of the background before it.
#[derive(Debug, Clone, Deserialize)]
struct Element {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    steps: Vec<Step>,
    #[serde(default)]
    before: Vec<Step>,
    #[serde(default)]
    after: Vec<Step>,
}

/// A step, or a hook (which has no name).
#[derive(Debug, Clone, Deserialize)]
struct Step {
    #[serde(default)]
    name: String,
    result: StepResult,
}

#[derive(Debug, Clone, Deserialize)]
struct StepResult {
    status: String,
}

impl Results {
    /// Reads the JSON a Cucumber runner wrote.
    ///
    /// # Errors
    ///
    /// Fails when the text is not Cucumber JSON.
    pub fn parse(json: &str) -> Result<Results, String> {
        serde_json::from_str(json)
            .map(Results)
            .map_err(|e| format!("not Cucumber JSON: {e}"))
    }

    /// How a scenario of the spec in `folder` did.
    fn outcome(&self, folder: &str, scenario: &Written) -> Outcome {
        let file = format!("/{folder}/{SCENARIOS_FILE}");
        let found: Vec<&Element> = self
            .0
            .iter()
            .filter(|f| f.uri.replace('\\', "/").ends_with(&file))
            .flat_map(|f| &f.elements)
            .filter(|e| e.name == scenario.name)
            .collect();
        let runs: Vec<&&Element> = found.iter().filter(|e| e.kind == "scenario").collect();
        // The steps that ran must be the steps of the spec: older results say nothing about a changed scenario.
        let same = |e: &Element| {
            e.steps.len() <= scenario.steps.len()
                && (scenario.outline || e.steps.iter().zip(&scenario.steps).all(|(ran, (_, text))| ran.name == *text))
        };
        if runs.len() != scenario.runs || !runs.iter().all(|e| same(e)) {
            return Outcome::NotRun;
        }
        // Everything but `passed` fails. Runners write a step without code as `undefined` or `skipped`.
        let passed = |s: &Step| s.result.status == "passed";
        if !found.iter().all(|e| e.before.iter().chain(&e.steps).chain(&e.after).all(passed)) {
            return Outcome::Failed;
        }
        if runs.iter().all(|e| e.steps.len() == scenario.steps.len() && !e.steps.is_empty()) {
            Outcome::Passed
        } else {
            Outcome::NotRun
        }
    }
}

/// One line of a floor's gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub what: String,
    pub ok: bool,
    /// What it takes to tick it off, for an item still open; empty when `ok`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needed: String,
}

impl Check {
    /// A line that is ticked off when nothing is needed.
    fn new(what: impl Into<String>, needed: String) -> Check {
        Check {
            what: what.into(),
            ok: needed.is_empty(),
            needed,
        }
    }
}

/// Whether `text` is one sentence: no full stop inside it, and short.
fn one_sentence(text: &str) -> bool {
    let t = text.trim().trim_end_matches('.');
    !t.contains(". ") && !t.contains(".\n") && t.len() <= 240
}

/// What is wrong with the form of a spec's why (on every floor) and, below
/// the Idea floor, of its requirements: one sentence each, one rule each.
pub fn form_errors(level: Level, s: &Report) -> Vec<String> {
    let mut out = vec![];
    if !s.why.trim().is_empty() && !one_sentence(&s.why) {
        out.push("write the why as one sentence".to_string());
    }
    if level != Level::Idea {
        for r in &s.requirements {
            if !one_sentence(&r.text) {
                out.push(format!("{}: one sentence per requirement", r.id));
            } else if r.text.to_lowercase().matches(" must ").count() > 1 {
                out.push(format!("{}: one rule per requirement, split it", r.id));
            }
        }
    }
    out
}

/// Whether a feature may leave a floor.
///
/// Every role must be filled and no decision of the floor may still be
/// proposed (`open_decisions`). The Idea floor needs the title, owner and why
/// of every spec; from the Domain floor on the whole structure must be right.
/// Whether the scenarios pass is checked when the change merges, not here.
pub fn gate(level: Level, specs: &[Report], crew: &Crew, open_decisions: usize) -> Vec<Check> {
    let mut checks: Vec<Check> = template(level)
        .roles
        .iter()
        .map(|r| {
            let filled = crew.get(r.name).is_some_and(|w| !w.trim().is_empty());
            Check::new(
                format!("{} is filled", r.name),
                if filled {
                    String::new()
                } else {
                    format!("Name the {} of this floor: a person, their cat, or an agent", r.name)
                },
            )
        })
        .collect();
    let mut wrong: Vec<String> = vec![];
    for s in specs {
        if level == Level::Idea {
            let empty: Vec<&str> = [("title", &s.title), ("owner", &s.owner), ("why", &s.why)]
                .into_iter()
                .filter(|(_, v)| v.trim().is_empty())
                .map(|(k, _)| k)
                .collect();
            if !empty.is_empty() {
                wrong.push(format!("{}: fill in {}", s.id, empty.join(", ")));
            }
        } else if !s.errors.is_empty() {
            wrong.push(format!("{}: {}", s.id, s.errors.join("; ")));
        }
        let form = form_errors(level, s);
        if !form.is_empty() {
            wrong.push(format!("{}: {}", s.id, form.join("; ")));
        }
    }
    if specs.is_empty() {
        wrong.push("Write the feature's spec".into());
    }
    checks.push(Check::new(
        if level == Level::Idea {
            "The spec has a title, an owner and a why"
        } else {
            "The spec is complete"
        },
        wrong.join(" | "),
    ));
    checks.push(Check::new(
        "The decisions on this floor are accepted",
        match open_decisions {
            0 => String::new(),
            1 => "Accept or reject the 1 proposed decision on this floor".into(),
            n => format!("Accept or reject the {n} proposed decisions on this floor"),
        },
    ));
    checks
}

/// Lets a feature through an open gate, or through a closed one with a written reason.
///
/// # Errors
///
/// Fails with what is missing when the gate is closed and there is no reason.
pub fn leave(level: Level, checks: &[Check], reason: Option<&str>) -> Result<(), String> {
    let missing: Vec<&str> = checks.iter().filter(|c| !c.ok).map(|c| c.what.as_str()).collect();
    if missing.is_empty() || reason.is_some_and(|r| !r.trim().is_empty()) {
        return Ok(());
    }
    Err(format!("not ready to leave the {} floor: {}", level.name(), missing.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_floor_asks_for_an_owner_and_every_floor_has_a_facilitator() {
        for l in Level::ALL {
            let t = template(l);
            assert_eq!(t.roles.iter().any(|r| r.name == "Owner"), l == Level::Idea);
            assert!(t.roles.iter().any(|r| r.name == "Facilitator"));
        }
        assert_eq!(default_crew(Level::Code, Some("Jonny"))["Reviewer"], "reviewer");
    }

    #[test]
    fn requirements_are_numbered_rewritten_and_read_back() {
        let mut s = Spec {
            id: "digest".into(),
            title: "Weekly: digest".into(),
            ..Spec::default()
        };
        assert_eq!(s.require(None, "It must be sent on Monday.").unwrap(), "R1");
        assert_eq!(s.require(None, "It must be short.").unwrap(), "R2");
        s.requirements.remove(0);
        assert_eq!(
            s.require(None, "It must name the week.").unwrap(),
            "R3",
            "a number in use is not given again"
        );
        s.require(Some("R2"), "It must fit on a page.").unwrap();
        assert!(s.require(Some("R9"), "x").is_err());
        assert_eq!(
            s.require(None, " It must name the week. ").unwrap(),
            "R3",
            "two agents heard the same"
        );
        assert_eq!(Spec::parse(&s.render()).unwrap(), s);
        assert_eq!(s.requirements[0].text, "It must fit on a page.");
    }

    #[test]
    fn the_why_and_each_requirement_are_one_sentence_and_one_rule() {
        let req = |id: &str, text: &str| Tested { id: id.into(), text: text.into(), outcome: Outcome::NotRun, scenarios: vec![] };
        let mut r = Report { id: "digest".into(), title: "Digest".into(), owner: "Sofie".into(), why: "Leads miss updates.".into(), errors: vec![], requirements: vec![req("R1", "A lead must get one digest a week.")] };
        assert!(form_errors(Level::Domain, &r).is_empty());
        r.why = "Leads miss updates. They ask in Slack.".into();
        r.requirements.push(req("R2", "A digest must list changes and must link to them."));
        r.requirements.push(req("R3", "A digest must be short. It must load fast."));
        assert_eq!(form_errors(Level::Idea, &r), vec!["write the why as one sentence"]);
        assert_eq!(
            form_errors(Level::Domain, &r),
            vec!["write the why as one sentence", "R2: one rule per requirement, split it", "R3: one sentence per requirement"]
        );
    }

}
