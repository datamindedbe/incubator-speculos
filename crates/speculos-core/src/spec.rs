//! Specs: what each floor hands to the floor below it.
//!
//! A feature rides down six floors (Idea, Domain, Context, Container,
//! Component, Code). On every floor its crew fills that floor's spec: a
//! Markdown file with fixed sections, stored next to the feature as
//! `features/0007-ping-owners/03-context.md`. The floor's template says which
//! sections there are, which must be filled before the feature may leave the
//! floor, and which roles the floor needs.

use crate::decision::Level;
use std::collections::BTreeMap;

/// A role a floor needs, and who fills it when nobody chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    pub name: &'static str,
    /// The agent id that fills it by default, or `""` when a person must.
    pub default: &'static str,
}

/// What a floor looks like: its spec and its crew.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    pub level: Level,
    /// The name of the spec this floor hands down.
    pub spec: &'static str,
    pub sections: &'static [&'static str],
    /// Sections that must have at least one item before the feature leaves.
    pub required: &'static [&'static str],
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
        spec: "Brief",
        sections: &["Problem", "Who", "Outcome", "Issues"],
        required: &["Problem", "Outcome"],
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
        spec: "Rules and scenarios",
        sections: &["Rules", "Terms", "Scenarios", "Open questions"],
        required: &["Rules", "Scenarios"],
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
        spec: "Context map change",
        sections: &["Contexts touched", "Relationships", "Contracts"],
        required: &["Contexts touched"],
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
        spec: "Plan",
        sections: &["Containers", "APIs", "Data stores", "Qualities"],
        required: &["Containers"],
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
        spec: "Tasks",
        sections: &["Responsibilities", "Interfaces", "Tests"],
        required: &["Tests"],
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
        spec: "Pull request",
        sections: &["Tasks", "Changes", "Evidence"],
        required: &["Evidence"],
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

/// A floor's spec as written so far.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spec {
    pub level: Level,
    /// Sections in the template's order, then any others people added.
    pub sections: Vec<(String, Vec<String>)>,
}

impl Spec {
    /// An empty spec with the floor's sections.
    pub fn new(level: Level) -> Spec {
        Spec {
            level,
            sections: template(level).sections.iter().map(|s| (s.to_string(), vec![])).collect(),
        }
    }

    /// `01-idea.md` … `06-code.md`.
    pub fn file_name(level: Level) -> String {
        let n = Level::ALL.iter().position(|l| *l == level).unwrap_or(0) + 1;
        format!("{n:02}-{}.md", level.name())
    }

    pub fn items(&self, section: &str) -> &[String] {
        self.sections
            .iter()
            .find(|(s, _)| s.eq_ignore_ascii_case(section))
            .map_or(&[], |(_, i)| i.as_slice())
    }

    /// Adds an item to a section, making the section when it is new.
    pub fn add(&mut self, section: &str, item: &str) {
        let item = item.trim().trim_start_matches("- ").to_string();
        if item.is_empty() {
            return;
        }
        match self.sections.iter_mut().find(|(s, _)| s.eq_ignore_ascii_case(section)) {
            Some((_, items)) if !items.contains(&item) => items.push(item),
            Some(_) => {}
            None => self.sections.push((section.trim().to_string(), vec![item])),
        }
    }

    /// Removes an item; returns whether it was there.
    pub fn remove(&mut self, section: &str, item: &str) -> bool {
        let Some((_, items)) = self.sections.iter_mut().find(|(s, _)| s.eq_ignore_ascii_case(section)) else {
            return false;
        };
        let before = items.len();
        items.retain(|i| i != item.trim());
        items.len() != before
    }

    /// Rewrites an item in place; an empty `new` removes it. Returns whether
    /// `old` was there.
    pub fn replace(&mut self, section: &str, old: &str, new: &str) -> bool {
        let new = new.trim().trim_start_matches("- ").trim().to_string();
        let Some((_, items)) = self.sections.iter_mut().find(|(s, _)| s.eq_ignore_ascii_case(section)) else {
            return false;
        };
        let Some(i) = items.iter().position(|x| x == old.trim()) else {
            return false;
        };
        if new.is_empty() || items.iter().enumerate().any(|(j, x)| j != i && *x == new) {
            items.remove(i);
        } else {
            items[i] = new;
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|(_, i)| i.is_empty())
    }

    pub fn render(&self, feature_title: &str) -> String {
        let t = template(self.level);
        let mut out = format!(
            "# {} · {}\n\n{feature_title}, on the {} floor.\n",
            t.spec,
            self.level.title(),
            self.level.name()
        );
        for (name, items) in &self.sections {
            out.push_str(&format!("\n## {name}\n\n"));
            for i in items {
                out.push_str(&format!("- {i}\n"));
            }
        }
        out
    }

    /// Reads a spec file. Lines under a `## ` heading are its items; a leading
    /// `- ` is dropped. Text before the first section is ignored.
    pub fn parse(level: Level, text: &str) -> Spec {
        let mut spec = Spec::new(level);
        let mut current: Option<String> = None;
        for line in text.lines() {
            if let Some(h) = line.strip_prefix("## ") {
                let h = h.trim().to_string();
                if !spec.sections.iter().any(|(s, _)| *s == h) {
                    spec.sections.push((h.clone(), vec![]));
                }
                current = Some(h);
            } else if let Some(sec) = &current {
                let item = line.trim();
                if !item.is_empty() {
                    spec.add(sec, item);
                }
            }
        }
        spec
    }
}

/// One line of a floor's gate.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Check {
    pub what: String,
    pub ok: bool,
    /// What it takes to tick it off, for an item still open; empty when `ok`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needed: String,
}

/// Whether a feature may leave a floor: required sections filled, every role
/// filled, and the ADRs taken on the floor accepted. `open_decisions` counts
/// the floor's decisions that are still proposed.
pub fn gate(spec: &Spec, crew: &Crew, open_decisions: usize) -> Vec<Check> {
    let t = template(spec.level);
    let mut checks: Vec<Check> = t
        .roles
        .iter()
        .map(|r| {
            let ok = crew.get(r.name).is_some_and(|w| !w.trim().is_empty());
            Check {
                what: format!("{} is filled", r.name),
                ok,
                needed: if ok {
                    String::new()
                } else {
                    format!("Name the {} of this floor: a person, their cat, or an agent", r.name)
                },
            }
        })
        .collect();
    checks.extend(t.required.iter().map(|s| {
        let ok = !spec.items(s).is_empty();
        Check {
            what: format!("{s} has at least one item"),
            ok,
            needed: if ok {
                String::new()
            } else {
                format!("Write at least one item under {s} in this floor's spec")
            },
        }
    }));
    checks.push(Check {
        what: "The decisions on this floor are accepted".into(),
        ok: open_decisions == 0,
        needed: match open_decisions {
            0 => String::new(),
            1 => "Accept or reject the 1 proposed decision on this floor".into(),
            n => format!("Accept or reject the {n} proposed decisions on this floor"),
        },
    });
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_reads_back_the_same() {
        let mut s = Spec::new(Level::Domain);
        s.add("Rules", "An asset is stale when a required field is empty for 14 days");
        s.add("Rules", "- An owner gets at most one reminder a week");
        s.add(
            "Scenarios",
            "Given a stale asset, when the week starts, then its owner gets one reminder",
        );
        s.add("Notes", "Slack first");
        let text = s.render("Ping owners of incomplete assets");
        assert!(text.starts_with("# Rules and scenarios · Domain"));
        let back = Spec::parse(Level::Domain, &text);
        assert_eq!(back, s);
        assert_eq!(back.items("rules").len(), 2);
        assert_eq!(Spec::file_name(Level::Idea), "01-idea.md");
        assert_eq!(Spec::file_name(Level::Code), "06-code.md");
    }

    #[test]
    fn the_gate_needs_the_crew_the_required_sections_and_accepted_decisions() {
        let mut spec = Spec::new(Level::Idea);
        let mut crew = default_crew(Level::Idea, None);
        let open = |c: &[Check]| c.iter().filter(|c| !c.ok).map(|c| c.what.clone()).collect::<Vec<_>>();
        assert_eq!(
            open(&gate(&spec, &crew, 1)),
            [
                "Owner is filled",
                "Problem has at least one item",
                "Outcome has at least one item",
                "The decisions on this floor are accepted"
            ]
        );
        let checks = gate(&spec, &crew, 1);
        assert_eq!(checks[0].needed, "Name the Owner of this floor: a person, their cat, or an agent");
        assert!(checks.iter().all(|c| c.ok || !c.needed.is_empty()));
        crew.insert("Owner".into(), "Jonny".into());
        spec.add("Problem", "Owners don't see the HubSpot company of a client");
        spec.add("Outcome", "One click from a client to HubSpot");
        assert!(open(&gate(&spec, &crew, 0)).is_empty());
    }

    #[test]
    fn only_the_first_floor_asks_for_an_owner_and_every_floor_has_a_facilitator() {
        for l in Level::ALL {
            let t = template(l);
            assert_eq!(t.roles.iter().any(|r| r.name == "Owner"), l == Level::Idea);
            assert!(t.roles.iter().any(|r| r.name == "Facilitator"));
            assert!(t.required.iter().all(|r| t.sections.contains(r)));
        }
        assert_eq!(default_crew(Level::Code, Some("Jonny"))["Reviewer"], "reviewer");
    }

    #[test]
    fn an_item_is_replaced_in_place() {
        let mut s = Spec::new(Level::Idea);
        s.add("Problem", "one");
        s.add("Problem", "two");
        assert!(s.replace("problem", "one", "- uno"));
        assert_eq!(s.items("Problem"), ["uno", "two"]);
        assert!(!s.replace("Problem", "missing", "x"));
        assert!(s.replace("Problem", "uno", "two"), "a duplicate is dropped");
        assert_eq!(s.items("Problem"), ["two"]);
        assert!(s.replace("Problem", "two", " "));
        assert!(s.items("Problem").is_empty());
    }
}
