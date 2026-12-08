//! Which repositories pin a dependency, and in which order to bump them (ADR 0002, slice 1).
//!
//! A consumer is a direct sub-folder of the root whose `Cargo.toml` pins the dependency as a
//! git `rev`. A consumer that itself pins another consumer comes after it, so that it pins a
//! revision that already exists. Nothing is written and no git command runs.

use crate::binary::package_name;
use crate::forge::Error;
use crate::pin_manifest::{pin_kind, rev_of, with_rev, Kind};
use crate::pin_release::Release;
use std::fs;
use std::path::{Path, PathBuf};

/// A repository that pins the dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consumer {
    /// The folder name.
    pub name: String,
    pub dir: PathBuf,
    /// The revision it pins today.
    pub old_rev: String,
    /// It already pins the wanted revision.
    pub up_to_date: bool,
    package: String,
    manifest: String,
}

impl Consumer {
    /// The Cargo package this repository builds.
    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    /// The revision this repository pins of `dep`; `None` when it does not pin it.
    ///
    /// # Errors
    /// When `dep` is a git dependency here without a `rev`.
    pub fn pinned_rev(&self, dep: &str) -> Result<Option<String>, Error> {
        rev_of(&self.manifest, dep).map_err(|e| Error::Run(format!("{}: {e}", self.name)))
    }

    /// What this repository must pin of `dep` for `release`; `None` when it does not pin it.
    ///
    /// # Errors
    /// When its kind of pin wants the half of `release` that is unknown.
    pub fn wanted(&self, dep: &str, release: &Release) -> Result<Option<String>, Error> {
        release
            .wanted(&self.manifest, dep)
            .map_err(|e| Error::Run(format!("{}: {e}", self.name)))
    }
}

fn io(path: &Path, what: &str, e: &std::io::Error) -> Error {
    Error::Run(format!("{what} {}: {e}", path.display()))
}

/// The Rust repositories directly under `root`: folder name, folder and `Cargo.toml` text.
fn repositories(root: &Path) -> Result<Vec<(String, PathBuf, String)>, Error> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| io(root, "read", &e))? {
        let path = entry.map_err(|e| io(root, "read", &e))?.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();
    let mut found = Vec::new();
    for dir in dirs {
        let file = dir.join("Cargo.toml");
        if !file.exists() {
            continue; // not a Rust repository: nothing to pin there
        }
        let name = dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if dir.join(".git").is_file() {
            continue; // a linked worktree of another repository: that repository is the consumer
        }
        if name.to_lowercase().contains("emvi") {
            continue; // off limits: no edit, commit or pull request in an emvi repository
        }
        let manifest = fs::read_to_string(&file).map_err(|e| io(&file, "read", &e))?;
        found.push((name, dir, manifest));
    }
    Ok(found)
}

/// Whether some repository under `root` pins `dep` by commit, and whether some pins it by tag.
///
/// # Errors
/// When `root` or a manifest cannot be read, or a git dependency `dep` has no pin.
pub fn kinds(root: &Path, dep: &str) -> Result<(bool, bool), Error> {
    let (mut by_rev, mut by_tag) = (false, false);
    for (name, _, manifest) in repositories(root)? {
        match pin_kind(&manifest, dep).map_err(|e| Error::Run(format!("{name}: {e}")))? {
            Some(Kind::Rev) => by_rev = true,
            Some(Kind::Tag) => by_tag = true,
            None => {}
        }
    }
    Ok((by_rev, by_tag))
}

/// The consumers of `dep` under `root`, with their manifests read.
fn consumers(root: &Path, dep: &str, release: &Release) -> Result<Vec<Consumer>, Error> {
    let mut found = Vec::new();
    for (name, dir, manifest) in repositories(root)? {
        let old = rev_of(&manifest, dep).map_err(|e| Error::Run(format!("{name}: {e}")))?;
        let Some(old_rev) = old else { continue };
        // A pin by hash wants the commit, a pin by tag the tag; `with_rev` checks the value.
        let wanted = release
            .wanted(&manifest, dep)
            .map_err(|e| Error::Run(format!("{name}: {e}")))?
            .unwrap_or_default();
        with_rev(&manifest, dep, &wanted).map_err(|e| Error::Run(format!("{name}: {e}")))?;
        found.push(Consumer {
            up_to_date: old_rev == wanted,
            package: package_name(&manifest).unwrap_or_else(|| name.clone()),
            name,
            dir,
            old_rev,
            manifest,
        });
    }
    Ok(found)
}

/// Whether `c` pins the package of `other`.
fn pins(c: &Consumer, other: &Consumer) -> Result<bool, Error> {
    Ok(c.name != other.name
        && rev_of(&c.manifest, &other.package)
            .map_err(|e| Error::Run(format!("{}: {e}", c.name)))?
            .is_some())
}

/// The consumers of `dep` under `root`, ordered so that each follows those it pins.
///
/// # Errors
/// When a consumer wants the unknown half of `release`, `root` or a manifest cannot be read, a git dependency has no
/// `rev`, or the consumers pin each other in a cycle.
pub fn plan(root: &Path, dep: &str, release: impl Into<Release>) -> Result<Vec<Consumer>, Error> {
    let mut left = consumers(root, dep, &release.into())?;
    let mut ordered = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let mut ready = None;
        for (i, c) in left.iter().enumerate() {
            let mut blocked = false;
            for other in &left {
                blocked |= pins(c, other)?;
            }
            if !blocked {
                ready = Some(i);
                break;
            }
        }
        let Some(i) = ready else {
            let members: Vec<&str> = left.iter().map(|c| c.name.as_str()).collect();
            return Err(Error::Run(format!(
                "cycle among consumers of {dep}: {}",
                members.join(", ")
            )));
        };
        ordered.push(left.remove(i));
    }
    Ok(ordered)
}
