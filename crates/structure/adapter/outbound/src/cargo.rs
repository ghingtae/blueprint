//! Cargo.toml 읽기. 의존 표와 workspace 상속을 읽어 의존 목록으로 바꾼다. 내부 자리인지는 domain 이 정한다.

use core_platform::{DiskDir, DiskFile, Presence, ReadError, read_text};
use regex::Regex;
use structure_domain::RawImport;
use toml::{Table, Value};

use crate::text::splitlines;

const MANIFEST: &str = "Cargo.toml";

pub(crate) fn dependencies(manifest: &DiskFile, rust_roots: &[DiskDir]) -> Result<Vec<RawImport>, String> {
    let text = read_text(manifest).map_err(|e| e.to_string())?;
    let data = parse(&text)?;
    let crate_dir = manifest.parent();
    let (workspace_dir, workspace_deps) = workspace_of(&crate_dir, &data)?;

    let mut tables = dependency_tables(&data);
    if let Some(targets) = data.get("target").and_then(Value::as_table) {
        tables.extend(targets.values().filter_map(Value::as_table).flat_map(dependency_tables));
    }
    let lines = splitlines(&text);
    let mut found = Vec::new();
    for (table, dev) in tables {
        for (key, spec) in table {
            let own = spec.as_table();
            let inherits = own.and_then(|t| t.get("workspace")).and_then(Value::as_bool) == Some(true);
            let inherited = if inherits {
                workspace_deps.get(key).and_then(Value::as_table)
            } else {
                None
            };
            // 자기 crate 에 적은 값이 workspace 의 값을 덮는다.
            let field = |name: &str| own.and_then(|t| t.get(name)).or_else(|| inherited.and_then(|t| t.get(name)));
            let base = if inherits { &workspace_dir } else { &crate_dir };
            let path = match field("path").and_then(Value::as_str) {
                Some(path) => {
                    let dir = base.join_raw(path).on_disk().map_err(|e| e.to_string())?;
                    rust_roots.iter().find_map(|root| root.segments_of_dir(&dir))
                }
                None => None,
            };
            found.push(RawImport::Crate {
                line: line_of(&lines, key),
                package: field("package").and_then(Value::as_str).unwrap_or(key).to_owned(),
                path,
                dev,
                remote: field("git").is_some() || field("registry").is_some(),
            });
        }
    }
    Ok(found)
}

fn parse(text: &str) -> Result<Table, String> {
    text.parse().map_err(|e: toml::de::Error| e.message().to_owned())
}

/// 의존 표 셋과 그 표가 dev 의존인지. `_` 로 적은 옛 이름도 받는다.
fn dependency_tables(table: &Table) -> Vec<(&Table, bool)> {
    let named = |dashed: &str, underscored: &str| table.get(dashed).or_else(|| table.get(underscored)).and_then(Value::as_table);
    let found = [
        (table.get("dependencies").and_then(Value::as_table), false),
        (named("build-dependencies", "build_dependencies"), false),
        (named("dev-dependencies", "dev_dependencies"), true),
    ];
    found.into_iter().filter_map(|(table, dev)| Some((table?, dev))).collect()
}

/// 이 crate 가 속한 workspace 의 폴더와 `[workspace.dependencies]`. workspace 가 없으면 자기 폴더와 빈 표다.
/// 상위 Cargo.toml 을 읽지 못하거나 해석하지 못하면 실패다. cargo 도 그 상태에서는 빌드하지 못한다.
fn workspace_of(crate_dir: &DiskDir, manifest: &Table) -> Result<(DiskDir, Table), String> {
    let deps_of = |data: &Table| {
        data.get("workspace")
            .and_then(Value::as_table)
            .map(|w| w.get("dependencies").and_then(Value::as_table).cloned().unwrap_or_default())
    };
    if let Some(deps) = deps_of(manifest) {
        return Ok((crate_dir.clone(), deps));
    }
    let explicit = manifest
        .get("package")
        .and_then(Value::as_table)
        .and_then(|p| p.get("workspace"))
        .and_then(Value::as_str);
    let candidates = match explicit {
        Some(path) => vec![crate_dir.join_raw(path).on_disk().map_err(|e| e.to_string())?],
        None => std::iter::successors(crate_dir.parent(), DiskDir::parent).collect(),
    };
    for dir in candidates {
        if dir.presence(MANIFEST).map_err(|e| e.to_string())? != Presence::File {
            continue;
        }
        let file = dir.join_raw(MANIFEST).file_ends().map_err(|e| e.to_string())?.here;
        let text = text_of_confirmed(&file, read_text(&file))?;
        let data = parse(&text).map_err(|e| format!("상위 {} 를 해석하지 못했다: {e}", file.as_path().display()))?;
        if let Some(deps) = deps_of(&data) {
            return Ok((dir, deps));
        }
    }
    Ok((crate_dir.clone(), Table::new()))
}

/// 방금 있다고 확인한 상위 Cargo.toml 의 글. 그 사이에 사라진 것도 실패다.
/// 없는 것으로 넘기면 workspace 가 없다고 보고 상속한 path 의존을 조용히 버린다.
fn text_of_confirmed(file: &DiskFile, read: Result<String, ReadError>) -> Result<String, String> {
    read.map_err(|e| match e {
        ReadError::Absent => format!("{}: 있다고 확인한 뒤 읽는 사이에 사라졌다", file.as_path().display()),
        e => format!("{}: {e}", file.as_path().display()),
    })
}

/// 이 의존을 적은 줄. `name = ...`, `name.workspace = true`, `[dependencies.name]` 중 처음 나오는 줄이고 못 찾으면 0 이다.
fn line_of(lines: &[&str], key: &str) -> u32 {
    let key = regex::escape(key);
    let Ok(pattern) = Regex::new(&format!(r"^\s*({key}(\.workspace)?\s*=|\[.*dependencies\.{key}\])")) else {
        return 0;
    };
    let index = lines.iter().position(|line| pattern.is_match(line));
    index.and_then(|i| u32::try_from(i + 1).ok()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use core_platform::RawPath;

    use super::*;

    fn crate_at(dir: &std::path::Path, rel: &str, manifest: &str) -> DiskFile {
        fs::create_dir_all(dir.join(rel)).unwrap();
        fs::write(dir.join(rel).join(MANIFEST), manifest).unwrap();
        RawPath::new(dir.join(rel).join(MANIFEST)).file_ends().unwrap().here
    }

    fn summary(found: Vec<RawImport>) -> Vec<(u32, String, Option<String>, bool, bool)> {
        found
            .into_iter()
            .filter_map(|i| match i {
                RawImport::Crate {
                    line,
                    package,
                    path,
                    dev,
                    remote,
                } => Some((line, package, path.map(|p| p.joined()), dev, remote)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn dependencies_are_read_with_their_lines_and_workspace_inheritance() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join(MANIFEST),
            "[workspace]\nmembers = []\n[workspace.dependencies]\nshared = { path = \"crates/ordering/application\", package = \"ordering-application\" }\nserde = \"1\"\n",
        )
        .unwrap();
        let manifest = crate_at(
            tmp.path(),
            "crates/ordering/domain",
            "[package]\nname = \"ordering-domain\"\n\n[dependencies]\nshared.workspace = true\nserde = { workspace = true }\nlocal = { path = \"../adapter/outbound\" }\nremote = { git = \"https://example.invalid/x\" }\n\n[dev-dependencies]\nproptest = \"1\"\n\n[target.'cfg(unix)'.dependencies.libc]\nversion = \"0.2\"\n",
        );
        let root = RawPath::new(tmp.path().join("crates")).on_disk().unwrap();
        let got = summary(dependencies(&manifest, &[root]).unwrap());
        let row = |line, package: &str, path: Option<&str>, dev, remote| (line, package.to_owned(), path.map(str::to_owned), dev, remote);
        let mut want = vec![
            row(5, "ordering-application", Some("ordering/application"), false, false),
            row(6, "serde", None, false, false),
            row(7, "local", Some("ordering/adapter/outbound"), false, false),
            row(8, "remote", None, false, true),
            row(11, "proptest", None, true, false),
            row(13, "libc", None, false, false),
        ];
        let mut got_sorted = got;
        got_sorted.sort();
        want.sort();
        assert_eq!(want, got_sorted);
    }

    #[test]
    fn a_path_outside_every_root_has_no_segments() {
        let tmp = tempfile::tempdir().unwrap();
        let manifest = crate_at(
            tmp.path(),
            "crates/ordering/domain",
            "[package]\nname = \"x\"\n[dependencies]\nout = { path = \"../../../vendor/out\" }\n",
        );
        let root = RawPath::new(tmp.path().join("crates")).on_disk().unwrap();
        assert_eq!(
            vec![(4, "out".to_owned(), None, false, false)],
            summary(dependencies(&manifest, &[root]).unwrap())
        );
    }

    /// 3차 리뷰 12번. 있다고 확인한 상위 Cargo.toml 이 읽는 사이에 사라지면 workspace 가 없는 것으로 보고 상속한 path 의존을 버렸다.
    #[test]
    fn a_manifest_above_that_vanishes_between_the_check_and_the_read_is_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let manifest = crate_at(tmp.path(), "crates/ordering/domain", "[package]\nname = \"x\"\n");
        let vanished = text_of_confirmed(&manifest, Err(ReadError::Absent));
        assert!(vanished.is_err_and(|e| e.contains("사라졌다") && e.contains("Cargo.toml")));
        assert_eq!(Ok("a".to_owned()), text_of_confirmed(&manifest, Ok("a".to_owned())));
    }

    /// Python 판은 깨진 상위 Cargo.toml 을 건너뛰고 더 위를 찾았다. cargo 는 이 상태에서 빌드하지 못한다.
    #[test]
    fn a_broken_manifest_above_is_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(MANIFEST), "[workspace\n").unwrap();
        let manifest = crate_at(tmp.path(), "crates/ordering/domain", "[package]\nname = \"x\"\n");
        assert!(dependencies(&manifest, &[]).is_err_and(|e| e.contains("상위")));
        let broken = crate_at(tmp.path(), "crates/ordering/application", "[package\n");
        assert!(dependencies(&broken, &[]).is_err());
    }
}
