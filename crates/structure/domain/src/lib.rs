//! structure 컨텍스트의 업무 규칙. 파일의 자리, import 가 가리키는 자리, 의존 방향 판정. 값만 받고 값만 돌려준다. 디스크와 외부 crate 를 모른다.

mod config;
mod judge;
mod place;
mod python_stdlib;
mod resolve;
mod source;

pub use config::{
    ConfigError, Declared, Framework, PythonMinor, RawConfig, RawRoot, RawText, RootDecl, RootLang, RootPresence, declare_head,
    declare_root, nested_roots, no_roots, no_roots_of,
};
pub use judge::judge;
pub use place::{Layer, Misplaced, Place, locate_file, locate_target, rust_crate_dir};
pub use resolve::{Import, RootShape, Scope, code_behind, kotlin_prefix, resolve};
pub use source::{RawImport, SourceFacts, SourceFile, SourceKind, Unparseable, classify, skipped};
