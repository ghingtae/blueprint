//! 코드에서 만드는 문서의 규칙. 구조 문서와 API 문서의 글을 짓고, 사람이 쓴 도메인 문서가 코드를 가리키는지 본다. I/O 를 하지 않는다.
//!
//! 글이 한 글자라도 바뀌면 이미 만든 문서가 검사에서 걸린다.

mod api;
mod domain_page;
mod json;
mod structure_page;
mod text;

pub use api::{API_FILES, SpecError, api_pages};
pub use domain_page::{DomainPage, domain_problems};
pub use json::{Json, Number, Object};
pub use structure_page::{RootSources, code_contexts, structure_page};

/// bcode 가 만든 문서의 첫 줄.
const MARK: &str = "<!-- bcode 가 만든 문서다. 손으로 고치지 않는다. -->";

/// 이 글이 bcode 가 만든 문서인가. 편집기가 앞에 붙인 BOM 과 빈 줄은 넘긴다.
pub fn is_generated(text: &str) -> bool {
    text.trim_start_matches(['\u{feff}', ' ', '\n']).starts_with(MARK)
}
