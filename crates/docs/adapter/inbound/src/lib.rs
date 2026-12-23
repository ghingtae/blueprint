//! docs 의 adapter/inbound. 명령줄 인자를 유스케이스에 넘기고, 결과를 출력과 종료 코드로 옮긴다.

use std::ffi::OsString;
use std::io::{self, Write};

use core_platform::DiskFile;
use docs_application::{Checked, Docs, DocsError, Written};

/// `bcode docs` 의 종료 코드.
pub const PASSED: u8 = 0;
pub const FAILED: u8 = 1;
pub const BAD_USAGE: u8 = 2;
pub const NO_CONFIG: u8 = 3;

const USAGE: &str = "쓰는 법: bcode docs write|check";

/// 커밋하지 않은 소스는 이만큼만 이름을 적는다.
const SHOWN: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Write,
    Check,
}

impl Action {
    /// `args` 는 `docs` 다음의 인자다.
    pub fn from_args(args: &[OsString]) -> Option<Self> {
        match args {
            [action] if action == "write" => Some(Self::Write),
            [action] if action == "check" => Some(Self::Check),
            _ => None,
        }
    }
}

pub fn bad_usage(err: &mut dyn Write) -> io::Result<u8> {
    writeln!(err, "bcode docs: write 나 check 하나를 준다\n{USAGE}")?;
    Ok(BAD_USAGE)
}

pub fn no_config(err: &mut dyn Write) -> io::Result<u8> {
    writeln!(err, "docs: archcheck.toml 을 찾지 못했다. new 스킬로 설정 파일을 만든다.")?;
    Ok(NO_CONFIG)
}

/// 문서를 보기 전에 실패했다.
pub fn could_not_start(reason: &str, err: &mut dyn Write) -> io::Result<u8> {
    writeln!(err, "docs: {reason}")?;
    Ok(FAILED)
}

pub fn docs(action: Action, usecase: &Docs<'_>, config_file: &DiskFile, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
    let problems = match action {
        Action::Write => match usecase.write(config_file) {
            Ok(written) => tell_written(written, out, err)?,
            Err(e) => told(&e),
        },
        Action::Check => match usecase.check(config_file) {
            Ok(Checked::Off) => return Ok(PASSED),
            Ok(Checked::Same) => {
                writeln!(out, "docs: 문서가 코드와 같다")?;
                return Ok(PASSED);
            }
            Ok(Checked::Different(problems)) => problems,
            Err(e) => told(&e),
        },
    };
    for problem in &problems {
        writeln!(err, "docs: {problem}")?;
    }
    Ok(if problems.is_empty() { PASSED } else { FAILED })
}

fn told(error: &DocsError) -> Vec<String> {
    vec![error.to_string()]
}

fn tell_written(written: Written, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<Vec<String>> {
    for path in &written.made {
        writeln!(out, "만듦 {path}")?;
    }
    for path in &written.removed {
        writeln!(out, "지움 {path} (openapi.json 이 없다)")?;
    }
    if !written.left_out.is_empty() {
        let shown: Vec<&str> = written.left_out.iter().take(SHOWN).map(String::as_str).collect();
        let more = if written.left_out.len() > SHOWN { " 등" } else { "" };
        writeln!(
            err,
            "docs: git add 하지 않은 {}{more} 은 문서에 넣지 않았다. 더한 뒤 다시 만든다",
            shown.join(", ")
        )?;
    }
    Ok(written.problems)
}
