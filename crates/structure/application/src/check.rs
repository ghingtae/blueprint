//! 구조 검사 유스케이스. 검사할 파일을 고르고, 글을 읽고, domain 의 판정을 모은다.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;

use core_platform::{DiskDir, DiskFile, FsError, LinkEnd, Presence, RawPath, ReadError, read_text};
use core_types::{Lang, ReportPath, RuleId, Segments, Violation};
use structure_domain::{
    ConfigError, Import, Place, RootLang, Scope, SourceFacts, SourceFile, SourceKind, Unparseable, classify, code_behind, judge,
    jvm_prefix, locate_file, locate_target, resolve, rust_crate_dir, skipped,
};

use crate::port::{ConfigPort, ManifestPort, ScriptPort, ScriptToolError, SyntaxPort};
use crate::workspace::{Gap, Workspace, load};

/// 검사 결과. 위반이 없어도 `gaps` 가 있으면 통과가 아니다.
#[derive(Debug, Default)]
pub struct Report {
    pub violations: Vec<Violation>,
    pub gaps: Vec<Gap>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.violations.is_empty() && self.gaps.is_empty()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error("archcheck.toml 을 찾지 못했다")]
    NoConfig,
    #[error("{0}")]
    Config(ConfigError),
    /// 검사할 경로나 설정 파일의 자리를 정하지 못했다.
    #[error(transparent)]
    Path(#[from] FsError),
}

/// 무엇을 검사하는가. 경로는 밖에서 들어온 그대로다.
#[derive(Debug)]
pub struct CheckRequest {
    /// 파일을 주지 않았을 때 여기서부터 위로 설정 파일을 찾는다.
    pub cwd: RawPath,
    pub config: Option<RawPath>,
    /// 비어 있으면 레포 전체를 검사한다.
    pub files: Vec<RawPath>,
    /// 이 언어들의 소스만 검사한다. 비어 있으면 모든 언어다. 빌드 라이브러리가 자기 언어를 적는다. 다른 언어의 폴더나 도구(node)가 없는 곳에서도 빌드돼야 한다.
    pub langs: Vec<Lang>,
}

/// 포트를 꽂은 구조 검사.
pub struct Checker<'p> {
    pub config: &'p dyn ConfigPort,
    pub syntax: &'p dyn SyntaxPort,
    pub scripts: &'p dyn ScriptPort,
    pub manifest: &'p dyn ManifestPort,
}

impl Checker<'_> {
    /// 설정 파일을 찾아 레포 전체나 주어진 파일을 검사한다. 심볼릭 링크는 놓인 자리와 가리키는 대상을 둘 다 검사한다.
    pub fn check(&self, request: &CheckRequest) -> Result<Report, CheckError> {
        let mut files: Vec<DiskFile> = Vec::new();
        for raw in &request.files {
            files.extend(raw.file_ends()?.each().cloned());
        }
        let config_file = match &request.config {
            Some(raw) => {
                let ends = raw.file_ends()?;
                match ends.there {
                    LinkEnd::Other(target) => target,
                    LinkEnd::Same | LinkEnd::Unresolved(_) => ends.here,
                }
            }
            None => {
                let start = match files.first() {
                    Some(first) => first.parent(),
                    None => request.cwd.on_disk()?,
                };
                start.find_config_upward()?.ok_or(CheckError::NoConfig)?
            }
        };
        let workspace = load(self.config, &config_file, &request.langs).map_err(CheckError::Config)?;
        Ok(if request.files.is_empty() {
            self.check_repo(&workspace)
        } else {
            self.check_files(&workspace, &files)
        })
    }

    pub fn check_repo(&self, workspace: &Workspace) -> Report {
        let mut run = Run::new(self, workspace);
        for (index, root) in workspace.roots.iter().enumerate() {
            let files = run.sources_of(index, root);
            run.read_scripts(index, &files);
            for file in &files {
                run.check_file(file, index);
            }
        }
        run.finish()
    }

    /// 주어진 파일 가운데 검사 대상인 것만 검사한다. 없는 파일(지워진 파일)은 건너뛴다.
    pub fn check_files(&self, workspace: &Workspace, files: &[DiskFile]) -> Report {
        let mut run = Run::new(self, workspace);
        let mut seen = BTreeSet::new();
        let mut targets: Vec<(&DiskFile, usize)> = Vec::new();
        for file in files {
            // 링크와 원본이 같은 파일로 풀리면 한 번만 검사한다.
            if !seen.insert(file) {
                continue;
            }
            match file.presence() {
                Ok(Presence::File) => {}
                Ok(_) => continue,
                Err(e) => {
                    run.report.gaps.push(Gap::unknowable(&e));
                    continue;
                }
            }
            targets.extend(run.root_of(file).map(|index| (file, index)));
        }
        for index in 0..workspace.roots.len() {
            let in_root: Vec<DiskFile> = targets
                .iter()
                .filter(|(_, at)| *at == index)
                .map(|(file, _)| (*file).clone())
                .collect();
            run.read_scripts(index, &in_root);
        }
        for (file, index) in targets {
            run.check_file(file, index);
        }
        run.finish()
    }
}

/// 검사 한 번. Java 와 Kotlin 의 package 접두사처럼 여러 파일이 함께 쓰는 사실을 한 번만 모은다.
struct Run<'c, 'p> {
    checker: &'c Checker<'p>,
    workspace: &'c Workspace,
    report: Report,
    checked: BTreeSet<DiskFile>,
    jvm: OnceCell<JvmPrefixes>,
    /// TypeScript 컴파일러가 읽은 파일.
    scripts: BTreeMap<DiskFile, Result<SourceFacts, Unparseable>>,
    /// node 나 typescript 가 없어 다시 묻지 않는 루트.
    without_compiler: BTreeSet<usize>,
    /// 컴파일러를 돌리지 못한 마지막 이유와 그 루트. Python 판처럼 마지막 것 하나만 알린다.
    compiler_failure: Option<(usize, String)>,
}

#[derive(Default)]
struct JvmPrefixes {
    /// 긴 것부터.
    prefixes: Vec<Vec<String>>,
    /// 접두사를 모으다 읽지 못한 파일. 그 파일을 따로 검사하지 않는 실행에서는 여기서 A12 를 낸다.
    unreadable: Vec<(DiskFile, Violation)>,
    gaps: Vec<FsError>,
}

impl<'c, 'p> Run<'c, 'p> {
    fn new(checker: &'c Checker<'p>, workspace: &'c Workspace) -> Self {
        Self {
            checker,
            workspace,
            report: Report::default(),
            checked: BTreeSet::new(),
            jvm: OnceCell::new(),
            scripts: BTreeMap::new(),
            without_compiler: BTreeSet::new(),
            compiler_failure: None,
        }
    }

    fn finish(mut self) -> Report {
        if let Some(jvm) = self.jvm.take() {
            let unchecked = jvm.unreadable.into_iter().filter(|(file, _)| !self.checked.contains(file));
            self.report.violations.extend(unchecked.map(|(_, violation)| violation));
            self.report.gaps.extend(jvm.gaps.iter().map(Gap::unlistable));
        }
        self.report.gaps.extend(self.workspace.gaps.iter().cloned());
        if let Some((index, reason)) = self.compiler_failure.take()
            && let Some(root) = self.workspace.roots.get(index)
        {
            self.report.gaps.push(Gap::tool(root, reason));
        }
        self.report
    }

    fn lang(&self, index: usize) -> Option<&'c RootLang> {
        self.workspace.declared.roots.get(index).map(|decl| &decl.lang)
    }

    /// 루트 아래의 검사 대상 파일. 읽지 못한 폴더는 `gaps` 에 남는다.
    fn sources_of(&mut self, index: usize, root: &DiskDir) -> Vec<DiskFile> {
        let (files, failed) = list_sources(self.workspace, index, root);
        self.report.gaps.extend(failed.iter().map(Gap::unlistable));
        files
    }

    /// TypeScript 루트의 파일 가운데 아직 읽지 않은 것을 컴파일러에 한 번에 넘긴다. 읽지 못하면 이유를 남기고, 그 파일들은 읽지 않은 채로 둔다.
    fn read_scripts(&mut self, index: usize, files: &[DiskFile]) {
        if !matches!(self.lang(index), Some(RootLang::TypeScript { .. })) || self.without_compiler.contains(&index) {
            return;
        }
        let Some(root) = self.workspace.roots.get(index) else {
            return;
        };
        let unread: Vec<DiskFile> = files.iter().filter(|file| !self.scripts.contains_key(*file)).cloned().collect();
        if unread.is_empty() {
            return;
        }
        match self.checker.scripts.read(&self.workspace.config_dir, root, &unread) {
            Ok(read) => self.scripts.extend(unread.into_iter().zip(read)),
            Err(ScriptToolError::Unavailable(reason)) => {
                self.without_compiler.insert(index);
                self.compiler_failure = Some((index, reason));
            }
            Err(ScriptToolError::Failed(reason)) => self.compiler_failure = Some((index, reason)),
        }
    }

    fn root_of(&self, file: &DiskFile) -> Option<usize> {
        let contexts = &self.workspace.declared.contexts;
        self.workspace.roots.iter().enumerate().find_map(|(index, root)| {
            let segments = root.segments_of(file)?;
            let name = segments.as_slice().last()?;
            classify(self.lang(index)?, name)?;
            (!skipped(segments.dirs(), contexts)).then_some(index)
        })
    }

    fn violation(&mut self, rule: RuleId, file: &ReportPath, line: u32, detail: impl Into<String>) {
        self.report.violations.push(Violation::new(rule, file.clone(), line, detail));
    }

    fn check_file(&mut self, file: &DiskFile, index: usize) {
        let workspace = self.workspace;
        let (Some(root), Some(lang)) = (workspace.roots.get(index), self.lang(index)) else {
            return;
        };
        let Some(segments) = root.segments_of(file) else {
            return;
        };
        let Some(kind) = segments.as_slice().last().and_then(|name| classify(lang, name)) else {
            return;
        };
        self.checked.insert(file.clone());
        let shown = workspace.config_dir.report_path(file.as_path());
        let declared = &workspace.declared;
        let root_path = declared.roots.get(index).map_or("", |decl| decl.path.as_str());
        let scope = Scope {
            declared,
            root: lang,
            root_path,
            shape: workspace.shapes.get(index).copied().unwrap_or_default(),
            lang: kind.lang(lang),
            jvm_prefixes: &[],
        };
        if kind == SourceFile::Manifest {
            let Some(place) = locate_target(segments.dirs(), declared).filter(Place::is_settled) else {
                return;
            };
            match self.checker.manifest.dependencies(file, &workspace.rust_roots()) {
                Ok(raws) => self.judge(
                    &place,
                    raws.into_iter().filter_map(|raw| resolve(raw, &segments, &scope)).collect(),
                    &shown,
                    &scope,
                ),
                Err(e) => self.violation(RuleId::A12, &shown, 0, format!("Cargo.toml 을 읽을 수 없다: {e}")),
            }
            return;
        }
        let place = match locate_file(&segments, declared, lang) {
            Ok(place) => place,
            Err(misplaced) => return self.violation(misplaced.rule, &shown, 0, misplaced.detail),
        };
        if kind == SourceFile::RustCode {
            return self.check_rust_crate(root, &segments, &place, &shown);
        }
        let text = match read_text(file) {
            Ok(text) => text,
            Err(e) => return self.violation(RuleId::A12, &shown, 0, format!("파일을 읽을 수 없다: {e}")),
        };
        let read = match kind {
            SourceFile::Text(kind) => self.checker.syntax.facts(kind, &text),
            SourceFile::Script => {
                // 글은 컴파일러가 파일에서 직접 읽는다. 위에서 읽은 것은 UTF-8 이 아닌 파일을 Python 판처럼 A12 로 알리는 데만 쓴다.
                // 전체 검사와 파일 지정 검사는 루트의 파일을 먼저 한 번에 읽어 둔다. 그때 실행이 실패했으면 이 파일만 다시 묻는다.
                self.read_scripts(index, std::slice::from_ref(file));
                match self.scripts.get(file) {
                    Some(read) => read.clone(),
                    None => return,
                }
            }
            SourceFile::Manifest | SourceFile::RustCode => return,
        };
        let facts = match read {
            Ok(facts) => facts,
            Err(e) => return self.violation(RuleId::A12, &shown, e.line, format!("구문을 해석하지 못했다: {}", e.message)),
        };
        let mut prefixes = Vec::new();
        if let SourceFile::Text(SourceKind::Java | SourceKind::Kotlin) = kind {
            let Some(own) = jvm_prefix(facts.package.as_deref(), segments.dirs()) else {
                let detail = "package 선언이 폴더 경로와 다르다. package 는 <접두사>.<컨텍스트>.<계층> 이다";
                return self.violation(RuleId::A01, &shown, 0, detail);
            };
            prefixes = self.jvm_prefixes().to_vec();
            if !prefixes.contains(&own) {
                prefixes.push(own);
                sort_longest_first(&mut prefixes);
            }
        }
        let scope = Scope {
            jvm_prefixes: &prefixes,
            ..scope
        };
        for line in &facts.empty_catches {
            self.violation(RuleId::L01, &shown, *line, "비어 있는 catch 가 실패를 삼킨다");
        }
        let imports = facts
            .imports
            .into_iter()
            .filter_map(|raw| resolve(raw, &segments, &scope))
            .collect();
        self.judge(&place, imports, &shown, &scope);
    }

    fn judge(&mut self, place: &Place, mut imports: Vec<Import>, shown: &ReportPath, scope: &Scope<'_>) {
        for import in &mut imports {
            if let Import::Outside { paths, code, .. } = import {
                *code = *code || paths.iter().any(|path| self.hides_code(path));
            }
        }
        self.report.violations.extend(judge(place, &imports, shown, scope));
    }

    /// 자료 이름으로 가리킨 경로가 실제로는 코드로 풀리는가.
    fn hides_code(&mut self, path: &str) -> bool {
        for candidate in code_behind(path) {
            match self.workspace.config_dir.presence(candidate) {
                Ok(Presence::File) => return true,
                Ok(_) => {}
                Err(e) => {
                    // 후보마다 같은 까닭으로 실패한다. 한 번만 알린다.
                    self.report.gaps.push(Gap::unknowable(&e));
                    return false;
                }
            }
        }
        false
    }

    /// Rust 는 컨텍스트와 계층마다 crate 를 둔다. `.rs` 파일은 자리와 그 계층 폴더의 Cargo.toml 만 본다.
    fn check_rust_crate(&mut self, root: &DiskDir, segments: &Segments, place: &Place, shown: &ReportPath) {
        if !matches!(place, Place::Context { .. }) {
            return;
        }
        let has_manifest = match rust_crate_dir(segments.as_slice()) {
            Some(crate_dir) => match root.presence(format!("{}/Cargo.toml", crate_dir.join("/"))) {
                Ok(presence) => presence == Presence::File,
                Err(e) => return self.report.gaps.push(Gap::unknowable(&e)),
            },
            None => false,
        };
        if !has_manifest {
            self.violation(
                RuleId::A01,
                shown,
                0,
                "Rust 는 컨텍스트와 계층마다 crate 를 둔다. 이 계층 폴더에 Cargo.toml 이 없다",
            );
        }
    }

    /// 모든 Java, Kotlin 루트의 파일에서 모은 package 접두사. 한 번만 모은다.
    fn jvm_prefixes(&self) -> &[Vec<String>] {
        let found = self.jvm.get_or_init(|| {
            let mut found = JvmPrefixes::default();
            let workspace = self.workspace;
            let mut prefixes = BTreeSet::new();
            for (index, root) in workspace.roots.iter().enumerate() {
                let Some(lang @ (RootLang::Java | RootLang::Kotlin)) = self.lang(index) else {
                    continue;
                };
                let (files, failed) = list_sources(workspace, index, root);
                found.gaps.extend(failed);
                for file in files {
                    let Some(SourceFile::Text(kind)) = classify(lang, &file.file_name().to_string_lossy()) else {
                        continue;
                    };
                    let text = match read_text(&file) {
                        Ok(text) => text,
                        Err(ReadError::Absent) => continue,
                        Err(e) => {
                            let shown = workspace.config_dir.report_path(file.as_path());
                            let violation = Violation::new(RuleId::A12, shown, 0, format!("파일을 읽을 수 없다: {e}"));
                            found.unreadable.push((file, violation));
                            continue;
                        }
                    };
                    let package = match self.checker.syntax.facts(kind, &text) {
                        Ok(facts) => facts.package,
                        Err(e) => {
                            let shown = workspace.config_dir.report_path(file.as_path());
                            let violation = Violation::new(RuleId::A12, shown, e.line, format!("구문을 해석하지 못했다: {}", e.message));
                            found.unreadable.push((file, violation));
                            continue;
                        }
                    };
                    let dirs = root.segments_of(&file).unwrap_or_default();
                    prefixes.extend(jvm_prefix(package.as_deref(), dirs.dirs()));
                }
            }
            found.prefixes = prefixes.into_iter().collect();
            sort_longest_first(&mut found.prefixes);
            found
        });
        &found.prefixes
    }
}

fn sort_longest_first(prefixes: &mut [Vec<String>]) {
    prefixes.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
}

fn list_sources(workspace: &Workspace, index: usize, root: &DiskDir) -> (Vec<DiskFile>, Vec<FsError>) {
    let contexts = &workspace.declared.contexts;
    let Some(lang) = workspace.declared.roots.get(index).map(|decl| &decl.lang) else {
        return (Vec::new(), Vec::new());
    };
    let walk = root.walk(&mut |dirs| !skipped(dirs, contexts));
    let files = walk.files.into_iter().filter(|file| is_source_name(lang, file.file_name()));
    (files.collect(), walk.failed)
}

/// UTF-8 이 아닌 이름은 손실 변환한 글로 본다. 경로 조각([`DiskDir::segments_of`])과 파일 지정 검사가 그렇게 본다.
fn is_source_name(lang: &RootLang, name: &OsStr) -> bool {
    classify(lang, &name.to_string_lossy()).is_some()
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    /// 3차 리뷰 7번. UTF-8 로 옮길 수 없는 이름의 파일이 전체 검사에서 오류도 없이 빠졌다.
    #[test]
    fn a_file_name_that_is_not_utf8_is_still_a_source_file() {
        let python = RootLang::Python { version: None };
        assert!(is_source_name(&python, OsStr::from_bytes(b"order\xff.py")));
        assert!(!is_source_name(&python, OsStr::from_bytes(b"order\xff.txt")));
        assert!(is_source_name(&python, OsStr::new("order.py")));
    }
}
