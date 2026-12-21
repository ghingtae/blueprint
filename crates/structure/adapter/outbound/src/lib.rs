//! structure 의 adapter/outbound. 바깥을 부르는 쪽이다. 설정 파일과 소스의 글을 읽어 domain 이 판정할 값으로 바꾼다.
//! 파서 crate(ruff, oxc), `toml`, `regex` 의 타입은 이 crate 밖으로 나가지 않는다.

mod cargo;
mod config;
mod git;
mod identifier_gap;
mod js_depth;
mod jsdoc;
mod jsdoc_deps;
mod line_based;
mod python;
mod script;
mod text;

use std::panic::{AssertUnwindSafe, catch_unwind};

use core_platform::{DiskDir, DiskFile};
use structure_application::port::{Changed, ChangedFilesPort, ConfigPort, ManifestPort, SyntaxPort};
use structure_domain::{RawConfig, RawImport, SourceFacts, SourceKind, Unparseable};

/// archcheck.toml 을 `toml` crate 로 읽는다.
pub struct TomlConfig;

impl ConfigPort for TomlConfig {
    fn parse(&self, text: &str) -> Result<RawConfig, String> {
        config::parse(text)
    }
}

/// 다섯 언어의 구문 읽기.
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
            SourceKind::Script { ext, declaration } => script::facts(text, ext, declaration),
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
