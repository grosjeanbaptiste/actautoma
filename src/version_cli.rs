//! `actautoma version [--file MANIFEST] [--dry-run]`: moves the version a
//! manifest declares by the Conventional Commits made since that version was
//! set. Writes the manifest only: no commit, no tag.
//!
//! "Since it was set" is the newest commit whose manifest declares the
//! committed version name while its parent's does not: a new build number
//! (`1.4.0+3508` to `1.4.0+3509`) does not start a release. The version moves
//! from the committed one, so a second run before the commit writes the same.

use crate::bump::{next_name, release_bump, Bump};
use crate::forge::{Error, Runner};
use crate::version_file::Manifest;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: actautoma version [--file MANIFEST] [--dry-run]";

const GIT: &str = "git";
/// The manifests looked for when none is named, in this order.
const DEFAULT_MANIFESTS: [&str; 2] = ["pubspec.yaml", "Cargo.toml"];

struct Request {
    shown: String,
    path: PathBuf,
    dry: bool,
}

fn usage() -> Error {
    Error::Run(USAGE.to_string())
}

fn parse(args: &[String], cwd: &Path) -> Result<Request, Error> {
    let mut file = None;
    let mut dry = false;
    let mut rest = args.iter().skip(1);
    while let Some(option) = rest.next() {
        match option.as_str() {
            "--file" => file = Some(rest.next().ok_or_else(usage)?.clone()),
            "--dry-run" => dry = true,
            _ => return Err(usage()),
        }
    }
    let shown = match file {
        Some(file) => file,
        None => DEFAULT_MANIFESTS
            .iter()
            .find(|name| cwd.join(name).is_file())
            .ok_or_else(|| {
                Error::Run(format!(
                    "no pubspec.yaml or Cargo.toml in {}",
                    cwd.display()
                ))
            })?
            .to_string(),
    };
    Ok(Request {
        path: cwd.join(&shown),
        shown,
        dry,
    })
}

/// The version name `manifest` declares at `commit`; `None` where it is absent.
fn name_at(
    runner: &dyn Runner,
    dir: &Path,
    file: &str,
    manifest: Manifest,
    commit: &str,
) -> Option<String> {
    let text = runner
        .run(GIT, &["show", &format!("{commit}:./{file}")], Some(dir))
        .ok()?;
    manifest.name(&text)
}

/// The commit that set the version name `from`: the newest one declaring it
/// whose parent does not.
fn set_at(
    runner: &dyn Runner,
    dir: &Path,
    file: &str,
    manifest: Manifest,
    from: &str,
) -> Result<Option<String>, Error> {
    let changes = runner.run(
        GIT,
        &["log", "--format=%H", "-G^version", "--", file],
        Some(dir),
    )?;
    Ok(changes
        .lines()
        .find(|commit| {
            name_at(runner, dir, file, manifest, commit).as_deref() == Some(from)
                && name_at(runner, dir, file, manifest, &format!("{commit}^")).as_deref()
                    != Some(from)
        })
        .map(str::to_string))
}

pub fn run(
    args: &[String],
    cwd: &Path,
    runner: &dyn Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let request = parse(args, cwd)?;
    let manifest = Manifest::of(&request.path).ok_or_else(usage)?;
    let dir = request.path.parent().unwrap_or(cwd);
    let file = request
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(usage)?;
    let shown = &request.shown;
    let from = name_at(runner, dir, file, manifest, "HEAD")
        .ok_or_else(|| Error::Run(format!("{shown}: no version committed")))?;
    let range = match set_at(runner, dir, file, manifest, &from)? {
        Some(commit) => format!("{commit}..HEAD"),
        None => "HEAD".to_string(),
    };
    let log = runner.run(GIT, &["log", "--format=%B%x00", &range], Some(dir))?;
    let bump = release_bump(log.split('\0').map(str::trim));
    let next = next_name(&from, bump)
        .ok_or_else(|| Error::Run(format!("{shown}: version {from} is not MAJOR.MINOR.PATCH")))?;
    let line = if bump == Bump::None {
        format!("{shown}: {from}, no feature, fix or breaking change since it was set")
    } else if request.dry {
        format!("{shown}: {from} -> {next} (dry run: nothing written)")
    } else {
        let io = |e: std::io::Error| Error::Run(format!("{shown}: {e}"));
        let text = std::fs::read_to_string(&request.path).map_err(io)?;
        let moved = manifest
            .with_name(&text, &next)
            .ok_or_else(|| Error::Run(format!("{shown}: no version to rewrite")))?;
        std::fs::write(&request.path, moved).map_err(io)?;
        format!("{shown}: {from} -> {next}")
    };
    writeln!(out, "{line}").map_err(|e| Error::Run(e.to_string()))
}
