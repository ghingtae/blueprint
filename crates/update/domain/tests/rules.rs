//! 버전, 견주기, 하루에 한 번이라는 규칙.

use std::time::{Duration, SystemTime};

use update_domain::{Repository, Update, Version, due, newest};

#[test]
fn only_three_short_runs_of_ascii_digits_are_a_version() {
    for text in ["0.2.10", "999999.0.0", "01.0.0"] {
        assert!(Version::parse(text).is_some(), "{text}");
    }
    for text in [
        "",
        "1.0",
        "1.0.0.0",
        "0.2.4-rc.1",
        "v1.0.0",
        "1.0.0\n",
        "1.0.0\nx",
        "1000000.0.0",
        "+1.0.0",
        "1..0",
        "1.0.0\u{1b}[31m",
        "١.0.0",
    ] {
        assert!(Version::parse(text).is_none(), "{text:?}");
    }
}

#[test]
fn versions_are_compared_as_numbers() {
    let between = |current, found| Some(Update::between(Version::parse(current)?, Version::parse(found)?).is_some());
    assert_eq!(Some(true), between("0.9.0", "0.10.0"));
    assert_eq!(Some(false), between("0.10.0", "0.9.0"));
    assert_eq!(Some(false), between("1.0.0", "01.0.0"));
}

#[test]
fn other_names_are_ignored_and_the_first_of_equals_wins() {
    let found = newest(["99.0", "v99.0.0", "99.0.0.tmp", ".DS_Store", "01.2.0", "1.2.0", "1.1.0"]);
    assert_eq!(Some("01.2.0"), found.as_ref().map(Version::text));
    assert!(newest(["asked"]).is_none());
}

#[test]
fn only_a_github_repository_address_names_whom_to_ask() {
    let found = Repository::parse("https://github.com/acme/tool-rust-blueprint-bcode");
    assert_eq!(
        Some(("acme", "tool-rust-blueprint-bcode")),
        found.as_ref().map(|r| (r.owner(), r.name()))
    );
    for url in [
        "None",
        "http://github.com/a/b",
        "https://github.com/a",
        "https://github.com/a/b/c",
        "https://github.com/a/b\n",
        "https://github.com//b",
        "https://github.com/a/b?x",
    ] {
        assert_eq!(None, Repository::parse(url), "{url:?}");
    }
}

#[test]
fn asks_again_after_a_day_or_when_the_record_is_from_the_future() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let day = Duration::from_secs(24 * 60 * 60);
    assert!(due(None, now));
    assert!(!due(Some(now), now));
    assert!(!due(now.checked_sub(day - Duration::from_secs(1)), now));
    assert!(due(now.checked_sub(day), now));
    assert!(due(now.checked_add(Duration::from_secs(1)), now));
}
