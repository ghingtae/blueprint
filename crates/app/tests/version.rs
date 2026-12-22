//! `bcode version` 이 이 실행 파일의 출처를 말한다.

mod common;

use std::fs;
use std::process::Command;

use common::{Check, bcode, repo, stdout};
use sha2::{Digest, Sha256};

#[test]
fn version_names_the_commit_the_rules_and_the_target() -> Check {
    let output = bcode().args(["version", "--json"]).output()?;
    assert_eq!(Some(0), output.status.code());
    let data: serde_json::Value = serde_json::from_str(&stdout(&output))?;
    let text = |key: &str| data.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();

    assert_eq!(env!("CARGO_PKG_VERSION"), text("version"));
    let rules = fs::read(repo().join("rules/rules.toml"))?;
    let digest: String = Sha256::digest(&rules).iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(digest, text("rules_sha256"), "실행 파일의 규칙 표가 rules/rules.toml 과 다르다");
    assert!(!text("target").is_empty() && text("target") != "unknown");

    let head = Command::new("git").arg("-C").arg(repo()).args(["rev-parse", "HEAD"]).output();
    if let Ok(head) = head
        && head.status.success()
    {
        assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), text("commit"));
    }

    let plain = stdout(&bcode().arg("version").output()?);
    for value in [text("version"), text("commit"), text("rules_sha256"), text("target")] {
        assert!(plain.contains(&value), "{plain}");
    }
    Ok(())
}

#[test]
fn version_rejects_an_argument_it_does_not_know() -> Check {
    let output = bcode().args(["version", "--yaml"]).output()?;
    assert_eq!(Some(2), output.status.code());
    Ok(())
}
