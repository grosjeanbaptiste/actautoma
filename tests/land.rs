//! `actautoma land`: commit, catch up (every conflict settled), gate, push, pull request, merge,
//! pull. Real git against a bare origin; only the hosting platform is faked.

use actautoma::forge::{
    Error, Forge, Mergeable, NewPullRequest, NewRepo, PullRequest, Repo, Runner,
};
use actautoma::land::{land, Options};
use actautoma::process::ProcessRunner;
use actautoma::ship::{Options as ShipOptions, Outcome};
use std::cell::RefCell;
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

fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
}

fn commit(dir: &Path, file: &str, text: &str) {
    write(dir, file, text);
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

struct World {
    work: PathBuf,
    peer: PathBuf,
    origin: PathBuf,
}

/// A bare origin with `main`, a working clone on `feat/x` and a peer clone.
fn world() -> World {
    let root = std::env::temp_dir().join(format!(
        "actautoma-land-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    let origin = root.join("origin.git");
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "t"]);
    git(&work, &["config", "user.email", "t@t"]);
    git(
        &work,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    commit(&work, "a.txt", "one\ntwo\nthree\n");
    git(&work, &["push", "-q", "-u", "origin", "main"]);
    git(&root, &["clone", "-q", origin.to_str().unwrap(), "peer"]);
    let peer = root.join("peer");
    git(&peer, &["config", "user.name", "t"]);
    git(&peer, &["config", "user.email", "t@t"]);
    git(&work, &["switch", "-q", "-c", "feat/x"]);
    World { work, peer, origin }
}

fn peer_ships(w: &World, file: &str, text: &str) {
    commit(&w.peer, file, text);
    git(&w.peer, &["push", "-q", "origin", "main"]);
}

/// The platform: a merge fast-forwards `main` on the bare origin to the pushed branch.
struct Hub {
    origin: PathBuf,
    merged: RefCell<Vec<u64>>,
    /// Like `gh pr merge --delete-branch` run in this checkout: it also switches it to `main`
    /// and deletes the local branch.
    local: Option<PathBuf>,
}

impl Forge for Hub {
    fn view_pr(&self, _: Option<u64>) -> Result<PullRequest, Error> {
        Ok(PullRequest {
            number: 7,
            title: "t".into(),
            head: "feat/x".into(),
            base: "main".into(),
            author: "me".into(),
            mergeable: Mergeable::Mergeable,
            review: String::new(),
            merge_state: "CLEAN".into(),
        })
    }
    fn create_pr(&self, _: &NewPullRequest) -> Result<String, Error> {
        Ok("https://example.test/o/r/pull/7".into())
    }
    fn merge_pr(&self, number: u64) -> Result<(), Error> {
        let tip = git(&self.origin, &["rev-parse", "refs/heads/feat/x"]);
        git(&self.origin, &["update-ref", "refs/heads/main", &tip]);
        self.merged.borrow_mut().push(number);
        if let Some(work) = &self.local {
            git(work, &["switch", "-q", "main"]);
            git(work, &["branch", "-D", "feat/x"]);
        }
        Ok(())
    }
    fn view_repo(&self) -> Result<Repo, Error> {
        Ok(Repo {
            slug: "me/actindexer".into(),
            default_branch: "main".into(),
        })
    }
    fn set_default_branch(&self, _: &str, _: &str) -> Result<(), Error> {
        Err(Error::Unsupported("x".into()))
    }
    fn create_repo(&self, _: &NewRepo) -> Result<(), Error> {
        Err(Error::Unsupported("x".into()))
    }
    fn available(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn hub(w: &World) -> Hub {
    Hub {
        origin: w.origin.clone(),
        merged: RefCell::default(),
        local: None,
    }
}

fn options(paths: &[&str], gate: &str) -> Options {
    Options {
        message: "feat: add b".into(),
        paths: paths.iter().map(|p| p.to_string()).collect(),
        trailer: None,
        base: "main".into(),
        ship: ShipOptions {
            gate: Some(vec!["sh".into(), "-c".into(), gate.into()]),
            merge: true,
            body: None,
            settle: std::time::Duration::ZERO,
            ci_wait: std::time::Duration::ZERO,
        },
    }
}

/// Real git, but `actinstall` is only recorded: a test must never reinstall this machine's binaries.
struct Tools {
    installs: RefCell<Vec<PathBuf>>,
}

impl Runner for Tools {
    fn run(&self, program: &str, args: &[&str], dir: Option<&Path>) -> Result<String, Error> {
        if program == "actinstall" {
            // `--repo` keeps the update to this repository: a bare `update` also runs brew upgrade.
            let dir = dir.unwrap();
            assert_eq!(args, ["update", "--repo", dir.to_str().unwrap()]);
            self.installs.borrow_mut().push(dir.to_path_buf());
            return Ok(String::new());
        }
        ProcessRunner.run(program, args, dir)
    }
}

fn go_with(w: &World, options: &Options, tools: &Tools) -> Result<Outcome, Error> {
    land(&hub(w), tools, &w.work, options)
}

fn go(w: &World, options: &Options) -> Result<Outcome, Error> {
    go_with(
        w,
        options,
        &Tools {
            installs: RefCell::default(),
        },
    )
}

#[test]
fn the_binaries_are_reinstalled_from_the_checkout_after_the_merge_pulled_it() {
    let w = world();
    write(&w.work, "b.txt", "b\n");
    let tools = Tools {
        installs: RefCell::default(),
    };
    let out = go_with(&w, &options(&["b.txt"], "true"), &tools).unwrap();
    assert!(matches!(out, Outcome::Merged { .. }), "{out:?}");
    assert_eq!(
        tools.installs.borrow().as_slice(),
        std::slice::from_ref(&w.work)
    );
}

#[test]
fn an_uncommitted_file_is_committed_pushed_merged_and_pulled() {
    let w = world();
    write(&w.work, "b.txt", "b\n");
    let out = go(&w, &options(&["b.txt"], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { number: 7, .. }), "{out:?}");
    assert_eq!(git(&w.work, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert_eq!(
        git(&w.work, &["rev-parse", "HEAD"]),
        git(&w.origin, &["rev-parse", "refs/heads/main"])
    );
    assert!(w.work.join("b.txt").exists());
    assert_eq!(git(&w.work, &["branch", "--list", "feat/x"]), "");
}

#[test]
fn work_already_committed_needs_no_path() {
    let w = world();
    commit(&w.work, "b.txt", "b\n");
    let out = go(&w, &options(&[], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { .. }), "{out:?}");
}

#[test]
fn paths_with_nothing_left_to_commit_do_not_stop_the_landing() {
    let w = world();
    commit(&w.work, "b.txt", "b\n");
    let out = go(&w, &options(&["b.txt"], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { .. }), "{out:?}");
}

#[test]
fn a_conflict_with_main_is_settled_by_itself_and_lands() {
    let w = world();
    commit(&w.work, "a.txt", "one\ntwo\nMINE\nthree\n");
    peer_ships(&w, "a.txt", "one\ntwo\nPEER\nthree\n");
    let out = go(&w, &options(&[], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { .. }), "{out:?}");
    let text = std::fs::read_to_string(w.work.join("a.txt")).unwrap();
    assert!(text.contains("MINE") && text.contains("PEER"), "{text}");
    assert!(!text.contains("<<<<<<<"), "{text}");
    assert_eq!(
        git(&w.work, &["rev-parse", "HEAD"]),
        git(&w.origin, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn a_gate_that_fails_after_the_settlement_stops_before_the_push() {
    let w = world();
    commit(&w.work, "a.txt", "one\ntwo\nMINE\nthree\n");
    let before = git(&w.work, &["rev-parse", "HEAD"]);
    peer_ships(&w, "a.txt", "one\ntwo\nPEER\nthree\n");
    let main = git(&w.origin, &["rev-parse", "refs/heads/main"]);
    let err = go(&w, &options(&[], "exit 3")).unwrap_err().to_string();
    assert!(err.contains("gate"), "{err}");
    assert_eq!(git(&w.work, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&w.origin, &["rev-parse", "refs/heads/main"]), main);
}

#[test]
fn landing_from_the_base_branch_is_refused_and_touches_nothing() {
    let w = world();
    git(&w.work, &["switch", "-q", "main"]);
    let main = git(&w.work, &["rev-parse", "HEAD"]);
    peer_ships(&w, "p.txt", "p\n");
    let err = go(&w, &options(&[], "true")).unwrap_err().to_string();
    assert!(err.contains("main"), "{err}");
    assert_eq!(git(&w.work, &["rev-parse", "HEAD"]), main);
}

#[test]
fn a_held_pull_request_leaves_the_branch_checked_out() {
    let w = world();
    commit(&w.work, "b.txt", "b\n");
    let mut o = options(&[], "true");
    o.ship.merge = false;
    let out = go(&w, &o).unwrap();
    assert!(matches!(out, Outcome::Held { .. }), "{out:?}");
    assert_eq!(
        git(&w.work, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feat/x"
    );
}

#[test]
fn a_branch_pushed_before_catching_up_is_pushed_again_over_its_old_tip() {
    let w = world();
    commit(&w.work, "b.txt", "b\n");
    git(&w.work, &["push", "-q", "-u", "origin", "feat/x"]);
    peer_ships(&w, "c.txt", "c\n");
    let out = go(&w, &options(&[], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { .. }), "{out:?}");
    assert!(w.work.join("b.txt").exists() && w.work.join("c.txt").exists());
}

#[test]
fn a_branch_someone_else_pushed_to_is_not_overwritten() {
    let w = world();
    commit(&w.work, "b.txt", "b\n");
    git(&w.work, &["push", "-q", "-u", "origin", "feat/x"]);
    git(&w.peer, &["fetch", "-q", "origin", "feat/x:feat/x"]);
    git(&w.peer, &["switch", "-q", "feat/x"]);
    commit(&w.peer, "d.txt", "d\n");
    git(&w.peer, &["push", "-q", "origin", "feat/x"]);
    let theirs = git(&w.origin, &["rev-parse", "refs/heads/feat/x"]);
    git(&w.peer, &["switch", "-q", "main"]);
    peer_ships(&w, "c.txt", "c\n");
    assert!(go(&w, &options(&[], "true")).is_err());
    assert_eq!(git(&w.origin, &["rev-parse", "refs/heads/feat/x"]), theirs);
}

#[test]
fn a_branch_the_platform_tool_already_deleted_is_not_a_stale_landing() {
    let w = world();
    write(&w.work, "b.txt", "b\n");
    let gh = Hub {
        local: Some(w.work.clone()),
        ..hub(&w)
    };
    let tools = Tools {
        installs: RefCell::default(),
    };
    let out = land(&gh, &tools, &w.work, &options(&["b.txt"], "true")).unwrap();
    assert!(matches!(out, Outcome::Merged { number: 7, .. }), "{out:?}");
    assert_eq!(git(&w.work, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
}
