//! The version a manifest declares: `version: 1.4.0+3508` in a Dart
//! `pubspec.yaml`, `version = "1.4.0"` under `[package]` in a `Cargo.toml`.
//! Only the name (`1.4.0`) is read and rewritten; a build number stays.

use std::path::Path;

/// A kind of manifest that declares a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manifest {
    /// A Dart or Flutter `pubspec.yaml`.
    Pubspec,
    /// A Rust `Cargo.toml`.
    Cargo,
}

impl Manifest {
    /// The kind of the manifest at `path`, by its file name.
    pub fn of(path: &Path) -> Option<Manifest> {
        match path.file_name()?.to_str()? {
            "pubspec.yaml" => Some(Manifest::Pubspec),
            "Cargo.toml" => Some(Manifest::Cargo),
            _ => None,
        }
    }

    /// The version name `text` declares.
    pub fn name(self, text: &str) -> Option<String> {
        let (start, end) = self.name_span(text)?;
        Some(text[start..end].to_string())
    }

    /// `text` declaring `name` instead; `None` when it declares no version.
    pub fn with_name(self, text: &str, name: &str) -> Option<String> {
        let (start, end) = self.name_span(text)?;
        Some(format!("{}{name}{}", &text[..start], &text[end..]))
    }

    /// Where in `text` the version name lies, as byte offsets.
    fn name_span(self, text: &str) -> Option<(usize, usize)> {
        let mut offset = 0;
        let mut section = "";
        for line in text.split_inclusive('\n') {
            let at = offset;
            offset += line.len();
            let trimmed = line.trim_end();
            if trimmed.starts_with('[') {
                section = trimmed;
                continue;
            }
            let value = match self {
                Manifest::Pubspec => trimmed.strip_prefix("version:"),
                Manifest::Cargo if section == "[package]" => trimmed
                    .strip_prefix("version")
                    .and_then(|rest| rest.trim_start().strip_prefix('='))
                    .map(|rest| rest.trim_start().trim_matches('"')),
                Manifest::Cargo => None,
            };
            let Some(value) = value.map(str::trim_start) else {
                continue;
            };
            let name = value.split('+').next().unwrap_or_default();
            let start = at + (value.as_ptr() as usize - line.as_ptr() as usize);
            return Some((start, start + name.len()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUBSPEC: &str =
        "name: acteble\ndescription: x\nversion: 0.4.1+3508\n\nenvironment:\n  sdk: ^3.7.2\n";
    const CARGO: &str = "[package]\nname = \"a\"\nversion = \"1.2.3\"\nedition = \"2021\"\n\n[dependencies]\nserde_json = \"1\"\n";

    #[test]
    fn a_manifest_is_known_by_its_file_name() {
        assert_eq!(
            Manifest::of(Path::new("apps/acteble/pubspec.yaml")),
            Some(Manifest::Pubspec)
        );
        assert_eq!(Manifest::of(Path::new("Cargo.toml")), Some(Manifest::Cargo));
        assert_eq!(Manifest::of(Path::new("package.json")), None);
        assert_eq!(Manifest::of(Path::new("pubspec.yaml.bak")), None);
    }

    #[test]
    fn a_pubspec_name_leaves_the_build_out() {
        assert_eq!(Manifest::Pubspec.name(PUBSPEC).as_deref(), Some("0.4.1"));
    }

    #[test]
    fn a_pubspec_without_a_build_is_its_name() {
        assert_eq!(
            Manifest::Pubspec
                .name("name: a\nversion: 2.0.0\n")
                .as_deref(),
            Some("2.0.0")
        );
    }

    // A key indented under another one belongs to that one, not to the package.
    #[test]
    fn an_indented_version_is_not_the_package_one() {
        assert_eq!(
            Manifest::Pubspec.name("name: a\ndependencies:\n  version: 9.9.9\n"),
            None
        );
    }

    #[test]
    fn a_cargo_name_is_the_package_one() {
        assert_eq!(Manifest::Cargo.name(CARGO).as_deref(), Some("1.2.3"));
    }

    #[test]
    fn a_dependency_version_is_not_the_package_one() {
        let text = "[dependencies.serde]\nversion = \"9.9.9\"\n\n[package]\nname = \"a\"\nversion = \"1.0.0\"\n";
        assert_eq!(Manifest::Cargo.name(text).as_deref(), Some("1.0.0"));
        assert_eq!(
            Manifest::Cargo.name("[dependencies.serde]\nversion = \"9.9.9\"\n"),
            None
        );
    }

    #[test]
    fn rewriting_a_pubspec_keeps_its_build_and_every_other_line() {
        assert_eq!(
            Manifest::Pubspec.with_name(PUBSPEC, "0.5.0").as_deref(),
            Some("name: acteble\ndescription: x\nversion: 0.5.0+3508\n\nenvironment:\n  sdk: ^3.7.2\n")
        );
    }

    #[test]
    fn rewriting_a_pubspec_without_a_build_adds_none() {
        assert_eq!(
            Manifest::Pubspec
                .with_name("version: 1.0.0\n", "1.1.0")
                .as_deref(),
            Some("version: 1.1.0\n")
        );
    }

    #[test]
    fn rewriting_a_cargo_manifest_touches_only_the_package_version() {
        let text = "[dependencies.serde]\nversion = \"9.9.9\"\n\n[package]\nversion = \"1.0.0\"\n";
        assert_eq!(
            Manifest::Cargo.with_name(text, "1.1.0").as_deref(),
            Some("[dependencies.serde]\nversion = \"9.9.9\"\n\n[package]\nversion = \"1.1.0\"\n")
        );
    }

    #[test]
    fn a_manifest_without_a_version_cannot_be_rewritten() {
        assert_eq!(Manifest::Pubspec.with_name("name: a\n", "1.0.0"), None);
        assert_eq!(
            Manifest::Cargo.with_name("[package]\nname = \"a\"\n", "1.0.0"),
            None
        );
    }

    #[test]
    fn a_file_without_a_final_newline_keeps_none() {
        assert_eq!(
            Manifest::Pubspec
                .with_name("version: 1.0.0", "1.0.1")
                .as_deref(),
            Some("version: 1.0.1")
        );
    }
}
