//! 임시 폴더에 실제 파일을 만들어 본다.

use std::error::Error;
use std::fs;
use std::path::Path;

use core_types::Lang;
use scaffold_application::port::{ServiceFilesPort, TemplatePort};
use scaffold_domain::{Existing, FilePlan, Inputs, NewService, plan};
use scaffold_outbound::{DiskFiles, EmbeddedTemplates};

type Check = Result<(), Box<dyn Error>>;

fn planned() -> Result<FilePlan, Box<dyn Error>> {
    let inputs = Inputs {
        name: "demo".to_owned(),
        summary: "시험".to_owned(),
        lang: Lang::Python,
        root: "app/src".to_owned(),
        contexts: vec!["ordering".to_owned()],
        python: None,
        alias: Vec::new(),
        generated: Vec::new(),
        org: "acme".to_owned(),
        harness_ref: None,
        with_claude_settings: true,
    };
    let service = NewService::new(inputs, &EmbeddedTemplates.default_harness_ref()?)?;
    Ok(plan(&service, &EmbeddedTemplates.render(service.org(), service.harness_ref())?))
}

fn everything_under(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(here) = pending.pop() {
        for entry in fs::read_dir(&here)? {
            let path = entry?.path();
            found.push(path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().replace('\\', "/"));
            if path.is_dir() {
                pending.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

#[test]
fn files_are_created_with_their_folders_and_then_found_to_be_the_same() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    let all: Vec<_> = plan.files().iter().collect();
    for file in &all {
        assert_eq!(Existing::Missing, DiskFiles.existing(tmp.path(), file)?);
    }
    let created = DiskFiles.create(tmp.path(), &all).map_err(|e| e.cause)?;
    assert_eq!(5, created.len());
    assert_eq!(Some(&tmp.path().join("archcheck.toml")), created.first());
    assert!(tmp.path().join(".github").join("workflows").join("arch.yml").is_file());
    assert_eq!(0, fs::metadata(tmp.path().join("app/src/.gitkeep"))?.len());
    for file in &all {
        assert_eq!(Existing::Same, DiskFiles.existing(tmp.path(), file)?);
    }
    Ok(())
}

#[test]
fn a_file_with_other_content_or_a_folder_in_the_way_is_different() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    fs::write(tmp.path().join("CLAUDE.md"), "기존 내용")?;
    fs::create_dir_all(tmp.path().join("archcheck.toml"))?;
    let state = |name: &str| -> Result<Existing, Box<dyn Error>> {
        let file = plan.files().iter().find(|f| f.path.as_str() == name).ok_or("계획에 없는 파일")?;
        Ok(DiskFiles.existing(tmp.path(), file)?)
    };
    assert_eq!(Existing::Different, state("CLAUDE.md")?);
    assert_eq!(Existing::Different, state("archcheck.toml")?);
    assert_eq!(Existing::Missing, state("app/src/.gitkeep")?);
    Ok(())
}

/// `.github` 자리에 파일이 있으면 그 아래 폴더를 만들지 못한다. 앞서 만든 파일과 폴더를 지워야 한다.
#[test]
fn a_failure_midway_removes_what_this_run_created() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    fs::write(tmp.path().join(".github"), "폴더가 아니다")?;
    let all: Vec<_> = plan.files().iter().collect();
    let failure = DiskFiles.create(tmp.path(), &all).expect_err("만들지 못해야 한다");
    assert!(failure.cause.contains("arch.yml"), "{}", failure.cause);
    assert!(failure.left_behind.is_empty());
    assert_eq!(vec![".github"], everything_under(tmp.path())?);
    Ok(())
}

#[test]
fn an_existing_file_is_never_overwritten() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    fs::write(tmp.path().join("CLAUDE.md"), "기존 내용")?;
    let all: Vec<_> = plan.files().iter().collect();
    assert!(DiskFiles.create(tmp.path(), &all).is_err());
    assert_eq!("기존 내용", fs::read_to_string(tmp.path().join("CLAUDE.md"))?);
    assert_eq!(vec!["CLAUDE.md"], everything_under(tmp.path())?);
    Ok(())
}
