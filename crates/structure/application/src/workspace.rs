//! 설정을 디스크에 놓는다. archcheck.toml 이 선언한 것에 디스크 표기 경로와 루트 폴더의 모양을 붙인다.

use std::collections::BTreeSet;
use std::path::PathBuf;

use core_platform::{DiskDir, DiskFile, FsError, Presence, read_text};
use core_types::{ContextName, Lang, Segments};
use structure_domain::{
    ConfigError, Declared, RawConfig, RootDecl, RootLang, RootPresence, RootShape, classify, declare_head, declare_root, nested_roots,
    no_roots, no_roots_of, skipped,
};

use crate::port::ConfigPort;

/// 검사하지 못한 것. 하나라도 있으면 통과가 아니다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub kind: GapKind,
    pub path: PathBuf,
    /// 무엇 때문에 못 했는지 적은 문장.
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapKind {
    /// 폴더를 읽지 못해 그 아래 파일을 검사하지 못했다.
    Unlistable,
    /// 있는지 없는지 알 수 없었다.
    Unknowable,
    /// 바깥 도구(node, typescript)가 없거나 실패해 TypeScript 루트의 파일을 읽지 못했다.
    Tool,
}

impl Gap {
    pub fn unlistable(error: &FsError) -> Self {
        Self::new(GapKind::Unlistable, error)
    }

    pub fn unknowable(error: &FsError) -> Self {
        Self::new(GapKind::Unknowable, error)
    }

    /// `root` 는 읽지 못한 파일이 든 소스 루트다.
    pub fn tool(root: &DiskDir, reason: String) -> Self {
        Self {
            kind: GapKind::Tool,
            path: root.as_path().to_path_buf(),
            reason,
        }
    }

    fn new(kind: GapKind, error: &FsError) -> Self {
        Self {
            kind,
            path: error.path().to_path_buf(),
            reason: error.to_string(),
        }
    }
}

/// 디스크에 놓인 설정.
#[derive(Debug)]
pub struct Workspace {
    pub config_dir: DiskDir,
    pub declared: Declared,
    /// `declared.roots` 와 같은 순서. 서로 겹치지 않는다.
    pub roots: Vec<DiskDir>,
    /// `declared.roots` 와 같은 순서. 같은 언어의 루트끼리 합친 값이다.
    pub shapes: Vec<RootShape>,
    /// 루트의 모양을 묻다가 답을 얻지 못한 것. 모든 보고에 실린다.
    pub gaps: Vec<Gap>,
}

impl Workspace {
    pub fn rust_roots(&self) -> Vec<DiskDir> {
        let rust = self
            .declared
            .roots
            .iter()
            .zip(&self.roots)
            .filter(|(decl, _)| decl.lang.lang() == Lang::Rust);
        rust.map(|(_, dir)| dir.clone()).collect()
    }
}

/// 이 언어의 루트에서 이 파일(루트 기준 조각)을 소스로 보는가. 받아 온 코드와 도구가 만든 폴더의 파일은 아니다.
pub fn is_source(lang: &RootLang, contexts: &BTreeSet<ContextName>, file: &Segments) -> bool {
    let name = file.as_slice().last();
    name.is_some_and(|name| classify(lang, name).is_some()) && !skipped(file.dirs(), contexts)
}

/// 어느 소스 루트를 디스크에서 보는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look<'l> {
    All,
    /// 이 언어들의 루트만 본다. 다른 언어의 루트는 적힌 글이 맞는지만 보고, 폴더가 없어도 된다.
    Only(&'l [Lang]),
    /// 아직 만들지 않은 레포의 설정. 적힌 글만 본다.
    Text,
}

/// 설정 파일을 읽어 디스크에 놓는다. `langs` 를 주면 그 언어들의 루트만 남긴다. 실패는 전부 A11 이다.
pub fn load(config: &dyn ConfigPort, config_file: &DiskFile, langs: &[Lang]) -> Result<Workspace, ConfigError> {
    let name = config_file.file_name().to_string_lossy().into_owned();
    let text = read_text(config_file).map_err(|e| ConfigError(format!("{name} 를 읽을 수 없다: {e}")))?;
    let look = if langs.is_empty() { Look::All } else { Look::Only(langs) };
    place(config, &text, &config_file.parent(), &name, look)
}

/// 설정의 글이 규칙에 맞는가. 아직 만들지 않은 레포의 설정을 검증할 때 쓴다. 루트 폴더는 없어도 된다.
pub fn validate_config_text(config: &dyn ConfigPort, text: &str, config_dir: &DiskDir, name: &str) -> Result<(), ConfigError> {
    place(config, text, config_dir, name, Look::Text).map(|_| ())
}

fn place(config: &dyn ConfigPort, text: &str, config_dir: &DiskDir, name: &str, look: Look<'_>) -> Result<Workspace, ConfigError> {
    let raw: RawConfig = config
        .parse(text)
        .map_err(|e| ConfigError(format!("{name} 를 읽을 수 없다: {e}")))?;
    let (contexts, generated) = declare_head(&raw, name)?;
    let mut placed: Vec<(RootDecl, DiskDir)> = Vec::new();
    for raw_root in &raw.roots {
        let must_exist = match look {
            Look::All => true,
            Look::Only(langs) => langs.iter().any(|lang| raw_root.lang.as_deref() == Some(lang.name())),
            Look::Text => false,
        };
        let presence = match (&raw_root.path, must_exist) {
            (Some(path), true) => match config_dir.presence(path) {
                Ok(Presence::Dir) => RootPresence::Dir,
                Ok(_) => RootPresence::Missing,
                Err(e) => RootPresence::Unknown(e.to_string()),
            },
            _ => RootPresence::NotRequired,
        };
        let decl = declare_root(raw_root, &presence)?;
        let dir = config_dir.join_raw(&decl.path).on_disk();
        let dir = dir.map_err(|e| ConfigError(format!("[[root]] path '{}' 폴더를 확인할 수 없다: {e}", decl.path)))?;
        placed.push((decl, dir));
    }
    if placed.is_empty() {
        return Err(no_roots(name));
    }
    for (a, (_, outer)) in placed.iter().enumerate() {
        for (b, (_, inner)) in placed.iter().enumerate() {
            if a != b && outer.contains_dir(inner) {
                let shown = |dir: &DiskDir| config_dir.report_path(dir.as_path()).to_string();
                return Err(nested_roots(&shown(inner), &shown(outer)));
            }
        }
    }
    if let Look::Only(langs) = look {
        placed.retain(|(decl, _)| langs.contains(&decl.lang.lang()));
        if placed.is_empty() {
            return Err(no_roots_of(langs, name));
        }
    }
    let (decls, roots): (Vec<RootDecl>, Vec<DiskDir>) = placed.into_iter().unzip();
    let mut gaps = Vec::new();
    let own_shapes: Vec<RootShape> = roots.iter().map(|root| shape_of(root, &mut gaps)).collect();
    let lang_of = |i: usize| decls.get(i).map(|d| d.lang.lang());
    let shapes = (0..roots.len())
        .map(|i| {
            let same_lang = own_shapes.iter().enumerate().filter(|(j, _)| lang_of(*j) == lang_of(i));
            same_lang.fold(RootShape::default(), |all, (_, shape)| all.or(*shape))
        })
        .collect();
    Ok(Workspace {
        config_dir: config_dir.clone(),
        declared: Declared {
            contexts,
            generated,
            roots: decls,
        },
        roots,
        shapes,
        gaps,
    })
}

/// 루트에 공통 폴더가 있는가. 답을 얻지 못하면 있다고 보고(더 엄격한 쪽) 검사하지 못한 것으로 남긴다.
fn shape_of(root: &DiskDir, gaps: &mut Vec<Gap>) -> RootShape {
    let mut is_dir = |rel: &str| match root.presence(rel) {
        Ok(presence) => presence == Presence::Dir,
        Err(e) => {
            gaps.push(Gap::unknowable(&e));
            true
        }
    };
    RootShape {
        has_app: is_dir("app"),
        has_core: is_dir("core"),
        has_core_platform: is_dir("core/platform"),
    }
}
