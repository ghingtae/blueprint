//! 새 서비스 레포 만들기의 domain. 업무 규칙. 표준 라이브러리와 core 만 쓴다. 파일시스템, 파서, 직렬화 crate 를 쓰지 않는다(A08).
//!
//! 입력을 검증하고, 만들 파일의 내용을 정하고, 이미 있는 파일과 견줘 무엇을 만들지 정한다. 전부 값만 받는다.

mod render;

use std::fmt;

use core_types::{CONFIG_NAME, Lang};

/// 명령줄에서 받은 그대로의 입력. 아직 검증하지 않았다.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub name: String,
    pub summary: String,
    pub lang: Lang,
    pub framework: Option<String>,
    pub root: String,
    /// `이름=설명`. 설명은 없어도 된다.
    pub contexts: Vec<String>,
    pub python: Option<String>,
    /// `접두사=경로`.
    pub alias: Vec<String>,
    pub generated: Vec<String>,
    pub org: String,
    /// 없으면 템플릿에 적힌 버전을 쓴다.
    pub harness_ref: Option<String>,
    pub with_claude_settings: bool,
}

/// 입력이 받아들일 수 없는 모양이다. 문장은 무엇이 틀렸는지 적는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError(String);

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InputError {}

/// 검증한 입력. 여기 든 이름, 버전, 경로는 YAML, JSON, TOML, 파일 경로에 그대로 넣어도 뜻이 바뀌지 않는 글자뿐이다.
#[derive(Debug, Clone)]
pub struct NewService {
    name: String,
    summary: String,
    lang: Lang,
    framework: Option<String>,
    root: String,
    contexts: Vec<(String, String)>,
    python: Option<String>,
    alias: Vec<(String, String)>,
    generated: Vec<String>,
    org: String,
    harness_ref: String,
    with_claude_settings: bool,
}

impl NewService {
    pub fn new(inputs: Inputs, default_harness_ref: &str) -> Result<Self, InputError> {
        let harness_ref = inputs.harness_ref.unwrap_or_else(|| default_harness_ref.to_owned());
        if !safe(&inputs.org, NAME_REST) || !safe(&inputs.name, NAME_REST) {
            return Err(InputError("--org 와 --name 은 영문, 숫자, ., _, - 만 쓴다".to_owned()));
        }
        if !safe(&harness_ref, REF_REST) {
            return Err(InputError("--harness-ref 는 영문, 숫자, ., _, /, - 만 쓴다".to_owned()));
        }
        for path in std::iter::once(&inputs.root).chain(&inputs.generated) {
            if !safe_path(path) {
                return Err(InputError(format!(
                    "경로 '{path}' 는 레포 안의 상대 경로여야 하고 영문, 숫자, _, ., /, - 만 쓴다"
                )));
            }
        }
        let mut alias = Vec::new();
        for pair in &inputs.alias {
            let Some((prefix, target)) = pair.split_once('=') else {
                return Err(InputError(format!("--alias '{pair}' 는 접두사=경로 꼴이어야 한다")));
            };
            alias.push((prefix.to_owned(), target.to_owned()));
        }
        let contexts = inputs
            .contexts
            .iter()
            .map(|c| c.split_once('=').unwrap_or((c, "")))
            .map(|(n, d)| (n.to_owned(), d.to_owned()));
        Ok(Self {
            name: inputs.name,
            summary: inputs.summary,
            lang: inputs.lang,
            framework: inputs.framework,
            root: inputs.root,
            contexts: contexts.collect(),
            python: inputs.python,
            alias,
            generated: inputs.generated,
            org: inputs.org,
            harness_ref,
            with_claude_settings: inputs.with_claude_settings,
        })
    }

    pub fn org(&self) -> &str {
        &self.org
    }

    pub fn harness_ref(&self) -> &str {
        &self.harness_ref
    }

    pub fn with_claude_settings(&self) -> bool {
        self.with_claude_settings
    }

    /// 만들 archcheck.toml 의 글. 구조 검사의 설정 규칙에 맞는지는 부르는 쪽이 포트로 확인한다.
    pub fn config_text(&self) -> String {
        render::config(self)
    }
}

const NAME_REST: &str = "._-";
const REF_REST: &str = "._/-";

/// 영문이나 숫자로 시작하고 그 뒤는 영문, 숫자, `rest` 의 글자뿐이다.
fn safe(text: &str, rest: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(|c| c.is_ascii_alphanumeric() || rest.contains(c))
}

/// 레포 안의 상대 경로. `*` 는 `generated` 패턴에 쓸 수 있다. 첫 글자는 영문, 숫자, `_`, `*` 다.
fn safe_path(path: &str) -> bool {
    let plain = path.replace('*', "x");
    plain.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && plain.chars().all(|c| c.is_ascii_alphanumeric() || "_./-".contains(c))
        && path.split('/').all(|part| part != "..")
}

/// outbound 가 템플릿에 조직과 버전을 채운 글.
#[derive(Debug, Clone)]
pub struct Templates {
    /// `.github/workflows/arch.yml`.
    pub workflow: String,
    /// `.claude/settings.json`.
    pub settings: String,
    /// CLAUDE.md 에 넣을 `## 폴더 이름` 절. `templates/CLAUDE.md` 의 그 절이다.
    pub folder_names: String,
}

/// 레포 기준 상대 경로, `/` 구분. 빈 조각과 `.` 이 없다. 같은 자리를 가리키는 표기는 하나뿐이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelPath(String);

impl RelPath {
    /// `src/` 와 `app/./src` 는 입력으로 받는다. 그대로 조각마다 만들면 같은 폴더를 두 번 만든다(28차 리뷰 6번).
    fn new(written: &str) -> Self {
        let parts: Vec<&str> = written.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
        Self(parts.join("/"))
    }

    /// 한쪽이 다른 쪽 자신이거나 그 아래다. 둘 다 파일이면 함께 만들 수 없다.
    /// 조각은 Windows 가 여는 이름으로 비교한다. 대소문자를 가리지 않고 끝의 점과 공백을 지운다(29차 리뷰 2번).
    /// 그 규칙을 쓰지 않는 볼륨에서도 같은 계획을 거절한다. 조각은 ASCII 뿐이다.
    fn collides_with(&self, other: &Self) -> bool {
        let opened = |part: &str| part.trim_end_matches(['.', ' ']).to_ascii_lowercase();
        let mut pairs = self.parts().zip(other.parts());
        pairs.all(|(one, two)| opened(one) == opened(two))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 만들 파일 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub path: RelPath,
    pub content: Vec<u8>,
}

/// 만들 파일들. 순서대로 만든다. 어느 파일도 다른 파일의 자리나 그 아래에 있지 않다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePlan(Vec<PlannedFile>);

impl FilePlan {
    /// 파일끼리 자리를 다투는 계획은 만들지 않는다. `--root archcheck.toml` 이면 설정 파일을 만든 뒤 그 아래에 폴더를 만들려다
    /// 실패하고, 다시 돌려도 끝나지 않는 레포가 남는다(28차 리뷰 7번).
    fn new(files: Vec<PlannedFile>) -> Result<Self, InputError> {
        for (index, file) in files.iter().enumerate() {
            if let Some(other) = files.iter().take(index).find(|other| file.path.collides_with(&other.path)) {
                return Err(InputError(format!(
                    "만들 파일 '{}' 와 '{}' 가 한 자리를 다툰다. --root 를 다른 폴더로 준다",
                    other.path, file.path
                )));
            }
        }
        Ok(Self(files))
    }

    pub fn files(&self) -> &[PlannedFile] {
        &self.0
    }
}

/// 권한 파일(`.claude/settings.json`)은 보호 파일이라 사람이 옵션을 줄 때만 만든다.
pub fn plan(service: &NewService, templates: &Templates) -> Result<FilePlan, InputError> {
    let file = |path: String, text: String| PlannedFile {
        path: RelPath::new(&path),
        content: text.into_bytes(),
    };
    let mut files = vec![
        file(CONFIG_NAME.to_owned(), service.config_text()),
        file("CLAUDE.md".to_owned(), render::guide(service, &templates.folder_names)),
        file(".github/workflows/arch.yml".to_owned(), templates.workflow.clone()),
        file(format!("{}/.gitkeep", service.root), String::new()),
    ];
    if service.with_claude_settings {
        files.push(file(".claude/settings.json".to_owned(), templates.settings.clone()));
    }
    FilePlan::new(files)
}

/// 만들 자리에 이미 있는 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing {
    Missing,
    /// 만들 내용과 바이트까지 같은 파일.
    Same,
    /// 내용이 다른 파일이거나 파일이 아닌 것.
    Different,
}

/// 무엇을 만들 것인가. 같은 입력으로 만든 파일은 그대로 둔다(다시 돌려도 같은 결과).
/// 내용이 다른 것이 하나라도 있으면 아무것도 만들지 않고 그 경로들을 돌려준다. `existing` 은 `plan.files()` 와 같은 순서다.
pub fn to_create<'p>(plan: &'p FilePlan, existing: &[Existing]) -> Result<Vec<&'p PlannedFile>, Vec<&'p RelPath>> {
    let pairs = || plan.files().iter().zip(existing);
    let differing: Vec<&RelPath> = pairs()
        .filter(|(_, found)| **found == Existing::Different)
        .map(|(file, _)| &file.path)
        .collect();
    if !differing.is_empty() {
        return Err(differing);
    }
    Ok(pairs()
        .filter(|(_, found)| **found == Existing::Missing)
        .map(|(file, _)| file)
        .collect())
}

/// 템플릿의 워크플로에 적힌 하네스 버전(`harness_ref:` 의 값). `--harness-ref` 의 기본값이다.
pub fn template_harness_ref(workflow_template: &str) -> Option<&str> {
    let value = workflow_template
        .lines()
        .find_map(|line| line.trim().strip_prefix("harness_ref:"))?;
    Some(value.trim()).filter(|value| !value.is_empty())
}

/// 템플릿 CLAUDE.md 의 `## 폴더 이름` 절. 제목 줄부터 다음 `## ` 제목 앞까지이고 끝의 빈 줄은 뺀다.
pub fn template_folder_names(claude_template: &str) -> Option<&str> {
    let start = claude_template.find("\n## 폴더 이름\n")? + 1;
    let section = &claude_template[start..];
    let end = section.find("\n## ").unwrap_or(section.len());
    Some(section[..end].trim_end())
}
