//! `actautoma land`: commit, catch up on the base branch, gate, push, pull request, merge, pull.
//!
//! Every step that git or the platform can refuse is settled here rather than handed back: a
//! conflict with the base keeps both sides of a hunk and the branch's own version of a file the
//! other side deleted ([`crate::branches::catch_up_with`]); the gate then judges the result and a
//! red gate puts the branch back as it was, before anything is pushed. After the merge the
//! checkout lands on the base branch, fast-forwarded, and the merged local branch is deleted.

use crate::branches::{catch_up_with, CatchUp, Options as CatchUpOptions};
use crate::commit::commit;
use crate::forge::{Error, Forge, Runner};
use crate::pin_advance::advance_checkout;
use crate::ship::{checkout_kind, ship, Checkout, Options as ShipOptions, Outcome};
use std::path::Path;

/// What to land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Commit message, used when `paths` hold changes.
    pub message: String,
    /// Paths to commit first; none means the work is already committed.
    pub paths: Vec<String>,
    /// Trailer appended to the commit message after a blank line.
    pub trailer: Option<String>,
    /// The branch to catch up on and merge into.
    pub base: String,
    /// The shipping half: gate, merge or not, CI wait.
    pub ship: ShipOptions,
}

/// The words as one `sh -c` line that runs them unchanged: each word single-quoted.
fn shell_line(words: &[String]) -> String {
    let quoted: Vec<String> = words
        .iter()
        .map(|w| format!("'{}'", w.replace('\'', "'\\''")))
        .collect();
    quoted.join(" ")
}

fn fail(message: impl Into<String>) -> Error {
    Error::Run(message.into())
}

/// Commits `paths`, catches up on `base`, ships, and brings the checkout to the merged `base`.
///
/// # Errors
/// On the base branch itself, uncommitted changes outside `paths`, a red gate, or any refusal
/// of `git` or the platform: nothing later runs and the branch stays as it was.
pub fn land(
    forge: &impl Forge,
    runner: &impl Runner,
    dir: &Path,
    options: &Options,
) -> Result<Outcome, Error> {
    let git = |args: &[&str]| runner.run("git", args, Some(dir));
    let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_owned();
    if branch == options.base {
        return Err(fail(format!(
            "`{branch}` is the base branch: land a feature branch"
        )));
    }
    if !options.paths.is_empty() {
        let message = match &options.trailer {
            Some(trailer) => format!("{}\n\n{trailer}", options.message),
            None => options.message.clone(),
        };
        commit(runner, dir, &options.paths, &message)?;
    }
    let caught = CatchUpOptions {
        union: true,
        gate: options.ship.gate.as_deref().map(shell_line),
    };
    match catch_up_with(runner, dir, &options.base, &caught)? {
        CatchUp::Dirty { files } => {
            return Err(fail(format!(
                "uncommitted changes in {}: list them with --path or set them aside",
                files.join(", ")
            )))
        }
        CatchUp::Conflict { files, backup } => {
            return Err(fail(format!(
                "conflict in {}; original kept as {backup}",
                files.join(", ")
            )))
        }
        CatchUp::GateFailed { backup, output } => {
            return Err(fail(format!(
                "the gate failed after catching up, branch put back as it was; original kept as {backup}: {output}"
            )))
        }
        _ => {}
    }
    let outcome = ship(forge, runner, dir, &options.ship)?;
    let (number, url) = match &outcome {
        Outcome::Merged { number, url } | Outcome::MergedStale { number, url, .. } => {
            (*number, url.clone())
        }
        Outcome::Held { .. } => return Ok(outcome),
    };
    if !matches!(checkout_kind(runner, dir), Checkout::Primary) {
        return Ok(outcome);
    }
    Ok(match settle_here(runner, dir, &branch, &options.base) {
        Ok(()) => Outcome::Merged { number, url },
        Err(why) => Outcome::MergedStale { number, url, why },
    })
}

/// The merged work is on `base`: switch to it, fast-forward it, drop the merged local branch.
fn settle_here(runner: &impl Runner, dir: &Path, branch: &str, base: &str) -> Result<(), String> {
    let git = |args: &[&str]| runner.run("git", args, Some(dir));
    git(&["fetch", "-q", "origin"]).map_err(|e| format!("fetch failed: {e}"))?;
    git(&["switch", "-q", base]).map_err(|e| format!("cannot switch to {base}: {e}"))?;
    advance_checkout(runner, dir)?;
    // `gh pr merge --delete-branch` may have deleted it already: nothing left to do then.
    let local = format!("refs/heads/{branch}");
    if git(&["rev-parse", "--verify", "--quiet", &local]).is_err() {
        return Ok(());
    }
    // The platform squashes, so the branch never shows as merged to git; the platform said it is.
    git(&["branch", "-D", branch])
        .map(drop)
        .map_err(|e| format!("cannot delete `{branch}`: {e}"))
}

pub const USAGE: &str = "usage: actautoma land -m MESSAGE [--path PATH]... [--trailer TEXT] [--base BRANCH] [--gate \"PROGRAM ARGS\"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]";

/// The options of `actautoma land ARGS`; `args[0]` is the verb. Flags it does not own go to `ship`.
fn parse(args: &[String]) -> Result<Options, Error> {
    let (mut message, mut paths, mut trailer) = (None, Vec::new(), None);
    let mut base = "main".to_owned();
    let mut ship_args = vec!["ship".to_owned()];
    let mut it = args.iter().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| fail(USAGE));
        match flag.as_str() {
            "-m" => message = Some(value()?),
            "--path" => paths.push(value()?),
            "--trailer" => trailer = Some(value()?),
            "--base" => base = value()?,
            "--gate" | "--body" | "--ci-wait" => {
                ship_args.push(flag.clone());
                ship_args.push(value()?);
            }
            "--no-merge" => ship_args.push(flag.clone()),
            other => return Err(fail(format!("unknown option {other}\n{USAGE}"))),
        }
    }
    let message = message.filter(|m| !m.trim().is_empty());
    if message.is_none() && !paths.is_empty() {
        return Err(fail(USAGE));
    }
    Ok(Options {
        message: message.unwrap_or_default(),
        paths,
        trailer,
        base,
        ship: crate::cli::ship_options(&ship_args)?,
    })
}

/// `actautoma land`: see the module documentation.
pub fn run(
    args: &[String],
    cwd: &Path,
    forge: &impl Forge,
    runner: &impl Runner,
    out: &mut dyn std::io::Write,
) -> Result<(), Error> {
    let outcome = land(forge, runner, cwd, &parse(args)?)?;
    writeln!(out, "{}", crate::cli::describe_ship(&outcome))
        .map_err(|e| fail(format!("cannot write the answer: {e}")))
}

#[cfg(test)]
mod tests {
    use super::{parse, shell_line};

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("land")
            .chain(list.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn paths_need_a_message() {
        assert!(parse(&args(["--path", "a"].as_ref())).is_err());
        assert!(parse(&args(["--path", "a", "-m", "  "].as_ref())).is_err());
    }

    #[test]
    fn already_committed_work_needs_neither() {
        let o = parse(&args(&[])).unwrap();
        assert!(o.paths.is_empty() && o.base == "main" && o.ship.merge);
    }

    #[test]
    fn land_flags_and_ship_flags_are_split() {
        let o = parse(&args(&[
            "-m",
            "x",
            "--path",
            "a",
            "--path",
            "b",
            "--trailer",
            "T",
            "--base",
            "dev",
            "--gate",
            "make ci",
            "--no-merge",
            "--ci-wait",
            "0",
        ]))
        .unwrap();
        assert_eq!((o.message.as_str(), o.base.as_str()), ("x", "dev"));
        assert_eq!(o.paths, ["a", "b"]);
        assert_eq!(o.trailer.as_deref(), Some("T"));
        assert_eq!(
            o.ship.gate,
            Some(vec!["make".to_string(), "ci".to_string()])
        );
        assert!(!o.ship.merge && o.ship.ci_wait.is_zero());
    }

    #[test]
    fn an_unknown_flag_and_a_missing_value_are_refused() {
        assert!(parse(&args(&["--amend"])).is_err());
        assert!(parse(&args(&["-m"])).is_err());
    }

    #[test]
    fn each_word_is_one_argument_whatever_it_holds() {
        let words = ["sh", "-c", "exit 3", "it's"].map(String::from);
        assert_eq!(shell_line(&words), "'sh' '-c' 'exit 3' 'it'\\''s'");
    }
}
