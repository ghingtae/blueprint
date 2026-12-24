//! tests/fixtures 의 계약. Python 판과 같은 expect.toml 을 읽어 구조 검사의 결과가 정확히 그 집합인지 본다.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use core_platform::RawPath;
use core_types::RuleId;
use structure_application::{CheckError, CheckRequest, Report};
use structure_infrastructure::Structure;

type Check = Result<(), Box<dyn Error>>;
type Found = BTreeSet<(String, String, u32)>;

/// 지금 있는 fixture 수. 폴더를 읽지 못해 조용히 줄어든 채 통과하지 않게 하한으로 둔다.
const FIXTURE_COUNT: usize = 25;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures")
}

fn check(dir: &Path) -> Result<Result<Report, CheckError>, String> {
    let structure = Structure::new()?;
    let request = CheckRequest {
        cwd: RawPath::new(dir),
        config: None,
        files: Vec::new(),
        langs: Vec::new(),
    };
    Ok(structure.checker().check(&request))
}

fn found(report: &Report) -> Found {
    let rows = report
        .violations
        .iter()
        .map(|v| (v.rule.to_string(), v.file.to_string(), v.line_number()));
    rows.collect()
}

/// fixture 의 이름, 폴더, expect.toml.
type Expectation = (String, PathBuf, toml::Table);

fn expectations() -> Result<Vec<Expectation>, Box<dyn Error>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(fixtures_dir())? {
        let dir = entry?.path();
        let expect = dir.join("expect.toml");
        if expect.is_file() {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            all.push((name, dir, fs::read_to_string(expect)?.parse()?));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(all)
}

#[test]
fn each_fixture_reports_exactly_the_expected_violations() -> Check {
    let fixtures = expectations()?;
    assert!(fixtures.len() >= FIXTURE_COUNT, "fixture 가 {}개뿐이다", fixtures.len());
    let mut wrong = Vec::new();
    for (name, dir, expect) in &fixtures {
        let result = check(dir)?;
        if let Some(rule) = expect.get("config_error").and_then(toml::Value::as_str) {
            let message = expect.get("message").and_then(toml::Value::as_str).ok_or("message 가 없다")?;
            assert_eq!("A11", rule, "{name}");
            match result {
                Err(CheckError::Config(e)) if e.to_string().contains(message) => {}
                other => wrong.push(format!("{name}: 설정 오류 '{message}' 를 기대했다. 결과: {other:?}")),
            }
            continue;
        }
        let rows = expect
            .get("violations")
            .and_then(toml::Value::as_array)
            .ok_or("violations 가 없다")?;
        let mut want = Found::new();
        for row in rows {
            let cell = |i: usize| row.get(i).ok_or("위반 행은 [규칙, 파일, 줄] 이다");
            let line = u32::try_from(cell(2)?.as_integer().ok_or("줄은 정수다")?)?;
            want.insert((
                cell(0)?.as_str().unwrap_or_default().to_owned(),
                cell(1)?.as_str().unwrap_or_default().to_owned(),
                line,
            ));
        }
        match result {
            Ok(report) if found(&report) == want && report.gaps.is_empty() => {}
            Ok(report) => {
                let got = found(&report);
                let missing: Vec<_> = want.difference(&got).collect();
                let extra: Vec<_> = got.difference(&want).collect();
                wrong.push(format!(
                    "{name}: 빠진 것 {missing:?}, 더 나온 것 {extra:?}, 검사하지 못한 것 {:?}",
                    report.gaps
                ));
            }
            Err(e) => wrong.push(format!("{name}: {e}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// 검사기가 강제하는 규칙마다 그 규칙이 막는 실제 사례가 fixture 에 있어야 한다.
#[test]
fn every_checker_rule_has_a_fixture() -> Check {
    let mut covered = BTreeSet::new();
    for (_, _, expect) in expectations()? {
        covered.extend(expect.get("config_error").and_then(toml::Value::as_str).map(str::to_owned));
        let rows = expect
            .get("violations")
            .and_then(toml::Value::as_array)
            .cloned()
            .unwrap_or_default();
        covered.extend(rows.iter().filter_map(|row| row.get(0)?.as_str().map(str::to_owned)));
    }
    let known: BTreeSet<String> = RuleId::ALL.iter().map(ToString::to_string).collect();
    assert!(
        covered.is_subset(&known),
        "fixture 가 없는 규칙 번호를 쓴다: {:?}",
        covered.difference(&known)
    );
    let enforced = RuleId::ALL
        .iter()
        .filter(|rule| rule.text().enforced_by.contains("archcheck"))
        .map(ToString::to_string);
    let uncovered: Vec<String> = enforced.filter(|rule| !covered.contains(rule)).collect();
    assert!(uncovered.is_empty(), "{uncovered:?}");
    Ok(())
}

fn ignores_case(dir: &Path, lower: &str) -> std::io::Result<bool> {
    dir.join(lower.to_uppercase()).try_exists()
}

#[test]
fn a_volume_that_ignores_case_still_catches_nested_roots() -> Check {
    let holder = tempfile::tempdir()?;
    let tmp = holder.path().to_path_buf();
    fs::create_dir_all(tmp.join("crates/core"))?;
    if !ignores_case(&tmp, "crates")? {
        return Ok(());
    }
    fs::write(
        tmp.join("archcheck.toml"),
        "contexts = [\"ordering\"]\n[[root]]\npath = \"crates\"\nlang = \"rust\"\n[[root]]\npath = \"Crates/core\"\nlang = \"rust\"\n",
    )?;
    assert!(matches!(check(&tmp)?, Err(CheckError::Config(e)) if e.to_string().contains("겹친다")));
    Ok(())
}

#[test]
fn a_volume_that_ignores_case_reads_path_dependencies_by_their_real_names() -> Check {
    let holder = tempfile::tempdir()?;
    let tmp = holder.path().to_path_buf();
    let root = tmp.join("contexts");
    for krate in ["core/platform", "core/node_modules/reqwest", "ordering/domain"] {
        fs::create_dir_all(root.join(krate).join("src"))?;
        fs::write(root.join(krate).join("src/lib.rs"), "")?;
        let name = krate.rsplit('/').next().unwrap_or_default();
        fs::write(root.join(krate).join("Cargo.toml"), format!("[package]\nname = \"{name}\"\n"))?;
    }
    if !ignores_case(&tmp, "contexts")? {
        return Ok(());
    }
    fs::write(
        root.join("ordering/domain/Cargo.toml"),
        "[package]\nname = \"ordering-domain\"\n\n[dependencies]\na = { path = \"../../../Contexts/core/platform\" }\nb = { package = \"reqwest\", path = \"../../core/NODE_MODULES/reqwest\" }\nc = { path = \"../../core/Platform\" }\n",
    )?;
    fs::write(
        tmp.join("archcheck.toml"),
        "contexts = [\"ordering\"]\n[[root]]\npath = \"contexts\"\nlang = \"rust\"\n",
    )?;
    let report = check(&tmp)?.map_err(|e| e.to_string())?;
    let got: BTreeSet<(String, u32)> = report
        .violations
        .iter()
        .filter(|v| v.file.as_str().ends_with("ordering/domain/Cargo.toml"))
        .map(|v| (v.rule.to_string(), v.line_number()))
        .collect();
    let want: BTreeSet<(String, u32)> = [("A03", 5), ("A08", 6), ("A03", 7)]
        .into_iter()
        .map(|(r, l)| (r.to_owned(), l))
        .collect();
    assert_eq!(want, got);
    Ok(())
}
