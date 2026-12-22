//! `bcode version`. 이 실행 파일이 어느 소스에서 나왔는지 말한다. 값은 전부 빌드할 때 정해진다.

use std::ffi::OsString;

use core_types::RULES_SHA256;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const COMMIT: &str = env!("BCODE_COMMIT");
const TARGET: &str = env!("BCODE_TARGET");

/// `args` 는 `version` 다음의 인자다. 알아듣지 못한 인자가 있으면 `None`.
pub(crate) fn shown(args: &[OsString]) -> Option<String> {
    match args {
        [] => Some(format!(
            "bcode {VERSION}\n커밋 {COMMIT}\nrules.toml sha256 {RULES_SHA256}\n대상 {TARGET}"
        )),
        // 네 값은 영문, 숫자, `.`, `-`, `_` 뿐이라 JSON 이스케이프가 필요 없다.
        [json] if json == "--json" => Some(format!(
            r#"{{"version":"{VERSION}","commit":"{COMMIT}","rules_sha256":"{RULES_SHA256}","target":"{TARGET}"}}"#
        )),
        _ => None,
    }
}
