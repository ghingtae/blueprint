//! 새 버전 알림의 application. 유스케이스와 포트. domain 만 쓴다.
//!
//! 세션을 기다리게 하지 않으려고 둘로 나눈다. [`Updates::notice`] 는 저장해 둔 답만 읽고, [`Updates::refresh`] 가 하루에 한 번 답을 새로 받는다.
//! 버전을 알아내지 못하면 아무 말도 하지 않는다. 세션을 막지 않는 것이 알리는 것보다 먼저다.

pub mod port;

use std::time::SystemTime;

use update_domain::{Repository, Update, Version, due, newest};

use crate::port::{PluginPort, PublishedPort, RecordError, RecordPort};

/// 포트를 꽂은 유스케이스.
pub struct Updates<'p> {
    pub plugin: &'p dyn PluginPort,
    pub record: &'p dyn RecordPort,
    pub published: &'p dyn PublishedPort,
}

impl Updates<'_> {
    /// 저장해 둔 답이 설치된 것보다 새것이면 돌려준다. 네트워크를 쓰지 않는다.
    pub fn notice(&self) -> Option<Update> {
        let (current, repository) = self.installed()?;
        let current = Version::parse(&current?)?;
        // 읽지 못한 것은 받아 둔 답이 없는 것처럼 알리지 않는다.
        let names = self.record.names(&repository).ok()?;
        Update::between(current, newest(names.iter().map(String::as_str))?)
    }

    /// 물은 지 하루가 지났으면 다시 묻는다. 묻기 전에 적어, 실패해도 하루에 한 번만 묻는다.
    /// 받은 버전마다 따로 남긴다. 덮어쓰거나 지우지 않아 여러 세션이 함께 돌아도 답을 잃지 않는다.
    pub fn refresh(&self, now: SystemTime) -> Result<(), RecordError> {
        let Some((_, repository)) = self.installed() else {
            return Ok(());
        };
        // 물은 때를 읽지 못하면 물은 적이 없는 것으로 본다.
        if !due(self.record.asked_at(&repository).ok(), now) {
            return Ok(());
        }
        self.record.mark_asked(&repository)?;
        // 오프라인과 깨진 답은 알릴 일이 아니다. 내일 다시 묻는다.
        let Ok(Some(found)) = self.published.version(&repository) else {
            return Ok(());
        };
        match Version::parse(&found) {
            Some(version) => self.record.add(&repository, &version),
            None => Ok(()),
        }
    }

    /// 설치된 플러그인의 버전 글과 레포. 자기가 무엇인지 모르면 `None` 이다.
    fn installed(&self) -> Option<(Option<String>, Repository)> {
        let manifest = self.plugin.manifest().ok()?;
        let repository = Repository::parse(manifest.repository.as_deref()?)?;
        Some((manifest.version, repository))
    }
}
