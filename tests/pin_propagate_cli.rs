//! `actautoma pin-propagate DEP [--rev REV] [--root DIR] [--gate CMD] [--dry-run]`.

use actautoma::cli::dispatch;
use actautoma::forge::{Error, Runner};
use actautoma::gh::Gh;
use actautoma::process::ProcessRunner;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);
const OLD: &str = "1111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222";

/// Records every command; `answers` are the replies in order, then success with no output.
struct Tools {
    ran: RefCell<Vec<(String, Option<PathBuf>)>>,
    answers: RefCell<Vec<Result<String, Error>>>,
}

impl Runner for Tools {
    fn run(&self, program: &str, args: &[&str], dir: Option<&Path>) -> Result<String, Error> {
        self.ran.borrow_mut().push((
            format!("{program} {}", args.join(" ")),
            dir.map(Path::to_path_buf),
        ));
        let mut answers = self.answers.borrow_mut();
        if answers.is_empty() {
            Ok(String::new())
        } else {
            answers.remove(0)
        }
    }
}

fn tools(answers: Vec<Result<String, Error>>) -> Tools {
    Tools {
        ran: RefCell::default(),
        answers: RefCell::new(answers),
    }
}

fn root() -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("actautoma-pin-cli-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&p); // a leftover of an earlier run: start empty
    fs::create_dir_all(&p).unwrap();
    p
}

fn repo(root: &Path, folder: &str, rev: &str) {
    let dir = root.join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{folder}\"\nversion = \"0.1.0\"\n\n[dependencies]\nactit = {{ git = \"https://github.com/o/actit\", rev = \"{rev}\" }}\n"),
    )
    .unwrap();
}

fn run(root: &Path, args: &[&str], tools: &Tools) -> (Result<(), Error>, String) {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let mut out = Vec::new();
    let result = dispatch(
        &args,
        root,
        &|_| None,
        &Gh::new(ProcessRunner),
        tools,
        &mut out,
    );
    (result, String::from_utf8(out).unwrap())
}

#[test]
fn a_dry_run_names_each_consumer_and_runs_nothing() {
    let root = root();
    repo(&root, "actrepo", OLD);
    repo(&root, "actinstall", NEW);
    let t = tools(vec![]);
    let (result, out) = run(
        &root,
        &[
            "pin-propagate",
            "actit",
            "--rev",
            NEW,
            "--root",
            root.to_str().unwrap(),
            "--dry-run",
        ],
        &t,
    );
    result.unwrap();
    assert!(out.contains("actrepo: planned"), "{out}");
    assert!(out.contains("actinstall: up to date"), "{out}");
    assert!(t.ran.borrow().is_empty());
}

#[test]
fn without_a_rev_the_tip_of_the_dependency_origin_main_is_used() {
    let root = root();
    repo(&root, "actrepo", OLD);
    let t = tools(vec![Ok(String::new()), Ok(format!("{NEW}\n"))]);
    let (result, out) = run(
        &root,
        &[
            "pin-propagate",
            "actit",
            "--root",
            root.to_str().unwrap(),
            "--dry-run",
        ],
        &t,
    );
    result.unwrap();
    let ran = t.ran.borrow();
    let dep_dir = Some(root.join("actit"));
    assert_eq!(ran[0], ("git fetch origin".to_string(), dep_dir.clone()));
    assert_eq!(ran[1], ("git rev-parse origin/main".to_string(), dep_dir));
    assert!(out.contains("actrepo: planned"), "{out}");
}

#[test]
fn a_failed_step_is_reported_and_the_exit_is_an_error() {
    let root = root();
    repo(&root, "actrepo", OLD);
    let t = tools(vec![Err(Error::Run("no network".into()))]);
    let (result, out) = run(
        &root,
        &[
            "pin-propagate",
            "actit",
            "--rev",
            NEW,
            "--root",
            root.to_str().unwrap(),
        ],
        &t,
    );
    assert!(out.contains("actrepo: failed at fetch: "), "{out}");
    assert!(out.contains("no network"), "{out}");
    assert!(matches!(result, Err(Error::Run(m)) if m.contains("pin-propagate")));
}

#[test]
fn a_missing_dependency_or_an_unknown_option_prints_the_usage() {
    let root = root();
    for args in [
        vec!["pin-propagate"],
        vec!["pin-propagate", "actit", "--zap"],
        vec!["pin-propagate", "actit", "--rev"],
    ] {
        let (result, _) = run(&root, &args, &tools(vec![]));
        assert!(
            matches!(result, Err(Error::Run(m)) if m.contains("usage: actautoma pin-propagate")),
            "{args:?}"
        );
    }
}

#[test]
fn a_gate_is_accepted_and_an_empty_gate_is_refused() {
    let root = root();
    repo(&root, "actrepo", OLD);
    let r = root.to_str().unwrap();
    let base = [
        "pin-propagate",
        "actit",
        "--rev",
        NEW,
        "--root",
        r,
        "--dry-run",
    ];
    let with = |gate: &'static str| [&base[..], &["--gate", gate]].concat();
    let (result, out) = run(&root, &with("cargo test"), &tools(vec![]));
    result.unwrap();
    assert!(out.contains("actrepo: planned"), "{out}");
    let (result, _) = run(&root, &with("  "), &tools(vec![]));
    assert!(matches!(result, Err(Error::Run(m)) if m.contains("usage: actautoma pin-propagate")));
}

#[test]
fn a_borrowed_runner_runs_the_commands_of_the_runner_it_borrows() {
    let t = tools(vec![Ok("out".to_string())]);
    let borrowed = &t;
    let got = <&Tools as Runner>::run(&borrowed, "git", &["status"], None).unwrap();
    assert_eq!(got, "out");
    assert_eq!(t.ran.borrow()[0].0, "git status");
}

#[test]
fn a_merge_request_is_accepted_and_a_dry_run_still_touches_nothing() {
    let root = root();
    repo(&root, "actrepo", OLD);
    let t = tools(vec![]);
    let (result, out) = run(
        &root,
        &[
            "pin-propagate",
            "actit",
            "--rev",
            NEW,
            "--root",
            root.to_str().unwrap(),
            "--dry-run",
            "--merge",
        ],
        &t,
    );
    result.unwrap();
    assert!(out.contains("actrepo: planned"), "{out}");
    assert!(t.ran.borrow().is_empty());
}

#[test]
fn the_usage_names_the_merge_option() {
    assert!(actautoma::pin_propagate::USAGE.contains("[--merge]"));
}

#[test]
fn each_outcome_has_its_own_report_line() {
    use actautoma::pin_propagate::{line, Outcome};
    let url = || "https://example.test/pull/7".to_string();
    let cases = [
        (Outcome::UpToDate, "x: up to date"),
        (Outcome::Planned, "x: planned"),
        (
            Outcome::Opened { url: url() },
            "x: opened https://example.test/pull/7",
        ),
        (
            Outcome::Merged { url: url() },
            "x: merged https://example.test/pull/7",
        ),
        (
            Outcome::Held {
                url: url(),
                reason: "no gate".into(),
            },
            "x: held https://example.test/pull/7: no gate",
        ),
        (Outcome::Blocked { on: "mid".into() }, "x: blocked on mid"),
        (
            Outcome::Failed {
                step: "fetch".into(),
                output: "boom".into(),
            },
            "x: failed at fetch: boom",
        ),
    ];
    for (outcome, expected) in cases {
        assert_eq!(line(&("x".to_string(), outcome)), expected);
    }
}

#[test]
fn a_ci_wait_in_seconds_is_accepted_and_a_bad_one_is_refused() {
    let root = root();
    repo(&root, "actrepo", OLD);
    let r = root.to_str().unwrap();
    let base = [
        "pin-propagate",
        "actit",
        "--rev",
        NEW,
        "--root",
        r,
        "--dry-run",
    ];
    let with = |secs: &'static str| [&base[..], &["--ci-wait", secs]].concat();
    for good in ["0", "900"] {
        let (result, out) = run(&root, &with(good), &tools(vec![]));
        result.unwrap();
        assert!(out.contains("actrepo: planned"), "{good}: {out}");
    }
    for bad in ["", "-1", "ten", "1.5"] {
        let (result, _) = run(&root, &with(bad), &tools(vec![]));
        assert!(
            matches!(result, Err(Error::Run(m)) if m.contains("usage: actautoma pin-propagate")),
            "{bad:?}"
        );
    }
    let (result, _) = run(&root, &[&base[..], &["--ci-wait"]].concat(), &tools(vec![]));
    assert!(matches!(result, Err(Error::Run(m)) if m.contains("usage: actautoma pin-propagate")));
}

#[test]
fn the_usage_names_the_ci_wait_option() {
    assert!(actautoma::pin_propagate::USAGE.contains("[--ci-wait SECONDS]"));
}

#[test]
fn a_merged_consumer_with_a_stale_checkout_says_so_in_its_line() {
    use actautoma::pin_propagate::{line, Outcome};
    let got = line(&(
        "x".to_string(),
        Outcome::MergedStale {
            url: "https://example.test/pull/7".into(),
            why: "on feat/a, not main".into(),
        },
    ));
    assert_eq!(
        got,
        "x: merged https://example.test/pull/7; local checkout not advanced: on feat/a, not main"
    );
}

/// A consumer that pins `actit` by tag.
fn tagged_repo(root: &Path, folder: &str, tag: &str) {
    let dir = root.join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{folder}\"\nversion = \"0.1.0\"\n\n[dependencies]\nactit = {{ git = \"https://github.com/o/actit\", tag = \"{tag}\" }}\n"),
    )
    .unwrap();
}

fn dry(root: &Path, rev: &str, t: &Tools) -> (Result<(), Error>, String) {
    let root_s = root.to_str().unwrap().to_owned();
    run(
        root,
        &[
            "pin-propagate",
            "actit",
            "--rev",
            rev,
            "--root",
            &root_s,
            "--dry-run",
        ],
        t,
    )
}

#[test]
fn a_tag_is_resolved_to_its_commit_for_the_consumers_pinned_by_commit() {
    let root = root();
    repo(&root, "actrepo", OLD);
    tagged_repo(&root, "actinstall", "v0.4.0");
    let t = tools(vec![Ok(String::new()), Ok(format!("{NEW}\n"))]);
    let (result, out) = dry(&root, "v0.7.0", &t);
    result.unwrap();
    let ran = t.ran.borrow();
    let dep_dir = Some(root.join("actit"));
    assert_eq!(ran[0], ("git fetch origin".to_string(), dep_dir.clone()));
    assert_eq!(
        ran[1],
        ("git rev-parse v0.7.0^{commit}".to_string(), dep_dir)
    );
    assert!(out.contains("actrepo: planned"), "{out}");
    assert!(out.contains("actinstall: planned"), "{out}");
}

#[test]
fn a_commit_is_given_its_newest_tag_for_the_consumers_pinned_by_tag() {
    let root = root();
    repo(&root, "actrepo", OLD);
    tagged_repo(&root, "actinstall", "v0.7.0");
    let t = tools(vec![Ok(String::new()), Ok("v0.7.0\nv0.6.9\n".into())]);
    let (result, out) = dry(&root, NEW, &t);
    result.unwrap();
    let ran = t.ran.borrow();
    let dep_dir = Some(root.join("actit"));
    assert_eq!(ran[0], ("git fetch origin".to_string(), dep_dir.clone()));
    assert_eq!(
        ran[1],
        (
            format!("git tag --points-at {NEW} --sort=-v:refname"),
            dep_dir
        )
    );
    assert!(out.contains("actrepo: planned"), "{out}");
    assert!(out.contains("actinstall: up to date"), "{out}");
}

#[test]
fn a_tag_pinned_consumer_and_a_commit_with_no_tag_fail_before_anything_runs() {
    let root = root();
    tagged_repo(&root, "actinstall", "v0.4.0");
    let t = tools(vec![Ok(String::new()), Ok(String::new())]);
    let (result, out) = dry(&root, NEW, &t);
    let e = result.unwrap_err().to_string();
    assert!(
        e.contains("actinstall") && e.contains("pinned by tag"),
        "{e}"
    );
    assert!(out.is_empty(), "{out}");
}
