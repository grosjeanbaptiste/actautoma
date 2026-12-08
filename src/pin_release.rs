//! One release of a dependency: its commit and its tag, either known. A consumer pinned by
//! commit (`rev`) wants the commit; one pinned by tag wants the tag.

use crate::forge::Error;
use crate::pin_manifest::{is_full_hash, pin_kind, Kind};

/// A commit and its tag; `pin-propagate` fills the half a consumer needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub hash: Option<String>,
    pub tag: Option<String>,
}

impl From<&str> for Release {
    /// A full commit hash is the commit; any other text is the tag.
    fn from(text: &str) -> Self {
        if is_full_hash(text) {
            Self {
                hash: Some(text.into()),
                tag: None,
            }
        } else {
            Self {
                hash: None,
                tag: Some(text.into()),
            }
        }
    }
}

impl From<&Release> for Release {
    fn from(release: &Release) -> Self {
        release.clone()
    }
}

impl Release {
    /// What `dep` must be pinned to in `toml`; `None` when `toml` does not pin `dep` by git.
    ///
    /// # Errors
    /// When `dep` is pinned by a kind whose half of the release is unknown, or has no pin.
    pub fn wanted(&self, toml: &str, dep: &str) -> Result<Option<String>, Error> {
        let Some(kind) = pin_kind(toml, dep)? else {
            return Ok(None);
        };
        let (value, missing) = match kind {
            Kind::Rev => (
                &self.hash,
                "pinned by commit: it wants a full 40-character commit hash",
            ),
            Kind::Tag => (&self.tag, "pinned by tag: it wants a tag name"),
        };
        value.clone().map(Some).ok_or_else(|| {
            let known = self.hash.as_deref().or(self.tag.as_deref()).unwrap_or("");
            Error::Run(format!("{dep} is {missing}, and release {known} has none"))
        })
    }
}
