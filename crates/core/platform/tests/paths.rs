//! 디스크 표기 경로의 계약. 임시 폴더에 실제 파일과 링크를 만들어 확인한다.

use std::error::Error;
use std::fs;
use std::path::Path;

use core_platform::{DiskDir, FsError, Presence, RawPath, ReadError, Spelling, read_text};

type Check = Result<(), Box<dyn Error>>;

/// 링크를 따라가지 않고 그 이름이 있는지 본다. 없다는 답만 없는 것이고 그 밖의 오류는 테스트를 실패시킨다(28차 리뷰 11번).
#[cfg(unix)]
fn is_named(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn disk(path: &Path) -> Result<DiskDir, FsError> {
    RawPath::new(path).on_disk()
}

#[test]
fn a_missing_tail_is_kept_as_written() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir(tmp.path().join("src"))?;
    let got = disk(&tmp.path().join("src/new/deeper"))?;
    assert_eq!(disk(tmp.path())?.as_path().join("src/new/deeper"), got.as_path());
    Ok(())
}

#[test]
fn dot_and_dotdot_are_removed() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("a/b"))?;
    let got = disk(&tmp.path().join("a/./b/../b/../../a"))?;
    assert_eq!(disk(&tmp.path().join("a"))?, got);
    Ok(())
}

#[test]
fn a_volume_that_ignores_case_gives_the_name_written_on_disk() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("crates/Core"))?;
    if !tmp.path().join("CRATES").try_exists()? {
        return Ok(()); // 대소문자를 구분하는 파일시스템
    }
    let asked = disk(&tmp.path().join("CRATES/core"))?;
    assert_eq!(disk(tmp.path())?.as_path().join("crates/Core"), asked.as_path());
    let file = RawPath::new(tmp.path().join("CRATES/CORE/New.rs")).file_ends()?;
    assert_eq!(
        asked.as_path().join("New.rs"),
        file.here.as_path(),
        "아직 없는 파일 이름은 그대로 둔다"
    );
    fs::write(tmp.path().join("crates/Core/Lib.rs"), "")?;
    let folded = RawPath::new(tmp.path().join("CRATES/CORE/LIB.RS")).file_ends()?;
    assert_eq!(asked.as_path().join("Lib.rs"), folded.here.as_path());
    Ok(())
}

fn paths(spelled: &[Spelling]) -> Vec<&Path> {
    spelled.iter().map(Spelling::as_path).collect()
}

/// 보호 판정이 보는 표기들. 요청한 글자와 디스크에 적힌 이름이 다르면 둘 다 든다. 기준 폴더는 디스크 표기로 바꿔 두고 견준다.
/// 임시 폴더 경로에 링크나 짧은 이름(Windows 러너의 `RUNNER~1`)이 있어도 이 테스트는 이름의 대소문자만 본다(27차 리뷰 6번).
#[test]
fn every_spelling_of_a_file_is_given() -> Check {
    let tmp = tempfile::tempdir()?;
    let top = disk(tmp.path())?;
    fs::write(top.as_path().join("Lib.rs"), "")?;
    let exact = RawPath::new(top.as_path().join("Lib.rs")).spellings()?;
    assert_eq!(vec![top.as_path().join("Lib.rs")], paths(&exact.here));
    assert!(exact.here.iter().all(Spelling::is_pythons), "Python 판이 판정하던 표기다");
    assert!(exact.there.is_empty(), "링크가 아니면 끝이 하나다");
    let missing = RawPath::new(top.as_path().join("sub/../New.rs")).spellings()?;
    assert_eq!(vec![top.as_path().join("New.rs")], paths(&missing.here));
    if !top.as_path().join("LIB.RS").try_exists()? {
        return Ok(()); // 대소문자를 구분하는 파일시스템
    }
    let folded = RawPath::new(top.as_path().join("LIB.RS")).spellings()?;
    assert_eq!(
        vec![top.as_path().join("Lib.rs"), top.as_path().join("LIB.RS")],
        paths(&folded.here),
        "Python 판의 표기가 먼저고 요청한 글자가 뒤따른다"
    );
    assert!(folded.there.is_empty());
    Ok(())
}

/// 23차 리뷰 1번. 8.3 짧은 이름으로 적은 경로는 디스크에 적힌 긴 이름으로 바뀐다. 기대값은 운영체제가 푼 경로(`canonicalize`)다.
/// GitHub 의 Windows 러너는 임시 폴더 경로에 짧은 이름이 들어 있다(`C:\Users\RUNNER~1\...`). 짧은 이름이 없는 장비에서는 두 값이 처음부터 같다.
#[cfg(windows)]
#[test]
fn a_short_name_gives_the_long_name_written_on_disk() -> Check {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("settings.local.json");
    fs::write(&file, "")?;
    let long = long_path(&file)?;
    assert_eq!(long, RawPath::new(&file).file_ends()?.here.as_path());
    assert_eq!(long.parent(), Some(disk(tmp.path())?.as_path()));
    Ok(())
}

#[cfg(windows)]
fn long_path(path: &Path) -> Result<std::path::PathBuf, Box<dyn Error>> {
    let by_the_system = fs::canonicalize(path)?;
    let long = by_the_system.to_string_lossy();
    Ok(Path::new(long.strip_prefix(r"\\?\").unwrap_or(&long)).to_path_buf())
}

/// `path` 를 조각마다 8.3 짧은 이름으로 적은 경로. `cmd` 의 `%~sI` 로 얻는다. 볼륨이 짧은 이름을 만들지 않으면 긴 이름이 그대로 나온다.
#[cfg(windows)]
fn short_path(path: &Path) -> Result<std::path::PathBuf, Box<dyn Error>> {
    use std::os::windows::process::CommandExt;

    let out = std::process::Command::new("cmd")
        .raw_arg(format!(r#"/d /c for %I in ("{}") do @echo %~sI"#, path.display()))
        .output()?;
    let short = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    // 25차 리뷰 9번. 명령이 실패해 아무것도 내지 않은 것을 짧은 이름이 없는 볼륨으로 읽지 않는다.
    if !out.status.success() || short.is_empty() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(format!("cmd 가 짧은 이름을 알려 주지 않았다({}): {said}", out.status).into());
    }
    Ok(short.into())
}

/// 24차 리뷰 3번. 파일 이름 자체를 짧은 이름으로 적는다.
#[cfg(windows)]
#[test]
fn a_file_asked_by_its_short_name_gives_the_long_name() -> Check {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("settings.local.json");
    fs::write(&file, "")?;
    let short = short_path(&file)?;
    if short.file_name() == file.file_name() {
        return Ok(()); // 짧은 이름을 만들지 않는 볼륨
    }
    assert_eq!(
        long_path(&file)?,
        RawPath::new(&short).file_ends()?.here.as_path(),
        "{}",
        short.display()
    );
    Ok(())
}

/// 27차 리뷰 1번. 폴더와 파일을 모두 짧은 이름으로 적는다(`GENERA~1\CONFIG~1.TOM`). Python 판은 폴더만 긴 이름으로 풀고
/// 파일 이름은 요청한 글자로 둔 `generated\CONFIG~1.TOM` 으로 판정했다. 그 표기가 먼저 나오고, 요청한 글자도 함께 나온다.
/// 긴 이름은 Python 판의 링크를 푼 자리(`on_disk`)와 글자가 같아 그 끝에 한 번만 든다. 보호 판정은 두 끝을 모두 본다.
#[cfg(windows)]
#[test]
fn a_file_asked_by_short_names_keeps_the_spelling_the_python_guard_judged() -> Check {
    let tmp = tempfile::tempdir()?;
    let long = long_path(tmp.path())?.join("generated").join("configuration.toml");
    fs::create_dir(long.parent().ok_or("부모 없음")?)?;
    fs::write(&long, "")?;
    let short = short_path(&long)?;
    let short_name = short.file_name().ok_or("이름 없음")?;
    if Some(short_name) == long.file_name() {
        return Ok(()); // 짧은 이름을 만들지 않는 볼륨
    }
    let spelled = RawPath::new(&short).spellings()?;
    let here = paths(&spelled.here);
    assert_eq!(Some(long.with_file_name(short_name).as_path()), here.first().copied(), "{here:?}");
    assert!(here.contains(&short.as_path()), "{here:?}");
    let every: Vec<&Path> = spelled.each().map(Spelling::as_path).collect();
    assert!(every.contains(&long.as_path()), "{every:?}");
    Ok(())
}

/// 24차 리뷰 3번. 다른 프로세스가 읽기 공유 없이 연 파일이 폴더에 있어도, 그 파일 자체를 물어도 이름은 풀린다.
#[cfg(windows)]
#[test]
fn a_name_is_spelled_while_files_in_the_folder_are_locked() -> Check {
    use std::os::windows::fs::OpenOptionsExt;

    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("Settings.json");
    let sibling = tmp.path().join("locked.txt");
    fs::write(&file, "")?;
    fs::write(&sibling, "")?;
    let lock = |path: &Path| fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path);
    let _sibling = lock(&sibling)?;
    let long = long_path(&file)?;
    assert_eq!(long, RawPath::new(tmp.path().join("SETTINGS.JSON")).file_ends()?.here.as_path());
    let _file = lock(&file)?;
    assert_eq!(long, RawPath::new(tmp.path().join("settings.json.")).file_ends()?.here.as_path());
    Ok(())
}

#[test]
fn a_volume_that_ignores_normalization_gives_the_name_written_on_disk() -> Check {
    let tmp = tempfile::tempdir()?;
    let decomposed = "\u{110c}\u{116e}\u{1106}\u{116e}\u{11ab}"; // "주문" 의 NFD
    let composed = "\u{c8fc}\u{bb38}"; // "주문" 의 NFC
    assert_ne!(decomposed, composed);
    fs::create_dir(tmp.path().join(decomposed))?;
    if !tmp.path().join(composed).try_exists()? {
        return Ok(()); // 정규화를 구분하는 파일시스템
    }
    let written = fs::read_dir(tmp.path())?.next().ok_or("빈 폴더")??.file_name();
    assert_eq!(Some(written.as_os_str()), disk(&tmp.path().join(composed))?.as_path().file_name());
    Ok(())
}

#[test]
fn nesting_and_segments_compare_disk_paths() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("src/ordering/domain"))?;
    fs::write(tmp.path().join("src/ordering/domain/order.py"), "")?;
    let top = disk(tmp.path())?;
    let root = top.join_raw("src").on_disk()?;
    let inner = top.join_raw("src/ordering").on_disk()?;
    let sibling = top.join_raw("src2").on_disk()?;
    assert!(root.contains_dir(&inner) && root.contains_dir(&root));
    assert!(!inner.contains_dir(&root) && !root.contains_dir(&sibling));
    let file = top.join_raw("src/ordering/domain/order.py").file_ends()?.here;
    let segments = root.segments_of(&file).ok_or("루트 밖")?;
    assert_eq!(["ordering", "domain", "order.py"], segments.as_slice());
    assert!(sibling.segments_of(&file).is_none());
    assert_eq!("src/ordering/domain/order.py", top.report_path(file.as_path()).as_str());
    assert_eq!(root, file.parent().parent().and_then(|d| d.parent()).ok_or("부모 없음")?);
    Ok(())
}

#[test]
fn presence_tells_file_dir_and_absent_apart() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir(tmp.path().join("core"))?;
    fs::write(tmp.path().join("core/a.py"), "")?;
    let top = disk(tmp.path())?;
    assert_eq!(Presence::Dir, top.presence("core")?);
    assert_eq!(Presence::File, top.presence("core/a.py")?);
    assert_eq!(Presence::Absent, top.presence("core/platform")?);
    assert_eq!(Presence::Absent, top.presence("core/a.py/below-a-file")?);
    Ok(())
}

#[test]
fn the_nearest_config_above_is_found() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("svc/src/ordering"))?;
    fs::create_dir_all(tmp.path().join("archcheck.toml"))?; // 폴더는 설정 파일이 아니다
    let deep = disk(&tmp.path().join("svc/src/ordering"))?;
    let outside = deep.find_config_upward()?;
    assert!(outside.is_none_or(|found| {
        !found
            .as_path()
            .starts_with(disk(tmp.path()).map_or_else(|_| tmp.path().to_path_buf(), |d| d.as_path().to_path_buf()))
    }));
    fs::write(tmp.path().join("svc/archcheck.toml"), "")?;
    let found = deep.find_config_upward()?.ok_or("못 찾음")?;
    assert_eq!(disk(&tmp.path().join("svc"))?.as_path().join("archcheck.toml"), found.as_path());
    Ok(())
}

#[test]
fn text_is_read_without_the_bom_and_failures_are_named() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("bom.py"), b"\xef\xbb\xbfimport os\n")?;
    fs::write(tmp.path().join("latin.py"), b"ok\n\xff")?;
    let top = disk(tmp.path())?;
    let file = |name: &str| top.join_raw(name).file_ends().map(|ends| ends.here);
    assert_eq!("import os\n", read_text(&file("bom.py")?)?);
    assert!(matches!(read_text(&file("latin.py")?), Err(ReadError::NotUtf8 { at: 3 })));
    assert!(matches!(read_text(&file("none.py")?), Err(ReadError::Absent)));
    assert!(matches!(read_text(&file("bom.py/x")?), Err(ReadError::Absent)));
    Ok(())
}

#[test]
fn walk_lists_files_in_path_order_and_skips_what_the_caller_prunes() -> Check {
    let tmp = tempfile::tempdir()?;
    for file in ["b/x.py", "a/y.py", "a/skip/z.py", "a.py"] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().ok_or("부모 없음")?)?;
        fs::write(path, "")?;
    }
    let top = disk(tmp.path())?;
    let walk = top.walk(&mut |dirs| dirs.last().is_none_or(|d| d != "skip"));
    let names: Vec<String> = walk.files.iter().map(|f| top.report_path(f.as_path()).to_string()).collect();
    assert_eq!(["a/y.py", "a.py", "b/x.py"], names.as_slice());
    assert!(walk.failed.is_empty());
    Ok(())
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use core_platform::{LinkEnd, Unresolved};

    use super::*;

    #[test]
    fn a_linked_folder_is_resolved_to_the_real_one() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::create_dir_all(tmp.path().join("real/sub"))?;
        symlink("real", tmp.path().join("alias"))?;
        assert_eq!(disk(&tmp.path().join("real/sub"))?, disk(&tmp.path().join("alias/sub"))?);
        Ok(())
    }

    #[test]
    fn a_plain_file_has_one_end_and_a_link_has_two() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("real.py"), "")?;
        symlink("real.py", tmp.path().join("link.py"))?;
        let top = disk(tmp.path())?;
        let plain = RawPath::new(tmp.path().join("real.py")).file_ends()?;
        assert_eq!(LinkEnd::Same, plain.there);
        assert_eq!(1, plain.each().count());
        let link = RawPath::new(tmp.path().join("link.py")).file_ends()?;
        assert_eq!(top.as_path().join("link.py"), link.here.as_path());
        assert_eq!(LinkEnd::Other(plain.here.clone()), link.there);
        assert_eq!(2, link.each().count());
        Ok(())
    }

    /// 대상이 아직 없는 링크에 쓰면 대상이 생긴다. 보호 판정은 그 대상 경로를 알아야 한다.
    #[test]
    fn a_link_to_a_file_that_does_not_exist_yet_still_names_its_target() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::create_dir(tmp.path().join("secrets"))?;
        symlink("secrets/.env", tmp.path().join("notes.txt"))?;
        let ends = RawPath::new(tmp.path().join("notes.txt")).file_ends()?;
        let top = disk(tmp.path())?;
        match &ends.there {
            LinkEnd::Other(target) => assert_eq!(top.as_path().join("secrets/.env"), target.as_path()),
            other => return Err(format!("대상 경로가 없다: {other:?}").into()),
        }
        Ok(())
    }

    #[test]
    fn a_link_loop_is_a_named_state_and_not_an_error() -> Check {
        let tmp = tempfile::tempdir()?;
        symlink("b", tmp.path().join("a"))?;
        symlink("a", tmp.path().join("b"))?;
        let ends = RawPath::new(tmp.path().join("a")).file_ends()?;
        assert_eq!(LinkEnd::Unresolved(Unresolved::Loop), ends.there);
        assert_eq!(disk(tmp.path())?.as_path().join("a"), ends.here.as_path());
        assert_eq!(Presence::Absent, ends.here.presence()?, "열 수 없는 링크는 검사할 파일이 아니다");
        assert!(
            matches!(disk(&tmp.path().join("a/below")), Err(FsError::Loop { .. })),
            "폴더 자리의 순환은 풀 수 없는 오류다"
        );
        Ok(())
    }

    /// 27차 리뷰 2번. 대상 없는 링크를 다른 대소문자로 가리키면 Python 판은 요청한 글자를 그대로 뒀다(`samefile` 이 실패한다).
    /// 폴더에 적힌 이름만 내면 요청한 글자에 걸리던 패턴이 풀린다. 둘 다 낸다.
    #[test]
    fn a_dangling_link_asked_in_another_case_keeps_the_asked_name_too() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        symlink("missing.txt", top.as_path().join("AUTO.ts"))?;
        if !is_named(&top.as_path().join("auto.ts"))? {
            return Ok(()); // 대소문자를 구분하는 파일시스템
        }
        let asked = RawPath::new(top.as_path().join("auto.ts")).spellings()?;
        assert_eq!(
            vec![top.as_path().join("auto.ts"), top.as_path().join("AUTO.ts")],
            paths(&asked.here)
        );
        assert_eq!(vec![top.as_path().join("missing.txt")], paths(&asked.there));
        Ok(())
    }

    /// Python 판의 표기는 언제나 후보에 있다(설계 부록 AB). 리뷰가 짚은 입력마다 본다.
    /// 기대값은 CPython 3.15.0 에서 `archcheck.file_ends` 가 같은 나무에 낸 값이다. `Parity/diff_cli.py` 의 `pinned-*` 시나리오가 두 판을 돌려 같은 것을 본다.
    fn python_spellings(end: &[Spelling]) -> Vec<&Path> {
        end.iter().filter(|at| at.is_pythons()).map(Spelling::as_path).collect()
    }

    /// 28차 리뷰 10번. Python 3.13 부터 `Path.resolve()` 는 순환하는 링크를 만나면 그 링크의 경로를 돌려준다.
    #[test]
    fn a_link_to_a_looping_link_keeps_the_target_the_python_guard_judged() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        symlink(".env", top.as_path().join(".env"))?;
        symlink(".env", top.as_path().join("notes.txt"))?;
        let asked = RawPath::new(top.as_path().join("notes.txt")).spellings()?;
        assert_eq!(vec![top.as_path().join("notes.txt")], python_spellings(&asked.here));
        assert_eq!(vec![top.as_path().join(".env")], python_spellings(&asked.there));
        Ok(())
    }

    /// Python 판은 링크를 따라가는 횟수에 한도가 없다. 운영체제의 한도(40)보다 긴 사슬도 끝까지 푼다.
    #[test]
    fn a_chain_of_links_longer_than_the_system_follows_is_still_resolved() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        fs::write(top.as_path().join("real.ts"), "")?;
        for at in 0..46 {
            let target = if at == 45 {
                "real.ts".to_owned()
            } else {
                format!("l{}.ts", at + 1)
            };
            symlink(target, top.as_path().join(format!("l{at}.ts")))?;
        }
        let asked = RawPath::new(top.as_path().join("l0.ts")).spellings()?;
        assert_eq!(vec![top.as_path().join("real.ts")], python_spellings(&asked.there));
        Ok(())
    }

    /// 28차 리뷰 2번을 Unix 에서 본 것. 대상 없는 링크의 대상 경로가 링크인 폴더를 거친다.
    #[test]
    fn a_dangling_link_through_a_linked_folder_names_what_the_python_guard_judged() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        fs::create_dir(top.as_path().join("real"))?;
        symlink("real", top.as_path().join("conf"))?;
        symlink("conf/settings.ts", top.as_path().join("entry.txt"))?;
        let asked = RawPath::new(top.as_path().join("entry.txt")).spellings()?;
        assert_eq!(vec![top.as_path().join("real/settings.ts")], python_spellings(&asked.there));
        Ok(())
    }

    /// pathlib 은 마지막 조각 `..` 을 이름으로 둔다. Python 판의 놓인 자리는 `sub/..` 이다.
    #[test]
    fn a_last_part_of_two_dots_is_a_name_to_the_python_guard() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        fs::create_dir(top.as_path().join("sub"))?;
        let asked = RawPath::new(top.as_path().join("sub/..")).spellings()?;
        assert_eq!(vec![top.as_path().join("sub/..")], python_spellings(&asked.here));
        assert_eq!(vec![top.as_path()], python_spellings(&asked.there));
        Ok(())
    }

    /// 28차 리뷰 1번. Unix 에서 `\` 는 파일 이름의 글자다. 패턴에 댈 글에서 구분자로 바뀌지 않는다.
    #[test]
    fn a_backslash_in_a_name_stays_a_backslash_in_the_text_matched() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        fs::create_dir(top.as_path().join("src"))?;
        fs::write(top.as_path().join("src/\\file.ts"), "")?;
        let asked = RawPath::new(top.as_path().join("src/\\file.ts")).spellings()?;
        let texts: Vec<String> = asked.each().map(|at| at.as_posix_below(top.as_path())).collect();
        assert_eq!(vec!["src/\\file.ts"], texts);
        Ok(())
    }

    /// 링크인 폴더를 거친 경로는 요청한 글자 그대로도, 링크를 푼 표기로도 든다. 링크인 파일은 가리키는 자리가 따로 든다.
    #[test]
    fn a_path_through_links_is_spelled_as_asked_and_as_resolved() -> Check {
        let tmp = tempfile::tempdir()?;
        let top = disk(tmp.path())?;
        fs::create_dir(top.as_path().join("real"))?;
        fs::write(top.as_path().join("real/a.py"), "")?;
        symlink("real", top.as_path().join("alias"))?;
        symlink("a.py", top.as_path().join("real/link.py"))?;
        let asked = RawPath::new(top.as_path().join("alias/link.py")).spellings()?;
        assert_eq!(
            vec![top.as_path().join("real/link.py"), top.as_path().join("alias/link.py")],
            paths(&asked.here)
        );
        assert_eq!(vec![top.as_path().join("real/a.py")], paths(&asked.there));
        let up = RawPath::new(top.as_path().join("alias/../real/a.py")).spellings()?;
        assert_eq!(
            vec![top.as_path().join("real/a.py")],
            paths(&up.here),
            "`..` 는 링크를 푼 자리에서 올라간다"
        );
        let looped = top.as_path().join("loop.py");
        symlink("loop.py", &looped)?;
        let spelled = RawPath::new(&looped).spellings()?;
        assert_eq!(vec![looped.as_path()], paths(&spelled.here));
        assert!(spelled.there.is_empty(), "순환하는 링크는 가리키는 자리가 없다");
        Ok(())
    }

    #[test]
    fn walk_counts_a_link_to_a_file_and_does_not_enter_a_linked_folder() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::create_dir_all(tmp.path().join("root/real"))?;
        fs::create_dir_all(tmp.path().join("elsewhere"))?;
        fs::write(tmp.path().join("root/real/a.py"), "")?;
        fs::write(tmp.path().join("elsewhere/hidden.py"), "")?;
        symlink("real/a.py", tmp.path().join("root/link.py"))?;
        symlink("../elsewhere", tmp.path().join("root/linked_dir"))?;
        symlink("nowhere.py", tmp.path().join("root/dangling.py"))?;
        symlink("loop.py", tmp.path().join("root/loop.py"))?;
        let root = disk(&tmp.path().join("root"))?;
        let walk = root.walk(&mut |_| true);
        let names: Vec<String> = walk.files.iter().map(|f| root.report_path(f.as_path()).to_string()).collect();
        assert_eq!(["link.py", "real/a.py"], names.as_slice());
        assert!(walk.failed.is_empty(), "{:?}", walk.failed);
        Ok(())
    }

    /// 지난 리뷰의 결함: 권한 오류를 "없음"으로 바꾸면 검사가 거짓으로 통과한다.
    #[test]
    fn a_permission_error_is_an_error_and_not_absence() -> Check {
        let tmp = tempfile::tempdir()?;
        let locked = tmp.path().join("locked");
        fs::create_dir_all(locked.join("inner"))?;
        fs::write(locked.join("archcheck.toml"), "")?;
        let top = disk(tmp.path())?;
        let inner = disk(&locked.join("inner"))?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
        let readable_anyway = fs::read_dir(&locked).is_ok(); // root 로 돌면 권한 검사가 없다
        let presence = top.presence("locked/archcheck.toml");
        let named = disk(&locked.join("inner"));
        let found = inner.find_config_upward();
        let walk = top.walk(&mut |_| true);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
        if readable_anyway {
            return Ok(());
        }
        assert!(matches!(presence, Err(FsError::Denied { .. })), "{presence:?}");
        assert!(matches!(named, Err(FsError::Denied { .. })), "{named:?}");
        assert!(matches!(found, Err(FsError::Denied { .. })), "{found:?}");
        assert_eq!(1, walk.failed.len(), "읽지 못한 폴더는 조용히 빠지지 않는다");
        Ok(())
    }
}

/// 24차 리뷰 4번. 이름을 디스크 표기로 바꾸려고 폴더의 다른 항목을 열지 않는다. 쓰는 쪽이 없는 FIFO 는 열면 끝나지 않는다.
#[cfg(unix)]
#[test]
fn spelling_a_name_never_opens_what_is_in_the_folder() -> Check {
    let tmp = tempfile::tempdir()?;
    std::os::unix::fs::symlink("missing", tmp.path().join("notes.txt"))?;
    for fifo in ["queue", "pipe"] {
        assert!(std::process::Command::new("mkfifo").arg(tmp.path().join(fifo)).status()?.success());
    }
    let ignores_case = tmp.path().join("NOTES.TXT").symlink_metadata().is_ok();
    let dir = tmp.path().to_path_buf();
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let link = RawPath::new(dir.join("NOTES.TXT")).file_ends().map(|ends| ends.here);
        let fifo = RawPath::new(dir.join("PIPE")).file_ends().map(|ends| ends.here);
        done.send((link, fifo)).unwrap_or(());
    });
    let (link, fifo) = wait
        .recv_timeout(std::time::Duration::from_secs(10))
        .map_err(|_| "FIFO 를 열고 멈췄다")?;
    if ignores_case {
        let top = disk(tmp.path())?;
        assert_eq!(
            top.as_path().join("notes.txt"),
            link?.as_path(),
            "대상 없는 링크도 적힌 이름으로 바뀐다"
        );
        assert_eq!(top.as_path().join("pipe"), fifo?.as_path());
    }
    Ok(())
}

/// ef99b21 의 Windows CI 실패. `C:\Users` 에는 접근이 거부되는 정션(`Default User`)이 있다. 이름을 풀려고 형제 항목을 열면 거기서 실패한다.
/// 러너의 임시 폴더는 `C:\Users\RUNNER~1\...` 이라 짧은 이름을 풀 때마다 이 폴더를 지난다.
#[cfg(windows)]
#[test]
fn a_name_is_spelled_next_to_an_entry_that_denies_access() -> Check {
    let users = Path::new(r"C:\Users");
    // 없다는 답만 "그런 항목이 없는 장비"다. 다른 오류는 테스트의 실패다(25차 리뷰 9번).
    for needed in ["Public", "Default User"] {
        match fs::symlink_metadata(users.join(needed)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("{needed}: {e}").into()),
        }
    }
    assert_eq!(users.join("Public"), disk(&users.join("PUBLIC"))?.as_path());
    assert_eq!(users.join("Public"), disk(&users.join("Public."))?.as_path());
    Ok(())
}

/// 같은 성질을 unix 에서 본다. 읽을 수 없는 형제(권한 000)가 닮은 이름이어도 이름은 풀린다.
#[cfg(unix)]
#[test]
fn a_name_is_spelled_next_to_an_entry_that_cannot_be_opened() -> Check {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("Readme.md"), "")?;
    fs::write(tmp.path().join("locked.md"), "")?;
    fs::set_permissions(tmp.path().join("locked.md"), fs::Permissions::from_mode(0o000))?;
    fs::set_permissions(tmp.path().join("Readme.md"), fs::Permissions::from_mode(0o000))?;
    if !is_named(&tmp.path().join("README.MD"))? {
        return Ok(()); // 대소문자를 구분하는 파일시스템
    }
    let ends = RawPath::new(tmp.path().join("README.MD")).file_ends()?;
    assert_eq!(disk(tmp.path())?.as_path().join("Readme.md"), ends.here.as_path());
    Ok(())
}
