//! archcheck.toml 이 선언한 것과 그 검증. 디스크 경로는 여기 없다.

use std::collections::BTreeSet;
use std::fmt;

use core_types::{ContextName, Lang, Pattern};

/// 설정을 믿을 수 없다(A11). 문장은 무엇이 틀렸고 어떻게 고치는지 적는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn error<T>(message: impl Into<String>) -> Result<T, ConfigError> {
    Err(ConfigError(message.into()))
}

/// 대상 Python 의 부 버전(3.x 의 x). 구문 해석기가 아는 범위 밖의 값은 만들 수 없다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PythonMinor(u8);

impl PythonMinor {
    /// 구문 해석기(ruff_python_parser 0.0.25)가 대상으로 받는 범위. outbound 의 테스트가 해석기의 값과 같은지 확인한다.
    pub const MIN: u8 = 7;
    pub const MAX: u8 = 15;

    pub fn new(minor: u8) -> Option<Self> {
        (Self::MIN..=Self::MAX).contains(&minor).then_some(Self(minor))
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// 설정 파일에서 글자 그대로 읽은 것. 타입만 맞췄고 뜻은 아직 검증하지 않았다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawConfig {
    pub keys: Vec<String>,
    /// `None` 은 문자열 배열이 아닌 값이 적혀 있었다는 뜻이다.
    pub generated: Option<Vec<String>>,
    pub contexts: Vec<String>,
    pub roots: Vec<RawRoot>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawRoot {
    pub keys: Vec<String>,
    pub path: Option<String>,
    pub lang: Option<String>,
    pub alias: Vec<(String, String)>,
    pub python: RawText,
    pub framework: RawText,
}

/// 글로 적어야 하는 값.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RawText {
    #[default]
    Absent,
    Text(String),
    /// 문자열이 아닌 값(숫자 `3.10` 은 `3.1` 로 읽힌다).
    NotText,
}

/// archcheck.toml 이 선언한 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub contexts: BTreeSet<ContextName>,
    pub generated: Vec<Pattern>,
    pub roots: Vec<RootDecl>,
}

impl Declared {
    pub fn context(&self, name: &str) -> Option<&ContextName> {
        self.contexts.get(name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootDecl {
    /// 설정 폴더 기준으로 적은 경로 그대로.
    pub path: String,
    pub lang: RootLang,
}

/// 파일 몇 개의 자리를 스스로 정하는 프레임워크.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framework {
    Next,
}

/// Next.js 가 `app/` 옆에 두라고 정한 파일이다. 요청이 오거나 서버가 켜질 때 Next.js 가 부른다. middleware 는 proxy 의 옛 이름이다.
const NEXT_FILES: [&str; 5] = ["proxy", "middleware", "instrumentation", "instrumentation-client", "mdx-components"];

impl Framework {
    /// 소스 루트 바로 아래에 두라고 이 프레임워크가 정한 이름인가. `import` 에 적은 것처럼 확장자가 없어도 된다.
    pub(crate) fn places_at_root(self, file_name: &str) -> bool {
        match self {
            Self::Next => {
                let stem = ["ts", "tsx", "js", "jsx"]
                    .iter()
                    .find_map(|extension| file_name.strip_suffix(extension)?.strip_suffix('.'));
                NEXT_FILES.contains(&stem.unwrap_or(file_name))
            }
        }
    }
}

/// 언어와 그 언어에만 딸린 설정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootLang {
    Python {
        version: Option<PythonMinor>,
    },
    TypeScript {
        /// 긴 접두사부터 적용한다.
        alias: Vec<(String, String)>,
        framework: Option<Framework>,
    },
    Rust,
    Java,
    Kotlin,
    Swift,
}

impl RootLang {
    pub const fn lang(&self) -> Lang {
        match self {
            Self::Python { .. } => Lang::Python,
            Self::TypeScript { .. } => Lang::TypeScript,
            Self::Rust => Lang::Rust,
            Self::Java => Lang::Java,
            Self::Kotlin => Lang::Kotlin,
            Self::Swift => Lang::Swift,
        }
    }
}

const CONFIG_KEYS: [&str; 3] = ["contexts", "generated", "root"];
const ROOT_KEYS: [&str; 5] = ["path", "lang", "alias", "python", "framework"];

fn unknown_keys(keys: &[String], known: &[&str]) -> Option<String> {
    let mut unknown: Vec<&str> = keys.iter().map(String::as_str).filter(|k| !known.contains(k)).collect();
    unknown.sort_unstable();
    (!unknown.is_empty()).then(|| unknown.join(", "))
}

/// 루트가 아닌 부분의 검증. `config_name` 은 문장에 넣을 설정 파일 이름이다.
pub fn declare_head(raw: &RawConfig, config_name: &str) -> Result<(BTreeSet<ContextName>, Vec<Pattern>), ConfigError> {
    let Some(generated) = &raw.generated else {
        return error("generated 는 문자열 배열이다");
    };
    if let Some(unknown) = unknown_keys(&raw.keys, &CONFIG_KEYS) {
        return error(format!("{config_name} 에 알 수 없는 키가 있다: {unknown}"));
    }
    let mut contexts = BTreeSet::new();
    let mut bad = Vec::new();
    for name in &raw.contexts {
        match ContextName::new(name) {
            Some(context) => {
                contexts.insert(context);
            }
            None => bad.push(name.as_str()),
        }
    }
    if !bad.is_empty() {
        return error(format!("컨텍스트 이름이 규칙에 맞지 않는다: {}", bad.join(", ")));
    }
    Ok((contexts, generated.iter().map(|g| Pattern::new(g)).collect()))
}

/// 설정에 적힌 루트 폴더가 디스크에 있는가. application 이 미리 물어 온다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootPresence {
    Dir,
    Missing,
    /// 물었지만 답을 얻지 못했다. 이유를 담는다.
    Unknown(String),
    /// 아직 만들지 않은 레포의 설정을 검증할 때는 폴더가 없어도 된다.
    NotRequired,
}

pub fn declare_root(raw: &RawRoot, presence: &RootPresence) -> Result<RootDecl, ConfigError> {
    if let Some(unknown) = unknown_keys(&raw.keys, &ROOT_KEYS) {
        return error(format!("[[root]] 에 알 수 없는 키가 있다: {unknown}"));
    }
    let Some(lang) = raw.lang.as_deref().and_then(Lang::from_name) else {
        let names: Vec<&str> = Lang::ALL.iter().map(|l| l.name()).collect();
        return error(format!(
            "[[root]] lang 은 {} 중 하나다: {}",
            names.join(", "),
            raw.lang.as_deref().unwrap_or("(없음)")
        ));
    };
    let Some(path) = raw.path.clone() else {
        return error("[[root]] 에 path 가 없다");
    };
    match presence {
        RootPresence::Dir | RootPresence::NotRequired => {}
        RootPresence::Missing => {
            return error(format!(
                "[[root]] path '{path}' 폴더가 없다. 검사할 파일이 하나도 없으면 검사가 거짓으로 통과한다"
            ));
        }
        RootPresence::Unknown(why) => return error(format!("[[root]] path '{path}' 폴더를 확인할 수 없다: {why}")),
    }
    let version = match (&raw.python, lang) {
        (RawText::Absent, _) => None,
        (RawText::Text(text), Lang::Python) => Some(python_minor(text)?),
        _ => return error("[[root]] python 은 Python 루트에만 \"3.12\" 같은 형식으로 적는다"),
    };
    let framework = match (&raw.framework, lang) {
        (RawText::Absent, _) => None,
        (RawText::Text(name), Lang::TypeScript) if name == "next" => Some(Framework::Next),
        _ => return error("[[root]] framework 는 TypeScript 루트에만 적고, 값은 \"next\" 하나다. 다른 웹과 Node.js 서버는 적지 않는다"),
    };
    let lang = match lang {
        Lang::Python => RootLang::Python { version },
        Lang::TypeScript => {
            let mut alias = raw.alias.clone();
            alias.sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.chars().count()));
            RootLang::TypeScript { alias, framework }
        }
        Lang::Rust => RootLang::Rust,
        Lang::Java => RootLang::Java,
        Lang::Kotlin => RootLang::Kotlin,
        Lang::Swift => RootLang::Swift,
    };
    Ok(RootDecl { path, lang })
}

fn python_minor(text: &str) -> Result<PythonMinor, ConfigError> {
    let digits = text
        .strip_prefix("3.")
        .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    let Some(digits) = digits else {
        return error("[[root]] python 은 Python 루트에만 \"3.12\" 같은 형식으로 적는다");
    };
    // 지원하지 않는 버전을 조용히 받으면 그 버전의 문법 검사가 빠진 채 통과한다.
    match digits.parse::<u8>().ok().and_then(PythonMinor::new) {
        Some(minor) => Ok(minor),
        None => error(format!(
            "[[root]] python 은 3.{} 부터 3.{} 까지 지원한다: {text}. 더 새 버전이면 bcode 를 올린다",
            PythonMinor::MIN,
            PythonMinor::MAX
        )),
    }
}

pub fn no_roots(config_name: &str) -> ConfigError {
    ConfigError(format!("{config_name} 에 [[root]] 가 없다"))
}

pub fn no_roots_of(langs: &[Lang], config_name: &str) -> ConfigError {
    let names: Vec<String> = langs.iter().map(|lang| format!("\"{}\"", lang.name())).collect();
    ConfigError(format!(
        "{config_name} 에 lang = {} 인 [[root]] 가 없다. 검사할 소스가 하나도 없으면 검사가 거짓으로 통과한다",
        names.join(", ")
    ))
}

pub fn nested_roots(inner: &str, outer: &str) -> ConfigError {
    ConfigError(format!(
        "[[root]] 루트 '{inner}' 가 '{outer}' 안에 겹친다. 언어가 달라도 공통 폴더(core, app) 판정이 섞인다"
    ))
}
