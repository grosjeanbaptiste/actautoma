//! Advance a consumer's own checkout to `origin/main` after its bump was merged.
//!
//! Only a checkout that is on `main` with no tracked changes moves, and only by fast-forward. Any
//! other state is left alone and named, so the owner or the session that holds it decides.

use crate::forge::Runner;
use std::path::Path;

/// `Ok(())` when the checkout at `dir` now holds `origin/main`; `Err(why)` when it was left as
/// it was (or the fast-forward was refused), with the reason.
///
/// It fetches `origin` first: the merge happened after the bump's own fetch.
pub fn advance_checkout(runner: &impl Runner, dir: &Path) -> Result<(), String> {
    let git = |args: &[&str]| runner.run("git", args, Some(dir));
    git(&["fetch", "-q", "origin"]).map_err(|e| format!("fetch failed: {e}"))?;
    let branch = git(&["symbolic-ref", "--short", "HEAD"])
        .map_err(|e| format!("cannot read its branch: {e}"))?;
    let branch = branch.trim();
    if branch != "main" {
        return Err(format!("it is on `{branch}`, not main"));
    }
    let status = git(&["status", "--porcelain", "--untracked-files=no"])
        .map_err(|e| format!("cannot read its status: {e}"))?;
    if !status.trim().is_empty() {
        return Err("it has uncommitted changes".into());
    }
    git(&["merge", "--ff-only", "origin/main"])
        .map_err(|e| format!("fast-forward refused: {e}"))?;
    // The binaries of this repository follow its `main`: reinstall now that `main` moved.
    // `--repo` limits the update to this repository: a bare `actinstall update` also runs
    // `brew upgrade` for the whole machine.
    let repo = dir
        .to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8, cannot reinstall", dir.display()))?;
    runner
        .run("actinstall", &["update", "--repo", repo], Some(dir))
        .map(drop)
        .map_err(|e| format!("the checkout is current but actinstall update failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::Error;
    use crate::testing::Fake;

    const OK: fn() -> Result<String, Error> = || Ok(String::new());

    fn advance(answers: Vec<Result<String, Error>>) -> (Fake, Result<(), String>) {
        let fake = Fake::answering(answers);
        let result = advance_checkout(&fake, Path::new("/repo"));
        (fake, result)
    }

    fn main_clean() -> Vec<Result<String, Error>> {
        vec![OK(), Ok("main\n".into()), OK(), OK()]
    }

    #[test]
    fn after_the_fast_forward_actinstall_update_reinstalls_the_binaries() {
        let mut answers = main_clean();
        answers.push(OK());
        let (fake, result) = advance(answers);
        assert_eq!(result, Ok(()));
        assert_eq!(fake.calls_len(), 5);
        assert_eq!(
            fake.call(4),
            (
                "actinstall".into(),
                vec!["update".into(), "--repo".into(), "/repo".into()],
                Some("/repo".into())
            )
        );
    }

    #[test]
    fn a_failing_reinstall_is_an_error_naming_actinstall() {
        let mut answers = main_clean();
        answers.push(Err(Error::Run("no space left".into())));
        let (_, result) = advance(answers);
        let why = result.unwrap_err();
        assert!(why.contains("actinstall update failed"), "{why}");
        assert!(why.contains("no space left"), "{why}");
    }

    #[test]
    fn a_checkout_off_main_is_not_advanced_and_nothing_is_reinstalled() {
        let (fake, result) = advance(vec![OK(), Ok("feat\n".into())]);
        assert!(result.unwrap_err().contains("on `feat`, not main"));
        assert_eq!(fake.calls_len(), 2);
    }

    #[test]
    fn a_dirty_checkout_is_not_advanced_and_nothing_is_reinstalled() {
        let (fake, result) = advance(vec![OK(), Ok("main\n".into()), Ok(" M f\n".into())]);
        assert!(result.unwrap_err().contains("uncommitted"));
        assert_eq!(fake.calls_len(), 3);
    }

    #[test]
    fn a_refused_fast_forward_reinstalls_nothing() {
        let (fake, result) = advance(vec![
            OK(),
            Ok("main\n".into()),
            OK(),
            Err(Error::Run("not ff".into())),
        ]);
        assert!(result.unwrap_err().contains("fast-forward refused"));
        assert_eq!(fake.calls_len(), 4);
    }
}
