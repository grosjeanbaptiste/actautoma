//! `actautoma clean`: the verb over `clean::clean`, on real repositories.

use actautoma::cli::dispatch;
use actautoma::gh::Gh;
use actautoma::process::ProcessRunner;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A repository whose branch `feat/done` has a worktree, was pushed and merged into `main`.
fn merged() -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "actautoma-clean-cli-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&work, &["init", "-q", "-b", "main"]);
    let origin = root.join("origin.git");
    git(
        &work,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    std::fs::write(work.join("a.txt"), "base\n").unwrap();
    git(&work, &["add", "a.txt"]);
    git(&work, &["commit", "-q", "-m", "base"]);
    git(&work, &["push", "-q", "origin", "main"]);
    let wt = work.join(".worktrees/feat-done");
    git(
        &work,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/done",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(wt.join("b.txt"), "x\n").unwrap();
    git(&wt, &["add", "b.txt"]);
    git(&wt, &["commit", "-q", "-m", "work"]);
    git(&wt, &["push", "-q", "-u", "origin", "feat/done"]);
    git(
        &work,
        &["merge", "-q", "--no-ff", "-m", "merge", "feat/done"],
    );
    git(&work, &["push", "-q", "origin", "main"]);
    (work, wt)
}

fn clean(cwd: &Path, args: &[&str]) -> (Result<(), actautoma::forge::Error>, String) {
    let mut all = vec!["clean".to_string()];
    all.extend(args.iter().map(ToString::to_string));
    let env = |_: &str| None;
    let mut out = Vec::new();
    let result = dispatch(
        &all,
        cwd,
        &env,
        &Gh::new(ProcessRunner),
        &ProcessRunner,
        &mut out,
    );
    (result, String::from_utf8(out).unwrap())
}

#[test]
fn a_merged_branch_is_removed_and_said() {
    let (work, wt) = merged();
    let tip = git(&work, &["rev-parse", "--short", "feat/done"]);
    let (result, out) = clean(&work, &[]);
    result.unwrap();
    assert_eq!(out, format!("removed feat/done {}\n", tip.trim()));
    assert!(!wt.exists());
    assert!(git(&work, &["branch", "--list", "feat/done"])
        .trim()
        .is_empty());
    assert!(git(&work, &["ls-remote", "--heads", "origin", "feat/done"])
        .trim()
        .is_empty());
}

#[test]
fn dry_run_says_what_would_go_and_deletes_nothing() {
    let (work, wt) = merged();
    let tip = git(&work, &["rev-parse", "--short", "feat/done"]);
    let (result, out) = clean(&work, &["--dry-run"]);
    result.unwrap();
    assert_eq!(out, format!("would remove feat/done {}\n", tip.trim()));
    assert!(wt.exists());
}

#[test]
fn an_unknown_option_prints_the_usage() {
    let (work, _) = merged();
    let (result, _) = clean(&work, &["--force"]);
    assert!(format!("{result:?}").contains("usage: actautoma clean"));
}
