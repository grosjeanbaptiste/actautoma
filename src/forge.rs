//! The port: what a repository-hosting platform can do, whatever its CLI.

use std::fmt;
use std::path::{Path, PathBuf};

/// Why a platform operation failed. Never swallowed: callers see it.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The platform tool could not be run, or exited non-zero.
    Run(String),
    /// The platform tool answered something this adapter does not understand.
    Parse(String),
    /// This adapter does not implement the operation: nothing was run.
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Run(m) => write!(f, "{m}"),
            Error::Parse(m) => write!(f, "unexpected answer: {m}"),
            Error::Unsupported(m) => write!(f, "not supported: {m}"),
        }
    }
}

impl std::error::Error for Error {}

/// The seam to the outside world: runs a platform tool and returns its stdout.
pub trait Runner {
    fn run(&self, program: &str, args: &[&str], dir: Option<&Path>) -> Result<String, Error>;
}

/// A shared runner runs like the runner itself, so a forge can borrow the verb's runner.
impl<R: Runner + ?Sized> Runner for &R {
    fn run(&self, program: &str, args: &[&str], dir: Option<&Path>) -> Result<String, Error> {
        (**self).run(program, args, dir)
    }
}

/// Whether the platform can merge a pull request now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mergeable {
    Mergeable,
    Conflicting,
    /// Not computed yet; platforms compute it lazily, ask again later.
    Unknown,
    /// A value this crate has no name for, kept verbatim.
    Other(String),
}

impl fmt::Display for Mergeable {
    /// The platform's own word: `MERGEABLE`, `CONFLICTING`, `UNKNOWN`, or the kept value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Mergeable::Mergeable => "MERGEABLE",
            Mergeable::Conflicting => "CONFLICTING",
            Mergeable::Unknown => "UNKNOWN",
            Mergeable::Other(v) => v,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub head: String,
    pub base: String,
    pub author: String,
    pub mergeable: Mergeable,
    pub review: String,
    pub merge_state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPullRequest {
    pub base: String,
    pub head: String,
    pub title: String,
    pub body: String,
}

/// An open pull request, as far as a health report needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPr {
    pub number: u64,
    /// Opened by the signed-in user.
    pub mine: bool,
    /// Last update, `YYYY-MM-DDTHH:MM:SSZ` (UTC), so dates compare as text.
    pub updated_at: String,
}

/// The latest CI run of a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiRun {
    pub workflow: String,
    /// The conclusion when the run is over, its status while it runs.
    pub state: String,
    /// `YYYY-MM-DD`.
    pub date: String,
}

/// A hosted repository, as the platform names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// `owner/name`.
    pub slug: String,
    pub default_branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRepo {
    pub name: String,
    /// The local repository the hosted one is created from.
    pub source: PathBuf,
    pub private: bool,
    /// Push the local branches right after creating it.
    pub push: bool,
}

/// A release to publish on a hosted repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRelease {
    /// `owner/name`.
    pub slug: String,
    pub tag: String,
    pub title: String,
    pub notes: String,
    /// A prerelease is never the repository's "latest" release.
    pub prerelease: bool,
    /// File attached to the release, uploaded under its own file name.
    pub asset: Option<PathBuf>,
}

/// A published release, as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub prerelease: bool,
    /// The names of the files attached to it.
    pub assets: Vec<String>,
}

/// What a search of repository names found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSearch {
    /// The platform's own count of matches, which may exceed `names`.
    pub total: u64,
    /// `owner/name` of the best matches, as many as the platform returned (first page).
    pub names: Vec<String>,
}

/// A repository-hosting platform. One adapter per platform tool (`gh`, `glab`, ...).
pub trait Forge {
    /// The pull request of the current branch, or number `number`.
    fn view_pr(&self, number: Option<u64>) -> Result<PullRequest, Error>;
    /// Opens a pull request and returns its URL.
    fn create_pr(&self, pr: &NewPullRequest) -> Result<String, Error>;
    /// Copies the branch of pull request `number` (a remote `refs/backup/<branch>/<tip>` ref where the adapter supports it), merges it, and deletes its branch. A failing copy stops before the merge.
    fn merge_pr(&self, number: u64) -> Result<(), Error>;
    /// The hosted repository of the working directory.
    fn view_repo(&self) -> Result<Repo, Error>;
    /// Makes `branch` the default branch of repository `slug`.
    fn set_default_branch(&self, slug: &str, branch: &str) -> Result<(), Error>;
    fn create_repo(&self, repo: &NewRepo) -> Result<(), Error>;
    /// Every open pull request of the hosted repository.
    fn open_prs(&self) -> Result<Vec<OpenPr>, Error> {
        Err(Error::Unsupported("open_prs".into()))
    }
    /// The latest CI run on `branch`; `None` when it never ran.
    fn last_run(&self, _branch: &str) -> Result<Option<CiRun>, Error> {
        Err(Error::Unsupported("last_run".into()))
    }
    /// Fails unless the platform tool is installed: lets a caller refuse before changing anything.
    fn available(&self) -> Result<(), Error>;

    /// The login of the authenticated user.
    fn user(&self) -> Result<String, Error> {
        Err(Error::Unsupported("user".into()))
    }
    /// Renames repository `slug` to `new_name` (same owner) on the platform.
    fn rename_repo(&self, _slug: &str, _new_name: &str) -> Result<(), Error> {
        Err(Error::Unsupported("rename_repo".into()))
    }
    /// Whether repository `owner/name` exists; a platform error is not `false`.
    fn repo_exists(&self, _owner: &str, _name: &str) -> Result<bool, Error> {
        Err(Error::Unsupported("repo_exists".into()))
    }
    /// Publishes a release (and its asset) on repository `release.slug`.
    fn create_release(&self, _release: &NewRelease) -> Result<(), Error> {
        Err(Error::Unsupported("create_release".into()))
    }
    /// Whether release `tag` exists on repository `slug`; a platform error is not `false`.
    fn release_exists(&self, _slug: &str, _tag: &str) -> Result<bool, Error> {
        Err(Error::Unsupported("release_exists".into()))
    }
    /// Adds `file` to the existing release `tag` of `slug`, replacing a file of the same name.
    fn upload_release_asset(
        &self,
        _slug: &str,
        _tag: &str,
        _file: &std::path::Path,
    ) -> Result<(), Error> {
        Err(Error::Unsupported("upload_release_asset".into()))
    }
    /// Every release of repository `slug`, newest first.
    fn releases(&self, _slug: &str) -> Result<Vec<Release>, Error> {
        Err(Error::Unsupported("releases".into()))
    }
    /// Deletes release `tag` of `slug` and its git tag.
    fn delete_release(&self, _slug: &str, _tag: &str) -> Result<(), Error> {
        Err(Error::Unsupported("delete_release".into()))
    }
    /// Repositories, under any owner, whose name matches `text` (first page, best first).
    fn search_repos(&self, _text: &str) -> Result<RepoSearch, Error> {
        Err(Error::Unsupported("search_repos".into()))
    }
}

/// Parses `"<slug> <default branch>"`, the answer both adapters ask their tool for.
pub(crate) fn parse_repo(raw: String) -> Result<Repo, Error> {
    let mut words = raw.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some(slug), Some(branch), None) => Ok(Repo {
            slug: slug.into(),
            default_branch: branch.into(),
        }),
        _ => Err(Error::Parse(raw)),
    }
}

/// Splits `raw` into lines of `N` unit-separated fields; a line of another shape is a parse error.
pub(crate) fn fields<const N: usize>(raw: &str) -> Result<Vec<[&str; N]>, Error> {
    raw.lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\u{1f}').collect();
            <[&str; N]>::try_from(f).map_err(|_| Error::Parse(raw.to_string()))
        })
        .collect()
}

/// Builds the open pull requests from `number, author, updated` lines. `me` names the
/// signed-in user and is asked only when there is a line to compare it with.
pub(crate) fn parse_open_prs(
    raw: &str,
    me: impl FnOnce() -> Result<String, Error>,
    at: fn(&str) -> String,
) -> Result<Vec<OpenPr>, Error> {
    let rows = fields::<3>(raw)?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let me = me()?;
    let me = me.trim();
    rows.into_iter()
        .map(|[number, author, updated]| {
            Ok(OpenPr {
                number: number.parse().map_err(|_| Error::Parse(raw.to_string()))?,
                mine: author == me,
                updated_at: at(updated),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_failed() {
        assert_eq!(Error::Run("gh: boom".into()).to_string(), "gh: boom");
        assert_eq!(Error::Parse("x".into()).to_string(), "unexpected answer: x");
    }

    /// An adapter that predates the health-report queries: only the required methods.
    struct Old;

    impl Forge for Old {
        fn view_pr(&self, _: Option<u64>) -> Result<PullRequest, Error> {
            Err(Error::Run("x".into()))
        }
        fn create_pr(&self, _: &NewPullRequest) -> Result<String, Error> {
            Err(Error::Run("x".into()))
        }
        fn merge_pr(&self, _: u64) -> Result<(), Error> {
            Err(Error::Run("x".into()))
        }
        fn view_repo(&self) -> Result<Repo, Error> {
            Err(Error::Run("x".into()))
        }
        fn set_default_branch(&self, _: &str, _: &str) -> Result<(), Error> {
            Err(Error::Run("x".into()))
        }
        fn create_repo(&self, _: &NewRepo) -> Result<(), Error> {
            Err(Error::Run("x".into()))
        }
        fn available(&self) -> Result<(), Error> {
            Ok(())
        }
    }

    #[test]
    fn an_adapter_without_the_report_queries_says_unsupported_instead_of_failing_to_compile() {
        assert_eq!(Old.open_prs(), Err(Error::Unsupported("open_prs".into())));
        assert_eq!(
            Old.last_run("main"),
            Err(Error::Unsupported("last_run".into()))
        );
    }
}
