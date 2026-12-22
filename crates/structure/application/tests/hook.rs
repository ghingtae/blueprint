//! 훅이 부르는 유스케이스의 흐름을 가짜 포트로 확인한다. 경로는 임시 폴더의 실제 경로다.

use std::error::Error;
use std::fs;
use std::path::Path;

use core_platform::{DiskDir, DiskFile, RawPath};
use structure_application::port::{Changed, ChangedFilesPort, ConfigPort, ManifestPort, ScriptPort, ScriptToolError, SyntaxPort};
use structure_application::{Checker, Outcome, in_service};
use structure_domain::{RawConfig, RawImport, RawRoot, SourceFacts, SourceKind, Unparseable};

type Check = Result<(), Box<dyn Error>>;

/// `src` 를 Python 루트로, `ordering` 을 컨텍스트로 선언한다. 글에 `broken` 이 있으면 읽지 못한다.
struct FixedConfig;

impl ConfigPort for FixedConfig {
    fn parse(&self, text: &str) -> Result<RawConfig, String> {
        if text.contains("broken") {
            return Err("틀렸다".to_owned());
        }
        Ok(RawConfig {
            keys: vec!["contexts".to_owned(), "root".to_owned()],
            generated: Some(Vec::new()),
            contexts: vec!["ordering".to_owned()],
            roots: vec![RawRoot {
                keys: vec!["path".to_owned(), "lang".to_owned()],
                path: Some("src".to_owned()),
                lang: Some("python".to_owned()),
                ..RawRoot::default()
            }],
        })
    }
}

/// 글에 `requests` 가 있으면 그 import 를 돌려준다.
struct WordSyntax;

impl SyntaxPort for WordSyntax {
    fn facts(&self, _kind: SourceKind, text: &str) -> Result<SourceFacts, Unparseable> {
        let imports = text.contains("requests").then(|| RawImport::PythonAbsolute {
            line: 1,
            dotted: vec!["requests".to_owned()],
        });
        Ok(SourceFacts {
            imports: imports.into_iter().collect(),
            ..SourceFacts::default()
        })
    }
}

/// 이 테스트의 루트는 Python 이다. 불리면 안 된다.
struct NoScripts;

impl ScriptPort for NoScripts {
    fn read(
        &self,
        _config_dir: &DiskDir,
        _root: &DiskDir,
        _files: &[DiskFile],
    ) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError> {
        Err(ScriptToolError::Failed("TypeScript 루트가 없는데 컴파일러를 불렀다".to_owned()))
    }
}

struct NoManifest;

impl ManifestPort for NoManifest {
    fn dependencies(&self, _manifest: &DiskFile, _rust_roots: &[DiskDir]) -> Result<Vec<RawImport>, String> {
        Ok(Vec::new())
    }
}

/// 설정 폴더 기준 이름들을 바뀐 파일로 답한다. `None` 이면 모른다고 답한다.
struct Says(Option<Vec<&'static str>>);

impl ChangedFilesPort for Says {
    fn changed(&self, repo: &DiskDir) -> Changed {
        match &self.0 {
            Some(names) => Changed::Files(names.iter().map(|name| repo.join_raw(name)).collect()),
            None => Changed::Unknown,
        }
    }
}

const CHECKER: Checker<'static> = Checker {
    config: &FixedConfig,
    syntax: &WordSyntax,
    scripts: &NoScripts,
    manifest: &NoManifest,
};

fn service() -> Result<tempfile::TempDir, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    write(tmp.path(), "src/ordering/domain/dirty.py", "import requests")?;
    write(tmp.path(), "src/ordering/domain/clean.py", "pass")?;
    Ok(tmp)
}

fn write(base: &Path, rel: &str, text: &str) -> Check {
    let path = base.join(rel);
    fs::create_dir_all(path.parent().ok_or("부모 없음")?)?;
    Ok(fs::write(path, text)?)
}

fn violations(outcome: &Outcome) -> Vec<&str> {
    match outcome {
        Outcome::Checked(report) => report.violations.iter().map(|v| v.file.as_str()).collect(),
        Outcome::Nothing | Outcome::Config(_) => vec!["검사하지 않았다"],
    }
}

#[test]
fn an_edited_file_is_checked_alone() -> Check {
    let tmp = service()?;
    let outcomes = CHECKER.check_edited(&RawPath::new(tmp.path().join("src/ordering/domain/dirty.py")))?;
    assert_eq!(
        vec![vec!["src/ordering/domain/dirty.py"]],
        outcomes.iter().map(violations).collect::<Vec<_>>()
    );
    let clean = CHECKER.check_edited(&RawPath::new(tmp.path().join("src/ordering/domain/clean.py")))?;
    assert!(matches!(clean.as_slice(), [Outcome::Checked(report)] if report.passed()));
    Ok(())
}

#[test]
fn a_missing_file_is_nothing_even_when_the_config_is_broken() -> Check {
    let tmp = service()?;
    write(tmp.path(), "archcheck.toml", "broken")?;
    let gone = CHECKER.check_edited(&RawPath::new(tmp.path().join("src/ordering/domain/gone.py")))?;
    assert!(matches!(gone.as_slice(), [Outcome::Nothing]));
    let there = CHECKER.check_edited(&RawPath::new(tmp.path().join("src/ordering/domain/clean.py")))?;
    assert!(matches!(there.as_slice(), [Outcome::Config(_)]));
    Ok(())
}

#[test]
fn after_a_shell_command_only_the_changed_files_are_checked() -> Check {
    let tmp = service()?;
    let cwd = RawPath::new(tmp.path().join("src"));
    let changed = Says(Some(vec!["src/ordering/domain/clean.py", "src/ordering/domain/gone.py"]));
    assert!(violations(&CHECKER.check_after_shell(&cwd, &changed)?).is_empty());
    let changed = Says(Some(vec!["src/ordering/domain/dirty.py"]));
    assert_eq!(
        vec!["src/ordering/domain/dirty.py"],
        violations(&CHECKER.check_after_shell(&cwd, &changed)?)
    );
    Ok(())
}

#[test]
fn not_knowing_what_changed_checks_the_whole_repo() -> Check {
    let tmp = service()?;
    let outcome = CHECKER.check_after_shell(&RawPath::new(tmp.path()), &Says(None))?;
    assert_eq!(vec!["src/ordering/domain/dirty.py"], violations(&outcome));
    Ok(())
}

#[test]
fn a_folder_without_a_config_above_it_is_not_a_service() -> Check {
    let tmp = tempfile::tempdir()?;
    if tmp.path().ancestors().any(|up| up.join("archcheck.toml").is_file()) {
        return Ok(()); // 임시 폴더 위에 archcheck.toml 이 있다
    }
    assert!(!in_service(&RawPath::new(tmp.path()))?);
    assert!(matches!(
        CHECKER.check_after_shell(&RawPath::new(tmp.path()), &Says(None))?,
        Outcome::Nothing
    ));
    let inside = service()?;
    assert!(in_service(&RawPath::new(inside.path().join("src/ordering")))?);
    Ok(())
}
