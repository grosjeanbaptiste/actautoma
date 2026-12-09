//! How far a release moves the version, read from Conventional Commits
//! (<https://www.conventionalcommits.org/en/v1.0.0/>): a breaking change, a
//! feature, a fix, or nothing a user would see.

/// The part of a semantic version a release increments, smallest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bump {
    /// No commit a user would see: the version stays.
    None,
    /// A fix or a performance change.
    Patch,
    /// A feature.
    Minor,
    /// A breaking change.
    Major,
}

/// What one commit message asks of the version.
pub fn bump_of(message: &str) -> Bump {
    let mut lines = message.lines();
    let subject = lines.next().unwrap_or_default();
    let breaking_footer = lines
        .any(|line| line.starts_with("BREAKING CHANGE:") || line.starts_with("BREAKING-CHANGE:"));
    let Some((head, _)) = subject.split_once(':') else {
        return Bump::None;
    };
    let bang = head.ends_with('!');
    let head = head.trim_end_matches('!');
    let kind = head.split_once('(').map_or(head, |(kind, _)| kind);
    if bang || breaking_footer {
        return Bump::Major;
    }
    match kind.to_ascii_lowercase().as_str() {
        "feat" => Bump::Minor,
        "fix" | "perf" => Bump::Patch,
        _ => Bump::None,
    }
}

/// What a release of these commits asks of the version: the largest bump any of them asks.
pub fn release_bump<'a>(messages: impl IntoIterator<Item = &'a str>) -> Bump {
    messages
        .into_iter()
        .map(bump_of)
        .max()
        .unwrap_or(Bump::None)
}

/// The version after `bump` from `name` (`MAJOR.MINOR.PATCH`); `None` when `name`
/// is not that shape. Before 1.0.0 a breaking change moves the minor part.
pub fn next_name(name: &str, bump: Bump) -> Option<String> {
    let parts: Vec<u64> = name
        .split('.')
        .map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten()
        })
        .collect::<Option<_>>()?;
    let [major, minor, patch] = parts[..] else {
        return None;
    };
    let (major, minor, patch) = match bump {
        Bump::None => (major, minor, patch),
        Bump::Patch => (major, minor, patch + 1),
        Bump::Minor => (major, minor + 1, 0),
        Bump::Major if major == 0 => (0, minor + 1, 0),
        Bump::Major => (major + 1, 0, 0),
    };
    Some(format!("{major}.{minor}.{patch}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_is_minor() {
        assert_eq!(bump_of("feat: maps offline"), Bump::Minor);
    }

    #[test]
    fn a_scoped_feature_is_minor() {
        assert_eq!(bump_of("feat(map): offline"), Bump::Minor);
    }

    #[test]
    fn a_fix_is_patch() {
        assert_eq!(bump_of("fix: crash on launch"), Bump::Patch);
    }

    #[test]
    fn a_performance_change_is_patch() {
        assert_eq!(bump_of("perf(db): index"), Bump::Patch);
    }

    #[test]
    fn housekeeping_moves_nothing() {
        for message in ["chore: deps", "docs: readme", "refactor(a): b", "test: c"] {
            assert_eq!(bump_of(message), Bump::None, "{message}");
        }
    }

    #[test]
    fn a_type_is_read_whatever_its_case() {
        assert_eq!(bump_of("FEAT: shout"), Bump::Minor);
        assert_eq!(bump_of("Fix: case"), Bump::Patch);
    }

    #[test]
    fn a_word_that_only_starts_like_a_type_is_none() {
        assert_eq!(bump_of("feature: almost"), Bump::None);
        assert_eq!(bump_of("fixed: almost"), Bump::None);
    }

    #[test]
    fn a_subject_without_a_colon_is_none() {
        assert_eq!(bump_of("fix the crash"), Bump::None);
        assert_eq!(bump_of("Merge branch 'feat/x'"), Bump::None);
    }

    #[test]
    fn a_bang_after_the_type_is_major() {
        assert_eq!(bump_of("feat!: new api"), Bump::Major);
        assert_eq!(bump_of("refactor(core)!: drop v1"), Bump::Major);
    }

    #[test]
    fn a_breaking_change_footer_is_major() {
        assert_eq!(
            bump_of("chore: x\n\nBREAKING CHANGE: config renamed"),
            Bump::Major
        );
        assert_eq!(bump_of("fix: x\n\nBREAKING-CHANGE: flag gone"), Bump::Major);
    }

    // The footer token is case-sensitive in the specification, and only a
    // footer counts: the words inside a sentence are not one.
    #[test]
    fn breaking_change_words_in_prose_are_not_a_footer() {
        assert_eq!(
            bump_of("fix: x\n\nthis is no BREAKING CHANGE: at all"),
            Bump::Patch
        );
        assert_eq!(bump_of("fix: x\n\nbreaking change: lower"), Bump::Patch);
    }

    #[test]
    fn a_release_takes_the_largest_bump() {
        assert_eq!(release_bump(["fix: a", "feat: b", "chore: c"]), Bump::Minor);
        assert_eq!(release_bump(["fix: a", "feat!: b"]), Bump::Major);
    }

    #[test]
    fn a_release_of_nothing_moves_nothing() {
        assert_eq!(release_bump([]), Bump::None);
        assert_eq!(release_bump(["chore: a"]), Bump::None);
    }

    #[test]
    fn each_bump_resets_the_smaller_parts() {
        assert_eq!(next_name("1.2.3", Bump::Patch).as_deref(), Some("1.2.4"));
        assert_eq!(next_name("1.2.3", Bump::Minor).as_deref(), Some("1.3.0"));
        assert_eq!(next_name("1.2.3", Bump::Major).as_deref(), Some("2.0.0"));
    }

    #[test]
    fn no_bump_keeps_the_version() {
        assert_eq!(next_name("1.2.3", Bump::None).as_deref(), Some("1.2.3"));
    }

    #[test]
    fn before_one_a_breaking_change_moves_the_minor_part() {
        assert_eq!(next_name("0.2.3", Bump::Major).as_deref(), Some("0.3.0"));
        assert_eq!(next_name("0.2.3", Bump::Minor).as_deref(), Some("0.3.0"));
        assert_eq!(next_name("0.2.3", Bump::Patch).as_deref(), Some("0.2.4"));
    }

    #[test]
    fn parts_are_numbers_not_digits() {
        assert_eq!(next_name("1.9.19", Bump::Patch).as_deref(), Some("1.9.20"));
        assert_eq!(next_name("1.19.0", Bump::Minor).as_deref(), Some("1.20.0"));
    }

    #[test]
    fn a_name_of_another_shape_has_no_next() {
        for name in [
            "1.2",
            "1.2.3.4",
            "a.b.c",
            "1.2.3-beta.1",
            "",
            "1..3",
            "1.+2.3",
        ] {
            assert_eq!(next_name(name, Bump::Patch), None, "{name}");
        }
    }
}
