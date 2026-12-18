//! Spec folders on disk, shared by the gate, the API and `speculos check-specs`.
//!
//! The product's specs are in `speculos/specs/<id>/`. An open feature keeps
//! the specs it adds or changes in `specs/<id>/` of its own folder; they move
//! to the product's specs in the change that implements them.

// Rust guideline compliant 2026-07-18

use anyhow::{bail, Context as _, Result};
use speculos_core::spec::{Files, Report, Results, SCENARIOS_FILE, SPEC_FILE};
use std::path::{Path, PathBuf};

/// Where the tests leave their results, from the root of the repository.
pub const RESULTS_FILE: &str = "target/cucumber.json";

/// The folder with the product's specs, next to the model.
pub fn dir(model: &Path) -> PathBuf {
    crate::state::records_dir(model, "specs")
}

/// One spec's files; a file that is not there reads as empty.
pub fn read(folder: &Path) -> Files {
    let text = |name| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
    Files {
        spec: text(SPEC_FILE),
        scenarios: text(SCENARIOS_FILE),
    }
}

/// Every spec in a folder of specs, by id.
pub fn read_all(dir: &Path) -> Vec<(String, Files)> {
    let mut out: Vec<(String, Files)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().to_string(), read(&e.path())))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Writes a spec's two files.
pub fn write(folder: &Path, files: &Files) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(SPEC_FILE), &files.spec)?;
    std::fs::write(folder.join(SCENARIOS_FILE), &files.scenarios)
}

/// The results of the last test run, when there was one that can be read.
pub fn results(file: &Path) -> Option<Results> {
    Results::parse(&std::fs::read_to_string(file).ok()?).ok()
}

/// Checks every spec in `dir` against the results in `file`.
///
/// # Errors
///
/// Fails when there are specs but no readable results: then nothing proves the code follows them.
pub fn check(dir: &Path, file: &Path) -> Result<Vec<Report>> {
    let specs = read_all(dir);
    if specs.is_empty() {
        return Ok(vec![]);
    }
    let text = std::fs::read_to_string(file).with_context(|| format!("cannot read {}: run the tests first", file.display()))?;
    let results = match Results::parse(&text) {
        Ok(r) => r,
        Err(e) => bail!("{}: {e}", file.display()),
    };
    Ok(specs.iter().map(|(id, files)| Report::new(id, files, Some(&results))).collect())
}
