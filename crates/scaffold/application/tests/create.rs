//! 유스케이스의 흐름을 가짜 포트로 확인한다. 어느 단계에서 멈추고 무엇을 만들라고 시키는지 본다.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use core_platform::DiskDir;
use core_types::Lang;
use scaffold_application::port::{ConfigRulePort, CreateFailure, ServiceFilesPort, StructureCheckPort, TemplatePort, Transcript};
use scaffold_application::{CreateError, CreateService, Request};
use scaffold_domain::{Existing, Inputs, PlannedFile, Templates};

struct FixedTemplates;

impl TemplatePort for FixedTemplates {
    fn default_harness_ref(&self) -> Result<String, String> {
        Ok("v9.9.9".to_owned())
    }

    fn render(&self, org: &str, harness_ref: &str) -> Result<Templates, String> {
        Ok(Templates {
            workflow: format!("{org}@{harness_ref}"),
            settings: "{}".to_owned(),
            folder_names: String::new(),
        })
    }
}

/// 디스크 대신 기억한다. `already` 는 이미 있는 것, `asked` 는 만들라고 받은 경로다.
#[derive(Default)]
struct Shelf {
    already: Vec<(&'static str, Existing)>,
    unreadable: bool,
    fail_to_create: bool,
    asked: RefCell<Vec<String>>,
    workflow: RefCell<String>,
}

impl ServiceFilesPort for Shelf {
    fn existing(&self, _dir: &Path, file: &PlannedFile) -> Result<Existing, String> {
        if self.unreadable {
            return Err("권한 없음".to_owned());
        }
        let found = self.already.iter().find(|(path, _)| *path == file.path.as_str());
        Ok(found.map_or(Existing::Missing, |(_, existing)| *existing))
    }

    fn create(&self, dir: &Path, files: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
        if self.fail_to_create {
            return Err(CreateFailure {
                cause: "디스크 가득 참".to_owned(),
                placed: Vec::new(),
                partial: None,
            });
        }
        for file in files {
            self.asked.borrow_mut().push(file.path.to_string());
            if file.path.as_str().ends_with("arch.yml") {
                *self.workflow.borrow_mut() = String::from_utf8_lossy(&file.content).into_owned();
            }
        }
        Ok(files.iter().map(|file| dir.join(file.path.as_str())).collect())
    }
}

struct Rules(Result<(), &'static str>);

impl ConfigRulePort for Rules {
    fn validate(&self, _config_text: &str, _dir: &DiskDir) -> Result<(), String> {
        self.0.map_err(str::to_owned)
    }
}

/// 검사를 몇 번 불렀는지 세고 정해 둔 종료 코드를 돌려준다.
struct Checked(u8, RefCell<u32>);

impl StructureCheckPort for Checked {
    fn check(&self, _config_file: &Path) -> Transcript {
        *self.1.borrow_mut() += 1;
        Transcript {
            exit: self.0,
            ..Transcript::default()
        }
    }
}

fn request() -> Request {
    Request {
        dir: PathBuf::from("새레포"),
        inputs: Inputs {
            name: "demo".to_owned(),
            summary: "시험".to_owned(),
            lang: Lang::Python,
            framework: None,
            root: "src".to_owned(),
            contexts: vec!["ordering".to_owned()],
            python: None,
            alias: Vec::new(),
            generated: Vec::new(),
            org: "acme".to_owned(),
            harness_ref: None,
            with_claude_settings: false,
        },
    }
}

fn run(
    shelf: &Shelf,
    rules: Result<(), &'static str>,
    check: &Checked,
    request: Request,
) -> Result<scaffold_application::Created, CreateError> {
    let usecase = CreateService {
        templates: &FixedTemplates,
        files: shelf,
        rules: &Rules(rules),
        check,
    };
    usecase.create(request)
}

#[test]
fn a_new_repo_gets_every_file_and_is_checked_once() {
    let (shelf, check) = (Shelf::default(), Checked(0, RefCell::new(0)));
    let created = run(&shelf, Ok(()), &check, request()).expect("만들어야 한다");
    assert_eq!(
        vec!["archcheck.toml", "CLAUDE.md", ".github/workflows/arch.yml", "src/.gitkeep"],
        *shelf.asked.borrow()
    );
    assert_eq!(4, created.files.len());
    assert!(created.settings_left_to_a_person);
    assert_eq!(1, *check.1.borrow());
    assert_eq!("acme@v9.9.9", *shelf.workflow.borrow(), "주지 않은 버전은 템플릿의 값이다");
}

#[test]
fn a_rerun_creates_only_what_is_missing() {
    let shelf = Shelf {
        already: vec![
            ("archcheck.toml", Existing::Same),
            ("CLAUDE.md", Existing::Same),
            ("src/.gitkeep", Existing::Same),
        ],
        ..Shelf::default()
    };
    let mut asked = request();
    asked.inputs.with_claude_settings = true;
    let created = run(&shelf, Ok(()), &Checked(0, RefCell::new(0)), asked).expect("만들어야 한다");
    assert_eq!(vec![".github/workflows/arch.yml", ".claude/settings.json"], *shelf.asked.borrow());
    assert!(!created.settings_left_to_a_person);
}

#[test]
fn nothing_is_created_when_a_step_before_creation_fails() {
    let check = Checked(0, RefCell::new(0));
    let stopped = |shelf: Shelf, rules, request| {
        let error = run(&shelf, rules, &check, request).expect_err("멈춰야 한다");
        assert!(shelf.asked.borrow().is_empty(), "{error}");
        error
    };
    let mut unsafe_root = request();
    unsafe_root.inputs.root = "../shared".to_owned();
    assert!(matches!(stopped(Shelf::default(), Ok(()), unsafe_root), CreateError::Input(_)));
    assert!(matches!(
        stopped(Shelf::default(), Err("컨텍스트 이름"), request()),
        CreateError::Rule(_)
    ));
    let unreadable = Shelf {
        unreadable: true,
        ..Shelf::default()
    };
    assert!(matches!(stopped(unreadable, Ok(()), request()), CreateError::Unreadable(_)));
    let clash = Shelf {
        already: vec![("CLAUDE.md", Existing::Different)],
        ..Shelf::default()
    };
    let error = stopped(clash, Ok(()), request());
    assert_eq!("내용이 다른 파일이 이미 있어 아무것도 만들지 않았다: CLAUDE.md", error.to_string());
    assert_eq!(0, *check.1.borrow(), "만들지 않았으면 검사도 돌리지 않는다");
}

#[test]
fn a_failure_while_creating_is_reported_and_the_check_does_not_run() {
    let (shelf, check) = (
        Shelf {
            fail_to_create: true,
            ..Shelf::default()
        },
        Checked(0, RefCell::new(0)),
    );
    let error = run(&shelf, Ok(()), &check, request()).expect_err("실패해야 한다");
    assert_eq!("파일을 만들지 못해 이번에 만든 파일을 지웠다: 디스크 가득 참", error.to_string());
    assert_eq!(0, *check.1.borrow());
}

/// 만든 뒤의 구조 검사가 실패해도 유스케이스는 성공이다. 만든 파일을 되돌리지 않는다.
#[test]
fn a_failing_check_after_creation_keeps_the_files() {
    let (shelf, check) = (Shelf::default(), Checked(1, RefCell::new(0)));
    let created = run(&shelf, Ok(()), &check, request()).expect("만든 것은 남는다");
    assert_eq!(4, created.files.len());
    assert_eq!(1, created.check.exit);
}
