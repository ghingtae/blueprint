//! structure 의 adapter/inbound. 바깥이 먼저 부르는 쪽이다. 명령줄의 글자를 유스케이스 입력으로 옮기고, 결과를 stdout, stderr, 종료 코드로 옮긴다.

mod hook;

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::PathBuf;

use core_platform::RawPath;
use core_types::{CONFIG_NAME, Lang, ReportPath, RuleId, Violation};
use structure_application::{CheckError, CheckRequest, Checker};

pub use hook::{Hook, HookPorts, QUIET, REPORTED, hook};

/// `bcode check` 의 종료 코드.
pub const PASSED: u8 = 0;
pub const FAILED: u8 = 1;
pub const BAD_USAGE: u8 = 2;
pub const NO_CONFIG: u8 = 3;

/// `bcode check [--config PATH] [--lang LANG]... [FILE...]`. `args` 는 `check` 다음의 인자다.
/// 위반과 검사하지 못한 것은 stderr 로, "위반 없음"은 stdout 으로 낸다.
pub fn check(args: Vec<OsString>, cwd: PathBuf, checker: &Checker<'_>, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
    let request = match parse(args, cwd) {
        Ok(request) => request,
        Err(e) => {
            writeln!(
                err,
                "bcode check: {e}\n쓰는 법: bcode check [--config PATH] [--lang LANG]... [FILE...]"
            )?;
            return Ok(BAD_USAGE);
        }
    };
    let whole_repo = request.files.is_empty();
    let mut report = match checker.check(&request) {
        Ok(report) => report,
        Err(CheckError::NoConfig) => {
            writeln!(err, "archcheck: {CONFIG_NAME} 를 찾지 못했다. new 스킬로 설정 파일을 만든다.")?;
            return Ok(NO_CONFIG);
        }
        Err(CheckError::Config(e)) => {
            writeln!(
                err,
                "{}",
                Violation::new(RuleId::A11, ReportPath::new(CONFIG_NAME), 0, e.to_string())
            )?;
            return Ok(FAILED);
        }
        Err(CheckError::Path(e)) => {
            writeln!(err, "archcheck: 검사할 경로를 확인하지 못했다. {e}")?;
            return Ok(FAILED);
        }
    };
    report.violations.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    for violation in &report.violations {
        writeln!(err, "{violation}")?;
    }
    if !report.violations.is_empty() {
        writeln!(err, "archcheck: 위반 {}건", report.violations.len())?;
    }
    for gap in &report.gaps {
        writeln!(err, "archcheck: 일부 파일을 검사하지 못했다. {}", gap.reason)?;
    }
    if !report.passed() {
        return Ok(FAILED);
    }
    if whole_repo {
        writeln!(out, "archcheck: 위반 없음")?;
    }
    Ok(PASSED)
}

fn parse(args: Vec<OsString>, cwd: PathBuf) -> Result<CheckRequest, lexopt::Error> {
    let mut parser = lexopt::Parser::from_args(args);
    let mut request = CheckRequest {
        cwd: RawPath::new(cwd.clone()),
        config: None,
        files: Vec::new(),
        langs: Vec::new(),
    };
    while let Some(arg) = parser.next()? {
        match arg {
            lexopt::Arg::Long("config") => request.config = Some(RawPath::new(cwd.join(parser.value()?))),
            lexopt::Arg::Long("lang") => request.langs.push(lang(&parser.value()?)?),
            lexopt::Arg::Value(file) => request.files.push(RawPath::new(cwd.join(file))),
            other => return Err(other.unexpected()),
        }
    }
    Ok(request)
}

fn lang(name: &OsStr) -> Result<Lang, lexopt::Error> {
    name.to_str().and_then(Lang::from_name).ok_or_else(|| {
        let known: Vec<&str> = Lang::ALL.iter().map(|lang| lang.name()).collect();
        format!("--lang 은 {} 중 하나다: {}", known.join(", "), name.display()).into()
    })
}
