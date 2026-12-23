//! 새 버전 알림의 domain. 버전의 꼴과 견주기, 어느 레포에 묻는가, 하루에 한 번이라는 규칙. 파일, 프로세스, 시계, 환경 변수를 모른다.

use std::time::{Duration, SystemTime};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// `1.2.3` 꼴의 버전. 조각마다 ASCII 숫자 1개에서 6개다. 이 꼴이 아닌 글은 값이 되지 못한다.
#[derive(Debug, Clone)]
pub struct Version {
    text: String,
    numbers: [u32; 3],
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut numbers = [0; 3];
        for number in &mut numbers {
            let part = parts.next()?;
            if !(1..=6).contains(&part.len()) || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *number = part.parse().ok()?;
        }
        parts.next().is_none().then(|| Self {
            text: text.to_owned(),
            numbers,
        })
    }

    /// 적힌 글 그대로다. `01.0.0` 은 `1.0.0` 과 크기가 같지만 글은 다르다.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_newer_than(&self, other: &Self) -> bool {
        self.numbers > other.numbers
    }
}

/// 받아 둔 이름 가운데 가장 큰 버전. 버전 꼴이 아닌 이름은 지나치고, 크기가 같으면 먼저 온 것이다.
pub fn newest<'n>(names: impl IntoIterator<Item = &'n str>) -> Option<Version> {
    names
        .into_iter()
        .filter_map(Version::parse)
        .reduce(|best, next| if next.is_newer_than(&best) { next } else { best })
}

/// GitHub 의 레포. 포크는 plugin.json 의 repository 를 자기 것으로 바꾸므로 자기 stable 을 본다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    owner: String,
    name: String,
}

impl Repository {
    /// `https://github.com/<owner>/<name>` 만 받는다.
    pub fn parse(url: &str) -> Option<Self> {
        let (owner, name) = url.strip_prefix("https://github.com/")?.split_once('/')?;
        let plain = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        (plain(owner) && plain(name)).then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// 알릴 것. `newer` 는 `current` 보다 크다.
#[derive(Debug)]
pub struct Update {
    current: Version,
    newer: Version,
}

impl Update {
    pub fn between(current: Version, found: Version) -> Option<Self> {
        found.is_newer_than(&current).then_some(Self { current, newer: found })
    }

    pub fn current(&self) -> &Version {
        &self.current
    }

    pub fn newer(&self) -> &Version {
        &self.newer
    }
}

/// 다시 물을 때인가. 마지막으로 물은 지 하루가 안 됐으면 묻지 않는다. 물은 때가 지금보다 뒤면 믿지 않고 묻는다.
pub fn due(asked: Option<SystemTime>, now: SystemTime) -> bool {
    asked
        .and_then(|asked| now.duration_since(asked).ok())
        .is_none_or(|since| since >= DAY)
}
