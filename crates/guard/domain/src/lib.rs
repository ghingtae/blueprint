//! 도구 호출 전 보호 판정(A09, A10, A13)의 domain. 업무 규칙. 표준 라이브러리와 core 만 쓴다. 파일시스템, 파서, 직렬화 crate 를 쓰지 않는다(A08).
//!
//! 병합 명령 읽기(`merge.rs`)와 리뷰 보고서의 꼴(`report.rs`)도 여기 있다.
//!
//! 판정은 값만 받는다. 경로를 디스크 표기로 바꾸고 설정을 읽는 일은 application 과 outbound 가 먼저 한다.

mod locked;
mod merge;
mod report;
mod scan;
mod shell;

use core_types::{Pattern, ReportPath, RuleId, Violation};

pub use locked::{locked_files, locked_words};
pub use merge::{Destination, IsWord, MergeCommand, merge_command};
pub use report::Report;
pub use shell::Dialect;

/// 도구 호출 하나. 셸 명령이거나 파일 하나를 다루는 호출이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCall {
    Shell {
        dialect: Dialect,
        command: String,
    },
    /// 심볼릭 링크면 놓인 자리와 가리키는 대상이 따로 든다. 걸린 끝마다 한 번 보고한다.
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

/// 판정할 파일의 한 끝(놓인 자리, 또는 링크가 가리키는 자리). 그 자리를 가리키는 표기를 모두 담는다.
/// 표기 하나로 줄이지 않는다. 줄인 표기가 Python 판이 판정하던 표기와 다르면 보호가 풀린다(설계 부록 AA 1, 2번).
/// 하나라도 걸리면 막고, 처음 걸린 표기로 한 번 보고한다. Python 판의 표기가 먼저 오므로 Python 판이 막던 호출은 같은 글로 막힌다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub spellings: Vec<Spelling>,
}

/// 파일을 가리키는 표기 하나. 경로는 `/` 구분이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    /// 설정 폴더 기준. 설정 파일이 없으면 파일 이름.
    pub rel: String,
    pub full: String,
    /// 이 표기의 위에서 찾은 설정의 것. 표기마다 위의 폴더가 다를 수 있다.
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
///
/// 명령 하나에 낱말이 수만 개일 수 있다. 패턴은 한 번만 해석해 두고 쓴다.
struct Matcher {
    /// `spelled` 가 내는 여섯 꼴의 차례로.
    patterns: Vec<[Pattern; 6]>,
}

impl Matcher {
    fn new(patterns: &[impl AsRef<str>]) -> Self {
        let patterns = patterns.iter().map(AsRef::as_ref);
        Self {
            patterns: patterns
                .flat_map(|pattern| [Some(pattern), pattern.strip_prefix("**/")])
                .flatten()
                .map(|pattern| spelled(pattern).map(|text| Pattern::as_written(&text)))
                .collect(),
        }
    }

    fn matches(&self, path: &str) -> bool {
        let paths = spelled(path).map(|path| path.chars().collect::<Vec<char>>());
        self.patterns
            .iter()
            .any(|forms| forms.iter().zip(&paths).any(|(pattern, path)| pattern.matches_chars(path)))
    }
}

/// 적힌 그대로, `/` 로 모은 것, `\` 로 모은 것과 그 각각을 소문자로 접은 것.
fn spelled(text: &str) -> [String; 6] {
    let slash = text.replace('\\', "/");
    let backslash = text.replace('/', "\\");
    [
        text.to_lowercase(),
        slash.to_lowercase(),
        backslash.to_lowercase(),
        text.to_owned(),
        slash,
        backslash,
    ]
}

/// 막을 이유를 찾은 순서대로 돌려준다. 비어 있으면 도구 호출을 그대로 둔다.
pub fn judge(call: &ToolCall, protected: &[&str]) -> Vec<Violation> {
    match call {
        ToolCall::Shell { dialect, command } => {
            // 같은 파일을 가리키는 다른 표기(`.claude/./settings.json`)도 걸려야 한다. 보고에는 명령에 적힌 낱말을 쓴다.
            let protected = Matcher::new(protected);
            let names_protected = |word: &&shell::Word| protected.matches(&word.text) || protected.matches(&shell::tidy(&word.text));
            let words = shell::words(*dialect, command);
            // 한 자리를 다르게 읽은 낱말은 한 번만 보고한다. 이미 걸린 낱말과 자리가 겹치지 않을 때만 더한다.
            // PowerShell 의 `-Path:값` 은 값과 낱말 전체가 같은 자리에서 나온다(28차 리뷰 9번).
            // Python 판이 보던 낱말은 앞의 것들과 같은 자리를 다르게 읽은 것일 수 있다(27차 리뷰 8번).
            // 자리가 다르면 다른 경로이므로 합치지 않는다.
            let mut hits: Vec<&shell::Word> = Vec::new();
            for word in words.shell.iter().chain(&words.legacy).filter(names_protected) {
                if !hits.iter().any(|hit| hit.overlaps(word)) {
                    hits.push(word);
                }
            }
            // 따옴표를 읽지 않고 가른 낱말은 한 자리에서 여러 꼴로 나온다. 그 가운데 글이 같은 것은 한 번만 더한다.
            let read_with_quotes = hits.len();
            for word in words.flat.iter().filter(names_protected) {
                let same_text = |hit: &&shell::Word| hit.text == word.text;
                if !hits.iter().any(|hit| hit.overlaps(word)) && !hits.iter().skip(read_with_quotes).any(same_text) {
                    hits.push(word);
                }
            }
            hits.into_iter()
                .map(|word| Violation::new(RuleId::A10, ReportPath::new(word.text.clone()), 0, "셸 명령이 보호된 파일을 다룬다"))
                .collect()
        }
        ToolCall::File { access, targets } => {
            let protected = Matcher::new(protected);
            targets
                .iter()
                .filter_map(|target| target.spellings.iter().find_map(|at| judge_spelling(*access, at, &protected)))
                .collect()
        }
    }
}

fn judge_spelling(access: Access, at: &Spelling, protected: &Matcher) -> Option<Violation> {
    let hit = |rule, detail: &str| Some(Violation::new(rule, ReportPath::new(at.rel.clone()), 0, detail));
    if protected.matches(&at.rel) || protected.matches(&at.full) {
        return hit(RuleId::A10, "보호된 파일이다");
    }
    if access == Access::Read {
        return None;
    }
    match &at.generated {
        Generated::Unreadable {
            target_is_the_config: false,
        } => hit(
            RuleId::A09,
            "archcheck.toml 을 읽을 수 없어 생성 파일인지 판정할 수 없다. archcheck.toml 을 먼저 고친다",
        ),
        Generated::Known(patterns) if Matcher::new(patterns).matches(&at.rel) => hit(RuleId::A09, "스키마에서 생성한 파일이다"),
        Generated::NoConfig | Generated::Known(_) | Generated::Unreadable { .. } => None,
    }
}
