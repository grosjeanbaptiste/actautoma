//! `actautoma discard` on a real repository: only the listed paths are restored.

use actautoma::cli::dispatch;
use actautoma::forge::Error;
use actautoma::gh::Gh;
use actautoma::process::ProcessRunner;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository holding `mine.txt` and `peer.txt`, both committed with `v1`.
fn repo() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "actautoma-discard-cli-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for f in ["mine.txt", "peer.txt"] {
        std::fs::write(dir.join(f), "v1\n").unwrap();
    }
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    dir
}

fn discard(cwd: &Path, args: &[&str]) -> (Result<(), Error>, String) {
    let mut all = vec!["discard".to_string()];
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
fn only_the_listed_path_goes_back_and_a_peers_edit_stays() {
    let dir = repo();
    std::fs::write(dir.join("mine.txt"), "v2\n").unwrap();
    std::fs::write(dir.join("peer.txt"), "peer\n").unwrap();
    let (result, out) = discard(&dir, &["--path", "mine.txt"]);
    result.unwrap();
    assert_eq!(out.trim(), "discarded mine.txt");
    assert_eq!(
        std::fs::read_to_string(dir.join("mine.txt")).unwrap(),
        "v1\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("peer.txt")).unwrap(),
        "peer\n"
    );
}

#[test]
fn a_staged_change_is_unstaged_and_restored() {
    let dir = repo();
    std::fs::write(dir.join("mine.txt"), "v2\n").unwrap();
    git(&dir, &["add", "mine.txt"]);
    discard(&dir, &["--path", "mine.txt"]).0.unwrap();
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
}

#[test]
fn an_untracked_file_is_refused_and_kept() {
    let dir = repo();
    std::fs::write(dir.join("new.txt"), "keep\n").unwrap();
    let err = discard(&dir, &["--path", "new.txt"]).0.unwrap_err();
    assert!(format!("{err:?}").contains("untracked"));
    assert_eq!(
        std::fs::read_to_string(dir.join("new.txt")).unwrap(),
        "keep\n"
    );
}

#[test]
fn an_unchanged_path_is_refused() {
    let dir = repo();
    let err = discard(&dir, &["--path", "mine.txt"]).0.unwrap_err();
    assert!(format!("{err:?}").contains("nothing to discard in mine.txt"));
}
