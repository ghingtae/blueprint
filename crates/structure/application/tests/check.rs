//! 유스케이스의 흐름을 가짜 포트로 확인한다. 경로는 임시 폴더의 실제 경로다(디스크 표기 경로는 가짜로 만들 수 없다).

use std::cell::RefCell;
use std::error::Error;
use std::fs;
use std::path::Path;

use core_platform::{DiskDir, DiskFile, RawPath};
use core_types::RuleId;
use structure_application::port::{ConfigPort, ManifestPort, ScriptPort, ScriptToolError, SyntaxPort};
use structure_application::{CheckError, CheckRequest, Checker, validate_config_text};
use structure_domain::{RawConfig, RawImport, RawRoot, SourceFacts, SourceKind, Unparseable};

type Check = Result<(), Box<dyn Error>>;

/// 글이 무엇이든 `src` 를 `lang` 루트로, `ordering` 을 컨텍스트로 선언한 설정을 돌려준다.
struct FixedConfig(&'static str);

impl ConfigPort for FixedConfig {
    fn parse(&self, text: &str) -> Result<RawConfig, String> {
        if text.contains("broken") {
            return Err("3번째 줄이 틀렸다".to_owned());
        }
        Ok(RawConfig {
            keys: vec!["contexts".to_owned(), "root".to_owned()],
            generated: Some(Vec::new()),
            contexts: vec!["ordering".to_owned()],
            roots: vec![RawRoot {
                keys: vec!["path".to_owned(), "lang".to_owned()],
                path: Some("src".to_owned()),
                lang: Some(self.0.to_owned()),
                ..RawRoot::default()
            }],
        })
    }
}

/// 글에 `requests` 가 있으면 그 import 를, `syntax error` 가 있으면 3번째 줄의 오류를 돌려준다. 읽은 글을 적어 둔다.
#[derive(Default)]
struct ScriptedSyntax {
    read: RefCell<Vec<String>>,
}

impl SyntaxPort for ScriptedSyntax {
    fn facts(&self, _kind: SourceKind, text: &str) -> Result<SourceFacts, Unparseable> {
        self.read.borrow_mut().push(text.to_owned());
        if text.contains("syntax error") {
            return Err(Unparseable {
                line: 3,
                message: "여기가 틀렸다".to_owned(),
            });
        }
        let imports = text.contains("requests").then(|| RawImport::PythonAbsolute {
            line: 7,
            dotted: vec!["requests".to_owned()],
        });
        Ok(SourceFacts {
            imports: imports.into_iter().collect(),
            ..SourceFacts::default()
        })
    }
}

/// TypeScript 루트가 없는 테스트의 컴파일러. 불리면 안 된다.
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

/// 컴파일러 흉내. 실행마다 넘겨받은 파일 이름을 적는다. `pg.ts` 는 1행에서 pg 를 쓰고 2행에 빈 catch 가 있다. `broken.ts` 는 4행이 틀렸다.
/// 이름이 `crash` 로 시작하는 파일이 든 실행은 통째로 실패한다. `installed` 가 거짓이면 컴파일러가 없다.
struct ScriptedCompiler {
    installed: bool,
    runs: RefCell<Vec<Vec<String>>>,
}

impl ScriptedCompiler {
    fn new(installed: bool) -> Self {
        Self {
            installed,
            runs: RefCell::default(),
        }
    }
}

impl ScriptPort for ScriptedCompiler {
    fn read(
        &self,
        _config_dir: &DiskDir,
        _root: &DiskDir,
        files: &[DiskFile],
    ) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError> {
        let names: Vec<String> = files.iter().map(|file| file.file_name().to_string_lossy().into_owned()).collect();
        self.runs.borrow_mut().push(names.clone());
        if !self.installed {
            return Err(ScriptToolError::Unavailable("컴파일러가 없다".to_owned()));
        }
        if let Some(name) = names.iter().find(|name| name.starts_with("crash")) {
            return Err(ScriptToolError::Failed(format!("{name} 에서 멈췄다")));
        }
        let read = |name: &String| match name.as_str() {
            "broken.ts" => Err(Unparseable {
                line: 4,
                message: "여기가 틀렸다".to_owned(),
            }),
            "pg.ts" => Ok(SourceFacts {
                imports: vec![RawImport::Specifier {
                    line: 1,
                    text: "pg".to_owned(),
                }],
                empty_catches: vec![2],
                package: None,
            }),
            _ => Ok(SourceFacts::default()),
        };
        Ok(names.iter().map(read).collect())
    }
}

fn script_service() -> Result<tempfile::TempDir, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    for name in ["broken.ts", "pg.ts", "plain.ts"] {
        write(tmp.path(), &format!("src/ordering/domain/{name}"), "")?;
    }
    write(tmp.path(), "src/utils/misplaced.ts", "")?;
    Ok(tmp)
}

fn rules_found(report: &structure_application::Report) -> Vec<(RuleId, &str, u32)> {
    let mut got: Vec<(RuleId, &str, u32)> = report
        .violations
        .iter()
        .map(|v| (v.rule, v.file.as_str(), v.line_number()))
        .collect();
    got.sort();
    got
}

#[test]
fn a_typescript_root_goes_to_the_compiler_in_one_run() -> Check {
    let tmp = script_service()?;
    let compiler = ScriptedCompiler::new(true);
    let checker = Checker {
        config: &FixedConfig("typescript"),
        syntax: &ScriptedSyntax::default(),
        scripts: &compiler,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]))?;
    let want = [
        (RuleId::A02, "src/utils/misplaced.ts", 0),
        (RuleId::A08, "src/ordering/domain/pg.ts", 1),
        (RuleId::A12, "src/ordering/domain/broken.ts", 4),
        (RuleId::L01, "src/ordering/domain/pg.ts", 2),
    ];
    assert_eq!(want.as_slice(), rules_found(&report).as_slice());
    assert!(report.gaps.is_empty());
    assert_eq!(
        vec![vec!["broken.ts", "pg.ts", "plain.ts", "misplaced.ts"]],
        *compiler.runs.borrow()
    );

    let report = checker.check(&request(tmp.path(), &["src/ordering/domain/pg.ts", "src/ordering/domain/plain.ts"]))?;
    assert_eq!(2, report.violations.len());
    assert_eq!(
        Some(&vec!["pg.ts".to_owned(), "plain.ts".to_owned()]),
        compiler.runs.borrow().last()
    );
    Ok(())
}

#[test]
fn a_missing_compiler_is_asked_once_and_the_run_does_not_pass() -> Check {
    use structure_application::GapKind;

    let tmp = script_service()?;
    let compiler = ScriptedCompiler::new(false);
    let checker = Checker {
        config: &FixedConfig("typescript"),
        syntax: &ScriptedSyntax::default(),
        scripts: &compiler,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]))?;
    assert_eq!(
        [(RuleId::A02, "src/utils/misplaced.ts", 0)].as_slice(),
        rules_found(&report).as_slice(),
        "자리는 컴파일러 없이도 본다"
    );
    let gaps: Vec<(GapKind, &str)> = report.gaps.iter().map(|gap| (gap.kind, gap.reason.as_str())).collect();
    assert_eq!(vec![(GapKind::Tool, "컴파일러가 없다")], gaps);
    assert!(!report.passed());
    assert_eq!(1, compiler.runs.borrow().len(), "없는 컴파일러를 파일마다 다시 부르지 않는다");
    Ok(())
}

#[test]
fn a_run_that_fails_is_retried_file_by_file() -> Check {
    let tmp = script_service()?;
    write(tmp.path(), "src/ordering/domain/crash.ts", "")?;
    let compiler = ScriptedCompiler::new(true);
    let checker = Checker {
        config: &FixedConfig("typescript"),
        syntax: &ScriptedSyntax::default(),
        scripts: &compiler,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]))?;
    assert_eq!(
        4,
        report.violations.len(),
        "멈춘 파일 말고는 전부 판정한다: {:?}",
        report.violations
    );
    let reasons: Vec<&str> = report.gaps.iter().map(|gap| gap.reason.as_str()).collect();
    assert_eq!(vec!["crash.ts 에서 멈췄다"], reasons);
    let runs = compiler.runs.borrow();
    assert_eq!(Some(5), runs.first().map(Vec::len));
    assert!(runs.iter().skip(1).all(|run| run.len() == 1), "{runs:?}");
    assert_eq!(5, runs.len(), "자리가 틀린 파일은 다시 묻지 않는다: {runs:?}");
    Ok(())
}

struct FailingManifest;

impl ManifestPort for FailingManifest {
    fn dependencies(&self, _manifest: &DiskFile, _rust_roots: &[DiskDir]) -> Result<Vec<RawImport>, String> {
        Err("표가 닫히지 않았다".to_owned())
    }
}

fn write(base: &Path, rel: &str, text: &str) -> Result<(), Box<dyn Error>> {
    let path = base.join(rel);
    fs::create_dir_all(path.parent().ok_or("부모 없음")?)?;
    Ok(fs::write(path, text)?)
}

fn request(base: &Path, files: &[&str]) -> CheckRequest {
    CheckRequest {
        cwd: RawPath::new(base),
        config: None,
        files: files.iter().map(|f| RawPath::new(base.join(f))).collect(),
        langs: Vec::new(),
    }
}

#[test]
fn the_whole_repo_is_read_and_each_failure_becomes_a_violation() -> Check {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    write(tmp.path(), "src/ordering/domain/a.py", "import requests")?;
    write(tmp.path(), "src/ordering/domain/b.py", "syntax error")?;
    write(tmp.path(), "src/ordering/domain/c.py", "\u{feff}pass")?;
    write(tmp.path(), "src/ordering/domain/node_modules/skipped.py", "import requests")?;
    write(tmp.path(), "src/ordering/domain/notes.md", "import requests")?;
    fs::write(tmp.path().join("src/ordering/domain/d.py"), b"\xff")?;
    let syntax = ScriptedSyntax::default();
    let checker = Checker {
        config: &FixedConfig("python"),
        syntax: &syntax,
        scripts: &NoScripts,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]))?;
    let mut got: Vec<(RuleId, &str, u32)> = report
        .violations
        .iter()
        .map(|v| (v.rule, v.file.as_str(), v.line_number()))
        .collect();
    got.sort();
    let want = [
        (RuleId::A08, "src/ordering/domain/a.py", 7),
        (RuleId::A12, "src/ordering/domain/b.py", 3),
        (RuleId::A12, "src/ordering/domain/d.py", 0),
    ];
    assert_eq!(want.as_slice(), got.as_slice());
    assert!(report.gaps.is_empty());
    assert_eq!(
        vec!["import requests", "syntax error", "pass"],
        *syntax.read.borrow(),
        "경로 순으로, BOM 을 떼고, 제외 폴더와 다른 확장자는 읽지 않는다"
    );
    Ok(())
}

#[test]
fn given_files_are_checked_once_and_missing_ones_are_skipped() -> Check {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    write(tmp.path(), "src/ordering/domain/a.py", "import requests")?;
    write(tmp.path(), "src/ordering/domain/b.py", "import requests")?;
    let syntax = ScriptedSyntax::default();
    let checker = Checker {
        config: &FixedConfig("python"),
        syntax: &syntax,
        scripts: &NoScripts,
        manifest: &FailingManifest,
    };
    let files = [
        "src/ordering/domain/a.py",
        "src/ordering/domain/./a.py",
        "src/ordering/domain/gone.py",
        "src/ordering/domain",
        "outside.py",
    ];
    let report = checker.check(&request(tmp.path(), &files))?;
    assert_eq!(1, report.violations.len());
    assert_eq!(1, syntax.read.borrow().len(), "b.py 는 주지 않았다");
    Ok(())
}

#[test]
fn a_manifest_that_cannot_be_read_is_a12_on_that_crate() -> Check {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    write(tmp.path(), "src/ordering/domain/Cargo.toml", "")?;
    write(tmp.path(), "src/ordering/domain/src/lib.rs", "")?;
    write(tmp.path(), "src/ordering/application/src/lib.rs", "")?;
    write(tmp.path(), "src/Cargo.toml", "")?;
    let checker = Checker {
        config: &FixedConfig("rust"),
        syntax: &ScriptedSyntax::default(),
        scripts: &NoScripts,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]))?;
    let mut got: Vec<(RuleId, &str)> = report.violations.iter().map(|v| (v.rule, v.file.as_str())).collect();
    got.sort();
    let want = [
        (RuleId::A01, "src/ordering/application/src/lib.rs"),
        (RuleId::A12, "src/ordering/domain/Cargo.toml"),
    ];
    assert_eq!(
        want.as_slice(),
        got.as_slice(),
        "계층 밖의 Cargo.toml 은 읽지 않고, Cargo.toml 없는 계층의 .rs 는 A01 이다"
    );
    Ok(())
}

#[test]
fn a_config_that_cannot_be_trusted_stops_the_check() -> Check {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "broken")?;
    let checker = Checker {
        config: &FixedConfig("python"),
        syntax: &ScriptedSyntax::default(),
        scripts: &NoScripts,
        manifest: &FailingManifest,
    };
    let unreadable = checker.check(&request(tmp.path(), &[]));
    assert!(
        matches!(&unreadable, Err(CheckError::Config(e)) if e.to_string() == "archcheck.toml 를 읽을 수 없다: 3번째 줄이 틀렸다"),
        "{unreadable:?}"
    );
    write(tmp.path(), "archcheck.toml", "")?;
    let no_root = checker.check(&request(tmp.path(), &[]));
    assert!(
        matches!(&no_root, Err(CheckError::Config(e)) if e.to_string().contains("'src' 폴더가 없다")),
        "{no_root:?}"
    );
    let dir = RawPath::new(tmp.path()).on_disk()?;
    assert!(
        validate_config_text(&FixedConfig("python"), "", &dir, "archcheck.toml").is_ok(),
        "만들기 전의 설정은 루트 폴더가 없어도 된다"
    );
    assert!(validate_config_text(&FixedConfig("cobol"), "", &dir, "archcheck.toml").is_err());
    let nowhere = tempfile::tempdir()?;
    assert!(matches!(checker.check(&request(nowhere.path(), &[])), Err(CheckError::NoConfig)));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_is_a_gap_and_not_a_pass() -> Check {
    use std::os::unix::fs::PermissionsExt;

    use structure_application::GapKind;

    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "archcheck.toml", "")?;
    write(tmp.path(), "src/ordering/domain/locked/a.py", "import requests")?;
    let locked = tmp.path().join("src/ordering/domain/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let readable_anyway = fs::read_dir(&locked).is_ok();
    let checker = Checker {
        config: &FixedConfig("python"),
        syntax: &ScriptedSyntax::default(),
        scripts: &NoScripts,
        manifest: &FailingManifest,
    };
    let report = checker.check(&request(tmp.path(), &[]));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    let report = report?;
    if readable_anyway {
        return Ok(());
    }
    assert!(!report.passed() && report.violations.is_empty());
    assert_eq!(vec![GapKind::Unlistable], report.gaps.iter().map(|g| g.kind).collect::<Vec<_>>());
    Ok(())
}
