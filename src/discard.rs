//! `actautoma discard --path P... [--dir DIR]`: puts the listed tracked paths back
//! to their committed state, never a peer's file, never an untracked file.

use crate::forge::{Error, Runner};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: actautoma discard --path PATH... [--dir DIR]";

const GIT: &str = "git";

fn usage() -> Error {
    Error::Run(USAGE.to_string())
}

fn parse(args: &[String], cwd: &Path) -> Result<(Vec<String>, PathBuf), Error> {
    let mut paths = Vec::new();
    let mut dir = cwd.to_path_buf();
    let mut rest = args.iter().skip(1);
    while let Some(option) = rest.next() {
        let value = rest.next().ok_or_else(usage)?;
        match option.as_str() {
            "--path" => paths.push(value.clone()),
            "--dir" => dir = cwd.join(value),
            _ => return Err(usage()),
        }
    }
    if paths.is_empty() {
        return Err(usage());
    }
    Ok((paths, dir))
}

/// Puts the listed paths back to `HEAD`, index and working tree; refuses when they hold no
/// change or when one is untracked (a new file is never deleted), and then runs nothing more.
pub fn run(
    args: &[String],
    cwd: &Path,
    runner: &dyn Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let (paths, dir) = parse(args, cwd)?;
    let listed: Vec<&str> = paths.iter().map(String::as_str).collect();
    let status_args: Vec<&str> = ["status", "--porcelain", "--"]
        .into_iter()
        .chain(listed.iter().copied())
        .collect();
    let status = runner.run(GIT, &status_args, Some(&dir))?;
    if status.trim().is_empty() {
        return Err(Error::Run(format!(
            "nothing to discard in {}",
            listed.join(", ")
        )));
    }
    let untracked: Vec<&str> = status
        .lines()
        .filter_map(|l| l.strip_prefix("?? "))
        .collect();
    if !untracked.is_empty() {
        return Err(Error::Run(format!(
            "untracked, not discarded: {}",
            untracked.join(", ")
        )));
    }
    let restore: Vec<&str> = ["restore", "--source=HEAD", "--staged", "--worktree", "--"]
        .into_iter()
        .chain(listed.iter().copied())
        .collect();
    runner.run(GIT, &restore, Some(&dir))?;
    writeln!(out, "discarded {}", listed.join(", "))
        .map_err(|e| Error::Run(format!("cannot write the answer: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fake;

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("discard")
            .chain(list.iter().copied())
            .map(String::from)
            .collect()
    }

    fn go(list: &[&str], fake: &Fake) -> (Result<(), Error>, String) {
        let mut out = Vec::new();
        let r = run(&args(list), Path::new("/repo"), fake, &mut out);
        (r, String::from_utf8(out).unwrap())
    }

    fn refused(list: &[&str], needle: &str) {
        let fake = Fake::answering(vec![]);
        let (r, _) = go(list, &fake);
        let msg = format!("{:?}", r.unwrap_err());
        assert!(msg.contains(needle), "{msg}");
        assert_eq!(fake.calls_len(), 0, "nothing may run");
    }

    #[test]
    fn needs_a_path() {
        refused(&[], "usage: actautoma discard");
        refused(&["--dir", "sub"], "usage: actautoma discard");
    }

    #[test]
    fn refuses_an_unknown_option() {
        refused(&["--path", "a", "--hard"], "usage: actautoma discard");
        refused(&["--path", "a", "-m", "x"], "usage: actautoma discard");
    }

    #[test]
    fn a_path_with_no_change_is_refused_naming_it_and_nothing_is_restored() {
        let fake = Fake::answering(vec![Ok(String::new())]);
        let (r, _) = go(&["--path", "a.txt"], &fake);
        assert!(format!("{:?}", r.unwrap_err()).contains("nothing to discard in a.txt"));
        assert_eq!(fake.calls_len(), 1, "only the status check ran");
    }

    #[test]
    fn an_untracked_file_is_refused_naming_it_and_nothing_is_restored() {
        let fake = Fake::answering(vec![Ok(" M a.txt\n?? new.txt\n".into())]);
        let (r, _) = go(&["--path", "a.txt", "--path", "new.txt"], &fake);
        let msg = format!("{:?}", r.unwrap_err());
        assert!(msg.contains("untracked"), "{msg}");
        assert!(msg.contains("new.txt"), "{msg}");
        assert_eq!(fake.calls_len(), 1, "only the status check ran");
    }

    #[test]
    fn restores_staged_and_worktree_state_of_only_the_listed_paths() {
        let fake = Fake::answering(vec![Ok(" M a.txt\nM  b.txt\n".into()), Ok(String::new())]);
        let (r, out) = go(&["--path", "a.txt", "--path", "b.txt"], &fake);
        r.unwrap();
        assert_eq!(out.trim(), "discarded a.txt, b.txt");
        let (prog, status, _) = fake.call(0);
        assert_eq!(prog, "git");
        assert_eq!(status, ["status", "--porcelain", "--", "a.txt", "b.txt"]);
        assert_eq!(
            fake.call(1).1,
            [
                "restore",
                "--source=HEAD",
                "--staged",
                "--worktree",
                "--",
                "a.txt",
                "b.txt"
            ]
        );
    }

    #[test]
    fn runs_in_the_dir_when_given() {
        let fake = Fake::answering(vec![Ok(" M a\n".into()), Ok(String::new())]);
        go(&["--path", "a", "--dir", "sub"], &fake).0.unwrap();
        assert_eq!(fake.call(0).2, Some(Path::new("/repo/sub").to_path_buf()));
        assert_eq!(fake.call(1).2, Some(Path::new("/repo/sub").to_path_buf()));
    }

    #[test]
    fn a_failing_restore_is_an_error_and_prints_nothing() {
        let fake = Fake::answering(vec![
            Ok(" M a\n".into()),
            Err(Error::Run("restore failed".into())),
        ]);
        let (r, out) = go(&["--path", "a"], &fake);
        assert!(format!("{:?}", r.unwrap_err()).contains("restore failed"));
        assert!(out.is_empty());
    }
}
