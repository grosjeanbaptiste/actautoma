//! `actautoma clean [--base BRANCH] [--dir DIR] [--dry-run]`: the verb over `clean::clean`.

use crate::clean::{clean, Step};
use crate::forge::{Error, Runner};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: actautoma clean [--base BRANCH] [--dir DIR] [--dry-run]";

/// # Errors
/// On an unknown option, a failed git call or a failed write.
pub fn run(
    args: &[String],
    cwd: &Path,
    runner: &dyn Runner,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let mut base = "main".to_string();
    let mut dir: PathBuf = cwd.to_path_buf();
    let mut dry = false;
    let mut rest = args.iter().skip(1);
    while let Some(option) = rest.next() {
        if option == "--dry-run" {
            dry = true;
            continue;
        }
        let value = rest.next().ok_or_else(|| Error::Run(USAGE.to_string()))?;
        match option.as_str() {
            "--base" => base.clone_from(value),
            "--dir" => dir = cwd.join(value),
            _ => return Err(Error::Run(USAGE.to_string())),
        }
    }
    let verb = if dry { "would remove" } else { "removed" };
    for step in clean(runner, &dir, &base, !dry)? {
        let line = match step {
            Step::Removed { branch, tip } => format!("{verb} {branch} {tip}"),
            Step::Kept { branch, reason } => format!("kept {branch}: {reason}"),
        };
        writeln!(out, "{line}").map_err(|e| Error::Run(e.to_string()))?;
    }
    Ok(())
}
