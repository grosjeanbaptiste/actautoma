//! `actautoma rename-repo OWNER/OLD NEW [options]` as a library entry point, so another tool
//! (`repo`) can run it in-process; the `actautoma` binary only wraps it.

use crate::family;
use crate::forge::{Error, Forge, Runner};
use crate::registry::Registry;
use crate::rename::{check, execute, Outcome, Plan};
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: actautoma rename-repo OWNER/OLD NEW [--dir OLD_DIR] [--root DIR]... \
[--children DIR]... [--registry FILE] [--bin-dir DIR] [--into DIR] [--local-only] [--dry-run]";

const FAMILY_USAGE: &str = "usage: actautoma rename-family OLD NEW [--dir DIR]";

fn fail(message: &str) -> Error {
    Error::Run(message.to_string())
}

fn say(out: &mut dyn Write, line: &str) -> Result<(), Error> {
    writeln!(out, "{line}").map_err(|e| fail(&format!("cannot write the answer: {e}")))
}

fn parse(
    args: &[String],
    cwd: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(Plan, bool), Error> {
    let [cmd, slug, new, rest @ ..] = args else {
        return Err(fail(USAGE));
    };
    let (owner, old) = slug.split_once('/').ok_or_else(|| fail(USAGE))?;
    if cmd != "rename-repo" {
        return Err(fail(USAGE));
    }
    let home = env("HOME").ok_or_else(|| fail("HOME is not set"))?;
    let mut plan = Plan {
        owner: owner.into(),
        old: old.into(),
        new: new.clone(),
        old_dir: cwd.to_path_buf(),
        bin_dir: env("CARGO_HOME")
            .map_or_else(|| PathBuf::from(&home).join(".cargo"), PathBuf::from)
            .join("bin"),
        home: PathBuf::from(home),
        roots: vec![],
        children: vec![],
        on_platform: true,
        registry: None,
        into: None,
    };
    let (mut dry, mut it) = (false, rest.iter());
    while let Some(flag) = it.next() {
        let mut value = || it.next().map(PathBuf::from).ok_or_else(|| fail(USAGE));
        match flag.as_str() {
            "--dir" => plan.old_dir = value()?,
            "--root" => plan.roots.push(value()?),
            "--bin-dir" => plan.bin_dir = value()?,
            "--registry" => plan.registry = Some(value()?),
            "--children" => plan.children.push(value()?),
            "--into" => plan.into = Some(value()?),
            "--local-only" => plan.on_platform = false,
            "--dry-run" => dry = true,
            other => return Err(fail(&format!("unknown option {other}\n{USAGE}"))),
        }
    }
    Ok((plan, dry))
}

fn registry_line(found: &Registry) -> String {
    match found {
        Registry::Missing => "registry: no file, nothing renamed".into(),
        Registry::Unlisted => "registry: no entry at the moved folder, nothing renamed".into(),
        Registry::Renamed(n) => format!("registry: {n} entry renamed"),
    }
}

fn report(plan: &Plan, outcome: &Outcome, out: &mut dyn Write) -> Result<(), Error> {
    let moved = format!(
        "moved {} -> {}",
        plan.old_dir.display(),
        plan.new_dir().display()
    );
    say(out, &moved)?;
    for (root, r) in &outcome.reports {
        let (c, n, l) = (r.changed.len(), r.not_text.len(), r.links.len());
        say(
            out,
            &format!("{}: {c} rewritten, {n} not text, {l} links", root.display()),
        )?;
    }
    if let Some(bin) = &outcome.binary {
        let line = format!(
            "renamed binary {} (run `cargo install --path` to refresh cargo's record)",
            bin.display()
        );
        say(out, &line)?;
    }
    if !outcome.family.is_empty() {
        say(
            out,
            &format!("renamed family {}", outcome.family.join(", ")),
        )?;
    }
    if let Some(found) = &outcome.registry {
        say(out, &registry_line(found))?;
    }
    for path in &outcome.moved {
        say(out, &format!("renamed {}", path.display()))?;
    }
    Ok(())
}

/// `actautoma rename-family OLD NEW [--dir DIR]`: the family pass alone, for a repository
/// whose folder already carries the new name.
fn rename_family(args: &[String], cwd: &Path, out: &mut dyn Write) -> Result<(), Error> {
    let [_, old, new, rest @ ..] = args else {
        return Err(fail(FAMILY_USAGE));
    };
    let dir = match rest {
        [] => cwd.to_path_buf(),
        [flag, dir] if flag == "--dir" => PathBuf::from(dir),
        _ => return Err(fail(FAMILY_USAGE)),
    };
    let mut names = family::names(&dir, old)?;
    if names.is_empty() {
        names.push(old.clone()); // asked by name: rewrite the leftovers of an earlier pass
    }
    let done = family::apply(&dir, old, new, &names)?;
    let r = &done.report;
    let line = format!(
        "renamed family {}: {} rewritten, {} not text, {} links",
        names.join(", "),
        r.changed.len(),
        r.not_text.len(),
        r.links.len()
    );
    say(out, &line)?;
    for path in &done.moved {
        say(out, &format!("renamed {}", path.display()))?;
    }
    Ok(())
}

/// Run `actautoma <args>` in `cwd`; the report goes to `out`. `forge` renames on the platform,
/// `runner` runs `git`, `env` reads `HOME` and `CARGO_HOME`.
const SHIP_USAGE: &str =
    "usage: actautoma ship [--gate \"PROGRAM ARGS\"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]";

/// The options of `actautoma ship ARGS`; `args[0]` is the verb.
pub(crate) fn ship_options(args: &[String]) -> Result<crate::ship::Options, Error> {
    let mut options = crate::ship::Options {
        gate: None,
        merge: true,
        body: None,
        settle: std::time::Duration::from_secs(4),
        ci_wait: std::time::Duration::from_secs(crate::pin_propagate_cli::DEFAULT_CI_WAIT_SECS),
    };
    let mut it = args.iter().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--gate" => {
                let words = it.next().ok_or_else(|| fail(SHIP_USAGE))?;
                let words: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
                if words.is_empty() {
                    return Err(fail(SHIP_USAGE));
                }
                options.gate = Some(words);
            }
            "--body" => options.body = Some(it.next().ok_or_else(|| fail(SHIP_USAGE))?.clone()),
            "--no-merge" => options.merge = false,
            "--ci-wait" => {
                let seconds = it
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .ok_or_else(|| fail(SHIP_USAGE))?;
                options.ci_wait = std::time::Duration::from_secs(seconds);
            }
            other => return Err(fail(&format!("unknown option {other}\n{SHIP_USAGE}"))),
        }
    }
    Ok(options)
}

/// `actautoma ship`: see [`crate::ship`].
fn ship_verb(
    args: &[String],
    cwd: &Path,
    forge: &impl Forge,
    runner: &impl Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let options = ship_options(args)?;
    let branch = runner
        .run("git", &["rev-parse", "--abbrev-ref", "HEAD"], Some(cwd))
        .map(|b| b.trim().to_owned())
        .unwrap_or_default();
    let primary = match crate::ship::checkout_kind(runner, cwd) {
        crate::ship::Checkout::Linked(primary) => Some(primary),
        crate::ship::Checkout::Primary => Some(cwd.to_path_buf()),
        crate::ship::Checkout::Unknown => None,
    };
    let outcome = crate::ship::ship(forge, runner, cwd, &options)?;
    say(out, &describe_ship(&outcome))?;
    use crate::ship::Outcome;
    if let (Outcome::Merged { .. } | Outcome::MergedStale { .. }, Some(primary)) =
        (&outcome, primary)
    {
        // The worktree and its branch held only the shipped work: leave neither behind.
        let base = forge.view_repo()?.default_branch;
        match crate::clean::clean_branch(runner, &primary, &base, &branch) {
            Ok(steps) => {
                for step in steps {
                    say(out, &describe_step(&step))?;
                }
            }
            Err(e) => say(out, &format!("the clean-up of {branch} failed: {e}"))?,
        }
    }
    Ok(())
}

fn describe_step(step: &crate::clean::Step) -> String {
    match step {
        crate::clean::Step::Removed { branch, tip } => format!("removed {branch} {tip}"),
        crate::clean::Step::Kept { branch, reason } => format!("kept {branch}: {reason}"),
    }
}

pub(crate) fn describe_ship(outcome: &crate::ship::Outcome) -> String {
    use crate::ship::Outcome;
    match outcome {
        Outcome::Merged { number, url } => format!("merged #{number} {url}"),
        Outcome::MergedStale { number, url, why } => {
            format!(
                "merged #{number} {url}; the local follow-up (checkout, reinstall) is incomplete: {why}"
            )
        }
        Outcome::Held {
            number,
            url,
            reason,
        } => format!("held #{number} {url}: {reason}"),
    }
}

pub fn dispatch(
    args: &[String],
    cwd: &Path,
    env: &dyn Fn(&str) -> Option<String>,
    forge: &impl Forge,
    runner: &impl Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    if args.first().map(String::as_str) == Some("rename-family") {
        return rename_family(args, cwd, out);
    }
    if args.first().map(String::as_str) == Some("move") {
        return crate::move_dir::run(args, cwd, env, runner, out);
    }
    if args.first().map(String::as_str) == Some("ship") {
        return ship_verb(args, cwd, forge, runner, out);
    }
    if args.first().map(String::as_str) == Some("land") {
        return crate::land::run(args, cwd, forge, runner, out);
    }
    if args.first().map(String::as_str) == Some("pin-propagate") {
        return crate::pin_propagate::run(args, cwd, env, runner, out);
    }
    if args.first().map(String::as_str) == Some("commit") {
        return crate::commit::run(args, cwd, runner, out);
    }
    if args.first().map(String::as_str) == Some("discard") {
        return crate::discard::run(args, cwd, runner, out);
    }
    if args.first().map(String::as_str) == Some("catch-up") {
        return crate::catch_up::run(args, cwd, runner, out);
    }
    if args.first().map(String::as_str) == Some("clean") {
        return crate::clean_cli::run(args, cwd, runner, out);
    }
    if args.first().map(String::as_str) == Some("rename-file") {
        return crate::rename_file::run(args, cwd, runner, out);
    }
    if args.first().map(String::as_str) == Some("version") {
        return crate::version_cli::run(args, cwd, runner, out);
    }
    let (plan, dry) = parse(args, cwd, env)?;
    if dry {
        check(&plan)?;
        for r in plan.renames() {
            say(out, &format!("{} -> {}", r.from, r.to))?;
        }
        return say(out, "dry run: nothing was changed");
    }
    let outcome = execute(&plan, forge, runner)?;
    report(&plan, &outcome, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::Gh;
    use crate::testing::Fake;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("actautoma-cli-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p); // a leftover of a crashed run
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn run(
        base: &Path,
        args: &[&str],
        answers: Vec<Result<String, Error>>,
    ) -> (Result<(), Error>, String) {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        let env = |k: &str| match k {
            "HOME" => Some(base.display().to_string()),
            _ => None,
        };
        let f = Fake::answering(answers);
        let mut out = Vec::new();
        let r = dispatch(&args, base, &env, &Gh::new(&f), &&f, &mut out);
        (r, String::from_utf8(out).unwrap())
    }

    fn refused(args: &[&str], needle: &str) {
        let b = scratch("usage");
        let (r, out) = run(&b, args, vec![]);
        match r {
            Err(Error::Run(m)) => assert!(m.contains(needle), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(out.is_empty());
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn ship_refuses_an_unknown_option_and_a_gate_without_a_command() {
        refused(&["ship", "--force"], "unknown option --force");
        refused(&["ship", "--gate"], "usage: actautoma ship");
        refused(&["ship", "--gate", "  "], "usage: actautoma ship");
        refused(&["ship", "--body"], "usage: actautoma ship");
    }

    fn ship_args(rest: &[&str]) -> Vec<String> {
        std::iter::once("ship")
            .chain(rest.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn ship_waits_for_a_running_ci_for_a_quarter_hour_unless_told_otherwise() {
        let o = ship_options(&ship_args(&[])).unwrap();
        assert_eq!(o.ci_wait, std::time::Duration::from_secs(900));
        assert!(o.merge);
        assert_eq!(o.settle, std::time::Duration::from_secs(4));
    }

    #[test]
    fn ship_ci_wait_is_read_in_seconds_and_zero_never_waits() {
        let wait = |n: &str| ship_options(&ship_args(&["--ci-wait", n])).unwrap().ci_wait;
        assert_eq!(wait("30"), std::time::Duration::from_secs(30));
        assert_eq!(wait("0"), std::time::Duration::ZERO);
    }

    #[test]
    fn ship_ci_wait_needs_a_number_of_seconds() {
        for rest in [
            &["--ci-wait"][..],
            &["--ci-wait", "soon"],
            &["--ci-wait", "-1"],
        ] {
            match ship_options(&ship_args(rest)) {
                Err(Error::Run(m)) => assert!(m.contains("usage: actautoma ship"), "{m}"),
                other => panic!("{rest:?}: {other:?}"),
            }
        }
        assert!(SHIP_USAGE.contains("[--ci-wait SECONDS]"));
    }

    #[test]
    fn a_stale_primary_checkout_is_named_in_the_shipped_line() {
        let line = describe_ship(&crate::ship::Outcome::MergedStale {
            number: 7,
            url: "u".into(),
            why: "it is on `x`, not main".into(),
        });
        assert_eq!(
            line,
            "merged #7 u; the local follow-up (checkout, reinstall) is incomplete: it is on `x`, not main"
        );
    }

    #[test]
    fn ship_options_keep_the_gate_the_body_and_no_merge() {
        let o = ship_options(&ship_args(&[
            "--gate",
            "make ci",
            "--body",
            "text",
            "--no-merge",
        ]))
        .unwrap();
        assert_eq!(o.gate, Some(vec!["make".to_string(), "ci".to_string()]));
        assert_eq!(o.body.as_deref(), Some("text"));
        assert!(!o.merge);
    }

    #[test]
    fn no_arguments_print_the_usage() {
        refused(&[], "usage");
    }

    #[test]
    fn a_slug_without_an_owner_is_refused() {
        refused(&["rename-repo", "old", "new"], "usage");
    }

    #[test]
    fn an_unknown_option_is_named() {
        refused(&["rename-repo", "me/old", "new", "--zap"], "--zap");
    }

    #[test]
    fn a_dry_run_lists_the_renames_and_changes_nothing() {
        let b = scratch("dry");
        fs::create_dir_all(b.join("old")).unwrap();
        let dir = b.join("old").display().to_string();
        let (r, out) = run(
            &b,
            &["rename-repo", "me/old", "new", "--dir", &dir, "--dry-run"],
            vec![],
        );
        r.unwrap();
        assert!(
            out.contains("me/old -> me/new") && out.contains("dry run"),
            "{out}"
        );
        assert!(b.join("old").is_dir() && !b.join("new").exists());
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn a_real_run_moves_the_folder_and_reports_it() {
        let b = scratch("real");
        fs::create_dir_all(b.join("old")).unwrap();
        let dir = b.join("old").display().to_string();
        let answers = vec![
            Ok("gh 2".into()),
            Ok(String::new()),
            Ok("git@github.com:me/old.git".into()),
            Ok(String::new()),
            Ok(String::new()), // worktree list
        ];
        let (r, out) = run(
            &b,
            &["rename-repo", "me/old", "new", "--dir", &dir],
            answers,
        );
        r.unwrap();
        assert!(out.starts_with("moved ") && out.contains("old ->"), "{out}");
        assert!(b.join("new").is_dir() && !b.join("old").exists());
        fs::remove_dir_all(&b).unwrap();
    }
    #[test]
    fn a_registry_entry_at_the_moved_folder_takes_the_new_name() {
        let b = scratch("registry");
        fs::create_dir_all(b.join("old")).unwrap();
        let reg = b.join("projects.txt");
        let entry = format!("old|{}\nz|/z\n", b.join("new").display());
        fs::write(&reg, &entry).unwrap();
        let answers = vec![
            Ok("gh 2".into()),
            Ok(String::new()),
            Ok("git@github.com:me/old.git".into()),
            Ok(String::new()),
            Ok(String::new()), // worktree list
        ];
        let (dir, file) = (
            b.join("old").display().to_string(),
            reg.display().to_string(),
        );
        let args = [
            "rename-repo",
            "me/old",
            "new",
            "--dir",
            &dir,
            "--registry",
            &file,
        ];
        let (r, out) = run(&b, &args, answers);
        r.unwrap();
        assert!(out.contains("registry: 1 entry renamed"), "{out}");
        let text = fs::read_to_string(&reg).unwrap();
        assert_eq!(text, format!("new|{}\nz|/z\n", b.join("new").display()));
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn a_registry_that_is_not_a_file_refuses_before_any_change() {
        let b = scratch("registry-dir");
        fs::create_dir_all(b.join("old")).unwrap();
        let (dir, file) = (b.join("old").display().to_string(), b.display().to_string());
        let args = [
            "rename-repo",
            "me/old",
            "new",
            "--dir",
            &dir,
            "--registry",
            &file,
        ];
        let (r, _) = run(&b, &args, vec![]);
        match r {
            Err(Error::Run(m)) => assert!(m.contains("registry is not a file"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(b.join("old").is_dir() && !b.join("new").exists());
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn registry_findings_are_worded_distinctly() {
        assert!(registry_line(&Registry::Missing).contains("no file"));
        assert!(registry_line(&Registry::Unlisted).contains("no entry"));
        assert_eq!(
            registry_line(&Registry::Renamed(2)),
            "registry: 2 entry renamed"
        );
    }

    fn family_workspace(base: &Path) -> String {
        let w = base.join("new");
        fs::create_dir_all(w.join("pk/new-ui")).unwrap();
        fs::write(w.join("Cargo.toml"), "[workspace]\nmembers = [\"pk/*\"]\n").unwrap();
        fs::write(
            w.join("pk/new-ui/Cargo.toml"),
            "[package]\nname = \"old-ui\"\n",
        )
        .unwrap();
        fs::write(w.join("pk/new-ui/lib.rs"), "use old_ui::X; // OLD_TAG\n").unwrap();
        w.display().to_string()
    }

    #[test]
    fn rename_family_rewrites_a_folder_that_was_already_moved() {
        let b = scratch("family");
        let dir = family_workspace(&b);
        let (r, out) = run(&b, &["rename-family", "old", "new", "--dir", &dir], vec![]);
        r.unwrap();
        assert!(out.starts_with("renamed family old-ui: "), "{out}");
        let lib = fs::read_to_string(b.join("new/pk/new-ui/lib.rs")).unwrap();
        assert_eq!(lib, "use new_ui::X; // NEW_TAG\n");
        fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn rename_family_without_arguments_prints_its_usage() {
        refused(&["rename-family"], "rename-family OLD NEW");
    }

    #[test]
    fn rename_family_with_a_stray_argument_is_refused() {
        refused(
            &["rename-family", "old", "new", "--zap"],
            "rename-family OLD NEW",
        );
    }
}
