//! `actautoma ship` from a linked worktree, on real repositories: after the merge the branch,
//! the worktree and the `origin` copy are gone.

use actautoma::cli::dispatch;
use actautoma::forge::{Error, Forge, Mergeable, NewPullRequest, NewRepo, PullRequest, Repo};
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
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A forge whose merge is a real merge into the bare origin, branch deleted as `gh` does.
struct Local {
    origin: PathBuf,
    branch: String,
}

impl Forge for Local {
    fn view_pr(&self, _: Option<u64>) -> Result<PullRequest, Error> {
        Ok(PullRequest {
            number: 1,
            title: "t".into(),
            head: self.branch.clone(),
            base: "main".into(),
            author: "me".into(),
            mergeable: Mergeable::Mergeable,
            review: String::new(),
            merge_state: "CLEAN".into(),
        })
    }
    fn create_pr(&self, _: &NewPullRequest) -> Result<String, Error> {
        Ok("local://pr/1".into())
    }
    fn merge_pr(&self, _: u64) -> Result<(), Error> {
        let tmp = self.origin.with_file_name("merger");
        git(
            self.origin.parent().unwrap(),
            &["clone", "-q", self.origin.to_str().unwrap(), "merger"],
        );
        git(
            &tmp,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "merge",
                &format!("origin/{}", self.branch),
            ],
        );
        git(&tmp, &["push", "-q", "origin", "main"]);
        git(&tmp, &["push", "-q", "origin", "--delete", &self.branch]);
        Ok(())
    }
    fn view_repo(&self) -> Result<Repo, Error> {
        Ok(Repo {
            slug: "me/demo".into(),
            default_branch: "main".into(),
        })
    }
    fn set_default_branch(&self, _: &str, _: &str) -> Result<(), Error> {
        Ok(())
    }
    fn create_repo(&self, _: &NewRepo) -> Result<(), Error> {
        Ok(())
    }
    fn available(&self) -> Result<(), Error> {
        Ok(())
    }
}

#[test]
fn a_ship_from_a_linked_worktree_removes_the_branch_and_the_worktree() {
    let root = std::env::temp_dir().join(format!(
        "actautoma-ship-cli-{}-{}",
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
    let wt = work.join(".worktrees/feat-x");
    git(
        &work,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/x",
            wt.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(wt.join("b.txt"), "x\n").unwrap();
    git(&wt, &["add", "b.txt"]);
    git(&wt, &["commit", "-q", "-m", "work"]);

    let forge = Local {
        origin: origin.clone(),
        branch: "feat/x".into(),
    };
    let args: Vec<String> = ["ship", "--gate", "true", "--ci-wait", "0"]
        .map(String::from)
        .to_vec();
    let mut out = Vec::new();
    dispatch(&args, &wt, &|_| None, &forge, &ProcessRunner, &mut out).unwrap();

    let out = String::from_utf8(out).unwrap();
    assert!(out.starts_with("merged #1"), "{out}");
    assert!(out.contains("removed feat/x "), "{out}");
    assert!(!wt.exists(), "worktree still there");
    assert!(git(&work, &["branch", "--list", "feat/x"]).is_empty());
    assert!(git(&work, &["ls-remote", "--heads", "origin", "feat/x"]).is_empty());
}

#[test]
fn a_ship_from_the_primary_checkout_returns_it_to_main_and_removes_the_branch() {
    let root = std::env::temp_dir().join(format!(
        "actautoma-ship-primary-{}-{}",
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
    git(&work, &["switch", "-q", "-c", "feat/x"]);
    std::fs::write(work.join("b.txt"), "x\n").unwrap();
    git(&work, &["add", "b.txt"]);
    git(&work, &["commit", "-q", "-m", "work"]);

    let forge = Local {
        origin: origin.clone(),
        branch: "feat/x".into(),
    };
    let args: Vec<String> = ["ship", "--gate", "true", "--ci-wait", "0"]
        .map(String::from)
        .to_vec();
    let mut out = Vec::new();
    dispatch(&args, &work, &|_| None, &forge, &ProcessRunner, &mut out).unwrap();

    let out = String::from_utf8(out).unwrap();
    assert!(out.starts_with("merged #1"), "{out}");
    assert_eq!(
        git(&work, &["branch", "--show-current"]).trim(),
        "main",
        "{out}"
    );
    assert!(
        work.join("b.txt").exists(),
        "main not fast-forwarded: {out}"
    );
    assert!(out.contains("removed feat/x "), "{out}");
    assert!(git(&work, &["branch", "--list", "feat/x"]).is_empty());
}
