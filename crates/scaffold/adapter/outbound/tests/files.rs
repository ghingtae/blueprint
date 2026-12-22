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

/// `.github` 자리에 파일이 있으면 그 아래에 만들지 못한다. 제자리에는 아무것도 놓지 않고 임시 폴더도 남기지 않는다.
#[test]
fn a_failure_before_anything_is_placed_leaves_the_folder_as_it_was() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    fs::write(tmp.path().join(".github"), "폴더가 아니다")?;
    let all: Vec<_> = plan.files().iter().collect();
    let failure = DiskFiles.create(tmp.path(), &all).expect_err("만들지 못해야 한다");
    assert!(failure.cause.contains("arch.yml"), "{}", failure.cause);
    assert!(failure.placed.is_empty() && failure.staging_left.is_none(), "{failure:?}");
    assert_eq!(vec![".github"], everything_under(tmp.path())?);
    Ok(())
}

const ALL_FIVE: [&str; 10] = [
    ".claude",
    ".claude/settings.json",
    ".github",
    ".github/workflows",
    ".github/workflows/arch.yml",
    "CLAUDE.md",
    "app",
    "app/src",
    "app/src/.gitkeep",
    "archcheck.toml",
];

/// 만들 폴더와 그 위의 폴더가 아직 없으면 폴더째로 한 번에 놓는다. 옆에 임시 폴더가 남지 않는다.
#[test]
fn a_folder_that_does_not_exist_yet_appears_whole() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    let repo = tmp.path().join("team").join("repo");
    let all: Vec<_> = plan.files().iter().collect();
    let created = DiskFiles.create(&repo, &all).map_err(|e| e.cause)?;
    assert_eq!(Some(&repo.join("archcheck.toml")), created.first());
    assert_eq!(ALL_FIVE.to_vec(), everything_under(&repo)?);
    assert_eq!(1, fs::read_dir(tmp.path())?.count(), "team 말고는 남은 것이 없다");
    assert_eq!(1, fs::read_dir(tmp.path().join("team"))?.count(), "repo 말고는 남은 것이 없다");
    Ok(())
}

/// 이미 있는 레포에 더한다. 있던 폴더와 그 안의 남의 파일은 그대로고, 없던 것만 놓인다.
#[test]
fn files_are_added_next_to_what_the_folder_already_holds() -> Check {
    let (tmp, plan) = (tempfile::tempdir()?, planned()?);
    fs::create_dir_all(tmp.path().join(".github/workflows"))?;
    fs::write(tmp.path().join(".github/workflows/ci.yml"), "남의 것")?;
    fs::create_dir(tmp.path().join("app"))?;
    let all: Vec<_> = plan.files().iter().collect();
    assert_eq!(5, DiskFiles.create(tmp.path(), &all).map_err(|e| e.cause)?.len());
    assert_eq!("남의 것", fs::read_to_string(tmp.path().join(".github/workflows/ci.yml"))?);
    let mut expected: Vec<&str> = ALL_FIVE.to_vec();
    expected.insert(5, ".github/workflows/ci.yml");
    assert_eq!(expected, everything_under(tmp.path())?);
    for file in &all {
        assert_eq!(Existing::Same, DiskFiles.existing(tmp.path(), file)?);
    }
    Ok(())
}

/// 만들 것이 없으면(같은 입력으로 다시 돌렸다) 임시 폴더도 만들지 않는다. 쓸 수 없는 폴더에서도 성공한다.
#[test]
fn nothing_to_create_touches_nothing() -> Check {
    let tmp = tempfile::tempdir()?;
    assert!(
        DiskFiles
            .create(&tmp.path().join("없는 폴더"), &[])
            .map_err(|e| e.cause)?
            .is_empty()
    );
    assert!(everything_under(tmp.path())?.is_empty());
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

#[cfg(unix)]
mod on_unix {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn guide(plan: &FilePlan) -> Result<&scaffold_domain::PlannedFile, Box<dyn Error>> {
        Ok(plan
            .files()
            .iter()
            .find(|f| f.path.as_str() == "CLAUDE.md")
            .ok_or("계획에 없는 파일")?)
    }

    /// 4차 리뷰 9번. 만들 자리에 FIFO 가 있으면 읽으려다 쓰는 쪽이 붙을 때까지 멈췄다. 일반 파일이 아닌 것은 읽지 않는다.
    #[test]
    fn a_special_file_in_the_way_is_different_and_is_never_read() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let fifo = tmp.path().join("CLAUDE.md");
        if !Command::new("mkfifo").arg(&fifo).status()?.success() {
            return Err("mkfifo 를 돌리지 못했다".into());
        }
        let file = guide(&plan)?.clone();
        let dir = tmp.path().to_path_buf();
        let (done, waiting) = mpsc::channel();
        std::thread::spawn(move || done.send(DiskFiles.existing(&dir, &file)));
        let found = waiting.recv_timeout(Duration::from_secs(5));
        assert_eq!(Ok(Ok(Existing::Different)), found.map_err(|_| "FIFO 를 읽으려다 멈췄다"));
        Ok(())
    }

    /// 4차 리뷰 10번. 링크가 가리키는 파일을 읽지 못한 것은 "내용이 다르다"가 아니다. 원인을 그대로 알린다.
    #[test]
    fn a_link_whose_target_cannot_be_read_is_an_error_not_a_difference() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let secret = tmp.path().join("locked.md");
        fs::write(&secret, "기존 내용")?;
        fs::set_permissions(&secret, fs::Permissions::from_mode(0o000))?;
        symlink("locked.md", tmp.path().join("CLAUDE.md"))?;
        if fs::read(&secret).is_ok() {
            return Ok(()); // root 로 돌면 권한 검사가 없다
        }
        let found = DiskFiles.existing(tmp.path(), guide(&plan)?);
        assert!(found.as_ref().is_err_and(|e| e.contains("CLAUDE.md")), "{found:?}");

        symlink("nowhere.md", tmp.path().join("archcheck.toml"))?;
        let config = plan
            .files()
            .iter()
            .find(|f| f.path.as_str() == "archcheck.toml")
            .ok_or("계획에 없는 파일")?;
        assert_eq!(
            Existing::Different,
            DiskFiles.existing(tmp.path(), config)?,
            "대상 없는 링크는 그 자리에 있는 다른 것이다"
        );
        Ok(())
    }

    /// 링크가 가리키는 일반 파일의 내용이 같으면 같은 것이다(Python 판과 같다).
    #[test]
    fn a_link_to_a_regular_file_is_compared_by_content() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let file = guide(&plan)?;
        fs::write(tmp.path().join("real.md"), &file.content)?;
        symlink("real.md", tmp.path().join("CLAUDE.md"))?;
        assert_eq!(Existing::Same, DiskFiles.existing(tmp.path(), file)?);
        Ok(())
    }

    /// 4차 리뷰 11번. 중간 폴더가 레포 밖을 가리키는 링크면 그 밖에 파일을 만들었다.
    #[test]
    fn nothing_is_created_through_a_linked_folder() -> Check {
        for linked in [".github", "app"] {
            let (tmp, outside, plan) = (tempfile::tempdir()?, tempfile::tempdir()?, planned()?);
            symlink(outside.path(), tmp.path().join(linked))?;
            let all: Vec<_> = plan.files().iter().collect();
            let failure = DiskFiles.create(tmp.path(), &all).expect_err("링크를 거쳐 만들면 안 된다");
            assert!(failure.cause.contains("심볼릭 링크"), "{linked}: {}", failure.cause);
            assert!(everything_under(outside.path())?.is_empty(), "{linked}: 레포 밖에 만든 것이 있다");
            assert_eq!(vec![linked.to_owned()], everything_under(tmp.path())?, "제자리에 놓은 것이 없다");
        }
        Ok(())
    }

    /// 쓸 수 없는 폴더에 놓을 것이 있으면 제자리에 아무것도 놓기 전에 실패한다. 임시 폴더를 그 폴더에 만들기 때문이다.
    /// 다시 돌리면 전부 만든다.
    #[test]
    fn a_folder_that_cannot_be_written_fails_before_anything_is_placed() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let locked = tmp.path().join(".claude");
        fs::create_dir(&locked)?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555))?;
        if fs::write(locked.join("probe"), "").is_ok() {
            return Ok(()); // root 로 돌면 권한 검사가 없다
        }
        let all: Vec<_> = plan.files().iter().collect();
        let failure = DiskFiles.create(tmp.path(), &all).expect_err("잠긴 폴더에는 놓지 못한다");
        assert!(failure.cause.contains("settings.json"), "{}", failure.cause);
        assert!(failure.placed.is_empty() && failure.staging_left.is_none(), "{failure:?}");
        assert_eq!(vec![".claude"], everything_under(tmp.path())?, "놓은 것도 임시 폴더도 없다");

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
        assert_eq!(5, DiskFiles.create(tmp.path(), &all).map_err(|e| e.cause)?.len());
        assert_eq!(ALL_FIVE.to_vec(), everything_under(tmp.path())?);
        Ok(())
    }

    /// 26차 리뷰 8번. 임시 폴더는 놓을 자리마다 그 폴더 안에 만든다. 레포 루트에 만들면 루트에 쓸 수 없거나
    /// 하위 폴더가 다른 파일시스템일 때 하위 폴더에 더할 파일을 다시 돌려도 놓지 못한다.
    #[test]
    fn a_file_is_added_to_a_folder_under_a_root_that_cannot_be_written() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let all: Vec<_> = plan.files().iter().collect();
        DiskFiles.create(tmp.path(), &all).map_err(|e| e.cause)?;
        let keep = tmp.path().join("app/src/.gitkeep");
        fs::remove_file(&keep)?;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o555))?;
        let root_can_write = fs::write(tmp.path().join("probe"), "").is_ok(); // root 로 돌면 권한 검사가 없다
        let missing: Vec<_> = all
            .iter()
            .copied()
            .filter(|file| file.path.as_str() == "app/src/.gitkeep")
            .collect();
        let created = DiskFiles.create(tmp.path(), &missing);
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o755))?;
        if root_can_write {
            return Ok(());
        }
        assert_eq!(vec![keep], created.map_err(|e| e.cause)?);
        assert_eq!(ALL_FIVE.to_vec(), everything_under(tmp.path())?);
        Ok(())
    }

    /// 26차 리뷰 6번. 이미 있는 폴더가 새 파일에 물려주는 것(그룹, 기본 ACL)은 그 폴더에 바로 만든 파일과 같아야 한다.
    /// 레포 루트의 임시 폴더에 만들어 옮기면 루트가 물려주는 것이 붙는다. 여기서는 그룹으로 본다.
    #[test]
    fn a_file_in_an_existing_folder_inherits_what_that_folder_gives() -> Check {
        use std::os::unix::fs::MetadataExt;

        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let folder = tmp.path().join(".claude");
        fs::create_dir(&folder)?;
        let mine = Command::new("id").arg("-G").output()?;
        let root_group = fs::metadata(tmp.path())?.gid();
        let other = String::from_utf8(mine.stdout)?
            .split_whitespace()
            .filter_map(|gid| gid.parse::<u32>().ok())
            .find(|gid| *gid != root_group);
        let Some(other) = other else {
            return Ok(()); // 속한 그룹이 하나뿐이다
        };
        std::os::unix::fs::chown(&folder, None, Some(other))?;
        // Linux 는 setgid 폴더에서만 그룹을 물려준다. macOS 는 언제나 물려준다.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o2755))?;
        fs::write(folder.join("plain"), "")?;
        let all: Vec<_> = plan.files().iter().collect();
        DiskFiles.create(tmp.path(), &all).map_err(|e| e.cause)?;
        let group = |path: &Path| fs::metadata(path).map(|meta| meta.gid());
        assert_eq!(other, group(&folder.join("plain"))?, "폴더가 그룹을 물려주지 않는 장비다");
        assert_eq!(other, group(&folder.join("settings.json"))?);
        assert_eq!(root_group, group(&tmp.path().join("CLAUDE.md"))?);
        Ok(())
    }

    /// 놓인 폴더와 파일의 권한은 임시 폴더의 것(0700)이 아니라 평소 만들 때의 것이다.
    #[test]
    fn what_is_placed_has_ordinary_permissions() -> Check {
        let (tmp, plan) = (tempfile::tempdir()?, planned()?);
        let (repo, plain_dir, plain_file) = (tmp.path().join("repo"), tmp.path().join("d"), tmp.path().join("f"));
        fs::create_dir(&plain_dir)?;
        fs::write(&plain_file, "")?;
        let all: Vec<_> = plan.files().iter().collect();
        DiskFiles.create(&repo, &all).map_err(|e| e.cause)?;
        let mode = |path: &Path| fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
        assert_eq!(mode(&plain_dir)?, mode(&repo)?);
        assert_eq!(mode(&plain_dir)?, mode(&repo.join(".github"))?);
        assert_eq!(mode(&plain_file)?, mode(&repo.join("CLAUDE.md"))?);
        Ok(())
    }

    /// 만들 폴더 자체는 사용자가 준 경로다. 링크여도 따라간다.
    #[test]
    fn the_target_folder_itself_may_be_a_link() -> Check {
        let (tmp, real, plan) = (tempfile::tempdir()?, tempfile::tempdir()?, planned()?);
        let link = tmp.path().join("repo");
        symlink(real.path(), &link)?;
        let all: Vec<_> = plan.files().iter().collect();
        assert_eq!(5, DiskFiles.create(&link, &all).map_err(|e| e.cause)?.len());
        assert!(real.path().join("CLAUDE.md").is_file());
        Ok(())
    }
}
