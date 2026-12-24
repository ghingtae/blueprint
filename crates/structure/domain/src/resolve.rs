//! 글에서 읽은 import 에 뜻을 붙인다. 내부 자리를 가리키는가, 외부 라이브러리인가.

use std::collections::BTreeSet;

use core_types::{ContextName, Lang, Segments};

use crate::config::{Declared, PythonMinor, RootLang};
use crate::place::{LAYER_DIRS, Layer, locate_target};
use crate::python_stdlib;
use crate::source::{RawImport, SCRIPT_EXTENSIONS, skipped};

/// 같은 언어의 루트들에 공통 폴더가 있는가. application 이 디스크에 물어 만든다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RootShape {
    pub has_app: bool,
    pub has_core: bool,
    pub has_core_platform: bool,
}

impl RootShape {
    /// 여러 루트를 합친다. 한 루트에라도 있으면 있는 것이다.
    pub fn or(self, other: Self) -> Self {
        Self {
            has_app: self.has_app || other.has_app,
            has_core: self.has_core || other.has_core,
            has_core_platform: self.has_core_platform || other.has_core_platform,
        }
    }
}

/// import 하나를 판정하는 데 필요한 주변 사실.
#[derive(Debug, Clone, Copy)]
pub struct Scope<'a> {
    pub declared: &'a Declared,
    pub root: &'a RootLang,
    /// 이 루트를 archcheck.toml 에 적은 경로. 설정 폴더 기준이다.
    pub root_path: &'a str,
    pub shape: RootShape,
    /// 판정하는 파일의 언어.
    pub lang: Lang,
    /// 모든 Java, Kotlin 루트에서 모은 package 접두사. 긴 것부터다.
    pub jvm_prefixes: &'a [Vec<String>],
}

/// 뜻을 붙인 import. 내부, 외부 라이브러리, 소스 루트 밖의 파일 가운데 하나다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Import {
    Internal {
        line: u32,
        raw: String,
        target: Segments,
        /// 가리키는 것이 기호까지 적혀 있다. Cargo 의존처럼 crate 만 적히면 A06 을 판정할 수 없다.
        names_symbol: bool,
    },
    External {
        line: u32,
        raw: String,
        package: String,
    },
    /// 경로로 가리켰는데 어느 TypeScript 루트에도 들지 않는다.
    Outside {
        line: u32,
        raw: String,
        /// 가리킬 수 있는 경로. 설정 폴더 기준이다.
        paths: Vec<String>,
        /// 코드를 가리키는가. 자료 이름 뒤에 코드가 숨어 있는지는 application 이 디스크에 물어 더한다.
        code: bool,
    },
}

fn internal(line: u32, raw: impl Into<String>, target: impl IntoIterator<Item = impl Into<String>>, names_symbol: bool) -> Option<Import> {
    Some(Import::Internal {
        line,
        raw: raw.into(),
        target: target.into_iter().collect(),
        names_symbol,
    })
}

fn external(line: u32, raw: impl Into<String>, package: impl Into<String>) -> Option<Import> {
    Some(Import::External {
        line,
        raw: raw.into(),
        package: package.into(),
    })
}

/// `from` 은 import 를 적은 파일의 루트 기준 조각이다. 판정할 것이 없는 import 는 `None` 이다.
pub fn resolve(raw: RawImport, from: &Segments, scope: &Scope<'_>) -> Option<Import> {
    match raw {
        RawImport::PythonAbsolute { line, dotted } => python_absolute(line, dotted, scope),
        RawImport::PythonRelative { line, level, dotted } => {
            let base = from.dirs();
            // Python 판의 `base[: len(base) - (level - 1)]`. 루트보다 위로 가는 상대 import 는 음수 자르기가 된다.
            let up = usize::try_from(level.saturating_sub(1)).unwrap_or(usize::MAX);
            let keep = match base.len().checked_sub(up) {
                Some(keep) => keep,
                None => base.len().saturating_sub(up - base.len()),
            };
            let raw = format!("{}{}", ".".repeat(usize::try_from(level).unwrap_or(0)), dotted.join("."));
            internal(line, raw, base.iter().take(keep).cloned().chain(dotted), true)
        }
        RawImport::Specifier { line, text } => specifier(line, text, from, scope),
        RawImport::Crate {
            line,
            package,
            path,
            dev,
            remote,
        } => {
            let contexts = &scope.declared.contexts;
            if let Some(path) = path
                && !skipped(path.as_slice(), contexts)
                && locate_target(path.as_slice(), scope.declared).is_some_and(|place| place.is_settled())
            {
                return internal(line, package, path.into_vec(), false);
            }
            let by_name = if remote {
                None
            } else {
                rust_crate_target(&package, contexts, scope.shape.has_app)
            };
            match by_name {
                Some(target) => internal(line, package, target, false),
                None if dev => None,
                None => {
                    let name = package.replace('-', "_");
                    external(line, package, name)
                }
            }
        }
        RawImport::JvmName { line, dotted } => {
            let raw = dotted.join(".");
            match jvm_target(&dotted, scope) {
                Some(target) => internal(line, raw, target.iter().cloned(), true),
                None => external(line, raw.clone(), raw),
            }
        }
        RawImport::JvmMention { line, dotted } if dotted.last().is_some_and(|name| names_a_class(name)) => {
            resolve(RawImport::JvmName { line, dotted }, from, scope)
        }
        // 클래스로 끝나지 않으면 값에 딸린 이름일 수 있다. 아는 접두사로 시작할 때만 우리 코드다.
        RawImport::JvmMention { line, dotted } => {
            let target = after_prefix(&dotted, scope).filter(|target| target.len() < dotted.len())?;
            internal(line, dotted.join("."), target.iter().cloned(), true)
        }
        RawImport::SwiftModule { line, raw } => {
            let module = raw.split('.').next().unwrap_or_default();
            match swift_target(module, scope) {
                Some(target) => {
                    let names_symbol = raw.contains('.');
                    internal(line, raw, target, names_symbol)
                }
                None => {
                    let module = module.to_owned();
                    external(line, raw, module)
                }
            }
        }
    }
}

fn is_zone_head(name: &str, declared: &Declared) -> bool {
    matches!(name, "app" | "core" | "shared") || declared.context(name).is_some()
}

fn python_absolute(line: u32, dotted: Vec<String>, scope: &Scope<'_>) -> Option<Import> {
    let version = match scope.root {
        RootLang::Python { version } => *version,
        _ => None,
    };
    let head = dotted.first()?.clone();
    let second = dotted.get(1).map(String::as_str);
    let structural = second.is_some_and(|s| LAYER_DIRS.contains(&s) || s == "ui");
    let stdlib = is_python_stdlib(&head, version);
    let raw = dotted.join(".");
    if is_zone_head(&head, scope.declared) && (structural || !stdlib) {
        return internal(line, raw, dotted, true);
    }
    // `src.ordering.domain` 처럼 소스 루트 이름을 앞에 붙여 쓴 import.
    if !stdlib && second.is_some_and(|s| is_zone_head(s, scope.declared)) {
        return internal(line, raw, dotted.into_iter().skip(1), true);
    }
    external(line, raw, head)
}

/// 경로 조각의 `.` 과 `..` 을 정리한다. 처음보다 위로 올라간 만큼은 `..` 로 남긴다.
fn tidy<'p>(parts: impl IntoIterator<Item = &'p str>) -> Vec<&'p str> {
    let mut out: Vec<&str> = Vec::new();
    for part in parts {
        match part {
            ".." if out.last().is_some_and(|last| *last != "..") => {
                out.pop();
            }
            "." | "" => {}
            name => out.push(name),
        }
    }
    out
}

/// 소스 루트 밖에 있어도 되는 것. 코드가 아닌 자료다. 여기 없는 확장자와 확장자 없는 이름은 코드로 본다.
const DATA_EXTENSIONS: [&str; 43] = [
    "json", "json5", "yaml", "yml", "toml", "xml", "md", "txt", "csv", "html", "css", "scss", "sass", "less", "svg", "png", "jpg", "jpeg",
    "gif", "webp", "avif", "ico", "woff", "woff2", "ttf", "otf", "mp3", "mp4", "webm", "wav", "ogg", "m4a", "flac", "pdf", "graphql",
    "gql", "glsl", "vert", "frag", "wgsl", "glb", "gltf", "hdr",
];

fn without_query(specifier: &str) -> &str {
    specifier.split(['?', '#']).next().unwrap_or_default()
}

fn names_code(specifier: &str) -> bool {
    let name = without_query(specifier).rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.')
        .is_none_or(|(_, extension)| !DATA_EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

/// `rate.json` 이라고 적어도 이 가운데 하나가 있으면 TypeScript 는 그 코드를 읽는다.
pub fn code_behind(path: &str) -> impl Iterator<Item = String> {
    ["", "/index"]
        .into_iter()
        .flat_map(move |tail| SCRIPT_EXTENSIONS.iter().map(move |extension| format!("{path}{tail}.{extension}")))
}

/// `paths` 는 설정 폴더 기준으로 가리킬 수 있는 경로다. 어느 TypeScript 루트의 안이면 그 루트의 자리이고, 아니면 소스 루트 밖이다.
fn script_path(line: u32, text: &str, paths: &[Vec<&str>], declared: &Declared) -> Option<Import> {
    let targets: Vec<Vec<&str>> = paths.iter().map(|parts| tidy(parts.iter().copied())).collect();
    for target in &targets {
        for root in &declared.roots {
            if let RootLang::TypeScript { framework, .. } = root.lang
                && let Some(inside) = target.strip_prefix(tidy(root.path.split('/')).as_slice())
                && inside.first() != Some(&"..")
            {
                // 프레임워크가 루트 바로 아래에 둔 파일은 app/ 처럼 무엇이든 import 한다. 거꾸로 가리키는 것도 app/ 과 같게 본다.
                let starts = matches!((framework, inside), (Some(framework), [name]) if framework.places_at_root(name));
                return internal(line, text, starts.then_some("app").into_iter().chain(inside.iter().copied()), true);
            }
        }
    }
    Some(Import::Outside {
        line,
        raw: text.to_owned(),
        paths: targets.iter().map(|target| target.join("/")).collect(),
        code: names_code(text),
    })
}

fn specifier(line: u32, text: String, from: &Segments, scope: &Scope<'_>) -> Option<Import> {
    let parts: Vec<&str> = text.split('/').collect();
    let path = without_query(&text).split('/');
    let root_parts = scope.root_path.split('/');
    if text.starts_with('.') {
        let dirs = from.dirs().iter().map(String::as_str);
        return script_path(line, &text, &[root_parts.chain(dirs).chain(path).collect()], scope.declared);
    }
    let aliases: &[(String, String)] = match scope.root {
        RootLang::TypeScript { alias, .. } => alias,
        _ => &[],
    };
    if let Some((prefix, replacement)) = aliases.iter().find(|(prefix, _)| text.starts_with(prefix.as_str())) {
        let rest = format!("{}/{}", replacement.trim_matches('/'), text.get(prefix.len()..).unwrap_or_default());
        return script_path(
            line,
            &text,
            &[root_parts.chain(without_query(&rest).split('/')).collect()],
            scope.declared,
        );
    }
    if text.starts_with('/') {
        // 번들러는 `/` 를 프로젝트 폴더로 읽는다. 소스 루트의 바로 위부터 설정 폴더까지 가운데 어느 것인지는 모른다.
        let above = tidy(root_parts);
        let paths: Vec<Vec<&str>> = (0..above.len().max(1))
            .rev()
            .map(|depth| above.iter().take(depth).copied().chain(path.clone()).collect())
            .collect();
        return script_path(line, &text, &paths, scope.declared);
    }
    let package = if text.starts_with('@') {
        parts.iter().take(2).copied().collect::<Vec<_>>().join("/")
    } else {
        parts.first().copied().unwrap_or_default().to_owned()
    };
    external(line, text.clone(), package)
}

/// crate 이름이 `<컨텍스트>-<계층>` 이면 그 자리다. path 가 없거나 구조 밖을 가리킬 때의 판정이다.
fn rust_crate_target(package: &str, contexts: &BTreeSet<ContextName>, has_app: bool) -> Option<Vec<String>> {
    let name = package.replace('-', "_");
    for layer in Layer::ALL {
        let context = name.strip_suffix(layer.name()).and_then(|rest| rest.strip_suffix('_'));
        if let Some(context) = context.filter(|c| contexts.contains(*c)) {
            return Some(
                std::iter::once(context)
                    .chain(layer.segments().iter().copied())
                    .map(str::to_owned)
                    .collect(),
            );
        }
    }
    (name == "app" && has_app).then(|| vec!["app".to_owned()])
}

/// package 선언에서 소스 루트 앞의 접두사. 선언이 폴더 경로로 끝나지 않으면 `None`(A01).
pub fn jvm_prefix(package: Option<&[String]>, dirs: &[String]) -> Option<Vec<String>> {
    let package = package?;
    let prefix_len = package.len().checked_sub(dirs.len())?;
    (package.get(prefix_len..) == Some(dirs)).then(|| package.iter().take(prefix_len).cloned().collect())
}

/// Java 의 클래스 이름처럼 생겼는가. `MAX_SIZE` 같은 상수는 아니다.
fn names_a_class(name: &str) -> bool {
    name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase)
}

/// 아는 접두사로 시작하는 이름에서 접두사를 뺀 나머지. 정해진 자리를 가리킬 때만이다.
fn after_prefix<'a>(parts: &'a [String], scope: &Scope<'_>) -> Option<&'a [String]> {
    let settled = |rest: &&[String]| locate_target(rest, scope.declared).is_some_and(|place| place.is_settled());
    let mut rests = scope.jvm_prefixes.iter().filter_map(|prefix| parts.strip_prefix(prefix.as_slice()));
    rests.find(settled)
}

fn jvm_target<'a>(parts: &'a [String], scope: &Scope<'_>) -> Option<&'a [String]> {
    if let Some(rest) = after_prefix(parts, scope) {
        return Some(rest);
    }
    // 접두사를 모르는 모듈이라도 이름 안에 `<컨텍스트>.<계층>` 이나 `shared.ui` 가 보이면 내부다.
    parts.windows(2).enumerate().find_map(|(i, pair)| {
        let (first, second) = (pair.first()?.as_str(), pair.get(1)?.as_str());
        let structural = (scope.declared.context(first).is_some() && LAYER_DIRS.contains(&second)) || (first == "shared" && second == "ui");
        structural.then(|| parts.get(i..)).flatten()
    })
}

/// `LearningReport` 를 `learning_report` 로.
fn camel_to_snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn swift_target(module: &str, scope: &Scope<'_>) -> Option<Vec<String>> {
    let fixed: Option<&[&str]> = match module {
        "App" => Some(&["app"]),
        "CoreTypes" if scope.shape.has_core => Some(&["core"]),
        "CorePlatform" if scope.shape.has_core_platform => Some(&["core", "platform"]),
        "SharedUi" | "SharedUI" => Some(&["shared", "ui"]),
        _ => None,
    };
    if let Some(target) = fixed {
        return Some(target.iter().map(|s| (*s).to_owned()).collect());
    }
    const SUFFIXES: [(&str, Layer); 5] = [
        ("Domain", Layer::Domain),
        ("Application", Layer::Application),
        ("Inbound", Layer::Inbound),
        ("Outbound", Layer::Outbound),
        ("Infrastructure", Layer::Infrastructure),
    ];
    SUFFIXES.iter().find_map(|(suffix, layer)| {
        let context = camel_to_snake(module.strip_suffix(suffix)?);
        scope.declared.context(&context)?;
        Some(
            std::iter::once(context)
                .chain(layer.segments().iter().map(|s| (*s).to_owned()))
                .collect(),
        )
    })
}

/// 그 버전에서 표준 라이브러리에서 빠진 이름. 그보다 낮은 버전을 대상으로 하면 아직 표준 라이브러리다.
const PYTHON_STDLIB_REMOVED: [(u8, &[&str]); 2] = [
    (12, &["asynchat", "asyncore", "distutils", "imp", "smtpd"]),
    (
        13,
        &[
            "aifc",
            "audioop",
            "cgi",
            "cgitb",
            "chunk",
            "crypt",
            "imghdr",
            "lib2to3",
            "mailcap",
            "msilib",
            "nis",
            "nntplib",
            "ossaudiodev",
            "pipes",
            "sndhdr",
            "spwd",
            "sunau",
            "telnetlib",
            "uu",
            "xdrlib",
        ],
    ),
];

/// 그 버전에서 표준 라이브러리에 들어온 이름. 그보다 낮은 버전을 대상으로 하면 아직 표준 라이브러리가 아니다.
/// 3.10 부터는 각 버전의 `sys.stdlib_module_names` 를 견줘 얻었다(CPython 3.10.22, 3.11.17, 3.12.15, 3.13.16, 3.14.8, 3.15.0).
/// 3.9 의 것은 그 이름을 3.8.20 과 3.9.6 이 찾는지(`importlib.util.find_spec`)로 얻었다. 3.8 에 들어온 이름은 3.7 을 구하지 못해 싣지 않았다.
const PYTHON_STDLIB_ADDED: [(u8, &[&str]); 6] = [
    (9, &["_aix_support", "_zoneinfo", "graphlib", "zoneinfo"]),
    (11, &["_tokenize", "_typing", "tomllib"]),
    (12, &["_pydatetime", "_pylong", "_sha2", "_wmi"]),
    (
        13,
        &[
            "_android_support",
            "_apple_support",
            "_colorize",
            "_interpchannels",
            "_interpqueues",
            "_interpreters",
            "_ios_support",
            "_opcode_metadata",
            "_pyrepl",
            "_suggestions",
            "_sysconfig",
        ],
    ),
    (
        14,
        &[
            "_ast_unparse",
            "_hmac",
            "_py_warnings",
            "_remote_debugging",
            "_types",
            "_zstd",
            "annotationlib",
            "compression",
        ],
    ),
    (15, &["_math_integer", "profiling"]),
];

/// Python 판을 돌릴 수 있던 가장 낮은 Python.
const OLDEST_PYTHON_THAT_RAN_THE_CHECKER: u8 = 11;

/// 이 Python 버전에서 이 이름이 표준 라이브러리인가.
/// 버전을 적지 않은 루트를 Python 판은 돌리는 Python 의 표로 보았다. 3.11 부터 3.15 까지 어느 것으로 돌려도 표준이던 이름만
/// 표준으로 본다. 3.11 뒤에 들어온 이름도, 3.15 에 없는 이름도 표준이 아니다. 어느 Python 으로 돌린 Python 판보다도 덜 막지 않는다.
pub(crate) fn is_python_stdlib(name: &str, version: Option<PythonMinor>) -> bool {
    let listed_after =
        |table: &[(u8, &[&str])], minor: u8| table.iter().any(|(changed_in, names)| minor < *changed_in && names.contains(&name));
    let in_table = python_stdlib::MODULES.binary_search(&name).is_ok();
    match version {
        Some(v) => (in_table && !listed_after(&PYTHON_STDLIB_ADDED, v.get())) || listed_after(&PYTHON_STDLIB_REMOVED, v.get()),
        None => in_table && !listed_after(&PYTHON_STDLIB_ADDED, OLDEST_PYTHON_THAT_RAN_THE_CHECKER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_added_name_is_in_the_table_and_no_removed_name_is() {
        let in_table = |name: &&str| python_stdlib::MODULES.binary_search(name).is_ok();
        assert!(PYTHON_STDLIB_ADDED.iter().flat_map(|(_, names)| names.iter()).all(&in_table));
        assert!(!PYTHON_STDLIB_REMOVED.iter().flat_map(|(_, names)| names.iter()).any(in_table));
    }
}
