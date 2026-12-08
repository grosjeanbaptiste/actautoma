---
name: actautoma
description: Run every git and gh workflow through actautoma (commit, catch-up, ship, land, pin-propagate, rename, move). Use for any commit, push, pull request, merge, worktree, branch, or repository rename; raw git or gh only for a verb it lacks.
---

# actautoma

A Rust library over the hosting platforms' tools (`gh` adapter) plus one binary. Owner's rule (2026-11-30): git, gh, branches and worktrees are managed entirely by `actautoma`; raw `git` / `gh` is for a verb it lacks, and that verb is named and added to `ROADMAP.md`.

## Commands

- `actautoma commit --path PATH... -m MESSAGE [--trailer TEXT] [--dir DIR]`: commit those paths only.
- `actautoma catch-up [--base BRANCH] [--dir DIR] [--union] [--gate COMMAND]`: bring the base into the branch, settling conflicts.
- `actautoma ship [--gate "PROGRAM ARGS"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]`: gate, push, pull request, merge when green. Never merges in `acteble_api` or `melos_apps`.
- `actautoma land -m MESSAGE [--path PATH]... [--trailer TEXT] [--base BRANCH] [--gate "PROGRAM ARGS"] [--no-merge] [--body TEXT] [--ci-wait SECONDS]`: commit, catch-up, gate, push, pull request, merge, pull, in one run.
- `actautoma pin-propagate DEP [--rev REV] [--root DIR] [--gate CMD] [--merge] [--dry-run]`: bump a pinned dependency in every consumer, one PR each. `REV` is a commit or a tag; a consumer pinned by commit gets the commit, one pinned by tag gets the tag (the other half is read from `ROOT/DEP`: a tag's commit, a commit's newest tag). A commit with no tag fails on a tag-pinned consumer, naming it.
- `actautoma rename-repo OWNER/OLD NEW [...]`, `rename-family`, `rename-file`, `move DIR --into PARENT [...]`: renames and moves everywhere. Run `--dry-run` first.

`actautoma <verb>` with no arguments prints that verb's usage; trust it over this page.

## Missing (see `ROADMAP.md`)

`worktree add|list|remove|prune` (`--superseded`, `--closed`), `pr view|list|retarget|close`, `unlock`. Until they exist, `actrepo worktree|pr` and raw git stay the transition form.

## Limits

- Code in another repository that needs a forge operation depends on this library; it never runs `gh` itself.
- A rename is a breaking change: its consumers each get a migration pull request.
