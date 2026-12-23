//! 의존 방향 판정. 어느 자리에서 어느 자리를 import 하면 어떤 규칙을 어기는가.

use core_types::{ReportPath, RuleId, Violation};

use crate::config::RootLang;
use crate::place::{Layer, Place, locate_target};
use crate::resolve::{Import, Scope, is_python_stdlib};

/// 한 파일의 import 들을 판정한다. `place` 는 그 파일의 자리, `file` 은 보고에 쓸 경로다.
pub fn judge(place: &Place, imports: &[Import], file: &ReportPath, scope: &Scope<'_>) -> Vec<Violation> {
    let mut found = Vec::new();
    for import in imports {
        match import {
            Import::Internal {
                line,
                raw,
                target,
                names_symbol,
            } => {
                let Some(mut to) = locate_target(target.as_slice(), scope.declared) else {
                    continue;
                };
                // core/platform 폴더가 없는 레포에서 `core.platform` 은 core 의 파일이나 모듈 이름이다.
                if to == Place::CorePlatform && !scope.shape.has_core_platform {
                    to = Place::Core;
                }
                if let Some(rule) = edge_rule(place, &to, raw, *names_symbol) {
                    let detail = format!("{raw} 를 import 한다 ({} → {})", place.label(), to.label());
                    found.push(Violation::new(rule, file.clone(), *line, detail));
                }
            }
            Import::Outside { line, raw } => {
                if names_code(raw) {
                    let detail = format!("소스 루트 밖의 코드 {raw} 를 import 한다");
                    found.push(Violation::new(RuleId::A01, file.clone(), *line, detail));
                }
            }
            Import::External { line, package, .. } => {
                let in_domain = matches!(
                    place,
                    Place::Context {
                        layer: Some(Layer::Domain),
                        ..
                    }
                );
                if in_domain && !domain_allows(package, scope.root) {
                    let detail = format!("domain 이 외부 라이브러리 {package} 를 import 한다");
                    found.push(Violation::new(RuleId::A08, file.clone(), *line, detail));
                }
            }
        }
    }
    found
}

/// 소스 루트 밖에 있어도 되는 것. 코드가 아닌 자료다. 여기 없는 확장자와 확장자 없는 이름은 코드로 본다.
const DATA_EXTENSIONS: [&str; 31] = [
    "json", "json5", "yaml", "yml", "toml", "md", "txt", "csv", "html", "css", "scss", "sass", "less", "svg", "png", "jpg", "jpeg", "gif",
    "webp", "avif", "ico", "woff", "woff2", "ttf", "otf", "mp3", "mp4", "webm", "pdf", "graphql", "gql",
];

fn names_code(specifier: &str) -> bool {
    let path = specifier.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.')
        .is_none_or(|(_, extension)| !DATA_EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

fn edge_rule(from: &Place, to: &Place, raw: &str, names_symbol: bool) -> Option<RuleId> {
    match (from, to) {
        (Place::App, _) => None,
        (_, Place::App) => Some(RuleId::A07),
        (Place::Core | Place::CorePlatform, Place::Core | Place::CorePlatform) => None,
        (Place::Core | Place::CorePlatform, _) => Some(RuleId::A07),
        (Place::SharedUi, Place::Context { .. }) => Some(RuleId::A07),
        (Place::SharedUi, _) => None,
        (Place::Context { .. }, Place::Core) => None,
        (Place::Context { layer, .. }, Place::CorePlatform) => (*layer == Some(Layer::Domain)).then_some(RuleId::A03),
        (Place::Context { layer, .. }, Place::SharedUi) => (*layer != Some(Layer::Inbound)).then_some(RuleId::A07),
        (
            Place::Context {
                name: from_name,
                layer: from_layer,
            },
            Place::Context {
                name: to_name,
                layer: to_layer,
            },
        ) => {
            if from_name != to_name {
                return Some(RuleId::A04);
            }
            let (from_layer, to_layer) = ((*from_layer)?, (*to_layer)?);
            match (from_layer, to_layer) {
                (Layer::Inbound, Layer::Outbound) | (Layer::Outbound, Layer::Inbound) => Some(RuleId::A05),
                _ if !from_layer.may_use(to_layer) => Some(RuleId::A03),
                (Layer::Outbound, Layer::Application) if names_symbol && !names_a_port(raw) => Some(RuleId::A06),
                _ => None,
            }
        }
    }
}

fn domain_allows(package: &str, root: &RootLang) -> bool {
    if let RootLang::Python { version } = root
        && is_python_stdlib(package, *version)
    {
        return true;
    }
    root.lang()
        .domain_allowed()
        .iter()
        .any(|allowed| package == *allowed || (allowed.ends_with('.') && package.starts_with(allowed)))
}

/// import 한 이름에 `port`, `ports`, `repositor…` 낱말이 들어 있는가. camelCase 와 구분자를 낱말 경계로 본다.
fn names_a_port(raw: &str) -> bool {
    words(raw).iter().any(|w| w == "port" || w == "ports" || w.starts_with("repositor"))
}

fn words(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    for (i, c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            out.push(std::mem::take(&mut word));
            continue;
        }
        let prev = i.checked_sub(1).and_then(|p| chars.get(p));
        let next = chars.get(i + 1);
        // `HTTPServer` 는 HTTP 와 Server, `orderPort` 는 order 와 Port 로 가른다.
        let acronym_end =
            c.is_ascii_uppercase() && prev.is_some_and(char::is_ascii_uppercase) && next.is_some_and(char::is_ascii_lowercase);
        let camel_hump = c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit());
        if acronym_end || camel_hump {
            out.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    out.push(word);
    out.retain(|w| !w.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_on_humps_acronyms_and_separators() {
        assert_eq!(["order", "repository"], words("OrderRepository").as_slice());
        assert_eq!(["http", "server", "port"], words("HTTPServerPort").as_slice());
        assert_eq!(
            ["ordering", "application", "ports", "order", "port"],
            words("ordering.application.ports.order_port").as_slice()
        );
        assert_eq!(["v2", "port"], words("v2Port").as_slice());
        assert_eq!(["abc"], words("ABC").as_slice());
    }

    #[test]
    fn a_port_is_named_by_a_whole_word() {
        assert!(names_a_port("../application/orderPort"));
        assert!(names_a_port("ordering.application.repositories"));
        assert!(names_a_port("OrderingApplication.OrderRepository"));
        assert!(!names_a_port("../application/placeOrder"));
        assert!(!names_a_port("../application/report"));
        assert!(!names_a_port("../application/transport"));
        assert!(!names_a_port("../application/airports"));
    }
}
