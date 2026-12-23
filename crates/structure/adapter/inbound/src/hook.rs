//! 훅 이벤트 JSON 을 유스케이스 입력으로 옮기고, 결과를 stdout, stderr, 종료 코드로 옮긴다.

use std::io::{self, Write};
use std::path::PathBuf;

use core_platform::{FsError, RawPath};
use core_types::{CONFIG_NAME, ReportPath, RuleId, Violation};
use serde_json::{Map, Value, json};
use structure_application::port::ChangedFilesPort;
use structure_application::{Checker, Outcome, in_service};

use crate::FAILED;

/// 훅의 종료 코드. Claude Code 는 2 의 stderr 를 Claude 에게 보여 준다.
pub const QUIET: u8 = 0;
pub const REPORTED: u8 = 2;

/// 검사하지 못한 것은 통과가 아니다. Claude 가 사용자에게 알리게 한다.
const TELL_THE_USER: &str = "이 사실을 사용자에게 알린다.";

/// 메시지를 보낼 때마다 문맥에 넣는 글.
const MODE_FIRST: &str = "이 메시지가 코드, 설정, 문서를 만들거나 고치는 일이면(하던 일을 이어 하는 것도 포함한다) 다른 도구보다 먼저 Skill 도구로 bcode:mode 를 부른다. 본문이 이미 문맥에 있으면 다시 부르지 않고 그 순서를 따른다. 묻는 말에 답만 하면 되는 일이면 부르지 않는다.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    SessionStart,
    Prompt,
    PostEdit,
    PostBash,
}

impl Hook {
    /// `bcode hook <이름>` 의 이름.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "session-start" => Some(Self::SessionStart),
            "prompt" => Some(Self::Prompt),
            "post-edit" => Some(Self::PostEdit),
            "post-bash" => Some(Self::PostBash),
            _ => None,
        }
    }

    /// 돌리지 못했을 때의 종료 코드. 메시지를 보낼 때의 훅이 2 로 끝나면 사용자의 메시지가 지워지므로 1 로 끝난다.
    pub fn failed(self) -> u8 {
        match self {
            Self::Prompt => FAILED,
            Self::SessionStart | Self::PostEdit | Self::PostBash => REPORTED,
        }
    }
}

/// 훅이 쓰는 바깥 것들. `rules_source` 는 세션을 열 때 알리는 규칙 원천이다.
pub struct HookPorts<'p> {
    pub checker: &'p Checker<'p>,
    pub changed: &'p dyn ChangedFilesPort,
    pub rules_source: &'p str,
}

/// stdin 으로 받은 훅 이벤트 하나를 처리한다.
pub fn hook(hook: Hook, event: &[u8], ports: &HookPorts<'_>, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
    let event = match Event::read(event) {
        Ok(event) => event,
        Err(e) => {
            writeln!(err, "bcode: 훅 이벤트를 읽지 못했다({e}). 구조 검사를 하지 못했다. {TELL_THE_USER}")?;
            return Ok(hook.failed());
        }
    };
    let outcomes = match hook {
        Hook::SessionStart => in_service(&event.cwd()).map(|inside| if inside { vec![Shown::Guidance] } else { Vec::new() }),
        // 폴더를 읽지 못하는 문제는 세션을 열 때의 훅이 알린다. 여기서도 알리면 메시지마다 같은 오류가 나온다.
        Hook::Prompt => Ok(match in_service(&event.cwd()) {
            Ok(true) => vec![Shown::Mode],
            Ok(false) | Err(_) => Vec::new(),
        }),
        Hook::PostEdit => match event.file() {
            Some(file) => ports
                .checker
                .check_edited(&file)
                .map(|outcomes| outcomes.into_iter().map(Shown::Edited).collect()),
            None => Ok(Vec::new()),
        },
        Hook::PostBash => ports
            .checker
            .check_after_shell(&event.cwd(), ports.changed)
            .map(|outcome| vec![Shown::AfterShell(outcome)]),
    };
    let outcomes = match outcomes {
        Ok(outcomes) => outcomes,
        Err(e) => {
            unknown_path(&e, err)?;
            return Ok(hook.failed());
        }
    };
    let mut status = QUIET;
    for shown in outcomes {
        status = status.max(shown.write(ports.rules_source, out, err)?);
    }
    Ok(status)
}

fn unknown_path(error: &FsError, err: &mut dyn Write) -> io::Result<()> {
    writeln!(err, "bcode: 검사할 경로를 확인하지 못했다. {error}. {TELL_THE_USER}")
}

/// 훅 하나가 밖으로 내보낼 것.
enum Shown {
    Guidance,
    Mode,
    Edited(Outcome),
    AfterShell(Outcome),
}

impl Shown {
    fn write(self, rules_source: &str, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
        let (outcome, closing) = match self {
            Self::Guidance => {
                writeln!(
                    out,
                    "이 레포는 팀 공통 아키텍처를 쓴다(bcode). 코드를 만들거나 고치는 일은 mode 스킬로 시작한다. 파일을 고치면 구조 검사가 자동으로 돌고, 위반은 예외로 두지 않고 고친다. 규칙 원천: {rules_source}"
                )?;
                return Ok(QUIET);
            }
            Self::Mode => {
                let context = json!({ "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "additionalContext": MODE_FIRST } });
                writeln!(out, "{context}")?;
                return Ok(QUIET);
            }
            Self::Edited(outcome) => (outcome, "이 위반을 예외로 두지 말고 지금 고친다. 방법은 mode 스킬에 있다."),
            Self::AfterShell(outcome) => (
                outcome,
                "셸 명령으로 바뀐 파일에서 구조 위반이 나왔다. 예외로 두지 말고 지금 고친다. 방법은 mode 스킬에 있다.",
            ),
        };
        let report = match outcome {
            Outcome::Nothing => return Ok(QUIET),
            Outcome::Config(e) => {
                writeln!(
                    err,
                    "{}",
                    Violation::new(RuleId::A11, ReportPath::new(CONFIG_NAME), 0, e.to_string())
                )?;
                return Ok(REPORTED);
            }
            Outcome::Checked(report) => report,
        };
        for violation in &report.violations {
            writeln!(err, "{violation}")?;
        }
        for gap in &report.gaps {
            writeln!(err, "bcode: 일부 파일을 검사하지 못했다. {}. {TELL_THE_USER}", gap.reason)?;
        }
        if !report.violations.is_empty() {
            writeln!(err, "{closing}")?;
        }
        Ok(if report.passed() { QUIET } else { REPORTED })
    }
}

/// 훅 이벤트에서 구조 검사가 쓰는 값.
struct Event {
    cwd: PathBuf,
    file: Option<PathBuf>,
}

impl Event {
    fn read(event: &[u8]) -> Result<Self, String> {
        let event: Value = serde_json::from_slice(event).map_err(|e| e.to_string())?;
        // 이벤트의 꼴이 아닌 JSON 은 오류다. 빈 이벤트로 읽으면 검사 없이 조용히 끝난다.
        let event = event.as_object().ok_or("이벤트가 JSON 객체가 아니다")?;
        let no_input = Map::new();
        let input = match event.get("tool_input") {
            None | Some(Value::Null) => &no_input,
            Some(Value::Object(input)) => input,
            Some(_) => return Err("tool_input 이 객체가 아니다".to_owned()),
        };
        text_of(event, "tool_name")?;
        let mut file = None;
        for key in ["file_path", "notebook_path", "path"] {
            if file.is_none() {
                file = text_of(input, key)?;
            }
        }
        Ok(Self {
            cwd: PathBuf::from(text_of(event, "cwd")?.unwrap_or_else(|| ".".to_owned())),
            file: file.map(PathBuf::from),
        })
    }

    fn cwd(&self) -> RawPath {
        RawPath::new(self.cwd.clone())
    }

    /// 도구가 다룬 파일. 상대 경로는 이벤트의 `cwd` 기준이다.
    fn file(&self) -> Option<RawPath> {
        self.file.as_ref().map(|file| RawPath::new(self.cwd.join(file)))
    }
}

/// 없거나 빈 값은 `None`. 글이 아닌 값은 오류다.
fn text_of(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} 가 글이 아니다")),
    }
}
