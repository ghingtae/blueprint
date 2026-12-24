//! 무엇이 검사 대상 파일이고, 구문 해석기가 그 글에서 무엇을 읽어 오는가.

use std::collections::BTreeSet;

use core_types::{ContextName, Lang, Segments};

use crate::config::{PythonMinor, RootLang};

/// TypeScript 루트에서 검사하는 파일의 확장자. 어떤 문법으로 읽을지는 TypeScript 컴파일러가 파일 이름으로 정한다.
pub(crate) const SCRIPT_EXTENSIONS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];

/// 구문 해석기에 넘기는 "이 글을 어떤 문법으로 읽는가". 언어만으로는 모자라다.
/// 같은 글이라도 `python = "3.10"` 과 `"3.12"` 에서 판정이 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Python { version: Option<PythonMinor> },
    Java,
    Kotlin,
    Swift,
}

/// 루트 안의 검사 대상 파일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFile {
    /// `Cargo.toml`. Rust 의 의존은 여기서 읽는다.
    Manifest,
    /// `.rs`. 자리만 본다. `use` 는 컴파일러가 맡는다.
    RustCode,
    /// TypeScript, JavaScript. 글이 아니라 파일을 TypeScript 컴파일러에 넘겨 읽는다.
    Script,
    Text(SourceKind),
}

impl SourceFile {
    /// 이 파일의 언어. Java 와 Kotlin 은 한 루트에 섞어 둘 수 있어 루트의 언어와 다를 수 있다.
    pub fn lang(self, root: &RootLang) -> Lang {
        match self {
            Self::Text(SourceKind::Java) => Lang::Java,
            Self::Text(SourceKind::Kotlin) => Lang::Kotlin,
            _ => root.lang(),
        }
    }
}

/// Python `PurePath.suffix` 와 같다. 점으로 시작하거나 끝나는 이름에는 확장자가 없다.
fn suffix(file_name: &str) -> Option<&str> {
    let dot = file_name.rfind('.')?;
    (dot > 0 && dot + 1 < file_name.len()).then(|| file_name.get(dot + 1..)).flatten()
}

/// 이 루트에서 이 이름의 파일이 검사 대상인가.
pub fn classify(root: &RootLang, file_name: &str) -> Option<SourceFile> {
    let ext = suffix(file_name);
    match root {
        RootLang::Rust if file_name == "Cargo.toml" => Some(SourceFile::Manifest),
        RootLang::Rust => (ext == Some("rs")).then_some(SourceFile::RustCode),
        RootLang::Python { version } => (ext == Some("py")).then_some(SourceFile::Text(SourceKind::Python { version: *version })),
        // 모듈의 의존을 적는 설정이다. 소스 폴더의 맨 위에만 둘 수 있고 코드를 담지 못한다.
        RootLang::Java | RootLang::Kotlin if file_name == "module-info.java" => None,
        RootLang::Java | RootLang::Kotlin => match ext {
            Some("java") => Some(SourceFile::Text(SourceKind::Java)),
            Some("kt" | "kts") => Some(SourceFile::Text(SourceKind::Kotlin)),
            _ => None,
        },
        RootLang::Swift => (ext == Some("swift")).then_some(SourceFile::Text(SourceKind::Swift)),
        RootLang::TypeScript { .. } => ext
            .is_some_and(|ext| SCRIPT_EXTENSIONS.contains(&ext))
            .then_some(SourceFile::Script),
    }
}

const SKIP_DIRS: [&str; 3] = ["node_modules", "__pycache__", "site-packages"];

/// 이 폴더 조각 아래는 검사하지 않는가. 받아 온 코드와 도구가 만든 폴더다.
/// 첫 폴더가 컨텍스트 이름이면 그 폴더는 예외다(컨텍스트 이름이 `node_modules` 일 수도 있다).
pub fn skipped(dirs: &[String], contexts: &BTreeSet<ContextName>) -> bool {
    let dirs = match dirs.split_first() {
        Some((first, rest)) if contexts.contains(first.as_str()) => rest,
        _ => dirs,
    };
    dirs.iter().any(|d| SKIP_DIRS.contains(&d.as_str()) || d.starts_with('.'))
}

/// 구문 해석기가 글에서 읽은 것. 뜻은 아직 붙지 않았다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceFacts {
    pub imports: Vec<RawImport>,
    /// TypeScript 와 Java 의 빈 catch 가 시작하는 줄(L01). 다른 언어는 비어 있다.
    pub empty_catches: Vec<u32>,
    /// Java 와 Kotlin 의 package 선언. 선언이 없거나 다른 언어면 `None` 이다. import 가 없는 파일도 이 값으로 자리를 대조한다.
    pub package: Option<Vec<String>>,
}

/// 줄 번호는 1부터 세고, 줄을 알 수 없으면 0 이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawImport {
    /// `import a.b` 와 `from a import b` 는 둘 다 `["a", "b"]` 다.
    PythonAbsolute {
        line: u32,
        dotted: Vec<String>,
    },
    PythonRelative {
        line: u32,
        level: u32,
        dotted: Vec<String>,
    },
    /// TypeScript 의 모듈 지정자.
    Specifier {
        line: u32,
        text: String,
    },
    /// Cargo.toml 의 의존 하나. `path` 는 path 의존이 어떤 Rust 루트 안을 가리킬 때 그 루트 기준 조각이다.
    Crate {
        line: u32,
        package: String,
        path: Option<Segments>,
        dev: bool,
        remote: bool,
    },
    /// Java 와 Kotlin 의 import 문. Java 는 import 하지 않고 코드에 적은 클래스의 전체 이름도 이것이다.
    JvmName {
        line: u32,
        dotted: Vec<String>,
    },
    /// Java 코드에 점으로 이어 적었지만 값에 딸린 이름(`order.items`)일 수 있는 것. 아는 접두사로 시작할 때만 우리 코드다.
    JvmMention {
        line: u32,
        dotted: Vec<String>,
    },
    SwiftModule {
        line: u32,
        raw: String,
    },
}

/// 구문을 해석하지 못했다(A12). 통과로 보지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unparseable {
    pub line: u32,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contexts(names: &[&str]) -> BTreeSet<ContextName> {
        names.iter().filter_map(|n| ContextName::new(n)).collect()
    }

    fn dirs(path: &str) -> Vec<String> {
        path.split('/').map(str::to_owned).collect()
    }

    #[test]
    fn extensions_decide_what_is_checked() {
        let ts = RootLang::TypeScript {
            alias: Vec::new(),
            framework: None,
        };
        for name in ["Screen.tsx", "vite-env.d.ts", "types.d.mts", "a.d.js", "legacy.cjs"] {
            assert_eq!(Some(SourceFile::Script), classify(&ts, name), "{name}");
        }
        assert_eq!(None, classify(&ts, "styles.css"));
        assert_eq!(None, classify(&ts, ".ts"));
        assert_eq!(None, classify(&ts, "a.TS"));
        assert_eq!(Some(SourceFile::Manifest), classify(&RootLang::Rust, "Cargo.toml"));
        assert_eq!(Some(SourceFile::RustCode), classify(&RootLang::Rust, "lib.rs"));
        assert_eq!(None, classify(&RootLang::Python { version: None }, "Cargo.toml"));
        assert_eq!(
            Some(SourceFile::Text(SourceKind::Kotlin)),
            classify(&RootLang::Kotlin, "build.gradle.kts")
        );
        for jvm in [RootLang::Java, RootLang::Kotlin] {
            let langs = ["Order.java", "Order.kt"].map(|name| classify(&jvm, name).map(|file| file.lang(&jvm)));
            assert_eq!(
                [Some(Lang::Java), Some(Lang::Kotlin)],
                langs,
                "한 루트에 섞여 있어도 둘 다 검사한다"
            );
            assert_eq!(None, classify(&jvm, "module-info.java"));
        }
    }

    #[test]
    fn fetched_and_tool_made_folders_are_skipped_except_a_context_of_that_name() {
        let declared = contexts(&["node_modules", "ordering"]);
        assert!(!skipped(&dirs("node_modules/domain"), &declared));
        assert!(skipped(&dirs("node_modules/domain/node_modules"), &declared));
        assert!(skipped(&dirs("ordering/.cache"), &declared));
        assert!(skipped(&dirs(".venv/lib"), &declared));
        assert!(skipped(&dirs("lib/site-packages/x"), &declared));
        assert!(!skipped(&dirs("ordering/domain/build"), &declared));
        assert!(!skipped(&[], &declared));
    }
}
