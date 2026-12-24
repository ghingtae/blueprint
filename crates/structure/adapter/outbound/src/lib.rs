//! structure 의 adapter/outbound. 바깥을 부르는 쪽이다. 설정 파일과 소스의 글을 읽어 domain 이 판정할 값으로 바꾼다.
//! 파서 crate(ruff), `toml`, `regex`, `serde_json` 의 타입은 이 crate 밖으로 나가지 않는다.

mod cargo;
mod config;
mod git;
mod java;
mod line_based;
mod python;
mod text;
mod tsc;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use core_platform::{DiskDir, DiskFile};
use structure_application::port::{Changed, ChangedFilesPort, ConfigPort, ManifestPort, ScriptPort, ScriptToolError, SyntaxPort};
use structure_domain::{RawConfig, RawImport, SourceFacts, SourceKind, Unparseable};

/// archcheck.toml 을 `toml` crate 로 읽는다.
pub struct TomlConfig;

impl ConfigPort for TomlConfig {
    fn parse(&self, text: &str) -> Result<RawConfig, String> {
        config::parse(text)
    }
}

/// Python, Java, Kotlin, Swift 의 구문 읽기.
pub struct Parsers {
    line_rules: line_based::LineRules,
}

impl Parsers {
    /// 줄 기반 판정의 정규식을 한 번 만든다. 정규식은 소스에 박혀 있어 실패하면 bcode 의 결함이다.
    pub fn new() -> Result<Self, String> {
        let line_rules = line_based::LineRules::new().map_err(|e| e.to_string())?;
        Ok(Self { line_rules })
    }
}

impl SyntaxPort for Parsers {
    fn facts(&self, kind: SourceKind, text: &str) -> Result<SourceFacts, Unparseable> {
        // 파서의 패닉은 그 파일의 A12 다. 다른 파일의 결과는 남는다.
        let read = catch_unwind(AssertUnwindSafe(|| match kind {
            SourceKind::Python { version } => python::facts(text, version),
            SourceKind::Java => java::facts(text),
            SourceKind::Kotlin => Ok(self.line_rules.kotlin(text)),
            SourceKind::Swift => Ok(self.line_rules.swift(text)),
        }));
        read.unwrap_or_else(|_| {
            Err(Unparseable {
                line: 0,
                message: "구문 해석기가 이 파일에서 멈췄다. bcode 의 결함이니 파일과 함께 알린다".to_owned(),
            })
        })
    }
}

/// TypeScript, JavaScript 를 `node` 와 typescript 패키지로 읽는다.
pub struct TypeScriptCompiler {
    harness: Result<PathBuf, String>,
}

impl TypeScriptCompiler {
    /// `harness` 는 서비스보다 먼저 typescript 패키지를 찾을 폴더다(bcode 가 놓인 자리). 그 자리를 모르면 이유를 받는다.
    pub fn new(harness: Result<PathBuf, String>) -> Self {
        Self { harness }
    }
}

impl ScriptPort for TypeScriptCompiler {
    fn read(
        &self,
        config_dir: &DiskDir,
        root: &DiskDir,
        files: &[DiskFile],
    ) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError> {
        // 첫 자리를 빼고 찾으면 서비스에 깔린 다른 판의 컴파일러로 검사하게 된다.
        let harness = self.harness.as_ref().map_err(|why| {
            ScriptToolError::Unavailable(format!(
                "bcode 실행 파일의 자리를 알지 못해 TypeScript 파일을 검사할 수 없다: {why}"
            ))
        })?;
        tsc::read(&[harness.as_path(), config_dir.as_path(), root.as_path()], files)
    }
}

/// Cargo.toml 을 `toml` crate 로 읽는다.
pub struct CargoManifests;

impl ManifestPort for CargoManifests {
    fn dependencies(&self, manifest: &DiskFile, rust_roots: &[DiskDir]) -> Result<Vec<RawImport>, String> {
        cargo::dependencies(manifest, rust_roots)
    }
}

/// 바뀐 파일을 git 에 묻는다.
pub struct GitChanges;

impl ChangedFilesPort for GitChanges {
    fn changed(&self, repo: &DiskDir) -> Changed {
        git::changed(repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_platform::RawPath;

    /// 14차 리뷰 3번. bcode 의 자리를 모르면 그 자리를 빼고 찾지 않는다. 검사하지 못했다고 알린다.
    #[test]
    fn without_the_bcode_place_typescript_is_not_read_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.ts"), "import x from 'pg';\n").unwrap();
        let file = RawPath::new(dir.path().join("a.ts")).file_ends().unwrap().here;
        let root = RawPath::new(dir.path()).on_disk().unwrap();
        let compiler = TypeScriptCompiler::new(Err("권한이 없다".to_owned()));
        let got = compiler.read(&root, &root, &[file]);
        assert!(
            matches!(&got, Err(ScriptToolError::Unavailable(why)) if why.contains("자리를 알지 못해") && why.contains("권한이 없다")),
            "{got:?}"
        );
    }
}
