//! 어느 curl 을 부르고 얼마나 기다리는가. 네트워크를 쓰지 않는다.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use update_outbound::curl_program;

#[test]
fn windows_runs_only_the_system_curl() {
    let system = |root: &str| Path::new(root).join("System32").join("curl.exe");
    assert_eq!(system("D:\\Win"), curl_program(true, Some(OsString::from("D:\\Win"))));
    assert_eq!(system(r"C:\Windows"), curl_program(true, None));
    assert_eq!(PathBuf::from("curl"), curl_program(false, Some(OsString::from("D:\\Win"))));
}

/// 손자 프로세스가 stdout 을 쥔 채 남아도 한도에서 돌아온다.
#[cfg(unix)]
#[test]
fn a_curl_that_hangs_is_given_up_on() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    use update_application::port::PublishedPort;
    use update_domain::Repository;
    use update_outbound::CurlPublished;

    let tmp = tempfile::tempdir()?;
    let program = tmp.path().join("curl");
    std::fs::write(&program, "#!/bin/sh\nsleep 5\n")?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    let repository = Repository::parse("https://github.com/a/b").ok_or("레포 주소")?;
    let curl = CurlPublished {
        program,
        timeout: Duration::from_millis(200),
    };
    let started = Instant::now();
    let answer = curl.version(&repository);
    assert_eq!(Some(std::io::ErrorKind::TimedOut), answer.err().map(|e| e.kind()));
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    Ok(())
}
