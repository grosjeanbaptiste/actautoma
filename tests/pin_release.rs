//! `pin_release`: one release of a dependency, as a commit and its tag, and the value each kind
//! of pin wants from it.

use actautoma::pin_release::Release;

const H: &str = "2222222222222222222222222222222222222222";
const REV_PIN: &str = "[dependencies]\nactconf = { git = \"u\", rev = \"1111111111111111111111111111111111111111\" }\n";
const TAG_PIN: &str = "[dependencies]\nactconf = { git = \"u\", tag = \"v0.4.0\" }\n";

fn full() -> Release {
    Release {
        hash: Some(H.into()),
        tag: Some("v0.7.0".into()),
    }
}

#[test]
fn a_full_release_gives_the_hash_to_a_rev_pin_and_the_tag_to_a_tag_pin() {
    assert_eq!(full().wanted(REV_PIN, "actconf").unwrap(), Some(H.into()));
    assert_eq!(
        full().wanted(TAG_PIN, "actconf").unwrap(),
        Some("v0.7.0".into())
    );
}

#[test]
fn a_dependency_not_pinned_here_wants_nothing() {
    assert_eq!(full().wanted(TAG_PIN, "actit").unwrap(), None);
}

#[test]
fn a_hash_with_no_tag_cannot_feed_a_tag_pin_and_says_so() {
    let r = Release::from(H);
    assert_eq!(r.wanted(REV_PIN, "actconf").unwrap(), Some(H.into()));
    let e = r.wanted(TAG_PIN, "actconf").unwrap_err().to_string();
    assert!(e.contains("pinned by tag") && e.contains(H), "{e}");
}

#[test]
fn a_tag_with_no_commit_cannot_feed_a_rev_pin_and_says_so() {
    let r = Release::from("v0.7.0");
    assert_eq!(r.wanted(TAG_PIN, "actconf").unwrap(), Some("v0.7.0".into()));
    let e = r.wanted(REV_PIN, "actconf").unwrap_err().to_string();
    assert!(
        e.contains("pinned by commit") && e.contains("v0.7.0"),
        "{e}"
    );
}

#[test]
fn a_text_is_a_hash_when_it_is_a_full_hash_and_a_tag_otherwise() {
    assert_eq!(Release::from(H).hash.as_deref(), Some(H));
    assert_eq!(Release::from(H).tag, None);
    assert_eq!(Release::from("v1").tag.as_deref(), Some("v1"));
    assert_eq!(Release::from("v1").hash, None);
}
