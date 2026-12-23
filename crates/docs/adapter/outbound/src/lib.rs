//! docs 의 adapter/outbound. git 과 디스크에서 레포의 파일을 읽고, 문서를 쓰고, JSON 을 읽는다.

mod git;
mod json;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use core_platform::{DiskDir, Presence, RawPath};
use docs_application::port::{RepoPort, SpecPort};
use docs_domain::Json;
use regex::Regex;

use crate::git::Git;

/// 글자 하나가 글자나 숫자, `_` 인가. Python 의 `\w` 다. 결합 문자를 빼므로 `regex` 의 `\w` 와 `char::is_alphanumeric` 과 다르다.
const WORD: &str = r"\A[\p{L}\p{N}_]";

pub struct SpecReader {
    word: Regex,
}

impl SpecReader {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            word: Regex::new(WORD).map_err(|e| e.to_string())?,
        })
    }
}

impl SpecPort for SpecReader {
    fn parse(&self, text: &str) -> Result<Json, String> {
        json::parse(text)
    }

    fn is_word(&self, c: char) -> bool {
        self.word.is_match(c.encode_utf8(&mut [0; 4]))
    }
}

/// git 레포. 레포가 아니면 폴더에 있는 파일을 모두 커밋되는 것으로 본다.
pub struct GitRepo {
    top: DiskDir,
    git: Git,
}

impl GitRepo {
    /// `index` 는 만들고 있는 커밋의 인덱스다. 커밋 전 훅이 준다. 있으면 글도 폴더가 아니라 거기서 읽는다.
    pub fn new(top: DiskDir, index: Option<OsString>) -> Self {
        Self {
            top,
            git: Git::new(index.filter(|index| !index.is_empty())),
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.top.as_path().join(path)
    }
}

impl RepoPort for GitRepo {
    fn docs_folder(&self) -> Result<String, String> {
        let top = self.top.as_path();
        let entries = fs::read_dir(top).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        let mut found: Vec<String> = entries
            .map_err(|e| failed(top, "읽지", &e))?
            .iter()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.to_lowercase() == "docs" && top.join(name).is_dir())
            .collect();
        found.sort();
        Ok(found.into_iter().next().unwrap_or_else(|| "Docs".to_owned()))
    }

    fn committed(&self, folder: &DiskDir) -> Result<Vec<String>, String> {
        if !is_dir(folder)? {
            return Ok(Vec::new());
        }
        match self.git.committed(folder.as_path())? {
            Some(names) => Ok(names.into_iter().collect()),
            None => {
                let mut names = files_in(folder)?;
                names.sort();
                Ok(names)
            }
        }
    }

    fn left_out(&self, folder: &DiskDir) -> Result<Vec<String>, String> {
        if self.git.run(self.top.as_path(), &["rev-parse"])?.is_none() {
            return Ok(Vec::new());
        }
        let named = self.git.named(folder.as_path())?.unwrap_or_default();
        let committed = self.committed(folder)?;
        Ok(named.into_iter().filter(|name| committed.binary_search(name).is_err()).collect())
    }

    fn documents(&self, folder: &str) -> Result<Vec<String>, String> {
        let dir = RawPath::new(self.at(folder)).on_disk().map_err(|e| e.to_string())?;
        let names = if self.git.reads_an_index() {
            self.committed(&dir)?
        } else if is_dir(&dir)? {
            files_in(&dir)?
        } else {
            Vec::new()
        };
        Ok(names.into_iter().map(|name| format!("{folder}/{name}")).collect())
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        if self.git.reads_an_index() {
            return self.git.run(self.top.as_path(), &["show", &format!(":./{path}")]);
        }
        let file = self.at(path);
        match self.top.presence(path).map_err(|e| e.to_string())? {
            Presence::File => fs::read(&file).map(Some).map_err(|e| failed(&file, "읽지", &e)),
            Presence::Dir | Presence::Other | Presence::Absent => Ok(None),
        }
    }

    fn exists(&self, path: &str) -> Result<bool, String> {
        let presence = self.top.presence(path).map_err(|e| e.to_string())?;
        Ok(presence != Presence::Absent)
    }

    fn write(&self, path: &str, text: &str) -> Result<(), String> {
        let file = self.at(path);
        let folder = file.parent().map_or(Ok(()), fs::create_dir_all);
        folder.and_then(|()| fs::write(&file, text)).map_err(|e| failed(&file, "쓰지", &e))
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        let file = self.at(path);
        fs::remove_file(&file).map_err(|e| failed(&file, "지우지", &e))
    }
}

fn failed(path: &Path, what: &str, error: &io::Error) -> String {
    format!("{} 를 {what} 못했다: {error}", path.display())
}

fn is_dir(folder: &DiskDir) -> Result<bool, String> {
    Ok(folder.presence("").map_err(|e| e.to_string())? == Presence::Dir)
}

/// 폴더에 있는 파일. 폴더 기준 경로다. 읽지 못한 폴더가 있으면 목록이 모자라므로 실패다.
fn files_in(folder: &DiskDir) -> Result<Vec<String>, String> {
    let walk = folder.walk(&mut |_| true);
    if let Some(error) = walk.failed.first() {
        return Err(error.to_string());
    }
    Ok(walk
        .files
        .iter()
        .filter_map(|file| folder.segments_of(file))
        .map(|file| file.joined())
        .collect())
}
