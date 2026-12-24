//! 새 서비스 레포 만들기의 adapter/inbound. 바깥이 먼저 부르는 쪽. 명령줄 인자를 유스케이스 입력으로 옮기고, 결과를 출력과 종료 코드로 옮긴다.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

use core_types::Lang;
use scaffold_application::{CreateError, CreateService, Request};
use scaffold_domain::Inputs;

/// `bcode new-service` 의 종료 코드. 만든 뒤에는 구조 검사의 종료 코드로 끝난다.
pub const FAILED: u8 = 1;
pub const BAD_USAGE: u8 = 2;

const USAGE: &str = "쓰는 법: bcode new-service DIR --name NAME --summary TEXT --lang rust|python|typescript|java|kotlin|swift --root PATH --context 이름[=설명]...
       [--framework next] [--python 3.12] [--alias 접두사=경로]... [--generated PATTERN]... [--org ghingtae] [--harness-ref TAG] [--with-claude-settings]";

/// 주지 않았을 때 쓰는 GitHub 조직. blueprint 가 공개된 자리다.
const DEFAULT_ORG: &str = "ghingtae";

/// `args` 는 `new-service` 다음의 인자다.
pub fn new_service(args: Vec<OsString>, usecase: &CreateService<'_>, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
    let request = match parse(args) {
        Ok(request) => request,
        Err(Unusable::Usage(problem)) => {
            writeln!(err, "bcode new-service: {problem}\n{USAGE}")?;
            return Ok(BAD_USAGE);
        }
        Err(Unusable::NotUtf8(option)) => {
            writeln!(
                err,
                "new_service: 입력에 UTF-8 로 쓸 수 없는 문자가 있어 아무것도 만들지 않았다: {option}"
            )?;
            return Ok(FAILED);
        }
    };
    let created = match usecase.create(request) {
        Ok(created) => created,
        Err(e) => {
            writeln!(err, "new_service: {e}")?;
            if let CreateError::Failed(failure) = &e {
                if !failure.placed.is_empty() {
                    let placed: Vec<String> = failure.placed.iter().map(|path| path.display().to_string()).collect();
                    writeln!(
                        err,
                        "new_service: 이미 만들어 남긴 것(같은 입력으로 다시 돌리면 나머지만 만든다): {}",
                        placed.join(", ")
                    )?;
                }
                if let Some(partial) = &failure.partial {
                    writeln!(
                        err,
                        "new_service: 쓰다가 실패해 덜 찬 채 남은 파일(지운 뒤에 다시 돌린다): {}",
                        partial.display()
                    )?;
                }
            }
            return Ok(FAILED);
        }
    };
    for file in &created.files {
        writeln!(out, "만듦 {}", file.display())?;
    }
    if created.settings_left_to_a_person {
        writeln!(
            out,
            "남은 일: .claude/settings.json 은 보호 파일이라 사람이 만든다. 이 스크립트를 --with-claude-settings 로 다시 돌리거나 templates/settings.json 을 복사한다."
        )?;
    }
    out.write_all(&created.check.stdout)?;
    err.write_all(&created.check.stderr)?;
    Ok(created.check.exit)
}

enum Unusable {
    Usage(String),
    /// 어느 옵션의 값이 글이 아닌가.
    NotUtf8(String),
}

impl From<lexopt::Error> for Unusable {
    fn from(error: lexopt::Error) -> Self {
        Self::Usage(error.to_string())
    }
}

fn parse(args: Vec<OsString>) -> Result<Request, Unusable> {
    let mut parser = lexopt::Parser::from_args(args);
    let mut dir = None;
    let (mut name, mut summary, mut lang, mut framework) = (None, None, None, None);
    let (mut root, mut python, mut org, mut harness_ref) = (None, None, None, None);
    let (mut contexts, mut alias, mut generated) = (Vec::new(), Vec::new(), Vec::new());
    let mut with_claude_settings = false;
    while let Some(arg) = parser.next()? {
        let option = match arg {
            lexopt::Arg::Long(option) => option.to_owned(),
            lexopt::Arg::Value(value) if dir.is_none() => {
                dir = Some(PathBuf::from(value));
                continue;
            }
            other => return Err(other.unexpected().into()),
        };
        if option == "with-claude-settings" {
            with_claude_settings = true;
            continue;
        }
        let mut text =
            || -> Result<String, Unusable> { parser.value()?.into_string().map_err(|_| Unusable::NotUtf8(format!("--{option}"))) };
        match option.as_str() {
            "name" => name = Some(text()?),
            "summary" => summary = Some(text()?),
            "lang" => {
                let given = text()?;
                lang = Some(Lang::from_name(&given).ok_or_else(|| Unusable::Usage(format!("--lang '{given}' 는 모르는 언어다")))?);
            }
            "framework" => framework = Some(text()?),
            "root" => root = Some(text()?),
            "context" => contexts.push(text()?),
            "python" => python = Some(text()?),
            "alias" => alias.push(text()?),
            "generated" => generated.push(text()?),
            "org" => org = Some(text()?),
            "harness-ref" => harness_ref = Some(text()?),
            _ => return Err(Unusable::Usage(format!("--{option} 는 모르는 옵션이다"))),
        }
    }
    let required = |value: Option<String>, option: &str| value.ok_or_else(|| Unusable::Usage(format!("{option} 이 필요하다")));
    if contexts.is_empty() {
        return Err(Unusable::Usage("--context 가 필요하다".to_owned()));
    }
    Ok(Request {
        dir: dir.ok_or_else(|| Unusable::Usage("만들 폴더 DIR 이 필요하다".to_owned()))?,
        inputs: Inputs {
            name: required(name, "--name")?,
            summary: required(summary, "--summary")?,
            lang: lang.ok_or_else(|| Unusable::Usage("--lang 이 필요하다".to_owned()))?,
            framework,
            root: required(root, "--root")?,
            contexts,
            python,
            alias,
            generated,
            org: org.unwrap_or_else(|| DEFAULT_ORG.to_owned()),
            harness_ref,
            with_claude_settings,
        },
    })
}
