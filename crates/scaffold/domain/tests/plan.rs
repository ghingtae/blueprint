//! 입력 검증과 만들 파일의 내용. 값만 넣는다.

use core_types::Lang;
use scaffold_domain::{Existing, InputError, Inputs, NewService, Templates, plan, template_harness_ref, to_create};

fn inputs() -> Inputs {
    Inputs {
        name: "demo".to_owned(),
        summary: "시험 서비스".to_owned(),
        lang: Lang::TypeScript,
        framework: None,
        root: "src".to_owned(),
        contexts: vec!["ordering=주문".to_owned(), "report".to_owned()],
        python: None,
        alias: vec!["@/=".to_owned()],
        generated: vec!["src/*/adapter/outbound/generated/**".to_owned()],
        org: "acme".to_owned(),
        harness_ref: None,
        with_claude_settings: false,
    }
}

fn templates() -> Templates {
    Templates {
        workflow: "workflow".to_owned(),
        settings: "settings".to_owned(),
        folder_names: "## 폴더 이름\n\n- 규칙".to_owned(),
    }
}

fn paths(service: &NewService) -> Result<Vec<String>, InputError> {
    Ok(plan(service, &templates())?.files().iter().map(|f| f.path.to_string()).collect())
}

fn rooted(root: &str) -> Result<NewService, InputError> {
    let root = root.to_owned();
    NewService::new(Inputs { root, ..inputs() }, "v0.2.0")
}

/// 28차 리뷰 6번. `src/` 와 `app/./src` 는 받는 입력이다. 조각을 그대로 두면 같은 폴더를 두 번 만든다.
#[test]
fn a_root_written_with_empty_or_dot_parts_plans_the_same_file_as_the_plain_one() -> Result<(), InputError> {
    for (root, keep) in [
        ("src/", "src/.gitkeep"),
        ("src//", "src/.gitkeep"),
        ("app/./src", "app/src/.gitkeep"),
    ] {
        assert_eq!(Some(keep), paths(&rooted(root)?)?.get(3).map(String::as_str), "{root}");
    }
    Ok(())
}

/// 28차 리뷰 7번. 만들 파일의 자리를 폴더로도 쓰는 계획은 만들기 전에 거절한다. 대소문자만 다른 이름도 같은 자리다.
#[test]
fn a_root_that_sits_on_a_file_to_create_is_rejected_before_anything_is_made() -> Result<(), InputError> {
    for root in ["archcheck.toml", "CLAUDE.md", "claude.md/src", "archcheck.toml/./x/"] {
        let refused = plan(&rooted(root)?, &templates()).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(refused.contains("한 자리를 다툰다"), "{root}: {refused}");
    }
    assert!(plan(&rooted("claude")?, &templates()).is_ok());
    Ok(())
}

/// 29차 리뷰 2번. Windows 는 이름 끝의 점을 지워 `CLAUDE.md.` 와 `CLAUDE.md` 를 한 자리로 연다. 모든 OS 에서 같은 계획을 거절한다.
#[test]
fn a_root_that_differs_from_a_file_to_create_only_by_trailing_dots_is_rejected() -> Result<(), InputError> {
    for root in ["CLAUDE.md.", "archcheck.toml../src", "claude.MD./x"] {
        let refused = plan(&rooted(root)?, &templates()).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(refused.contains("한 자리를 다툰다"), "{root}: {refused}");
    }
    Ok(())
}

fn text_of(service: &NewService, path: &str) -> Result<String, Box<dyn std::error::Error>> {
    let plan = plan(service, &templates())?;
    let file = plan
        .files()
        .iter()
        .find(|file| file.path.as_str() == path)
        .ok_or(format!("계획에 {path} 가 없다"))?;
    Ok(String::from_utf8(file.content.clone())?)
}

#[test]
fn the_config_declares_contexts_root_and_alias() -> Result<(), Box<dyn std::error::Error>> {
    let service = NewService::new(inputs(), "v0.2.0")?;
    assert_eq!(
        "contexts = [\"ordering\", \"report\"]\ngenerated = [\"src/*/adapter/outbound/generated/**\"]\n\n[[root]]\npath = \"src\"\nlang = \"typescript\"\nalias = { \"@/\" = \"\" }\n",
        service.config_text()
    );
    let python = NewService::new(
        Inputs {
            lang: Lang::Python,
            python: Some("3.12".to_owned()),
            alias: Vec::new(),
            generated: Vec::new(),
            ..inputs()
        },
        "v0.2.0",
    )?;
    assert_eq!(
        "contexts = [\"ordering\", \"report\"]\n\n[[root]]\npath = \"src\"\nlang = \"python\"\npython = \"3.12\"\n",
        python.config_text()
    );
    let next = NewService::new(
        Inputs {
            framework: Some("next".to_owned()),
            generated: Vec::new(),
            ..inputs()
        },
        "v0.2.0",
    )?;
    assert_eq!(
        "contexts = [\"ordering\", \"report\"]\n\n[[root]]\npath = \"src\"\nlang = \"typescript\"\nframework = \"next\"\nalias = { \"@/\" = \"\" }\n",
        next.config_text()
    );
    Ok(())
}

#[test]
fn the_guide_lists_contexts_and_the_commands_of_the_language() -> Result<(), Box<dyn std::error::Error>> {
    let guide = text_of(&NewService::new(inputs(), "v0.2.0")?, "CLAUDE.md")?;
    assert!(
        guide.starts_with("# demo\n\n시험 서비스\n\n이 레포는 팀 공통 아키텍처를 쓴다."),
        "{guide}"
    );
    assert!(guide.contains("소스 루트는 `src` 다."));
    assert!(guide.contains(
        "\n- `ordering`: 주문\n- `report`\n\n## 폴더 이름\n\n- 규칙\n\n## 명령\n\n- 빌드: `npm run build`\n- 테스트: `npm test`\n- 구조 검사: `<blueprint>/bin/bcode check`\n"
    ));
    Ok(())
}

#[test]
fn the_settings_file_is_planned_only_when_asked() -> Result<(), Box<dyn std::error::Error>> {
    let plain = NewService::new(inputs(), "v0.2.0")?;
    assert_eq!(
        vec!["archcheck.toml", "CLAUDE.md", ".github/workflows/arch.yml", "src/.gitkeep"],
        paths(&plain)?
    );
    let asked = NewService::new(
        Inputs {
            with_claude_settings: true,
            ..inputs()
        },
        "v0.2.0",
    )?;
    assert_eq!(Some(".claude/settings.json"), paths(&asked)?.last().map(String::as_str));
    assert_eq!("settings", text_of(&asked, ".claude/settings.json")?);
    Ok(())
}

#[test]
fn unsafe_inputs_are_rejected() {
    let rejected = |change: &dyn Fn(&mut Inputs)| {
        let mut inputs = inputs();
        change(&mut inputs);
        NewService::new(inputs, "v0.2.0").is_err()
    };
    for root in ["../shared", "/abs/src", "src\\test", "a/../b", ".", "", "src dir", "src\n"] {
        assert!(rejected(&|i| i.root = root.to_owned()), "root {root:?}");
    }
    for name in ["", "-x", "a b", "a/b", "이름", "demo\n"] {
        assert!(rejected(&|i| i.name = name.to_owned()), "name {name:?}");
        assert!(rejected(&|i| i.org = name.to_owned()), "org {name:?}");
    }
    assert!(rejected(&|i| i.harness_ref = Some("v1\"x".to_owned())));
    assert!(rejected(&|i| i.generated = vec!["src/../../x/**".to_owned()]));
    assert!(rejected(&|i| i.alias = vec!["@/".to_owned()]));
    assert!(!rejected(&|i| i.harness_ref = Some("release/v0.3.0-rc.1".to_owned())));
    assert!(!rejected(&|i| i.root = "app/src/main/java".to_owned()));
}

#[test]
fn the_default_harness_version_is_the_one_in_the_template() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        Some("v0.2.0"),
        template_harness_ref("jobs:\n  arch:\n    with:\n      harness_ref: v0.2.0\n")
    );
    assert_eq!(None, template_harness_ref("jobs: {}\n"));
    assert_eq!("v9", NewService::new(inputs(), "v9")?.harness_ref());
    let given = Inputs {
        harness_ref: Some("v1".to_owned()),
        ..inputs()
    };
    assert_eq!("v1", NewService::new(given, "v9")?.harness_ref());
    Ok(())
}

#[test]
fn same_files_are_left_alone_and_one_different_file_stops_everything() -> Result<(), Box<dyn std::error::Error>> {
    let plan = plan(&NewService::new(inputs(), "v0.2.0")?, &templates())?;
    let names = |files: Vec<&scaffold_domain::PlannedFile>| -> Vec<String> { files.iter().map(|f| f.path.to_string()).collect() };
    let all_missing = [Existing::Missing; 4];
    assert_eq!(4, to_create(&plan, &all_missing).map(names).unwrap_or_default().len());
    let rerun = [Existing::Same; 4];
    assert_eq!(Ok(Vec::new()), to_create(&plan, &rerun).map(names));
    let partial = [Existing::Same, Existing::Same, Existing::Missing, Existing::Same];
    assert_eq!(
        Ok(vec![".github/workflows/arch.yml".to_owned()]),
        to_create(&plan, &partial).map(names)
    );
    let clash = [Existing::Missing, Existing::Different, Existing::Missing, Existing::Different];
    let differing = to_create(&plan, &clash)
        .map(names)
        .map_err(|paths| paths.iter().map(ToString::to_string).collect::<Vec<_>>());
    assert_eq!(Err(vec!["CLAUDE.md".to_owned(), "src/.gitkeep".to_owned()]), differing);
    Ok(())
}
