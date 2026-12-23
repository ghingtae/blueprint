//! 새 서비스 레포 만들기의 adapter/outbound. 바깥을 부르는 쪽. 실행 파일에 든 템플릿을 채우고, 새 레포의 파일을 만든다.

mod files;

use std::path::{Path, PathBuf};

use scaffold_application::port::{CreateFailure, ServiceFilesPort, TemplatePort};
use scaffold_domain::{Existing, PlannedFile, Templates, template_folder_names, template_harness_ref};
use serde_json::Value;

/// 플러그인의 `templates/` 가 원본이다. 빌드할 때 실행 파일에 넣는다.
const WORKFLOW: &str = include_str!("../../../../../templates/arch.yml");
const SETTINGS: &str = include_str!("../../../../../templates/settings.json");
const GUIDE: &str = include_str!("../../../../../templates/CLAUDE.md");
const ORG_PLACEHOLDER: &str = "<조직>";

/// 실행 파일에 든 템플릿.
pub struct EmbeddedTemplates;

impl TemplatePort for EmbeddedTemplates {
    fn default_harness_ref(&self) -> Result<String, String> {
        template_harness_ref(WORKFLOW)
            .map(str::to_owned)
            .ok_or_else(|| "templates/arch.yml 에 harness_ref 가 없다".to_owned())
    }

    fn render(&self, org: &str, harness_ref: &str) -> Result<Templates, String> {
        let template_ref = self.default_harness_ref()?;
        Ok(Templates {
            workflow: WORKFLOW.replace(ORG_PLACEHOLDER, org).replace(&template_ref, harness_ref),
            settings: settings(org)?,
            folder_names: template_folder_names(GUIDE)
                .ok_or("templates/CLAUDE.md 에 ## 폴더 이름 절이 없다")?
                .to_owned(),
        })
    }
}

/// 마켓플레이스 항목의 저장소만 바꾼다. 플러그인은 `stable` 을 따라가고, 버전을 고정하는 것은 CI 뿐이다. 나머지는 템플릿 그대로이고 키 순서도 지킨다.
fn settings(org: &str) -> Result<String, String> {
    let mut data: Value = serde_json::from_str(SETTINGS).map_err(|e| format!("templates/settings.json: {e}"))?;
    let source = data
        .pointer_mut("/extraKnownMarketplaces/blueprint/source")
        .and_then(Value::as_object_mut)
        .ok_or("templates/settings.json 에 마켓플레이스 source 가 없다")?;
    source.insert("repo".to_owned(), Value::from(format!("{org}/tool-rust-blueprint-bcode")));
    let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    Ok(text + "\n")
}

/// 디스크의 파일.
pub struct DiskFiles;

impl ServiceFilesPort for DiskFiles {
    fn existing(&self, dir: &Path, file: &PlannedFile) -> Result<Existing, String> {
        files::existing(&files::path_of(dir, &file.path), &file.content)
    }

    fn create(&self, dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
        files::create(dir, planned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workflow_gets_the_org_and_the_version_everywhere() {
        let templates = EmbeddedTemplates.render("acme", "v1.2.3").expect("템플릿");
        assert!(
            templates
                .workflow
                .contains("uses: acme/tool-rust-blueprint-bcode/.github/workflows/arch.yml@v1.2.3")
        );
        assert!(templates.workflow.contains("harness_repo: acme/tool-rust-blueprint-bcode\n"));
        assert!(templates.workflow.contains("harness_ref: v1.2.3\n"));
        assert!(!templates.workflow.contains(ORG_PLACEHOLDER));
    }

    #[test]
    fn the_settings_keep_the_template_and_change_only_the_marketplace() {
        let default_ref = EmbeddedTemplates.default_harness_ref().expect("기본 버전");
        let same = EmbeddedTemplates.render("<조직>", &default_ref).expect("템플릿");
        assert_eq!(SETTINGS, same.settings, "값을 바꾸지 않으면 템플릿과 바이트까지 같아야 한다");
        let filled = EmbeddedTemplates.render("acme", "v1.2.3").expect("템플릿");
        let data: Value = serde_json::from_str(&filled.settings).expect("JSON");
        assert_eq!(
            Some("acme/tool-rust-blueprint-bcode"),
            data.pointer("/extraKnownMarketplaces/blueprint/source/repo")
                .and_then(Value::as_str)
        );
        assert_eq!(
            Some("stable"),
            data.pointer("/extraKnownMarketplaces/blueprint/source/ref").and_then(Value::as_str)
        );
        assert_eq!(
            Some(true),
            data.pointer("/extraKnownMarketplaces/blueprint/autoUpdate")
                .and_then(Value::as_bool)
        );
        assert_eq!(Some(true), data.pointer("/enabledPlugins/bcode@blueprint").and_then(Value::as_bool));
        assert_eq!(SETTINGS.lines().count(), filled.settings.lines().count());
    }
}
