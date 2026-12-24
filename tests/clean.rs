//! `clean::clean` on scratch repositories: merged work goes, everything else stays.

use actautoma::clean::{clean, clean_branch, Step};
use actautoma::process::ProcessRunner;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn git(dir: &Path, args: &[&str]) {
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
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn commit(dir: &Path, file: &str, text: &str, msg: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", msg]);
}

/// A repository on `main` and an `origin` that holds it.
fn repo() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "actautoma-clean-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&work, &["init", "-q", "-b", "main"]);
    git(
        &work,
        &[
            "remote",
            "add",
            "origin",
            root.join("origin.git").to_str().unwrap(),
        ],
    );
    commit(&work, "a.txt", "base\n", "base");
    git(&work, &["push", "-q", "origin", "main"]);
    work
}

/// A branch with its own worktree and one commit, pushed, then merged into `main`.
fn merged_with_worktree(dir: &Path, name: &str) -> PathBuf {
    let wt = dir.join(".worktrees").join(name);
    git(
        dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            name,
            wt.to_str().unwrap(),
            "main",
        ],
    );
    commit(
        &wt,
        &format!("{}.txt", name.replace('/', "-")),
        "x\n",
        "work",
    );
    git(&wt, &["push", "-q", "-u", "origin", name]);
    git(dir, &["merge", "-q", "--no-ff", "-m", "merge", name]);
    git(dir, &["push", "-q", "origin", "main"]);
    wt
}

fn removed(steps: &[Step], name: &str) -> bool {
    steps
        .iter()
        .any(|s| matches!(s, Step::Removed { branch, .. } if branch == name))
}

#[test]
fn a_removed_step_carries_the_tip_so_reflog_can_recover_it() {
    let dir = repo();
    merged_with_worktree(&dir, "feat/tip");
    let tip = git_out(&dir, &["rev-parse", "--short", "feat/tip"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(steps.iter().any(
        |s| matches!(s, Step::Removed { branch, tip: t } if branch == "feat/tip" && t == tip.trim())
    ));
}

fn has_local(dir: &Path, name: &str) -> bool {
    !git_out(dir, &["branch", "--list", name]).trim().is_empty()
}

fn has_remote(dir: &Path, name: &str) -> bool {
    !git_out(dir, &["ls-remote", "--heads", "origin", name])
        .trim()
        .is_empty()
}

#[test]
fn a_merged_pushed_branch_loses_its_worktree_and_both_refs() {
    let dir = repo();
    let wt = merged_with_worktree(&dir, "feat/done");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "worktree still there");
    assert!(!has_local(&dir, "feat/done"));
    assert!(!has_remote(&dir, "feat/done"));
    assert!(removed(&steps, "feat/done"));
}

#[test]
fn a_dirty_worktree_of_a_merged_branch_is_kept() {
    let dir = repo();
    let wt = merged_with_worktree(&dir, "feat/dirty");
    std::fs::write(wt.join("scratch.txt"), "mine\n").unwrap();

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(wt.exists());
    assert!(has_local(&dir, "feat/dirty"));
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Kept { branch, .. } if branch == "feat/dirty")));
}

#[test]
fn a_branch_never_pushed_with_no_commit_is_kept() {
    let dir = repo();
    git(&dir, &["branch", "feat/just-cut", "main"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "feat/just-cut"));
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Kept { branch, .. } if branch == "feat/just-cut")));
}

#[test]
fn a_branch_with_unmerged_work_is_left_alone() {
    let dir = repo();
    git(&dir, &["checkout", "-q", "-b", "feat/open", "main"]);
    commit(&dir, "o.txt", "o\n", "open work");
    git(&dir, &["push", "-q", "-u", "origin", "feat/open"]);
    git(&dir, &["checkout", "-q", "main"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "feat/open"));
    assert!(has_remote(&dir, "feat/open"));
    assert!(steps.is_empty(), "{steps:?}");
}

#[test]
fn a_dry_run_reports_and_deletes_nothing() {
    let dir = repo();
    let wt = merged_with_worktree(&dir, "feat/dry");

    let steps = clean(&ProcessRunner, &dir, "main", false).unwrap();

    assert!(wt.exists());
    assert!(has_local(&dir, "feat/dry"));
    assert!(has_remote(&dir, "feat/dry"));
    assert!(removed(&steps, "feat/dry"));
}

#[test]
fn a_branch_never_pushed_whose_tree_is_the_base_is_removed_with_its_worktree() {
    let dir = repo();
    let wt = dir.join(".worktrees/feat/same");
    git(
        &dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/same",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    commit(&wt, "f.txt", "same\n", "work, never pushed");
    commit(
        &dir,
        "f.txt",
        "same\n",
        "the same work, landed on main by another way",
    );
    git(&dir, &["push", "-q", "origin", "main"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "worktree still there");
    assert!(!has_local(&dir, "feat/same"));
    assert!(removed(&steps, "feat/same"));
}

#[test]
fn a_branch_never_pushed_with_work_the_base_lacks_is_kept() {
    let dir = repo();
    git(&dir, &["checkout", "-q", "-b", "feat/lonely", "main"]);
    commit(&dir, "l.txt", "l\n", "unpushed work");
    git(&dir, &["checkout", "-q", "main"]);

    clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "feat/lonely"));
}

#[test]
fn a_branch_behind_the_base_that_adds_nothing_to_it_is_removed_with_its_worktree() {
    let dir = repo();
    let wt = dir.join(".worktrees/feat/behind");
    git(
        &dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/behind",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    // net-empty branch: an own commit that changes nothing against the base
    git(&wt, &["commit", "-q", "--allow-empty", "-m", "nothing"]);
    // the base moves on, so the branch tree differs from the base tree
    commit(&dir, "later.txt", "later\n", "base moves on");
    git(&dir, &["push", "-q", "origin", "main"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "worktree still there");
    assert!(!has_local(&dir, "feat/behind"));
    assert!(removed(&steps, "feat/behind"));
}

#[test]
fn a_branch_the_remote_already_deleted_is_still_cleaned() {
    let dir = repo();
    let wt = merged_with_worktree(&dir, "feat/gone");
    // The platform deleted the branch at merge: origin lacks it, the local `origin/feat/gone`
    // tracking ref is stale.
    let origin = dir.parent().unwrap().join("origin.git");
    git(&origin, &["branch", "-q", "-D", "feat/gone"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "worktree still there");
    assert!(!has_local(&dir, "feat/gone"));
    assert!(removed(&steps, "feat/gone"));
}

/// A `backup/..` branch with one commit; `merged` lands it in `main` (as `catch-up` leaves it
/// once its replayed twin is merged), otherwise `main` lacks that commit.
fn backup(dir: &Path, name: &str, merged: bool) {
    git(dir, &["switch", "-q", "-c", name, "main"]);
    commit(dir, "backup.txt", "b\n", "work");
    git(dir, &["switch", "-q", "main"]);
    if merged {
        git(dir, &["merge", "-q", "--no-ff", "-m", "merge", name]);
        git(dir, &["push", "-q", "origin", "main"]);
    }
}

#[test]
fn a_backup_branch_whose_commits_are_all_in_the_base_is_removed() {
    let dir = repo();
    backup(&dir, "backup/feat/x/abc", true);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!has_local(&dir, "backup/feat/x/abc"));
    assert!(removed(&steps, "backup/feat/x/abc"));
}

#[test]
fn a_backup_branch_holding_a_commit_the_base_lacks_is_kept() {
    let dir = repo();
    backup(&dir, "backup/feat/x/abc", false);

    clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "backup/feat/x/abc"));
}

#[test]
fn a_dry_run_keeps_a_removable_backup_but_reports_it() {
    let dir = repo();
    backup(&dir, "backup/feat/x/abc", true);

    let steps = clean(&ProcessRunner, &dir, "main", false).unwrap();

    assert!(has_local(&dir, "backup/feat/x/abc"));
    assert!(removed(&steps, "backup/feat/x/abc"));
    let named: Vec<_> = steps
        .iter()
        .filter(|s| match s {
            Step::Removed { branch, .. } | Step::Kept { branch, .. } => {
                branch == "backup/feat/x/abc"
            }
        })
        .collect();
    assert_eq!(named.len(), 1, "a backup is reported once: {named:?}");
}

#[test]
fn a_backup_whose_effect_the_base_already_has_is_removed_though_its_patch_differs() {
    let dir = repo();
    // The backup edits a.txt; `main` gets the same edit in a commit that also adds c.txt, so
    // the two patches differ (`git cherry` sees the backup's commit as missing) but merging
    // the backup into `main` changes nothing.
    git(&dir, &["switch", "-q", "-c", "backup/feat/y/abc", "main"]);
    commit(&dir, "a.txt", "edited\n", "edit");
    git(&dir, &["switch", "-q", "main"]);
    std::fs::write(dir.join("a.txt"), "edited\n").unwrap();
    std::fs::write(dir.join("c.txt"), "c\n").unwrap();
    git(&dir, &["add", "a.txt", "c.txt"]);
    git(&dir, &["commit", "-q", "-m", "same edit and more"]);
    git(&dir, &["push", "-q", "origin", "main"]);

    clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!has_local(&dir, "backup/feat/y/abc"));
}

#[test]
fn a_backup_that_would_change_the_base_when_merged_is_kept() {
    let dir = repo();
    git(&dir, &["switch", "-q", "-c", "backup/feat/y/abc", "main"]);
    commit(&dir, "a.txt", "mine\n", "edit");
    git(&dir, &["switch", "-q", "main"]);
    commit(&dir, "c.txt", "c\n", "unrelated");
    git(&dir, &["push", "-q", "origin", "main"]);

    clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "backup/feat/y/abc"));
}

#[test]
fn a_backup_that_conflicts_with_the_base_is_kept() {
    let dir = repo();
    git(&dir, &["switch", "-q", "-c", "backup/feat/y/abc", "main"]);
    commit(&dir, "a.txt", "mine\n", "edit");
    git(&dir, &["switch", "-q", "main"]);
    commit(&dir, "a.txt", "theirs\n", "other edit");
    git(&dir, &["push", "-q", "origin", "main"]);

    clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "backup/feat/y/abc"));
}

#[test]
fn clean_branch_touches_only_the_branch_it_is_given() {
    let dir = repo();
    let mine = merged_with_worktree(&dir, "feat/mine");
    let other = merged_with_worktree(&dir, "feat/other");

    let steps = clean_branch(&ProcessRunner, &dir, "main", "feat/mine").unwrap();

    assert_eq!(steps.len(), 1, "{steps:?}");
    assert!(removed(&steps, "feat/mine"));
    assert!(!mine.exists());
    assert!(other.exists());
    assert!(has_local(&dir, "feat/other"));
    assert!(has_remote(&dir, "feat/other"));
}

/// A branch with a worktree and one commit, pushed, then merged into `origin/main` by a peer
/// clone: the local `main` stays behind.
fn merged_elsewhere(dir: &Path, name: &str) -> PathBuf {
    let wt = dir.join(".worktrees").join(name);
    git(
        dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            name,
            wt.to_str().unwrap(),
            "main",
        ],
    );
    commit(
        &wt,
        &format!("{}.txt", name.replace('/', "-")),
        "x\n",
        "work",
    );
    git(&wt, &["push", "-q", "-u", "origin", name]);
    let origin = git_out(dir, &["remote", "get-url", "origin"]);
    let peer = dir.with_file_name(format!("peer-{}", name.replace('/', "-")));
    git(dir, &["clone", "-q", origin.trim(), peer.to_str().unwrap()]);
    git(
        &peer,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "merge",
            &format!("origin/{name}"),
        ],
    );
    git(&peer, &["push", "-q", "origin", "main"]);
    wt
}

#[test]
fn a_branch_merged_on_origin_while_local_main_is_behind_is_cleaned() {
    let dir = repo();
    let wt = merged_elsewhere(&dir, "feat/elsewhere");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(removed(&steps, "feat/elsewhere"), "{steps:?}");
    assert!(!wt.exists());
    assert!(!has_local(&dir, "feat/elsewhere"));
    assert!(!has_remote(&dir, "feat/elsewhere"));
}

#[test]
fn the_base_branch_itself_is_never_removed() {
    let dir = repo();
    merged_elsewhere(&dir, "feat/elsewhere");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!removed(&steps, "main"), "{steps:?}");
    assert!(has_local(&dir, "main"));
}

/// A linked worktree on a detached HEAD at `rev`.
fn detached_at(dir: &Path, name: &str, rev: &str) -> PathBuf {
    let wt = dir.join(".worktrees").join(name);
    git(
        dir,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            wt.to_str().unwrap(),
            rev,
        ],
    );
    wt
}

#[test]
fn a_detached_worktree_contained_in_the_base_is_removed() {
    let dir = repo();
    let wt = detached_at(&dir, "scratch", "main");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "{steps:?}");
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Removed { branch, .. } if branch.contains("scratch"))));
}

#[test]
fn a_detached_worktree_with_changes_or_with_work_of_its_own_is_kept() {
    let dir = repo();
    let dirty = detached_at(&dir, "dirty", "main");
    std::fs::write(dirty.join("mine.txt"), "m\n").unwrap();
    let ahead = detached_at(&dir, "ahead", "main");
    commit(&ahead, "own.txt", "o\n", "own");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(dirty.exists());
    assert!(ahead.exists());
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Kept { branch, .. } if branch.contains("dirty"))));
}

#[test]
fn a_detached_main_checkout_is_never_removed() {
    let dir = repo();
    let linked = dir.join(".worktrees/other");
    git(
        &dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            linked.to_str().unwrap(),
            "main",
        ],
    );
    git(&dir, &["checkout", "-q", "--detach"]);

    let steps = clean(&ProcessRunner, &linked, "main", true).unwrap();

    assert!(dir.exists(), "{steps:?}");
    let main = dir.canonicalize().unwrap();
    let main = main.to_string_lossy();
    assert!(
        !steps.iter().any(|s| match s {
            Step::Removed { branch, .. } | Step::Kept { branch, .. } => *branch == *main,
        }),
        "the main checkout is not a candidate: {steps:?}"
    );
}

#[test]
fn a_branch_merged_only_on_the_remote_and_deleted_there_is_removed() {
    let dir = repo();
    let wt = dir.join(".worktrees").join("feat-remote");
    git(
        &dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/remote",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    commit(&wt, "remote.txt", "x\n", "work");
    git(&wt, &["push", "-q", "-u", "origin", "feat/remote"]);
    // The platform merges with a merge commit and deletes the branch; this clone's `main` and
    // HEAD never see the merge, so `git branch -d` would call the branch unmerged.
    let other = dir.parent().unwrap().join("other");
    let origin = dir.parent().unwrap().join("origin.git");
    git(
        dir.parent().unwrap(),
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    git(
        &other,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "merge",
            "origin/feat/remote",
        ],
    );
    git(&other, &["push", "-q", "origin", "main"]);
    git(&origin, &["branch", "-q", "-D", "feat/remote"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(!wt.exists(), "worktree still there");
    assert!(!has_local(&dir, "feat/remote"));
    assert!(removed(&steps, "feat/remote"));
}

#[test]
fn a_pushed_branch_still_at_the_tip_of_the_base_is_kept() {
    let dir = repo();
    let wt = dir.join(".worktrees/fresh");
    git(
        &dir,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "fresh",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    git(&wt, &["push", "-q", "-u", "origin", "fresh"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(wt.exists(), "{steps:?}");
    assert!(has_local(&dir, "fresh"));
    assert!(!removed(&steps, "fresh"));
}

#[test]
fn a_merged_branch_whose_upstream_is_gone_is_removed_though_local_main_is_behind() {
    let dir = repo();
    merged_elsewhere(&dir, "feat/old");
    git(&dir, &["push", "-q", "origin", "--delete", "feat/old"]);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(removed(&steps, "feat/old"), "{steps:?}");
    assert!(!has_local(&dir, "feat/old"));
}

#[test]
fn a_branch_whose_worktree_folder_is_gone_is_kept_and_does_not_stop_the_rest() {
    let dir = repo();
    let lost = merged_elsewhere(&dir, "feat/lost");
    std::fs::remove_dir_all(&lost).unwrap();
    let fine = merged_elsewhere(&dir, "feat/fine");

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(has_local(&dir, "feat/lost"));
    assert!(
        steps
            .iter()
            .any(|s| matches!(s, Step::Kept { branch, .. } if branch == "feat/lost")),
        "{steps:?}"
    );
    assert!(removed(&steps, "feat/fine"), "{steps:?}");
    assert!(!fine.exists());
}

/// A process whose working directory is `dir`, killed when dropped.
struct Busy(std::process::Child);

impl Busy {
    fn in_dir(dir: &Path) -> Self {
        Busy(
            Command::new("sleep")
                .arg("60")
                .current_dir(dir)
                .spawn()
                .expect("sleep runs"),
        )
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn kept_because(steps: &[Step], name: &str, why: &str) -> bool {
    steps.iter().any(
        |s| matches!(s, Step::Kept { branch, reason } if branch == name && reason.contains(why)),
    )
}

#[test]
fn a_merged_worktree_a_running_process_uses_is_kept() {
    // Seen on 2026-12-24: `pr merge` cleaned actcorpus `.worktrees/lots`, merged long before,
    // under three `chaine` workers that ran its binary and read its files.
    let dir = repo();
    let wt = merged_with_worktree(&dir, "feat/busy");
    let _busy = Busy::in_dir(&wt);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(wt.exists(), "worktree removed under a running process");
    assert!(has_local(&dir, "feat/busy"));
    assert!(
        kept_because(&steps, "feat/busy", "a running process uses it"),
        "{steps:?}"
    );
}

#[test]
fn a_detached_worktree_a_running_process_uses_is_kept() {
    let dir = repo();
    let wt = detached_at(&dir, "busy", "main");
    let _busy = Busy::in_dir(&wt);

    let steps = clean(&ProcessRunner, &dir, "main", true).unwrap();

    assert!(wt.exists(), "worktree removed under a running process");
    // git may print the folder through a resolved symlink (/private/var on macOS).
    assert!(
        steps.iter().any(|s| matches!(s, Step::Kept { branch, reason }
            if branch.ends_with(".worktrees/busy") && reason.contains("a running process uses it"))),
        "{steps:?}"
    );
}
