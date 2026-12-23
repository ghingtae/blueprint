//! 새 버전 알림의 adapter/outbound. plugin.json, 기록 폴더, 시스템의 curl 을 다룬다.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value};
use update_application::port::{Manifest, PluginPort, PublishedPort, RecordError, RecordPort};
use update_domain::{Repository, Version};

/// curl 하나를 기다리는 한도. curl 자신의 `--max-time` 이 먹지 않아도 훅이 끝난다.
pub const CURL_TIMEOUT: Duration = Duration::from_secs(15);

/// 설치된 플러그인의 폴더.
pub struct DiskPlugin {
    pub root: PathBuf,
}

impl PluginPort for DiskPlugin {
    fn manifest(&self) -> io::Result<Manifest> {
        let bytes = fs::read(self.root.join(".claude-plugin").join("plugin.json"))?;
        let object = object_of(&bytes);
        Ok(Manifest {
            version: text_of(&object, "version"),
            repository: text_of(&object, "repository"),
        })
    }
}

/// JSON 객체가 아닌 글은 빈 객체로 본다. 받은 것과 읽은 것 어느 쪽이 깨져도 할 말이 없을 뿐이다.
fn object_of(bytes: &[u8]) -> Map<String, Value> {
    match serde_json::from_str(&String::from_utf8_lossy(bytes)) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

fn text_of(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// `<CLAUDE_PLUGIN_DATA>/versions/<owner>@<name>/`. 물은 때는 `asked` 의 수정 시각이고, 받은 버전마다 그 이름의 빈 파일을 둔다.
pub struct DiskRecord {
    data: PathBuf,
}

impl DiskRecord {
    pub fn new(data: &Path) -> Self {
        // Python 의 pathlib 처럼 겹친 구분자와 `.` 조각을 지운다. 오류 글에 경로가 그대로 나온다.
        let tidy: PathBuf = data.components().filter(|part| *part != Component::CurDir).collect();
        Self { data: tidy }
    }

    fn folder(&self, repository: &Repository) -> PathBuf {
        self.data
            .join("versions")
            .join(format!("{}@{}", repository.owner(), repository.name()))
    }
}

impl RecordPort for DiskRecord {
    fn asked_at(&self, repository: &Repository) -> io::Result<SystemTime> {
        fs::metadata(self.folder(repository).join("asked"))?.modified()
    }

    fn mark_asked(&self, repository: &Repository) -> Result<(), RecordError> {
        let folder = self.folder(repository);
        make_dirs(&folder)?;
        let asked = folder.join("asked");
        fs::write(&asked, "").map_err(|source| RecordError { path: asked, source })
    }

    fn names(&self, repository: &Repository) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.folder(repository))? {
            // UTF-8 이 아닌 이름은 버전 꼴일 수 없다.
            if let Ok(name) = entry?.file_name().into_string() {
                names.push(name);
            }
        }
        Ok(names)
    }

    fn add(&self, repository: &Repository, version: &Version) -> Result<(), RecordError> {
        let path = self.folder(repository).join(version.text());
        if path.exists() {
            return Ok(());
        }
        match fs::OpenOptions::new().write(true).create(true).truncate(false).open(&path) {
            Ok(_) => Ok(()),
            Err(source) => Err(RecordError { path, source }),
        }
    }
}

/// Python 의 `mkdir(parents=True, exist_ok=True)`. 실패하면 Python 이 말하던 것과 같은 조각을 알린다.
fn make_dirs(path: &Path) -> Result<(), RecordError> {
    let failed = |source| RecordError {
        path: path.to_path_buf(),
        source,
    };
    let made = match fs::create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => match path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            Some(parent) => {
                make_dirs(parent)?;
                fs::create_dir(path)
            }
            None => Err(e),
        },
        made => made,
    };
    match made {
        Err(_) if path.is_dir() => Ok(()),
        made => made.map_err(failed),
    }
}

/// Windows 는 이름만 주면 작업 폴더의 curl.exe 를 먼저 찾는다. 받은 레포에 든 파일을 실행하지 않게 시스템의 것을 적는다.
pub fn curl_program(windows: bool, system_root: Option<OsString>) -> PathBuf {
    if !windows {
        return PathBuf::from("curl");
    }
    let root = system_root.unwrap_or_else(|| OsString::from(r"C:\Windows"));
    PathBuf::from(root).join("System32").join("curl.exe")
}

/// GitHub 의 공개 파일 하나를 받는다. 보내는 정보는 없다.
pub struct CurlPublished {
    pub program: PathBuf,
    pub timeout: Duration,
}

impl PublishedPort for CurlPublished {
    fn version(&self, repository: &Repository) -> io::Result<Option<String>> {
        let url = format!(
            "https://raw.githubusercontent.com/{}/{}/stable/.claude-plugin/plugin.json",
            repository.owner(),
            repository.name()
        );
        let mut command = Command::new(&self.program);
        // -q 는 맨 앞에 있어야 사용자의 curl 설정을 읽지 않는다.
        command.args([
            "-q",
            "-fsS",
            "--proto",
            "=https",
            "--max-time",
            "10",
            "--max-filesize",
            "65536",
            &url,
        ]);
        let answer = output_within(command, self.timeout)?;
        Ok(text_of(&object_of(&answer), "version"))
    }
}

/// 성공한 실행의 stdout. 시간이 다 되면 죽이고 오류를 돌려준다.
fn output_within(mut command: Command, timeout: Duration) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let result = finished(&mut child, deadline);
    if result.is_err() {
        // 이미 끝난 프로세스를 죽이지 못한 것은 문제가 아니다. 거두어 좀비를 남기지 않는다.
        drop(child.kill());
        drop(child.wait());
    }
    result
}

fn finished(child: &mut Child, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut pipe = child.stdout.take().ok_or_else(|| io::Error::other("stdout 을 열지 못했다"))?;
    let (send, received) = mpsc::channel();
    // 손자 프로세스가 pipe 를 쥐고 있으면 읽기가 끝나지 않는다. 그래서 기다리지 않고 두는 thread 에서 읽는다.
    thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let read = pipe.read_to_end(&mut bytes).map(|_| bytes);
        // 받는 쪽이 시간이 다 돼 떠났으면 버릴 결과다.
        drop(send.send(read));
    })?;
    let late = || io::Error::from(io::ErrorKind::TimedOut);
    let bytes = received
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| late())??;
    loop {
        if let Some(status) = child.try_wait()? {
            return match status.success() {
                true => Ok(bytes),
                false => Err(io::Error::other(format!("curl: {status}"))),
            };
        }
        if Instant::now() >= deadline {
            return Err(late());
        }
        thread::sleep(Duration::from_millis(10));
    }
}
