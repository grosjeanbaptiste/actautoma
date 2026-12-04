# actautoma

Project-level instructions for Claude Code. Loaded on top of the user-wide
`~/.claude/CLAUDE.md` in any session opened inside this repo.

Keep this file focused on what is *specific* to this project. Cross-machine
rules belong in the user-wide file; conventions that only apply here belong
here.

## Start of every session

Read `CONTEXT.md` first: it holds the verified current state, deadlines and
pending items, so the repository does not have to be re-read to rebuild
them. Update it (and its date) after any act that changes that state.

## What this is

Rust library that handles the tools of repository-hosting platforms: `gh` for
GitHub, `glab` for GitLab, and others. The `Forge` port and the `gh` adapter exist;
`glab` does not yet.

## Conventions

- Run cargo through `actqueue run --medium -- cargo test|clippy --all-targets -- -D warnings`, and `cargo fmt --check`.
- A new git or gh verb is a `Forge` port method with a `gh` adapter; a verb the repository lacks is added to `ROADMAP.md`.
- Every automated workflow is implemented here, test first (owner, 2026-12-04): ship, merge, clean up merged branches, worktrees and `origin` copies, resolve conflicts, propagate pins, release and publish chains. `actrepo` is only a wrapper and an API over these verbs and holds no workflow logic. A leftover branch, worktree or `origin` copy after a merge is a defect of this repository.

## Commands worth knowing

| Want | Run |
|---|---|
| Test | `actqueue run --medium -- cargo test` |
| Lint | `actqueue run --medium -- cargo clippy --all-targets -- -D warnings` |
| Commit by pathspec | `actautoma commit --path P... -m MSG` |
| Merge a branch | `actautoma ship --gate "PROGRAM ARGS"` |

## When in doubt

Open the README, or grep the repo. The source is the documentation.
