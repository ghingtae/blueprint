//! 도구 호출 전 보호 판정(A09, A10)의 domain. 업무 규칙. 표준 라이브러리와 core 만 쓴다. 파일시스템, 파서, 직렬화 crate 를 쓰지 않는다(A08).
//!
//! 판정은 값만 받는다. 경로를 디스크 표기로 바꾸고 설정을 읽는 일은 application 과 outbound 가 먼저 한다.

mod shell;

use core_types::{Pattern, ReportPath, RuleId, Violation};

pub use shell::Dialect;

/// 도구 호출 하나. 셸 명령이거나 파일 하나를 다루는 호출이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCall {
    Shell {
        dialect: Dialect,
        command: String,
    },
    /// 심볼릭 링크면 놓인 자리와 가리키는 대상이 따로 든다. 둘 중 하나라도 걸리면 막는다.
    File {
        access: Access,
        targets: Vec<Target>,
    },
}

/// 파일을 고치는 도구인가. 생성 파일(A09)은 고칠 때만 막는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Edit,
}

impl Access {
    /// 훅 이벤트의 `tool_name`. 고치는 도구로 알려진 넷이 아니면 읽기로 본다.
    pub fn of_tool(name: &str) -> Self {
        match name {
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Self::Edit,
            _ => Self::Read,
        }
    }
}

/// 판정할 경로 하나. 경로는 `/` 구분이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 설정 폴더 기준. 설정 파일이 없으면 파일 이름.
    pub rel: String,
    pub full: String,
    pub generated: Generated,
}

/// 이 경로에 걸리는 archcheck.toml 의 `generated`. 읽지 못한 것과 빈 목록을 가른다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Generated {
    NoConfig,
    Known(Vec<String>),
    /// 설정을 읽지 못하면 생성 파일인지 알 수 없어 수정을 막는다. 깨진 설정 파일 자신은 고칠 수 있어야 한다.
    Unreadable {
        target_is_the_config: bool,
    },
}

/// 패턴 일치는 어느 운영체제에서나 대소문자를 접는다. 대소문자를 구분하지 않는 볼륨에서 `.ENV` 는 `.env` 다.
fn matches(pattern: &str, path: &str) -> bool {
    Pattern::new(&pattern.to_lowercase()).matches(&path.to_lowercase())
}

fn any_matches(patterns: &[impl AsRef<str>], path: &str) -> bool {
    patterns.iter().any(|pattern| matches(pattern.as_ref(), path))
}

/// 막을 이유를 찾은 순서대로 돌려준다. 비어 있으면 도구 호출을 그대로 둔다.
pub fn judge(call: &ToolCall, protected: &[&str]) -> Vec<Violation> {
    match call {
        ToolCall::Shell { dialect, command } => {
            let tokens = shell::tokens(*dialect, command);
            let hits = tokens.into_iter().filter(|token| {
                // Windows 의 경로 구분자로 적은 낱말도 같은 패턴에 걸려야 한다.
                any_matches(protected, token) || any_matches(protected, &token.replace('\\', "/"))
            });
            hits.map(|token| Violation::new(RuleId::A10, ReportPath::new(token), 0, "셸 명령이 보호된 파일을 다룬다"))
                .collect()
        }
        ToolCall::File { access, targets } => targets
            .iter()
            .filter_map(|target| judge_target(*access, target, protected))
            .collect(),
    }
}

fn judge_target(access: Access, target: &Target, protected: &[&str]) -> Option<Violation> {
    let hit = |rule, detail: &str| Some(Violation::new(rule, ReportPath::new(target.rel.clone()), 0, detail));
    if any_matches(protected, &target.rel) || any_matches(protected, &target.full) {
        return hit(RuleId::A10, "보호된 파일이다");
    }
    if access == Access::Read {
        return None;
    }
    match &target.generated {
        Generated::Unreadable {
            target_is_the_config: false,
        } => hit(
            RuleId::A09,
            "archcheck.toml 을 읽을 수 없어 생성 파일인지 판정할 수 없다. archcheck.toml 을 먼저 고친다",
        ),
        Generated::Known(patterns) if any_matches(patterns, &target.rel) => hit(RuleId::A09, "스키마에서 생성한 파일이다"),
        Generated::NoConfig | Generated::Known(_) | Generated::Unreadable { .. } => None,
    }
}
