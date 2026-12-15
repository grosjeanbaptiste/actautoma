//! actautoma — TODO: describe the crate.

pub mod binary;
pub mod branches;
pub mod bump;
pub mod catch_up;
pub mod clean;
pub mod clean_cli;
pub mod cli;
pub mod commit;
pub mod discard;
pub mod family;
pub mod forge;
pub mod gh;
mod gh_backup;
pub mod glab;
mod glab_backup;
pub mod install_records;
pub mod land;
pub mod move_dir;
mod pin_advance;
mod pin_bump;
pub mod pin_manifest;
pub mod pin_plan;
pub mod pin_propagate;
pub mod pin_propagate_cli;
pub mod pin_release;
pub mod process;
pub mod pulls;
pub mod realign_fs;
pub mod registry;
pub mod rename;
pub mod rename_file;
pub mod ship;
pub mod ship_ci;
pub mod version_cli;
pub mod version_file;
pub mod worktree_links;

/// Moved to `actpath` (ADR 0001); re-exported so existing `actautoma::realign` users keep working.
pub use actpath::realign;

#[cfg(test)]
mod testing;

/// Compiles the README examples so the documented API cannot drift from the code.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }
}
