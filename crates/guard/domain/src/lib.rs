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

/// 판정할 파일 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 디스크에 적힌 표기.
    pub disk: Spelling,
    /// Python 판이 적던 표기. 디스크 표기와 다를 때만 있다(글자로 닮지 않은 별칭으로 가리켰다).
    /// 두 표기 가운데 하나라도 걸리면 막는다. 디스크 표기만 보면 Python 판이 막던 별칭이 풀린다.
    pub legacy: Option<Spelling>,
    pub generated: Generated,
}

/// 파일을 가리키는 표기 하나. 경로는 `/` 구분이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    /// 설정 폴더 기준. 설정 파일이 없으면 파일 이름.
    pub rel: String,
    pub full: String,
}

impl Target {
    /// 디스크 표기가 먼저다.
    fn spellings(&self) -> impl Iterator<Item = &Spelling> {
        std::iter::once(&self.disk).chain(&self.legacy)
    }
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

/// 패턴 일치는 Python 판이 어느 운영체제에서든 맞다고 한 것을 모두 맞다고 한다. 하나라도 맞으면 맞다.
/// - 적힌 그대로(POSIX 의 `fnmatch`).
/// - 대소문자를 접어서. 대소문자를 구분하지 않는 볼륨에서 `.ENV` 는 `.env` 다(Windows 의 `fnmatch` 도 접는다).
///   접은 것만 보면 `[!A]` 같은 패턴의 뜻이 바뀌므로 적힌 그대로의 일치를 버리지 않는다.
/// - 구분자를 한쪽으로 모아서. Windows 의 `fnmatch` 는 패턴과 경로의 `/` 를 `\` 로 바꾸고 접어서 견준다(`ntpath.normcase`).
///   `[0-_]` 처럼 `\` 는 품고 `/` 는 품지 않는 글자 범위가 있으므로 `\` 쪽으로 모은 것이 Windows 의 판정이다.
///   `/` 쪽으로 모은 것은 `\` 로 적은 패턴을 Windows 밖에서도 지키려고 함께 본다.
///
/// `**/` 로 시작하는 패턴은 그 앞부분을 뗀 것도 같은 세 가지로 견준다. Python 판이 뗀 패턴을 `fnmatch` 에 다시 넘기기 때문이다.
/// 구분자를 바꾼 뒤에는 `**\` 가 되어 떼어지지 않으므로 여기서 먼저 뗀다. 떼는 것은 한 번이다(`**/**/*.ts` 는 `**/*.ts` 까지).
fn matches(pattern: &str, path: &str) -> bool {
    let either_case = |pattern: &str, path: &str| {
        Pattern::as_written(pattern).matches(path) || Pattern::as_written(&pattern.to_lowercase()).matches(&path.to_lowercase())
    };
    let any_separator = |pattern: &str| {
        either_case(pattern, path)
            || either_case(&pattern.replace('\\', "/"), &path.replace('\\', "/"))
            || either_case(&pattern.replace('/', "\\"), &path.replace('/', "\\"))
    };
    any_separator(pattern) || pattern.strip_prefix("**/").is_some_and(any_separator)
}

fn any_matches(patterns: &[impl AsRef<str>], path: &str) -> bool {
    patterns.iter().any(|pattern| matches(pattern.as_ref(), path))
}

/// 막을 이유를 찾은 순서대로 돌려준다. 비어 있으면 도구 호출을 그대로 둔다.
pub fn judge(call: &ToolCall, protected: &[&str]) -> Vec<Violation> {
    match call {
        ToolCall::Shell { dialect, command } => {
            // 같은 파일을 가리키는 다른 표기(`.claude/./settings.json`)도 걸려야 한다. 보고에는 명령에 적힌 낱말을 쓴다.
            let names_protected = |token: &String| any_matches(protected, token) || any_matches(protected, &shell::tidy(token));
            let words = shell::words(*dialect, command);
            let mut hits: Vec<String> = words.shell.into_iter().filter(names_protected).collect();
            // Python 판이 보던 낱말은 셸의 낱말로 걸린 것을 품고 있지 않을 때만 더한다. 같은 낱말을 두 번 보고하지 않는다.
            let only_legacy: Vec<String> = words
                .legacy
                .into_iter()
                .filter(|token| names_protected(token) && !hits.iter().any(|hit| token.contains(hit.as_str())))
                .collect();
            hits.extend(only_legacy);
            // 따옴표를 읽지 않고 가른 낱말은 앞의 것들의 조각이다. 이미 걸린 낱말에 들어 있지 않은 것만 더한다. 한 경로를 두 번 보고하지 않는다.
            // 그 낱말은 이스케이프 글자를 남긴 꼴과 지운 꼴로 두 번 나오고 따옴표 글자가 지워져 있으므로 그 글자들을 빼고 견준다.
            let bare = |word: &str| word.replace(['\\', '`', '\'', '"'], "");
            for token in words.flat {
                if names_protected(&token) && !hits.iter().any(|hit| bare(hit).contains(&bare(&token))) {
                    hits.push(token);
                }
            }
            hits.into_iter()
                .map(|token| Violation::new(RuleId::A10, ReportPath::new(token), 0, "셸 명령이 보호된 파일을 다룬다"))
                .collect()
        }
        ToolCall::File { access, targets } => targets
            .iter()
            .filter_map(|target| judge_target(*access, target, protected))
            .collect(),
    }
}

fn judge_target(access: Access, target: &Target, protected: &[&str]) -> Option<Violation> {
    let hit = |rule, at: &Spelling, detail: &str| Some(Violation::new(rule, ReportPath::new(at.rel.clone()), 0, detail));
    let is_protected = |at: &&Spelling| any_matches(protected, &at.rel) || any_matches(protected, &at.full);
    if let Some(at) = target.spellings().find(is_protected) {
        return hit(RuleId::A10, at, "보호된 파일이다");
    }
    if access == Access::Read {
        return None;
    }
    match &target.generated {
        Generated::Unreadable {
            target_is_the_config: false,
        } => hit(
            RuleId::A09,
            &target.disk,
            "archcheck.toml 을 읽을 수 없어 생성 파일인지 판정할 수 없다. archcheck.toml 을 먼저 고친다",
        ),
        Generated::Known(patterns) => target
            .spellings()
            .find(|at| any_matches(patterns, &at.rel))
            .and_then(|at| hit(RuleId::A09, at, "스키마에서 생성한 파일이다")),
        Generated::NoConfig | Generated::Unreadable { .. } => None,
    }
}
