//! Command line of `actautoma pin-propagate`: parse the arguments, call
//! [`crate::pin_propagate::propagate`], print one line per consumer.

use crate::forge::{Error, Runner};
use crate::gh::Gh;
use crate::pin_plan::kinds;
use crate::pin_propagate::{propagate, Options, Outcome};
use crate::pin_release::Release;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const USAGE: &str =
    "usage: actautoma pin-propagate DEP [--rev REV] [--root DIR] [--gate \"PROGRAM ARGS\"] [--dry-run] [--merge] [--ci-wait SECONDS]";

/// Longest wait for CI per consumer when `--merge` is given without `--ci-wait`; `ship` waits as
/// long.
pub(crate) const DEFAULT_CI_WAIT_SECS: u64 = 900;

fn usage() -> Error {
    Error::Run(USAGE.to_string())
}

/// The release to pin: `rev` (a commit or a tag), else the tip of `origin/main` of `ROOT/DEP`.
/// The other half (a commit's newest tag, a tag's commit) is read from `ROOT/DEP` only when a
/// consumer is pinned that way; a commit with no tag stays without one, and the plan names the
/// consumer that needs it.
fn release(
    runner: &impl Runner,
    root: &Path,
    dep: &str,
    rev: Option<String>,
) -> Result<Release, Error> {
    let dir = root.join(dep);
    let fetched = rev.is_none();
    let fetch = || {
        runner
            .run("git", &["fetch", "origin"], Some(&dir))
            .map(drop)
    };
    let mut release = match rev {
        Some(rev) => Release::from(rev.as_str()),
        None => {
            fetch()?;
            let tip = runner.run("git", &["rev-parse", "origin/main"], Some(&dir))?;
            Release::from(tip.trim())
        }
    };
    let (by_rev, by_tag) = kinds(root, dep)?;
    if by_rev && release.hash.is_none() {
        let tag = release.tag.clone().unwrap_or_default();
        fetch()?;
        let commit = runner.run(
            "git",
            &["rev-parse", &format!("{tag}^{{commit}}")],
            Some(&dir),
        )?;
        release.hash = Some(commit.trim().to_owned());
    }
    if by_tag && release.tag.is_none() {
        let hash = release.hash.clone().unwrap_or_default();
        if !fetched {
            fetch()?;
        }
        let tags = runner.run(
            "git",
            &["tag", "--points-at", &hash, "--sort=-v:refname"],
            Some(&dir),
        )?;
        release.tag = tags
            .lines()
            .next()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from);
    }
    Ok(release)
}

/// One report line per consumer.
#[must_use]
pub fn line((name, outcome): &(String, Outcome)) -> String {
    match outcome {
        Outcome::UpToDate => format!("{name}: up to date"),
        Outcome::Planned => format!("{name}: planned"),
        Outcome::Opened { url } => format!("{name}: opened {url}"),
        Outcome::Merged { url } => format!("{name}: merged {url}"),
        Outcome::MergedStale { url, why } => {
            format!("{name}: merged {url}; local checkout not advanced: {why}")
        }
        Outcome::Held { url, reason } => format!("{name}: held {url}: {reason}"),
        Outcome::Blocked { on } => format!("{name}: blocked on {on}"),
        Outcome::Failed { step, output } => format!("{name}: failed at {step}: {output}"),
    }
}

/// `actautoma pin-propagate DEP [--rev REV] [--root DIR] [--gate CMD] [--dry-run]`. `REV` is the
/// tip of `origin/main` of `ROOT/DEP` (fetched first) when absent; `ROOT` is
/// `~/Source/Acteble/openacte` by default.
///
/// # Errors
/// On a bad command line, a plan that cannot be made, or a consumer that failed (after its line
/// is printed).
pub fn run(
    args: &[String],
    cwd: &Path,
    env: &dyn Fn(&str) -> Option<String>,
    runner: &impl Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let mut it = args.iter().skip(1);
    let dep = it
        .next()
        .filter(|a| !a.starts_with("--"))
        .ok_or_else(usage)?;
    let (mut rev, mut root, mut gate, mut dry_run, mut merge) = (None, None, None, false, false);
    let mut ci_wait: Option<u64> = None;
    while let Some(flag) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(usage);
        match flag.as_str() {
            "--ci-wait" => ci_wait = Some(value()?.parse().map_err(|_| usage())?),
            "--dry-run" => dry_run = true,
            "--merge" => merge = true,
            "--rev" => rev = Some(value()?),
            "--root" => root = Some(cwd.join(value()?)),
            "--gate" => {
                let words: Vec<String> = value()?.split_whitespace().map(str::to_owned).collect();
                if words.is_empty() {
                    return Err(usage());
                }
                gate = Some(words);
            }
            _ => return Err(usage()),
        }
    }
    let root: PathBuf = root.unwrap_or_else(|| {
        PathBuf::from(env("HOME").unwrap_or_default()).join("Source/Acteble/openacte")
    });
    let release = release(runner, &root, dep, rev)?;
    let options = Options {
        gate,
        dry_run,
        merge,
        settle: Duration::from_secs(4),
        ci_wait: Duration::from_secs(ci_wait.unwrap_or(if merge {
            DEFAULT_CI_WAIT_SECS
        } else {
            0
        })),
    };
    let forge_for = |wt: &Path| Gh::new(runner).in_dir(wt);
    let results = propagate(runner, &forge_for, &root, dep, &release, &options)?;
    for result in &results {
        writeln!(out, "{}", line(result)).map_err(|e| Error::Run(e.to_string()))?;
    }
    if results
        .iter()
        .any(|(_, o)| matches!(o, Outcome::Failed { .. }))
    {
        return Err(Error::Run(
            "pin-propagate stopped on a failed consumer".into(),
        ));
    }
    Ok(())
}
