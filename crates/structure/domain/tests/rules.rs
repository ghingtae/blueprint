//! 자리 판정, import 해석, 의존 방향 판정을 값만 넣어 확인한다.

use core_types::{ContextName, ReportPath, RuleId, Segments};
use structure_domain::{
    Declared, Framework, Import, Place, PythonMinor, RawConfig, RawImport, RawRoot, RawText, RootDecl, RootLang, RootPresence, RootShape,
    Scope, classify, declare_head, declare_root, judge, jvm_prefix, locate_file, resolve,
};

fn declared(contexts: &[&str]) -> Declared {
    Declared {
        contexts: contexts.iter().filter_map(|c| ContextName::new(c)).collect(),
        generated: Vec::new(),
        roots: Vec::new(),
    }
}

fn segments(path: &str) -> Segments {
    path.split('/').collect()
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_owned()).collect()
}

/// `from` 파일에서 `raw` 를 import 했을 때 나오는 규칙 번호들.
fn rules(declared: &Declared, root: &RootLang, shape: RootShape, from: &str, raw: RawImport) -> Vec<RuleId> {
    judged(declared, root, "src", shape, from, raw)
}

fn judged(declared: &Declared, root: &RootLang, root_path: &str, shape: RootShape, from: &str, raw: RawImport) -> Vec<RuleId> {
    let from = segments(from);
    let file = from.as_slice().last().and_then(|name| classify(root, name));
    let scope = Scope {
        declared,
        root,
        root_path,
        shape,
        lang: file.map_or(root.lang(), |file| file.lang(root)),
        jvm_prefixes: &[strings(&["com", "team", "shop"])],
    };
    let place = locate_file(&from, declared, root).unwrap_or(Place::App);
    let imports: Vec<Import> = resolve(raw, &from, &scope).into_iter().collect();
    judge(&place, &imports, &ReportPath::new("f"), &scope)
        .into_iter()
        .map(|v| v.rule)
        .collect()
}

fn py(dotted: &str) -> RawImport {
    RawImport::PythonAbsolute {
        line: 1,
        dotted: dotted.split('.').map(str::to_owned).collect(),
    }
}

fn spec(text: &str) -> RawImport {
    RawImport::Specifier {
        line: 1,
        text: text.to_owned(),
    }
}

fn jvm(name: &str) -> RawImport {
    RawImport::JvmName {
        line: 1,
        dotted: name.split('.').map(str::to_owned).collect(),
    }
}

const PYTHON: RootLang = RootLang::Python { version: None };
static REACT: RootLang = RootLang::TypeScript {
    alias: Vec::new(),
    framework: None,
};
static NEXT: RootLang = RootLang::TypeScript {
    alias: Vec::new(),
    framework: Some(Framework::Next),
};

#[test]
fn files_sit_only_in_the_named_places() {
    let d = declared(&["ordering"]);
    let at = |path: &str, root| locate_file(&segments(path), &d, root).map_err(|m| m.rule);
    assert_eq!(Ok(Place::App), at("app/main.py", &PYTHON));
    assert_eq!(Ok(Place::App), at("__init__.py", &PYTHON));
    assert_eq!(Ok(Place::App), at("vite-env.d.ts", &REACT));
    assert_eq!(Err(RuleId::A01), at("main.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("__init__.py", &REACT));
    assert_eq!(Ok(Place::Core), at("core/ids.py", &PYTHON));
    assert_eq!(Ok(Place::Core), at("core/platform.py", &PYTHON));
    assert_eq!(Ok(Place::CorePlatform), at("core/platform/disk.py", &PYTHON));
    assert_eq!(Ok(Place::SharedUi), at("shared/ui/Button.tsx", &REACT));
    assert_eq!(Err(RuleId::A01), at("shared/ui/button.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("shared/util/x.ts", &REACT));
    assert_eq!(Err(RuleId::A02), at("billing/domain/x.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("ordering/service.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("ordering/services/x.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("ordering/adapter/x.py", &PYTHON));
    assert_eq!(Err(RuleId::A01), at("ordering/adapter/inbound", &PYTHON));
    assert!(matches!(at("ordering/adapter/inbound/api.py", &PYTHON), Ok(Place::Context { .. })));
}

/// Next.js 는 이 파일들을 `app/` 옆에서만 찾는다. 다른 웹과 서버에서는 그냥 자리를 벗어난 파일이다.
#[test]
fn next_places_a_few_files_beside_app() {
    let d = declared(&["ordering"]);
    let at = |path: &str, root| locate_file(&segments(path), &d, root).map_err(|m| (m.rule, m.detail));
    for name in [
        "proxy.ts",
        "middleware.js",
        "instrumentation.ts",
        "instrumentation-client.ts",
        "mdx-components.tsx",
    ] {
        assert_eq!(Ok(Place::App), at(name, &NEXT), "{name}");
        let Err((RuleId::A01, said)) = at(name, &REACT) else {
            panic!("{name}");
        };
        assert!(said.contains("framework = \"next\""), "{said}");
    }
    for name in ["server.ts", "proxy.mts", "proxy.config.ts", "my-proxy.ts"] {
        assert_eq!(
            Err((RuleId::A01, "소스 루트 바로 아래에 파일을 두었다".to_owned())),
            at(name, &NEXT),
            "{name}"
        );
    }
    assert!(at("ordering/proxy.ts", &NEXT).is_err());
}

#[test]
fn dependencies_point_inward_only() {
    let d = declared(&["ordering", "payment"]);
    let with_platform = RootShape {
        has_core_platform: true,
        ..RootShape::default()
    };
    let none = RootShape::default();
    let check = |from: &str, import: &str, shape| rules(&d, &PYTHON, shape, from, py(import));
    assert_eq!(
        [RuleId::A03],
        check("ordering/domain/a.py", "ordering.application.place", none).as_slice()
    );
    assert_eq!(
        [RuleId::A04],
        check("ordering/application/a.py", "payment.domain.money", none).as_slice()
    );
    assert_eq!(
        [RuleId::A05],
        check("ordering/adapter/inbound/a.py", "ordering.adapter.outbound.db", none).as_slice()
    );
    assert_eq!(
        [RuleId::A06],
        check("ordering/adapter/outbound/a.py", "ordering.application.place_order", none).as_slice()
    );
    assert!(check("ordering/adapter/outbound/a.py", "ordering.application.order_port", none).is_empty());
    assert_eq!([RuleId::A07], check("core/a.py", "ordering.domain.order", none).as_slice());
    assert_eq!([RuleId::A07], check("ordering/domain/a.py", "app.main", none).as_slice());
    assert_eq!([RuleId::A08], check("ordering/domain/a.py", "requests", none).as_slice());
    assert!(check("ordering/application/a.py", "requests", none).is_empty());
    assert!(check("ordering/domain/a.py", "dataclasses", none).is_empty());
    assert!(check("ordering/infrastructure/a.py", "ordering.adapter.outbound.db", none).is_empty());
    assert!(check("app/a.py", "payment.adapter.outbound.db", none).is_empty());
    assert_eq!(
        [RuleId::A03],
        check("ordering/domain/a.py", "core.platform.disk", with_platform).as_slice()
    );
    assert!(
        check("ordering/domain/a.py", "core.platform.disk", none).is_empty(),
        "폴더가 없으면 core 의 모듈이다"
    );
    assert!(check("ordering/application/a.py", "core.platform.disk", with_platform).is_empty());
    assert_eq!(
        [RuleId::A03],
        check("ordering/domain/a.py", "src.ordering.application.x", none).as_slice(),
        "루트 이름을 붙인 import"
    );
}

#[test]
fn a_module_removed_from_the_standard_library_is_external_from_that_version_on() {
    let d = declared(&["ordering"]);
    let at = |minor: u8| RootLang::Python {
        version: PythonMinor::new(minor),
    };
    let check = |root: &RootLang| rules(&d, root, RootShape::default(), "ordering/domain/a.py", py("imghdr"));
    assert!(check(&at(12)).is_empty());
    assert_eq!([RuleId::A08], check(&at(13)).as_slice());
    assert_eq!([RuleId::A08], check(&PYTHON).as_slice());
}

/// 23차 리뷰 5번. 기대값은 그 버전의 CPython 으로 돌린 Python 판이다(3.11.17 에서 `import profiling` 은 선언이 없으면 A08, 있으면 A04).
#[test]
fn a_module_added_to_the_standard_library_is_external_before_that_version() {
    let d = declared(&["ordering"]);
    let at = |minor: u8| RootLang::Python {
        version: PythonMinor::new(minor),
    };
    let check = |name: &str, root: &RootLang| rules(&d, root, RootShape::default(), "ordering/domain/a.py", py(name));
    for (name, added_in) in [
        ("zoneinfo", 9),
        ("tomllib", 11),
        ("_pylong", 12),
        ("_colorize", 13),
        ("annotationlib", 14),
        ("profiling", 15),
    ] {
        assert_eq!([RuleId::A08], check(name, &at(added_in - 1)).as_slice(), "{name}");
        assert!(check(name, &at(added_in)).is_empty(), "{name}");
        // 24차 리뷰 6번. 버전을 적지 않은 루트를 Python 판은 돌리는 Python(3.11 이상)의 표로 보았다. 3.11 로 돌리면 막던 이름을 통과시키지 않는다.
        assert_eq!(
            added_in > 11,
            !check(name, &PYTHON).is_empty(),
            "버전을 적지 않으면 3.11 에도 있던 이름만 표준이다: {name}"
        );
    }
    let with_profiling = declared(&["ordering", "profiling"]);
    let cross = |root: &RootLang| rules(&with_profiling, root, RootShape::default(), "ordering/domain/a.py", py("profiling"));
    assert_eq!([RuleId::A04], cross(&at(11)).as_slice());
    assert!(cross(&at(15)).is_empty());
    assert_eq!([RuleId::A04], cross(&PYTHON).as_slice());
    // 없어진 모듈은 버전을 적지 않으면 표준이 아니다. 3.15 로 돌린 Python 판이 막았다.
    assert_eq!([RuleId::A08], check("telnetlib", &PYTHON).as_slice());
    assert!(check("telnetlib", &at(12)).is_empty());
}

#[test]
fn a_relative_import_is_resolved_from_the_file() {
    let d = declared(&["ordering"]);
    let relative = |level, dotted: &[&str]| RawImport::PythonRelative {
        line: 1,
        level,
        dotted: strings(dotted),
    };
    let check = |raw| rules(&d, &PYTHON, RootShape::default(), "ordering/domain/model/a.py", raw);
    assert_eq!([RuleId::A03], check(relative(3, &["application", "place"])).as_slice());
    assert!(check(relative(1, &["sibling"])).is_empty());
    assert!(check(relative(9, &["x"])).is_empty(), "루트 위로 나가는 import 는 구조 밖이다");
}

#[test]
fn a_typescript_specifier_is_relative_aliased_or_a_package() {
    let root = RootLang::TypeScript {
        alias: vec![
            ("@/payment/".to_owned(), "ordering/domain/".to_owned()),
            ("@/".to_owned(), String::new()),
        ],
        framework: None,
    };
    let mut d = declared(&["ordering", "payment"]);
    for path in ["src", "./packages/kit/", "web/src"] {
        d.roots.push(RootDecl {
            path: path.to_owned(),
            lang: root.clone(),
        });
    }
    let check = |from: &str, text: &str| rules(&d, &root, RootShape::default(), from, spec(text));
    assert_eq!([RuleId::A03], check("ordering/domain/a.ts", "../application/place").as_slice());
    assert_eq!(
        [RuleId::A03],
        check("ordering/domain/a.ts", "@/ordering/adapter/outbound/db").as_slice()
    );
    assert!(
        check("ordering/application/a.ts", "@/payment/money").is_empty(),
        "긴 접두사가 먼저다"
    );
    for outside in [
        "../../../lib/rate",
        "../../../lib/rate.TS",
        "@/../lib/rate",
        "/lib/rate.ts?worker",
        "../../../..",
    ] {
        assert_eq!([RuleId::A01], check("ordering/domain/a.ts", outside).as_slice(), "{outside}");
    }
    let mut whole = declared(&["ordering"]);
    whole.roots.push(RootDecl {
        path: ".".to_owned(),
        lang: root.clone(),
    });
    let in_whole = |text: &str| judged(&whole, &root, ".", RootShape::default(), "ordering/domain/a.ts", spec(text));
    assert_eq!([RuleId::A01], in_whole("../../../sibling/x").as_slice());
    assert_eq!([RuleId::A01], in_whole("/../sibling/x").as_slice());
    assert_eq!([RuleId::A03], in_whole("/ordering/application/x").as_slice());
    let in_web = |text: &str| judged(&d, &root, "web/src", RootShape::default(), "ordering/domain/a.ts", spec(text));
    assert!(in_web("/src/ordering/domain/o").is_empty(), "번들러의 프로젝트 폴더는 web 이다");
    assert_eq!([RuleId::A03], in_web("/src/ordering/application/o").as_slice());
    assert_eq!([RuleId::A01], in_web("/lib/rate").as_slice());
    for data in [
        "../../../data/rate.json",
        "/content/rules.TOML?raw",
        "../../../a/beep.wav",
        "@/../styles/base.css#x",
    ] {
        assert!(check("ordering/domain/a.ts", data).is_empty(), "{data}");
    }
    for back_inside in [
        "/src/ordering/application/place",
        "../../../src/ordering/application/place",
        "../../../packages/kit/ordering/application/x",
    ] {
        assert_eq!(
            [RuleId::A03],
            check("ordering/domain/a.ts", back_inside).as_slice(),
            "{back_inside}"
        );
    }
    assert_eq!([RuleId::A08], check("ordering/domain/a.ts", "@team/pkg/deep").as_slice());
    assert_eq!([RuleId::A08], check("ordering/domain/a.ts", "zod/v4").as_slice());
}

#[test]
fn a_cargo_dependency_is_placed_by_path_first_and_by_name_second() {
    let d = declared(&["ordering", "payment"]);
    let dep = |package: &str, path: Option<&str>, dev, remote| RawImport::Crate {
        line: 5,
        package: package.to_owned(),
        path: path.map(segments),
        dev,
        remote,
    };
    let in_domain = |raw| {
        let scope = Scope {
            declared: &d,
            root: &RootLang::Rust,
            root_path: "src",
            shape: RootShape::default(),
            lang: RootLang::Rust.lang(),
            jvm_prefixes: &[],
        };
        let from = segments("ordering/domain/Cargo.toml");
        let place = Place::Context {
            name: ContextName::new("ordering").unwrap(),
            layer: Some(structure_domain::Layer::Domain),
        };
        let imports: Vec<Import> = resolve(raw, &from, &scope).into_iter().collect();
        judge(&place, &imports, &ReportPath::new("f"), &scope)
            .into_iter()
            .map(|v| v.rule)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        [RuleId::A03],
        in_domain(dep("anything", Some("ordering/adapter/outbound"), false, false)).as_slice()
    );
    assert_eq!([RuleId::A04], in_domain(dep("payment-domain", None, false, false)).as_slice());
    assert_eq!(
        [RuleId::A08],
        in_domain(dep("payment-domain", None, false, true)).as_slice(),
        "git 의존은 이름이 같아도 외부다"
    );
    assert_eq!(
        [RuleId::A08],
        in_domain(dep("reqwest", Some("ordering/.vendor/reqwest"), false, false)).as_slice()
    );
    assert_eq!(
        [RuleId::A08],
        in_domain(dep("hyper", Some("ordering/libs/hyper"), false, false)).as_slice()
    );
    assert!(
        in_domain(dep("proptest", None, true, false)).is_empty(),
        "dev 의존의 외부 crate 는 보지 않는다"
    );
    assert!(in_domain(dep("thiserror", None, false, false)).is_empty());
    assert_eq!(
        [RuleId::A04],
        in_domain(dep("payment-domain", None, true, false)).as_slice(),
        "dev 의존이라도 내부 자리는 본다"
    );
}

#[test]
fn a_jvm_package_must_end_with_the_folder_path() {
    let package = strings(&["com", "team", "shop", "ordering", "domain"]);
    assert_eq!(
        Some(strings(&["com", "team", "shop"])),
        jvm_prefix(Some(&package), &strings(&["ordering", "domain"]))
    );
    assert_eq!(None, jvm_prefix(Some(&package), &strings(&["ordering", "application"])));
    assert_eq!(None, jvm_prefix(Some(&strings(&["domain"])), &strings(&["ordering", "domain"])));
    assert_eq!(None, jvm_prefix(None, &strings(&["ordering", "domain"])));
}

#[test]
fn kotlin_and_swift_names_are_placed_by_prefix_and_module_suffix() {
    let d = declared(&["ordering", "learning_report"]);
    let swift = |raw: &str| RawImport::SwiftModule {
        line: 1,
        raw: raw.to_owned(),
    };
    let k = |from: &str, name: &str| rules(&d, &RootLang::Kotlin, RootShape::default(), from, jvm(name));
    assert_eq!(
        [RuleId::A03],
        k("ordering/domain/A.kt", "com.team.shop.ordering.application.Place").as_slice()
    );
    assert_eq!(
        [RuleId::A03],
        k("ordering/domain/A.kt", "other.prefix.ordering.application.Place").as_slice()
    );
    assert_eq!([RuleId::A08], k("ordering/domain/A.kt", "retrofit2.Retrofit").as_slice());
    assert!(k("ordering/domain/A.kt", "kotlin.collections.List").is_empty());
    let core = RootShape {
        has_core: true,
        has_core_platform: true,
        ..RootShape::default()
    };
    let s = |from: &str, raw: &str, shape| rules(&d, &RootLang::Swift, shape, from, swift(raw));
    assert_eq!([RuleId::A04], s("ordering/domain/A.swift", "LearningReportDomain", core).as_slice());
    assert_eq!([RuleId::A03], s("ordering/domain/A.swift", "CorePlatform", core).as_slice());
    assert_eq!(
        [RuleId::A08],
        s("ordering/domain/A.swift", "CorePlatform", RootShape::default()).as_slice(),
        "폴더가 없으면 외부 모듈이다"
    );
    assert_eq!(
        [RuleId::A06],
        s("ordering/adapter/outbound/A.swift", "OrderingApplication.PlaceOrder", core).as_slice()
    );
    assert!(
        s("ordering/adapter/outbound/A.swift", "OrderingApplication", core).is_empty(),
        "모듈만 적으면 기호를 알 수 없다"
    );
    assert!(s("ordering/domain/A.swift", "Foundation", core).is_empty());
}

/// Java 와 Kotlin 은 한 루트에 섞여 있다. domain 이 쓸 수 있는 이름은 파일의 언어가 정한다.
#[test]
fn java_is_judged_by_the_language_of_the_file() {
    let d = declared(&["ordering"]);
    for root in [RootLang::Java, RootLang::Kotlin] {
        let check = |from: &str, name: &str| rules(&d, &root, RootShape::default(), from, jvm(name));
        assert!(check("ordering/domain/A.java", "java.util.List").is_empty());
        assert!(check("ordering/domain/A.kt", "javax.inject.Inject").is_empty());
        for name in ["javax.persistence.Entity", "kotlin.collections.List", "java", "lombok.Data"] {
            assert_eq!([RuleId::A08], check("ordering/domain/A.java", name).as_slice(), "{name}");
        }
        let outbound = "ordering/adapter/outbound/A.java";
        assert!(check(outbound, "com.team.shop.ordering.application.OrderRepository").is_empty());
        assert_eq!(
            [RuleId::A06],
            check(outbound, "com.team.shop.ordering.application.*").as_slice(),
            "무엇을 쓰는지 알 수 없으면 포트만 쓴다고 보지 않는다"
        );
    }
}

/// import 를 막으면 전체 이름을 적어 돌아갈 수 있다. 값에 딸린 이름을 의존으로 잘못 보지도 않는다.
#[test]
fn a_full_name_in_java_code_is_a_dependency_too() {
    let d = declared(&["ordering", "payment"]);
    let check = |from: &str, name: &str| {
        let mention = RawImport::JvmMention {
            line: 1,
            dotted: name.split('.').map(str::to_owned).collect(),
        };
        rules(&d, &RootLang::Java, RootShape::default(), from, mention)
    };
    let domain = "ordering/domain/A.java";
    for (name, rule) in [
        ("com.team.shop.payment.domain.Money", RuleId::A04),
        ("com.team.shop.payment.domain", RuleId::A04),
        ("other.prefix.ordering.application.Place", RuleId::A03),
        ("org.springframework.stereotype.Component", RuleId::A08),
        ("lombok.Data", RuleId::A08),
    ] {
        assert_eq!([rule], check(domain, name).as_slice(), "{name}");
    }
    for name in [
        "java.util.List",
        "com.team.shop.ordering.domain.Order",
        "request.payment.application.id",
        "payment.domain.name",
        "this.items.size",
        "limits.quantity.MAX",
        "core.run",
    ] {
        assert!(check(domain, name).is_empty(), "{name}");
    }
    assert!(check("ordering/application/A.java", "org.springframework.stereotype.Component").is_empty());
}

#[test]
fn a_java_package_may_be_described_in_any_folder() {
    let d = declared(&["ordering"]);
    let at = |path: &str| locate_file(&segments(path), &d, &RootLang::Java).map_err(|m| m.rule);
    for path in [
        "package-info.java",
        "ordering/package-info.java",
        "ordering/adapter/package-info.java",
    ] {
        assert_eq!(Ok(Place::App), at(path), "{path}");
    }
    assert!(matches!(at("ordering/domain/package-info.java"), Ok(Place::Context { .. })));
    assert_eq!(Ok(Place::SharedUi), at("shared/ui/PrimaryButton.java"));
    assert_eq!(Err(RuleId::A01), at("ShopApplication.java"));
    assert_eq!(Err(RuleId::A01), at("ordering/Order.java"));
    assert_eq!(Err(RuleId::A02), at("billing/domain/Bill.java"));
}

#[test]
fn the_config_is_rejected_for_what_it_declares() {
    let head = |raw: &RawConfig| declare_head(raw, "archcheck.toml").map_err(|e| e.0);
    let base = RawConfig {
        generated: Some(Vec::new()),
        ..RawConfig::default()
    };
    assert!(head(&base).is_ok());
    assert!(
        head(&RawConfig {
            generated: None,
            ..base.clone()
        })
        .is_err_and(|e| e.contains("generated"))
    );
    let unknown = RawConfig {
        keys: strings(&["contexts", "ignore", "allow"]),
        ..base.clone()
    };
    assert_eq!(
        Err("archcheck.toml 에 알 수 없는 키가 있다: allow, ignore".to_owned()),
        head(&unknown)
    );
    let bad_names = RawConfig {
        contexts: strings(&["ordering", "Billing", "core"]),
        ..base
    };
    assert!(head(&bad_names).is_err_and(|e| e.ends_with(": Billing, core")));

    let root = |lang: &str, python: RawText| RawRoot {
        keys: strings(&["path", "lang"]),
        path: Some("src".to_owned()),
        lang: Some(lang.to_owned()),
        alias: Vec::new(),
        python,
        framework: RawText::Absent,
    };
    let decl = |raw: &RawRoot, presence| declare_root(raw, &presence).map(|r| r.lang).map_err(|e| e.0);
    let text = |v: &str| RawText::Text(v.to_owned());
    assert_eq!(
        Ok(RootLang::Python {
            version: PythonMinor::new(10)
        }),
        decl(&root("python", text("3.10")), RootPresence::Dir)
    );
    assert!(decl(&root("python", RawText::NotText), RootPresence::Dir).is_err_and(|e| e.contains("python")));
    assert!(decl(&root("rust", text("3.12")), RootPresence::Dir).is_err_and(|e| e.contains("Python 루트에만")));
    assert!(decl(&root("python", text("2.7")), RootPresence::Dir).is_err());
    assert!(
        decl(&root("python", text("3.5")), RootPresence::Dir).is_err_and(|e| e.contains("3.7 부터 3.15 까지")),
        "지원하지 않는 버전은 조용히 받지 않는다"
    );
    assert!(decl(&root("python", text("3.99")), RootPresence::Dir).is_err_and(|e| e.contains("3.99")));
    assert!(decl(&root("go", RawText::Absent), RootPresence::Dir).is_err_and(|e| e.contains("lang 은")));
    assert!(decl(&root("rust", RawText::Absent), RootPresence::Missing).is_err_and(|e| e.contains("폴더가 없다")));
    assert!(decl(&root("rust", RawText::Absent), RootPresence::Unknown("권한".to_owned())).is_err_and(|e| e.contains("확인할 수 없다")));
    assert_eq!(Ok(RootLang::Rust), decl(&root("rust", RawText::Absent), RootPresence::NotRequired));
    let framework = |lang: &str, value: RawText| {
        let raw = RawRoot {
            framework: value,
            ..root(lang, RawText::Absent)
        };
        decl(&raw, RootPresence::Dir)
    };
    assert_eq!(Ok(NEXT.clone()), framework("typescript", text("next")));
    assert_eq!(Ok(REACT.clone()), framework("typescript", RawText::Absent));
    for (lang, value) in [
        ("typescript", text("react")),
        ("typescript", text("Next")),
        ("typescript", RawText::NotText),
        ("kotlin", text("next")),
    ] {
        assert!(
            framework(lang, value.clone()).is_err_and(|e| e.contains("값은 \"next\" 하나다")),
            "{lang} {value:?}"
        );
    }
}

/// 그 파일들은 app/ 처럼 무엇이든 import 한다. 컨텍스트가 그것을 거쳐 다른 곳으로 가는 길이 되면 안 된다.
#[test]
fn a_file_that_next_places_is_used_like_app() {
    let mut d = declared(&["ordering", "payment"]);
    let root = RootLang::TypeScript {
        alias: vec![("@/".to_owned(), String::new())],
        framework: Some(Framework::Next),
    };
    d.roots.push(RootDecl {
        path: "src".to_owned(),
        lang: root.clone(),
    });
    let check = |from: &str, text: &str| rules(&d, &root, RootShape::default(), from, spec(text));
    assert!(check("proxy.ts", "@/ordering/infrastructure/assembly").is_empty());
    assert!(check("instrumentation.ts", "./payment/adapter/outbound/db").is_empty());
    for text in ["@/proxy", "../../../instrumentation", "@/instrumentation-client.js"] {
        assert_eq!(
            [RuleId::A07],
            check("ordering/adapter/inbound/Screen.tsx", text).as_slice(),
            "{text}"
        );
    }
    assert!(
        check("ordering/adapter/inbound/Screen.tsx", "@/proxy/x").is_empty(),
        "그런 이름의 폴더는 이 규칙이 아니다"
    );
}
