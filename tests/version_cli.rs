//! `actautoma version`: moves the version a manifest declares by the
//! Conventional Commits made since that version was set, on real repositories.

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

fn repo() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "actautoma-version-cli-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    dir
}

/// Commits `file` with `text` (or an empty commit when `None`) under `message`.
fn commit(dir: &Path, message: &str, file: Option<(&str, &str)>) {
    match file {
        Some((path, text)) => {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            git(dir, &["add", "-A"]);
            git(dir, &["commit", "-q", "-m", message]);
        }
        None => {
            git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
        }
    }
}

fn pubspec(version: &str) -> String {
    format!("name: app\nversion: {version}\n")
}

fn version(cwd: &Path, args: &[&str]) -> (Result<(), actautoma::forge::Error>, String) {
    let mut all = vec!["version".to_string()];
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

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

#[test]
fn a_feature_since_the_version_was_set_moves_the_minor_part() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0+7"))),
    );
    commit(&dir, "feat: maps", None);
    commit(&dir, "fix: crash", None);

    let (result, out) = version(&dir, &[]);

    result.unwrap();
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.1.0+7"));
    assert_eq!(out, "pubspec.yaml: 1.0.0 -> 1.1.0\n");
}

#[test]
fn commits_before_the_version_was_set_do_not_count() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0"))),
    );
    commit(&dir, "feat!: old break", None);
    commit(
        &dir,
        "chore: release",
        Some(("pubspec.yaml", &pubspec("2.0.0"))),
    );
    commit(&dir, "fix: crash", None);

    let (result, _) = version(&dir, &[]);

    result.unwrap();
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("2.0.1"));
}

// A build number changes on every upload: the version name it carries was
// set earlier, and the commits since then are the release's.
#[test]
fn a_new_build_number_does_not_reset_the_release() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0+1"))),
    );
    commit(&dir, "feat: maps", None);
    commit(
        &dir,
        "chore: build 2",
        Some(("pubspec.yaml", &pubspec("1.0.0+2"))),
    );
    commit(&dir, "fix: crash", None);

    let (result, _) = version(&dir, &[]);

    result.unwrap();
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.1.0+2"));
}

#[test]
fn nothing_a_user_sees_leaves_the_version() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0"))),
    );
    commit(&dir, "docs: readme", None);

    let (result, out) = version(&dir, &[]);

    result.unwrap();
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.0.0"));
    assert_eq!(
        out,
        "pubspec.yaml: 1.0.0, no feature, fix or breaking change since it was set\n"
    );
}

// The version moves from the committed one: a second run before the commit
// writes the same version, not one more step.
#[test]
fn running_twice_moves_once() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0"))),
    );
    commit(&dir, "feat: maps", None);

    version(&dir, &[]).0.unwrap();
    version(&dir, &[]).0.unwrap();

    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.1.0"));
}

#[test]
fn a_dry_run_says_the_next_version_and_writes_nothing() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0"))),
    );
    commit(&dir, "fix: crash", None);

    let (result, out) = version(&dir, &["--dry-run"]);

    result.unwrap();
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.0.0"));
    assert_eq!(
        out,
        "pubspec.yaml: 1.0.0 -> 1.0.1 (dry run: nothing written)\n"
    );
}

#[test]
fn a_named_manifest_in_a_folder_is_moved() {
    let dir = repo();
    let cargo = |v: &str| format!("[package]\nname = \"a\"\nversion = \"{v}\"\n");
    commit(
        &dir,
        "chore: start",
        Some(("crates/a/Cargo.toml", &cargo("0.3.1"))),
    );
    commit(&dir, "feat!: new api", None);

    let (result, out) = version(&dir, &["--file", "crates/a/Cargo.toml"]);

    result.unwrap();
    assert_eq!(read(&dir, "crates/a/Cargo.toml"), cargo("0.4.0"));
    assert_eq!(out, "crates/a/Cargo.toml: 0.3.1 -> 0.4.0\n");
}

#[test]
fn without_a_named_manifest_the_cargo_one_is_found() {
    let dir = repo();
    let cargo = "[package]\nname = \"a\"\nversion = \"1.0.0\"\n";
    commit(&dir, "chore: start", Some(("Cargo.toml", cargo)));
    commit(&dir, "fix: crash", None);

    version(&dir, &[]).0.unwrap();

    assert!(read(&dir, "Cargo.toml").contains("version = \"1.0.1\""));
}

#[test]
fn a_manifest_of_an_unknown_kind_is_refused() {
    let dir = repo();
    commit(&dir, "chore: start", Some(("package.json", "{}")));

    let (result, _) = version(&dir, &["--file", "package.json"]);

    assert!(format!("{result:?}").contains("usage: actautoma version"));
}

#[test]
fn a_folder_without_a_manifest_is_refused() {
    let dir = repo();
    commit(&dir, "chore: start", Some(("a.txt", "x")));

    let (result, _) = version(&dir, &[]);

    assert!(format!("{result:?}").contains("no pubspec.yaml or Cargo.toml"));
}

#[test]
fn a_version_of_another_shape_is_refused() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0-beta.1"))),
    );
    commit(&dir, "fix: crash", None);

    let (result, _) = version(&dir, &[]);

    assert!(format!("{result:?}").contains("1.0.0-beta.1"));
    assert_eq!(read(&dir, "pubspec.yaml"), pubspec("1.0.0-beta.1"));
}

#[test]
fn an_unknown_option_prints_the_usage() {
    let dir = repo();
    commit(
        &dir,
        "chore: start",
        Some(("pubspec.yaml", &pubspec("1.0.0"))),
    );

    let (result, _) = version(&dir, &["--force"]);

    assert!(format!("{result:?}").contains("usage: actautoma version"));
}
