//! 구조 문서. 소스 폴더의 모양과 업무 단위의 목록이다.

use std::collections::BTreeSet;

use core_types::{ContextName, Lang, Segments};

use crate::MARK;
use crate::text::is_space;

/// 소스 루트 하나와 그 안에서 커밋되는 소스.
#[derive(Debug, Clone)]
pub struct RootSources {
    /// archcheck.toml 에 적은 그대로의 경로.
    pub declared: String,
    pub lang: Lang,
    pub files: Vec<Segments>,
}

/// 코드가 있는 컨텍스트.
pub fn code_contexts<'c>(contexts: &'c BTreeSet<ContextName>, roots: &[RootSources]) -> BTreeSet<&'c ContextName> {
    let firsts = roots.iter().flat_map(|root| &root.files).filter_map(|file| file.get(0));
    firsts.filter_map(|first| contexts.get(first)).collect()
}

pub fn structure_page(contexts: &BTreeSet<ContextName>, roots: &[RootSources]) -> String {
    let mut out: Vec<String> = [
        MARK,
        "",
        "# 구조",
        "",
        "소스 폴더에서 만든다. 폴더가 바뀌면 함께 바뀐다.",
        "",
        "## 업무 단위",
        "",
    ]
    .map(str::to_owned)
    .into();
    let with_code = code_contexts(contexts, roots);
    if with_code.is_empty() {
        out.push("아직 코드가 없다.".to_owned());
    }
    out.extend(with_code.iter().map(|name| format!("- [{name}](domains/{name}.md)")));
    let mut sorted: Vec<&RootSources> = roots.iter().collect();
    sorted.sort_by_key(|root| &root.declared);
    for root in sorted {
        let folders: BTreeSet<&[String]> = root.files.iter().flat_map(|file| prefixes(file.dirs())).collect();
        out.extend([
            String::new(),
            format!("## `{}` ({})", root.declared, root.lang.name()),
            String::new(),
            "```text".to_owned(),
            format!("{}/", root.declared.trim_end_matches('/')),
        ]);
        out.extend(folders.into_iter().map(|folder| row(folder, contexts)));
        out.push("```".to_owned());
    }
    out.join("\n") + "\n"
}

fn prefixes(dirs: &[String]) -> impl Iterator<Item = &[String]> {
    (1..=dirs.len()).filter_map(|n| dirs.get(..n))
}

fn row(folder: &[String], contexts: &BTreeSet<ContextName>) -> String {
    let name = folder.last().map_or("", String::as_str);
    let shown = format!("{}{name}/", "  ".repeat(folder.len()));
    format!("{shown:<34}{}", about(folder, contexts))
        .trim_end_matches(is_space)
        .to_owned()
}

fn about(folder: &[String], contexts: &BTreeSet<ContextName>) -> &'static str {
    let parts: Vec<&str> = folder.iter().map(String::as_str).collect();
    let in_context = parts.first().is_some_and(|first| contexts.contains(*first));
    match parts.as_slice() {
        [_] if in_context => "업무 단위",
        ["app"] => "여러 컨텍스트를 모으는 시작점",
        ["core"] => "공통 기본 타입",
        ["shared"] => "함께 쓰는 화면 부품",
        ["core", "platform"] => "공통 절차",
        [_, "domain"] if in_context => "업무 규칙",
        [_, "application"] if in_context => "유스케이스와 포트",
        [_, "adapter"] if in_context => "바깥과 만나는 코드",
        [_, "infrastructure"] if in_context => "설정과 조립",
        [_, "adapter", "inbound"] if in_context => "바깥이 먼저 부르는 코드",
        [_, "adapter", "outbound"] if in_context => "바깥을 부르는 코드",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_drawn_once_with_what_they_are_for() {
        let contexts: BTreeSet<ContextName> = ["ordering", "payment"].iter().filter_map(|n| ContextName::new(n)).collect();
        let files = [
            "ordering/adapter/inbound/http.py",
            "ordering/adapter/inbound/cli.py",
            "core/platform/clock.py",
            "main.py",
        ];
        let root = RootSources {
            declared: "src/".to_owned(),
            lang: Lang::Python,
            files: files.iter().map(|f| f.split('/').collect()).collect(),
        };
        let page = structure_page(&contexts, &[root]);
        let tree = "## 업무 단위\n\n- [ordering](domains/ordering.md)\n\n## `src/` (python)\n\n```text\nsrc/\n  core/                           공통 기본 타입\n    platform/                     공통 절차\n  ordering/                       업무 단위\n    adapter/                      바깥과 만나는 코드\n      inbound/                    바깥이 먼저 부르는 코드\n```\n";
        assert!(page.ends_with(tree), "{page}");
        assert!(crate::is_generated(&format!("\u{feff}\n{page}")));
    }
}
