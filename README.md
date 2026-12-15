# actautoma

Rust library that handles the tools of repository-hosting platforms (`gh` for
GitHub, `glab` for GitLab, and others). The `gh` adapter exists; this README
states what exists today and grows with the API.

## Contents

- [How it works](#how-it-works)
- [Install](#install)
- [API](#api)
  - [Command line](#command-line)
  - [Landing a branch](#landing-a-branch)
  - [Shipping a branch](#shipping-a-branch)
  - [Renaming a file](#renaming-a-file)
  - [Committing paths](#committing-paths)
  - [Catching a branch up](#catching-a-branch-up)
  - [Cleaning merged branches](#cleaning-merged-branches)
  - [Versioning a release](#versioning-a-release)
  - [Moving a folder](#moving-a-folder)
  - [Library](#library)
  - [Realign after a rename](#realign-after-a-rename)
  - [Limits](#limits)
- [Develop](#develop)

## How it works

```mermaid
flowchart LR
    callers["callers: actautoma binary, actrepo, other crates"] --> dispatch["cli::dispatch"]
    dispatch --> flow["land, ship, catch-up, commit, clean"]
    dispatch --> renames["rename-repo, rename-family, rename-file, move"]
    dispatch --> pins["pin-propagate"]
    dispatch --> version["version: bump + version_file"]
    flow --> git["git"]
    flow --> forge["Forge port"]
    pins --> forge
    renames --> forge
    renames --> actpath["actpath (path rewrites)"]
    version --> git
    version --> manifest["pubspec.yaml / Cargo.toml"]
    forge --> gh["gh adapter: GitHub"]
    forge --> glab["glab adapter: GitLab"]
    flow --> actinstall["actinstall update (after a merge)"]
```

## Install

Needs Rust (`rustup`). `actautoma` is a library with one binary, `actautoma`, whose verbs are below.
On this machine: `dotfiles project install actautoma`. Add the library to another crate:

```text
cargo add --git https://github.com/grosjeanbaptiste/actautoma
```

From a checkout: `cargo test` builds and checks it.

## API

### Command line

```text
actautoma rename-repo OWNER/OLD NEW [--dir OLD_DIR] [--root DIR]... [--children DIR]... [--registry FILE] [--bin-dir DIR] [--into DIR] [--local-only] [--dry-run]
```

Renames `OWNER/OLD` to `NEW` on GitHub (`gh`), repoints the local `origin`, moves `OLD_DIR`
(default: the current folder) to its sibling `NEW`, rewrites the old name in the text files
under each `--root` and renames the children of each `--children` folder named after the
encoded old folder. When the moved project's root `Cargo.toml` names its package (or `[[bin]]`) `OLD`, that name, the `Cargo.lock` root entry and the installed executable `BIN_DIR/OLD` (default `$CARGO_HOME/bin`) become `NEW`; cargo's install records (`.crates.toml`, `.crates2.json`) follow. Workspace members (`dir/*` or literal paths) are renamed too; another wildcard is refused up front. `--registry FILE` (`name|path` lines, e.g. `projects.txt`) gives the entry at the moved folder the new name; a missing file or an unlisted folder is reported, never skipped quietly. Every check runs before the first change. `--local-only` skips the
platform (it already has the new name); `--dry-run` prints the rewrites and changes nothing.
On this machine, `dotfiles project rename OWNER/OLD NEW` supplies the roots.

### Landing a branch

```text
actautoma land -m MESSAGE [--path PATH]... [--trailer TEXT] [--base BRANCH] [--gate "PROGRAM ARGS"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]
```

The whole pipeline in one verb, nothing left to hand: commit the `--path` files (none: the work
is already committed; nothing to commit in them is not an error), catch up on `origin/BASE` with
every conflict settled (`catch-up --union`: both sides of a hunk, the branch's version of a file
the other side deleted), run the gate (a red gate puts the branch back as it was, before any
push), push, open the pull request, merge it when `ship` says it is safe, then pull: the
checkout lands on `BASE` fast-forwarded and the merged local branch is deleted. Run from a linked
worktree, the primary checkout is fast-forwarded instead. A pull request that is held leaves the
branch checked out. On `BASE` itself it refuses and touches nothing.

### Shipping a branch

```text
actautoma ship [--gate "PROGRAM ARGS"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]
```

Run in a feature branch with a clean tree: runs the gate, pushes the branch, opens its pull request
(the last commit's subject and body) and **merges it only when it is safe**: the gate ran green,
the platform says `MERGEABLE` and the merge state is `CLEAN` (no conflict, branch up to date,
nothing blocking). While the platform still answers `UNKNOWN` (just after the pull request opens),
it reads again, 8 times 4 seconds apart, before it holds. Otherwise it prints `held #N URL: reason` and leaves the pull request open.
Without `--gate` nothing is merged. On the default branch or with uncommitted changes it refuses.
`acteble_api` and `melos_apps` are never merged by it (`ship::NEVER_MERGED`), whatever the owner:
the pull request is opened and held.

### Renaming a file

```text
actautoma rename-file OLD NEW [--root DIR]... [--replace FROM TO]... [--dry-run]
```

Moves one tracked file with `git mv` (run in its folder; the target must not exist and its folder must), then rewrites, under each `--root`, the old file name and the old full path by whole name, and every `--replace FROM TO` pair (for example `ADR-042` to `ADR-043` when an ADR is renumbered). A failing `git mv` stops before any rewrite. `--dry-run` prints the rewrites and changes nothing.

### Committing paths

```text
actautoma commit --path PATH... -m MESSAGE [--trailer TEXT] [--dir DIR]
```

Commits exactly the listed paths and nothing else: a file a peer session staged stays staged and out of the commit. A path set with no change is refused (`nothing to commit in a.txt`) and no commit is made. `--trailer TEXT` ends the message after a blank line (the session's `Co-Authored-By`). There is no `--no-verify` and no `--amend`: the repository's hooks run. It prints `committed SHA`.

### Catching a branch up

```text
actautoma catch-up [--base BRANCH] [--dir DIR] [--union] [--gate COMMAND]
```

Brings the checked-out branch onto `origin/BRANCH` (default `main`): `fetch`, then up to date (says how many commits are left to push), fast-forward when only behind, or, when diverged, a copy of the original as the local branch `backup/<branch>/<tip>` and a `rebase`. A conflict (files named) or uncommitted tracked changes make it fail and touch nothing. `--union` settles a conflict where both sides only add lines by keeping both (HEAD's first), resumes the replay itself and names the files; a file one side deleted keeps the branch's version (its edit, or its deletion) and is named too: nothing is left to stop on, the gate judges the guess. `--gate COMMAND` runs a shell command in the repository after the replay; when it fails the branch is put back to the copy. It never pushes, tags or bumps a version. See `docs/adr/0001-catch-up.md`.

### Cleaning merged branches

```text
actautoma clean [--base BRANCH] [--dir DIR] [--dry-run]
```

For each branch the base (default `main`) already holds, removes the local branch, its worktree and its `origin` copy, and prints `removed BRANCH TIP`. A branch never pushed, checked out in the main checkout, or with a dirty worktree is kept and printed as `kept BRANCH: reason`. `--dry-run` prints `would remove BRANCH` and deletes nothing. `ship` run inside a linked worktree does the same for its own branch once merged, and prints `removed BRANCH`. `backup/*` branches that hold nothing more than the base go too.

### Versioning a release

```text
actautoma version [--file MANIFEST] [--dry-run]
```

Moves the version a manifest declares (`pubspec.yaml`, or `Cargo.toml` under `[package]`; without `--file`, whichever of the two the current folder holds, `pubspec.yaml` first) by the [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) made since that version was set: a breaking change (`type!:` or a `BREAKING CHANGE:` footer) moves the major part (the minor one before 1.0.0), `feat` the minor part, `fix` and `perf` the patch part; anything else leaves it. "Since it was set" is the newest commit whose manifest declares the committed version name while its parent's does not, so a new build number (`1.4.0+3508` to `+3509`) does not start a release, and no tag is needed. The version moves from the committed one: a second run before the commit writes the same. A build number is kept. Prints `FILE: OLD -> NEW`; writes the manifest only, never commits or tags. `--dry-run` writes nothing. A version that is not `MAJOR.MINOR.PATCH` (a pre-release such as `1.0.0-beta.1`) is refused.

### Moving a folder

```text
actautoma move DIR --into PARENT [--root DIR]... [--children DIR]... [--registry FILE] [--cargo-home DIR] [--dry-run]
```

Moves `DIR` under `PARENT`, keeping its name: one repository, or a folder of repositories. The repositories are found by scanning `DIR` (a folder holding `.git`, linked worktrees included; `target`, `node_modules` and caches are skipped), never listed by hand. The folder moves in one `rename`, so the `../sibling` paths between its repositories stay true. Then each main clone runs `git worktree repair` with its worktrees (inside or outside `DIR`), and a worktree git lost track of (moved by hand, or left behind by an older move) is found among the repositories around and re-linked from its main clone; a repository git cannot read is reported as skipped, never stops the pass. and every written path is rewritten, in the moved folder and in the folders around it (`PARENT` of `DIR`), Claude's session folders (`~/.claude/projects`, children renamed after each repository), cargo's install records, `--registry` and the user-wide Claude files, without being named. A path is rewritten as an absolute path, `~/`, `$HOME/` or `${HOME}/` form, the encoded folder name, the tail it shares with the new place when it hangs on a variable (`$D/../Source/old` becomes `$D/../Source/Dest/old`), and a `../x` path whose target still exists, recomputed from its file (the target must exist, so `../../etc/passwd` in a test is left alone). Files over 16 MiB are named in the report, never read. When `PARENT` is a repository it starts ignoring the folder (`/name/` in its `.gitignore`, once). Every check runs before the move; `--dry-run` lists the repositories found and changes nothing.

### Library

```rust,no_run
use actautoma::{forge::{Forge, NewPullRequest}, gh::Gh, process::ProcessRunner};

let forge = Gh::new(ProcessRunner).in_dir("."); // `.program("/opt/gh")` picks another binary
let url = forge.create_pr(&NewPullRequest {
    base: "main".into(),
    head: "feat/x".into(),
    title: "Add x".into(),
    body: "Why x.".into(),
})?;
let pr = forge.view_pr(None)?; // PullRequest { number, title, head, base, author, mergeable, review, merge_state }
if pr.mergeable == actautoma::forge::Mergeable::Mergeable {
    forge.merge_pr(pr.number)?; // merges and deletes the branch
}
# Ok::<(), actautoma::forge::Error>(())
```

- `Forge` (in `forge`) is the port: pull requests (`view_pr`, `create_pr`, `merge_pr`),
  repositories (`view_repo`, `set_default_branch`, `create_repo`) and `available`, which
  fails when the platform tool is missing. Name lookups: `user` (the authenticated login),
  `repo_exists(owner, name)` (a platform error is never `false`) and `search_repos(text)`
  (`RepoSearch { total, names }`, first page). They default to `Error::Unsupported`. One adapter per
  platform tool: `Gh` (GitHub, `gh`) and `Glab` (GitLab, `glab`; a pull request is a merge
  request). Others plug in by implementing the trait. `Glab::new(ProcessRunner)` is a drop-in
  for `Gh::new(ProcessRunner)`.
- `Runner` is the seam to the process: `ProcessRunner` spawns it, a test supplies a fake.
- `Mergeable` is `Mergeable`, `Conflicting`, `Unknown` (the platform computes it lazily,
  ask again later) or `Other(text)` for a value this crate has no name for.
- Every failure is an `Error`: `Run` (tool missing, non-zero exit, with its stderr),
  `Parse` (an answer of the wrong shape) or `Unsupported` (the adapter lacks the operation,
  nothing was run). Nothing is swallowed.

### Realign after a rename

`Forge::rename_repo(slug, new_name)` renames the repository on the platform (`Gh` only; `Glab`
answers `Error::Unsupported`). The written references are then realigned by `realign`:

```rust,no_run
use actautoma::realign::{for_repo, replace};
use actautoma::realign_fs::{realign_tree, rename_children};
use std::path::Path;

let home = Path::new("/Users/me");
let renames = for_repo(
    "me", "polytech-corpus", "corpus",
    Path::new("/Users/me/Source/polytech-corpus"), Path::new("/Users/me/Source/corpus"), home,
);
let (_text, _count) = replace("git@github.com:me/polytech-corpus.git", &renames);
let report = realign_tree(Path::new("/Users/me/machine"), &renames)?; // rewrites text files
let _moved = rename_children(Path::new("/Users/me/claude-memory/projects"), &renames)?;
println!("{} files rewritten, {} not text, {} links", report.changed.len(), report.not_text.len(), report.links.len());
# Ok::<(), actautoma::forge::Error>(())
```

- `for_repo` lists the literal forms a rename leaves behind: `owner/old`, the directory, its
  `~/` form under `home`, and the directory encoded as a file name (`/` becomes `-`).
- `replace` only rewrites a whole name: `polytech` is not touched inside `polytech-corpus`.
  A `.git` suffix and a sentence period do not hide a match.
- `realign_tree` rewrites text files under a root and skips `.git`, `.venv`, `target`,
  `node_modules`, `.lake` and caches. A non-UTF-8 file and a symlink are listed in the
  `Report`, never skipped quietly. `rename_children` renames direct children whose whole name
  is a `from`, and refuses to overwrite an existing target.

### Limits

`Gh` and `Glab` exist; no Gitea or Bitbucket yet. Nothing here depends on **actit** or
**actname**.

`Glab` does not implement `user`, `repo_exists` and `search_repos`: they answer
`Error::Unsupported`.

`Glab` is tested against a scripted runner only, never against a live GitLab: its JSON field
names (`iid`, `detailed_merge_status`, `has_conflicts`, `path_with_namespace`,
`default_branch`) come from the GitLab API documentation. Its differences from `Gh`:
`PullRequest::review` is empty (`glab mr view` reports no review decision), and
`create_repo` has no push flag in `glab`, so a requested push is a separate
`git push -u origin --all` run in the source directory.

## Develop

```text
actqueue run --medium -- cargo test
actqueue run --medium -- cargo clippy --all-targets -- -D warnings
```
