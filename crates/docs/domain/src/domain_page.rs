//! 사람이 쓴 도메인 문서. 맞는 말인지는 리뷰가 보고, 여기서는 있는지와 가리키는 코드가 남아 있는지만 본다.

use std::collections::{BTreeSet, HashSet};

use core_types::ContextName;

use crate::structure_page::{RootSources, code_contexts};
use crate::text::is_space;

/// `Docs/domains/<이름>.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainPage {
    pub name: String,
    pub text: String,
}

/// `docs` 는 문서 폴더의 이름이고 `committed` 는 레포에서 커밋되는 파일이다.
pub fn domain_problems(
    docs: &str,
    contexts: &BTreeSet<ContextName>,
    roots: &[RootSources],
    pages: &[DomainPage],
    committed: &[String],
) -> Vec<String> {
    let written = |name: &str| pages.iter().any(|page| page.name == name && !page.text.chars().all(is_space));
    let missing = code_contexts(contexts, roots).into_iter().filter(|name| !written(name.as_str()));
    let mut out: Vec<String> = missing
        .map(|name| format!("{docs}/domains/{name}.md 가 없거나 비었다. '{name}' 의 용어와 규칙을 적는다"))
        .collect();
    let known: HashSet<&str> = committed.iter().flat_map(|file| with_folders(file)).collect();
    let heads: HashSet<&str> = roots.iter().map(|root| head(root.declared.trim_matches('/'))).collect();
    for DomainPage { name, text } in pages {
        if !contexts.contains(name.as_str()) && !["index", "readme"].contains(&name.to_lowercase().as_str()) {
            out.push(format!(
                "{docs}/domains/{name}.md 와 이름이 같은 컨텍스트가 archcheck.toml 에 없다. 이름을 맞추거나 지운다"
            ));
        }
        let mut seen = HashSet::new();
        for path in quoted_paths(text).into_iter().filter(|path| seen.insert(*path)) {
            if heads.contains(head(path)) && !known.contains(path.trim_end_matches('/')) {
                out.push(format!(
                    "{docs}/domains/{name}.md 가 가리키는 {path} 가 git 에 없다. 바뀐 코드를 읽고 고친다"
                ));
            }
        }
    }
    out
}

fn head(path: &str) -> &str {
    path.split('/').next().unwrap_or_default()
}

/// 파일과 그 위의 폴더들.
fn with_folders(file: &str) -> impl Iterator<Item = &str> {
    let folders = file.match_indices('/').filter_map(|(at, _)| file.get(..at));
    folders.chain(std::iter::once(file))
}

/// 백틱으로 감싼 경로. 빈칸과 `: * < > { }` 가 든 것은 경로가 아니라 명령, 주소, 패턴이다.
/// 정규식으로는 `` `([^`\s:*<>{}]+/[^`\s:*<>{}]*)` `` 이다.
fn quoted_paths(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('`') {
        let end = after.find(|c| is_space(c) || "`:*<>{}".contains(c)).unwrap_or(after.len());
        let (path, tail) = after.split_at(end);
        rest = after;
        if let Some(behind) = tail.strip_prefix('`')
            && path.char_indices().any(|(at, c)| at > 0 && c == '/')
        {
            found.push(path);
            rest = behind;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_code_spans_that_look_like_a_path_are_read() {
        let text = "`src/a.py` `GET /x` `/abs` `//` `a/` `src/**` ``src/b.py`` `x`src/c.py`\n`src/d\n.py` `끝/";
        assert_eq!(vec!["src/a.py", "//", "a/", "src/b.py", "src/c.py"], quoted_paths(text));
    }
}
