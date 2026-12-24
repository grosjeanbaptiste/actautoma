//! Remove what is already merged: a branch, its worktree and its remote copy.
//!
//! Only a branch that `branches::classify` calls `Merged` is touched, and only when it was
//! pushed once (a branch just cut from the base has no commit either, and looks merged), its
//! worktree is clean, no running process uses it, and it is not checked out in the main checkout. A superseded branch whose
//! tree is exactly the base's is removed too, pushed or not: it holds nothing more than the base.
//! Everything else is kept and says why. Unmerged, other superseded and conflicting branches are
//! never touched: those are the owner's call.

use crate::branches::{classify, Class};
use crate::forge::{Error, Runner};
use std::path::{Path, PathBuf};

/// What `clean` did, or would do, for one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The branch, its worktree and its remote copy are gone; `tip` is the short sha the branch
    /// pointed at, so `git reflog` or `git branch NAME TIP` brings it back.
    Removed { branch: String, tip: String },
    /// The branch was left, for `reason`.
    Kept { branch: String, reason: String },
}

fn git(runner: &dyn Runner, dir: &Path, args: &[&str]) -> Result<String, Error> {
    runner.run("git", args, Some(dir))
}

/// The worktrees of the repository: their folder and the local branch each has checked out.
fn worktrees(runner: &dyn Runner, dir: &Path) -> Result<Vec<(PathBuf, String)>, Error> {
    let text = git(runner, dir, &["worktree", "list", "--porcelain"])?;
    let mut found = Vec::new();
    let mut path = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            path = Some(PathBuf::from(p));
        } else if let (Some(b), Some(p)) = (line.strip_prefix("branch refs/heads/"), &path) {
            found.push((p.clone(), b.to_owned()));
        }
    }
    Ok(found)
}

/// The paths running processes hold open, working directory and executable included, leaving
/// out this process and its ancestors (the shell that ran `ship` inside the worktree it cleans);
/// `None` when `lsof` cannot say. `-n -P` skip the name lookups that made one call take 45 s.
fn open_paths(runner: &dyn Runner) -> Option<Vec<PathBuf>> {
    let text = runner
        .run("lsof", &["-w", "-n", "-P", "-FpRn"], None)
        .ok()?;
    Some(foreign_paths(&text, std::process::id()))
}

/// The `n` paths of `lsof -FpRn` output that belong to no process in the chain from `me` up.
fn foreign_paths(text: &str, me: u32) -> Vec<PathBuf> {
    let mut parent = std::collections::HashMap::new();
    let mut files: Vec<(u32, PathBuf)> = Vec::new();
    let mut pid = 0;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(r) = line.strip_prefix('R') {
            parent.insert(pid, r.parse::<u32>().unwrap_or(0));
        } else if let Some(n) = line.strip_prefix('n').filter(|n| n.starts_with('/')) {
            files.push((pid, PathBuf::from(n)));
        }
    }
    let mut mine = std::collections::HashSet::new();
    let mut at = me;
    while at > 1 && mine.insert(at) {
        at = parent.get(&at).copied().unwrap_or(0);
    }
    files
        .into_iter()
        .filter(|(p, _)| !mine.contains(p))
        .map(|(_, f)| f)
        .collect()
}

/// Why `tree` must stay because of a running process, if it must: one holds a file under it, or
/// `lsof` could not tell (removing blind is what cost a running job its files).
fn busy(tree: &Path, open: Option<&[PathBuf]>) -> Option<&'static str> {
    let Some(open) = open else {
        return Some("cannot tell whether a running process uses it: lsof failed");
    };
    let real = std::fs::canonicalize(tree).unwrap_or_else(|_| tree.to_path_buf());
    open.iter()
        .any(|p| p.starts_with(tree) || p.starts_with(&real))
        .then_some("a running process uses it")
}

/// The short sha `name` points at; empty when git cannot say.
fn tip(runner: &dyn Runner, dir: &Path, name: &str) -> String {
    git(runner, dir, &["rev-parse", "--short", name])
        .map(|t| t.trim().to_owned())
        .unwrap_or_default()
}

/// The prefix of the copies `catch-up` keeps of a branch before replaying it.
const BACKUP: &str = "backup/";

/// Whether merging `name` into `base` would change nothing: the merge is clean and its tree is
/// `base`'s own. A conflict or any difference is "no": the backup may hold something.
fn changes_nothing(runner: &dyn Runner, dir: &Path, base: &str, name: &str) -> bool {
    let merged = git(runner, dir, &["merge-tree", "--write-tree", base, name]);
    let tree = git(runner, dir, &["rev-parse", &format!("{base}^{{tree}}")]);
    match (merged, tree) {
        (Ok(merged), Ok(tree)) => merged.lines().next().map(str::trim) == Some(tree.trim()),
        _ => false,
    }
}

/// Removes each `backup/..` branch that holds nothing more than `base`: every commit has an
/// equivalent in it (`git cherry` prints no `+` line), or merging the branch would change
/// nothing (same effect, different patch). Any other backup stays.
fn backups(runner: &dyn Runner, dir: &Path, base: &str, apply: bool) -> Result<Vec<Step>, Error> {
    let names = git(
        runner,
        dir,
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "refs/heads/backup/",
        ],
    )?;
    let mut steps = Vec::new();
    for name in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let cherry = git(runner, dir, &["cherry", base, name])?;
        if cherry.lines().any(|l| l.starts_with('+')) && !changes_nothing(runner, dir, base, name) {
            steps.push(Step::Kept {
                branch: name.to_owned(),
                reason: "holds a commit the base lacks".into(),
            });
            continue;
        }
        let tip = tip(runner, dir, name);
        if apply {
            git(runner, dir, &["branch", "-D", name])?;
        }
        steps.push(Step::Removed {
            branch: name.to_owned(),
            tip,
        });
    }
    Ok(steps)
}

/// Removes every merged branch with its worktree and remote copy; with `apply` false, reports
/// the same steps and deletes nothing.
///
/// # Errors
/// When a git call fails.
pub fn clean(runner: &dyn Runner, dir: &Path, base: &str, apply: bool) -> Result<Vec<Step>, Error> {
    clean_scoped(runner, dir, base, apply, None)
}

/// [`clean`] for the one branch `branch`, the backups left alone: what `ship` runs after its
/// own merge, so it never touches the work of another session.
///
/// # Errors
/// When a git call fails.
pub fn clean_branch(
    runner: &dyn Runner,
    dir: &Path,
    base: &str,
    branch: &str,
) -> Result<Vec<Step>, Error> {
    clean_scoped(runner, dir, base, true, Some(branch))
}

fn clean_scoped(
    runner: &dyn Runner,
    dir: &Path,
    base: &str,
    apply: bool,
    only: Option<&str>,
) -> Result<Vec<Step>, Error> {
    // What another clone merged is only known after a fetch; a branch the remote deleted loses
    // its tracking ref here.
    git(runner, dir, &["fetch", "-q", "-p", "origin"])?;
    let local_base = base;
    // Merges happen on the remote: the local base may be behind.
    let remote_base = format!("origin/{base}");
    let base = if git(runner, dir, &["rev-parse", "--verify", "-q", &remote_base]).is_ok() {
        remote_base.as_str()
    } else {
        base
    };
    let top = PathBuf::from(git(runner, dir, &["rev-parse", "--show-toplevel"])?.trim());
    let trees = worktrees(runner, dir)?;
    let open = open_paths(runner);
    let mut steps = Vec::new();
    if only.is_none() {
        steps.extend(backups(runner, dir, base, apply)?);
    }
    for b in classify(runner, dir, base)? {
        if b.name == local_base || b.name.starts_with("origin/") || b.name.starts_with(BACKUP) {
            continue;
        }
        if only.is_some_and(|o| o != b.name) {
            continue;
        }
        // Superseded: merging it would change nothing, so the branch holds nothing the base
        // lacks, even when its commits were never pushed or landed another way.
        let identical = b.class == Class::Superseded;
        if b.class != Class::Merged && !identical {
            continue;
        }
        let name = b.name;
        let keep = |reason: &str| Step::Kept {
            branch: name.clone(),
            reason: reason.into(),
        };
        if !identical
            && git(
                runner,
                dir,
                &["config", "--get", &format!("branch.{name}.merge")],
            )
            .is_err()
        {
            steps.push(keep("never pushed: cannot tell merged from just cut"));
            continue;
        }
        // Pushed right after being cut, it holds no commit yet and the base contains it: that is
        // fresh work, not merged work.
        let at_base_tip = git(runner, dir, &["rev-parse", &name])
            .is_ok_and(|t| git(runner, dir, &["rev-parse", base]).is_ok_and(|b| b == t));
        if at_base_tip {
            steps.push(keep("still at the tip of the base: just cut"));
            continue;
        }
        let tree = trees
            .iter()
            .find(|(_, branch)| *branch == name)
            .map(|(p, _)| p);
        if tree.is_some_and(|p| *p == top) {
            steps.push(keep("checked out in the main checkout"));
            continue;
        }
        if tree.is_some_and(|p| !p.exists()) {
            steps.push(keep(
                "its worktree folder is gone: `git worktree prune` first",
            ));
            continue;
        }
        if let Some(p) = tree {
            if !git(runner, p, &["status", "--porcelain"])?
                .trim()
                .is_empty()
            {
                steps.push(keep("its worktree has local changes"));
                continue;
            }
            if let Some(why) = busy(p, open.as_deref()) {
                steps.push(keep(why));
                continue;
            }
        }
        let tip = tip(runner, dir, &name);
        if apply {
            if let Some(p) = tree {
                git(runner, dir, &["worktree", "remove", &p.to_string_lossy()])?;
            }
            // Both classes are proven against `origin/<base>` above: merged holds no commit
            // it lacks, superseded changes nothing. `-d` would judge against HEAD or a
            // tracking ref the platform deleted at merge, and refuse a merged branch.
            git(runner, dir, &["branch", "-D", &name])?;
            let on_remote = format!("refs/remotes/origin/{name}");
            if git(runner, dir, &["rev-parse", "--verify", "-q", &on_remote]).is_ok() {
                // The platform may have deleted the branch at merge: only the local tracking
                // ref is left then, and deleting on the remote would fail. The remote is asked,
                // not the tracking ref; a network failure still stops here.
                let heads = git(runner, dir, &["ls-remote", "--heads", "origin", &name])?;
                if heads.trim().is_empty() {
                    git(runner, dir, &["update-ref", "-d", &on_remote])?;
                } else {
                    git(runner, dir, &["push", "origin", "--delete", &name])?;
                }
            }
        }
        steps.push(Step::Removed { branch: name, tip });
    }
    if only.is_none() {
        steps.extend(detached(runner, dir, base, &top, apply, open.as_deref())?);
    }
    Ok(steps)
}

/// The linked worktrees on no branch, with the commit each stands on (the first block of git's
/// listing is the main checkout: never a candidate).
fn detached_trees(runner: &dyn Runner, dir: &Path) -> Result<Vec<(PathBuf, String)>, Error> {
    let text = git(runner, dir, &["worktree", "list", "--porcelain"])?;
    let mut found = Vec::new();
    for block in text.split("\n\n").skip(1) {
        let field = |key: &str| block.lines().find_map(|l| l.strip_prefix(key));
        if block.lines().any(|l| l.starts_with("prunable"))
            || !block.lines().any(|l| l == "detached")
        {
            continue;
        }
        if let (Some(path), Some(head)) = (field("worktree "), field("HEAD ")) {
            found.push((PathBuf::from(path), head.to_owned()));
        }
    }
    Ok(found)
}

/// Removes each clean detached worktree whose commit `base` already holds: what a merge leaves
/// in the copy it ran from. One with changes, or with commits of its own, stays.
fn detached(
    runner: &dyn Runner,
    dir: &Path,
    base: &str,
    top: &Path,
    apply: bool,
    open: Option<&[PathBuf]>,
) -> Result<Vec<Step>, Error> {
    let mut steps = Vec::new();
    for (path, head) in detached_trees(runner, dir)? {
        let name = path.to_string_lossy().into_owned();
        if path == top || git(runner, dir, &["merge-base", "--is-ancestor", &head, base]).is_err() {
            continue;
        }
        if !git(runner, &path, &["status", "--porcelain"])?
            .trim()
            .is_empty()
        {
            steps.push(Step::Kept {
                branch: name,
                reason: "its worktree has local changes".into(),
            });
            continue;
        }
        if let Some(why) = busy(&path, open) {
            steps.push(Step::Kept {
                branch: name,
                reason: why.into(),
            });
            continue;
        }
        let tip = tip(runner, dir, &head);
        if apply {
            git(runner, dir, &["worktree", "remove", &name])?;
        }
        steps.push(Step::Removed { branch: name, tip });
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_this_process_and_its_ancestors_do_not_count() {
        let text = "p1\nR0\nn/\np10\nR1\nn/wt/shell\np20\nR10\nn/wt/me\np30\nR1\nn/wt/job\nnpipe\n";
        assert_eq!(
            foreign_paths(text, 20),
            [PathBuf::from("/"), PathBuf::from("/wt/job")]
        );
    }

    #[test]
    fn a_tree_is_busy_when_a_path_under_it_is_open_or_when_lsof_failed() {
        let open = [PathBuf::from(
            "/r/.worktrees/lots/rust/target/release/chaine",
        )];
        assert!(busy(Path::new("/r/.worktrees/lots"), Some(&open)).is_some());
        assert!(busy(Path::new("/r/.worktrees/lot"), Some(&open)).is_none());
        assert!(busy(Path::new("/r/.worktrees/other"), Some(&open)).is_none());
        assert!(busy(Path::new("/r/.worktrees/other"), None).is_some());
    }
}
