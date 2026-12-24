//! 자리. 소스 루트 기준 경로 조각이 어느 구역, 어느 컨텍스트, 어느 계층인가.

use core_types::{ContextName, RuleId, Segments};

use crate::config::{Declared, Framework, RootLang};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Domain,
    Application,
    Inbound,
    Outbound,
    Infrastructure,
}

impl Layer {
    pub const ALL: [Self; 5] = [Self::Domain, Self::Application, Self::Inbound, Self::Outbound, Self::Infrastructure];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::Application => "application",
            Self::Inbound => "inbound",
            Self::Outbound => "outbound",
            Self::Infrastructure => "infrastructure",
        }
    }

    /// 컨텍스트 폴더 아래에서 이 계층이 놓이는 조각. inbound 와 outbound 는 `adapter/` 아래다.
    pub fn segments(self) -> &'static [&'static str] {
        match self {
            Self::Domain => &["domain"],
            Self::Application => &["application"],
            Self::Inbound => &["adapter", "inbound"],
            Self::Outbound => &["adapter", "outbound"],
            Self::Infrastructure => &["infrastructure"],
        }
    }

    /// 같은 컨텍스트 안에서 이 계층이 import 해도 되는 계층인가(A03).
    pub const fn may_use(self, other: Self) -> bool {
        match self {
            Self::Domain => matches!(other, Self::Domain),
            Self::Application => matches!(other, Self::Domain | Self::Application),
            Self::Inbound => matches!(other, Self::Domain | Self::Application | Self::Inbound),
            Self::Outbound => matches!(other, Self::Domain | Self::Application | Self::Outbound),
            Self::Infrastructure => true,
        }
    }
}

/// 컨텍스트 폴더 바로 아래에 올 수 있는 폴더 이름.
pub(crate) const LAYER_DIRS: [&str; 4] = ["domain", "application", "adapter", "infrastructure"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    App,
    Core,
    CorePlatform,
    SharedUi,
    /// `layer` 가 없는 값은 import 대상에서만 나온다(컨텍스트는 맞지만 계층 폴더가 아닌 곳).
    Context {
        name: ContextName,
        layer: Option<Layer>,
    },
}

impl Place {
    pub fn label(&self) -> String {
        match self {
            Self::App => "app/".to_owned(),
            Self::Core => "core/".to_owned(),
            Self::CorePlatform => "core/platform/".to_owned(),
            Self::SharedUi => "shared/ui/".to_owned(),
            Self::Context { name, layer: Some(layer) } => format!("{name}/{}", layer.name()),
            Self::Context { name, layer: None } => name.to_string(),
        }
    }

    /// 계층까지 정해진 자리인가. 컨텍스트만 맞고 계층이 없으면 내부 자리로 치지 않는다.
    pub fn is_settled(&self) -> bool {
        !matches!(self, Self::Context { layer: None, .. })
    }
}

/// 파일이 놓일 수 없는 자리에 있다. 어느 파일인지는 부르는 쪽이 붙인다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misplaced {
    pub rule: RuleId,
    pub detail: String,
}

fn misplaced(rule: RuleId, detail: impl Into<String>) -> Misplaced {
    Misplaced {
        rule,
        detail: detail.into(),
    }
}

fn layer_at(segments: &[String], min_len: usize) -> Option<Layer> {
    let layer = match (segments.get(1).map(String::as_str), segments.get(2).map(String::as_str)) {
        (Some("domain"), _) => Layer::Domain,
        (Some("application"), _) => Layer::Application,
        (Some("infrastructure"), _) => Layer::Infrastructure,
        (Some("adapter"), Some("inbound")) => Layer::Inbound,
        (Some("adapter"), Some("outbound")) => Layer::Outbound,
        _ => return None,
    };
    // adapter 는 조각을 하나 더 쓴다.
    let needed = min_len + usize::from(matches!(layer, Layer::Inbound | Layer::Outbound));
    (segments.len() >= needed).then_some(layer)
}

/// 소스 파일의 자리. 정해진 자리가 아니면 A01 이나 A02 다.
pub fn locate_file(segments: &Segments, declared: &Declared, root: &RootLang) -> Result<Place, Misplaced> {
    let placed = settle(segments, declared, root);
    match segments.as_slice().last().map(String::as_str) {
        // package 를 설명하는 파일이라 계층 밖의 package 에도 둘 수 있다. 설명에는 다른 폴더의 코드가 필요 없으므로 core 처럼 컨텍스트를 모르게 한다.
        Some("package-info.java") => placed.or(Ok(Place::Core)),
        _ => placed,
    }
}

fn settle(segments: &Segments, declared: &Declared, root: &RootLang) -> Result<Place, Misplaced> {
    let segs = segments.as_slice();
    let (Some(head), Some(second)) = (segments.get(0), segments.get(1)) else {
        let detail = "소스 루트 바로 아래에 파일을 두었다";
        return match (root, segments.get(0)) {
            (RootLang::Python { .. }, Some("__init__.py")) => Ok(Place::App),
            (RootLang::TypeScript { .. }, Some(name)) if name.ends_with(".d.ts") => Ok(Place::App),
            (RootLang::TypeScript { framework, .. }, Some(name)) if Framework::Next.places_at_root(name) => match framework {
                Some(Framework::Next) => Ok(Place::App),
                None => Err(misplaced(
                    RuleId::A01,
                    format!("{detail}. Next.js 가 자리를 정한 파일이면 archcheck.toml 의 [[root]] 에 framework = \"next\" 를 적는다"),
                )),
            },
            _ => Err(misplaced(RuleId::A01, detail)),
        };
    };
    match head {
        "core" if segs.len() > 2 && second == "platform" => Ok(Place::CorePlatform),
        "app" => Ok(Place::App),
        "core" => Ok(Place::Core),
        "shared" => {
            let ui_lang = matches!(
                root,
                RootLang::TypeScript { .. } | RootLang::Java | RootLang::Kotlin | RootLang::Swift
            );
            if ui_lang && second == "ui" && segs.len() > 2 {
                Ok(Place::SharedUi)
            } else {
                Err(misplaced(RuleId::A01, "shared/ 아래에는 ui/ 만 둔다(웹과 앱)"))
            }
        }
        _ => {
            let Some(name) = declared.context(head) else {
                return Err(misplaced(
                    RuleId::A02,
                    format!("'{head}' 는 archcheck.toml 에 선언한 컨텍스트가 아니다"),
                ));
            };
            if segs.len() == 2 {
                return Err(misplaced(RuleId::A01, format!("컨텍스트 '{head}' 바로 아래에 파일을 두었다")));
            }
            match layer_at(segs, 3) {
                Some(layer) => Ok(Place::Context {
                    name: name.clone(),
                    layer: Some(layer),
                }),
                None => Err(misplaced(RuleId::A01, format!("'{head}/{second}' 는 계층 자리가 아니다"))),
            }
        }
    }
}

/// import 가 가리키는 자리. 구조 밖(선언하지 않은 이름, `shared/ui` 가 아닌 `shared`)이면 `None`.
pub fn locate_target(segments: &[String], declared: &Declared) -> Option<Place> {
    let head = segments.first()?.as_str();
    let second = segments.get(1).map(String::as_str);
    match head {
        "core" if second == Some("platform") => Some(Place::CorePlatform),
        "app" => Some(Place::App),
        "core" => Some(Place::Core),
        "shared" => (second == Some("ui")).then_some(Place::SharedUi),
        _ => {
            let name = declared.context(head)?.clone();
            Some(Place::Context {
                name,
                layer: layer_at(segments, 2),
            })
        }
    }
}

/// Rust 에서 이 파일이 속한 crate 폴더의 조각. 계층 폴더가 crate 다.
pub fn rust_crate_dir(segments: &[String]) -> Option<&[String]> {
    let depth = if segments.len() > 2 && segments.get(1).is_some_and(|s| s == "adapter") {
        3
    } else {
        2
    };
    if segments.len() > depth { segments.get(..depth) } else { None }
}
