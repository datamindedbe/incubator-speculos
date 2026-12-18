//! Locating, loading and saving the model file.

use anyhow::{bail, Context, Result};
use speculos_core::{format, likec4, Model};
use std::path::{Path, PathBuf};

/// The deprecated single-file YAML model. Still read and written, so old
/// models keep working until `speculos convert` moves them to a folder.
pub const DEFAULT_FILE: &str = "speculos.yaml";
/// A model stored as a folder of LikeC4 files: the format for new models.
pub const DEFAULT_DIR: &str = "speculos";

/// True when `path` is a model folder rather than one file. A path that does
/// not exist yet is a folder when it has no extension.
pub fn is_folder(path: &Path) -> bool {
    path.is_dir() || (!path.exists() && path.extension().is_none())
}

/// `--file` if given, else the nearest `speculos/` LikeC4 folder or
/// `speculos.yaml` in this or a parent directory, else `./speculos/`.
pub fn locate(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.ancestors().find_map(model_in).unwrap_or_else(|| cwd.join(DEFAULT_DIR))
}

/// The model in directory `d`: its `speculos/` folder, else its
/// `speculos.yaml`, else nothing. The folder wins when both exist.
pub fn model_in(d: &Path) -> Option<PathBuf> {
    if d.join(DEFAULT_DIR).join(likec4::CONFIG).is_file() {
        return Some(d.join(DEFAULT_DIR));
    }
    Some(d.join(DEFAULT_FILE)).filter(|f| f.is_file())
}

/// A note for models still in the deprecated YAML format, or `None`.
pub fn deprecation(path: &Path) -> Option<String> {
    (path.is_file() && !is_folder(path)).then(|| {
        format!(
            "note: {} is a YAML model, which is deprecated. `speculos convert` moves it to a folder of LikeC4 files.",
            path.display()
        )
    })
}

pub fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().unwrap().join(p)
        }
    })
}

pub fn load(path: &Path) -> Result<Model> {
    snapshot(path).map(|(_, m)| m)
}

/// The model and the text it was read from, so the watcher can tell our own
/// writes from someone else's. For a folder the text is every file joined.
pub fn snapshot(path: &Path) -> Result<(String, Model)> {
    if !is_folder(path) {
        let src = std::fs::read_to_string(path).with_context(|| format!("cannot read {} (run `speculos init` first?)", path.display()))?;
        let m = format::parse_any(&src).with_context(|| format!("invalid model in {}", path.display()))?;
        return Ok((src, m));
    }
    let files = read_folder(path)?;
    if files.is_empty() {
        bail!("{} holds no LikeC4 files (run `speculos init` first?)", path.display());
    }
    let m = likec4::read(&files).with_context(|| format!("invalid model in {}", path.display()))?;
    Ok((joined(&files), m))
}

/// The LikeC4 files of a model folder and its `likec4.config.json`, as
/// `(path relative to the folder, text)` sorted by path. Hidden folders and
/// `node_modules` are skipped. A folder that does not exist yet is empty.
pub fn read_folder(dir: &Path) -> Result<Vec<(String, String)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Ok(()) };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if path.is_dir() {
                if !name.starts_with('.') && name != "node_modules" {
                    walk(root, &path, out)?;
                }
                continue;
            }
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if likec4::is_source(&rel) || rel == likec4::CONFIG {
                let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
                out.push((rel, text));
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// One string for a set of files, to compare snapshots.
fn joined(files: &[(String, String)]) -> String {
    files.iter().map(|(p, t)| format!("--- {p}\n{t}")).collect()
}

/// What the watcher hands the session: the text, and the model or why it is invalid.
pub type Snapshot = (String, Result<Model, String>);

/// Read the model for the watcher. An unreadable file yields `None`
/// (an editor mid-save); an invalid model yields its error.
pub fn snapshot_text(path: &Path) -> Option<Snapshot> {
    if !is_folder(path) {
        let src = std::fs::read_to_string(path).ok()?;
        let m = format::parse_any(&src).map_err(|e| e.to_string());
        return Some((src, m));
    }
    let files = read_folder(path).ok()?;
    let m = likec4::read(&files).map_err(|e| e.to_string());
    Some((joined(&files), m))
}

/// The model at a git revision.
///
/// A folder that did not exist yet at `rev` falls back to the
/// `speculos.yaml` beside it, so history from before `speculos convert`
/// still shows.
pub fn load_at(path: &Path, rev: &str) -> Result<Model> {
    if !is_folder(path) {
        let text = crate::git::show(path, rev)?;
        return Ok(format::parse_any(&text)?);
    }
    let files = crate::git::show_tree(path, rev)?;
    if files.is_empty() {
        let text = crate::git::show(&path.with_file_name(DEFAULT_FILE), rev)?;
        return Ok(format::parse_any(&text)?);
    }
    Ok(likec4::read(&files)?)
}

pub fn default_name(path: &Path) -> String {
    canonical(path)
        .parent()
        .and_then(|d| d.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Architecture".into())
}

/// Write atomically (temp file + rename) and return what was written.
///
/// A folder: only files whose text changes are written, and files speculos
/// wrote that hold nothing any more are removed. Elements stay in the file
/// they were read from.
pub fn save(path: &Path, model: &Model) -> Result<String> {
    if !is_folder(path) {
        let text = format::to_yaml(model);
        write_atomic(path, &text)?;
        return Ok(text);
    }
    let mut files = read_folder(path)?;
    let changes = likec4::write(model, &files).with_context(|| format!("cannot update {}", path.display()))?;
    for (rel, change) in &changes {
        let file = path.join(rel);
        match change {
            likec4::FileChange::Write(text) => {
                if let Some(d) = file.parent() {
                    std::fs::create_dir_all(d).with_context(|| format!("cannot create {}", d.display()))?;
                }
                write_atomic(&file, text)?;
            }
            likec4::FileChange::Delete => {
                std::fs::remove_file(&file).with_context(|| format!("cannot remove {}", file.display()))?;
            }
        }
    }
    likec4::apply(&mut files, changes);
    Ok(joined(&files))
}

/// The text `model` would be saved as, without writing it: the YAML, or the
/// folder's LikeC4 files after the update, joined with a `--- path` line each.
pub fn render(path: &Path, model: &Model) -> Result<String> {
    if !is_folder(path) {
        return Ok(format::to_yaml(model));
    }
    let mut files = read_folder(path)?;
    let changes = likec4::write(model, &files).with_context(|| format!("cannot render {}", path.display()))?;
    likec4::apply(&mut files, changes);
    files.retain(|(p, _)| p != likec4::CONFIG);
    Ok(joined(&files))
}

fn write_atomic(path: &Path, text: &str) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text).with_context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))
}

/// Directory for runtime data (transcripts) next to the model file.
pub fn data_dir(path: &Path) -> PathBuf {
    canonical(path)
        .parent()
        .map(|p| p.join(".speculos"))
        .unwrap_or_else(|| PathBuf::from(".speculos"))
}
