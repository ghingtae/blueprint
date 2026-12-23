//! 코드에서 문서를 만들고, 커밋된 문서가 코드와 같은지 보는 유스케이스와 포트.

pub mod port;

use core_platform::{DiskFile, FsError, RawPath};
use core_types::Segments;
use docs_domain::{API_FILES, DomainPage, RootSources, SpecError, api_pages, domain_problems, is_generated, structure_page};

use crate::port::{Layout, LayoutPort, RepoPort, Root, SpecPort};

const SPEC_FILE: &str = "openapi.json";

#[derive(Debug, thiserror::Error)]
pub enum DocsError {
    #[error("{0}")]
    Config(String),
    #[error("{0} 이 UTF-8 이 아니다")]
    NotUtf8(String),
    /// 어느 명세이고 무엇이 틀렸는가.
    #[error("{0}: {1}")]
    Spec(&'static str, SpecProblem),
    #[error("{0}: 이름을 {SPEC_FILE} 으로 적는다")]
    SpecName(String),
    #[error("{} 은 사람이 쓴 문서라 덮어쓰지 않았다. 이름을 바꾸거나 옮긴 뒤 다시 한다. 아무것도 만들지 않았다", .0.join(", "))]
    Taken(Vec<String>),
    /// 파일이나 git 을 다루다가 실패했다.
    #[error("{0}")]
    Repo(String),
}

#[derive(Debug, thiserror::Error)]
pub enum SpecProblem {
    #[error("{0} 이 UTF-8 이 아니다")]
    NotUtf8(String),
    /// JSONDecodeError 는 Python 판이 같은 자리에 적는 이름이다.
    #[error("명세를 읽을 수 없다(JSONDecodeError: {0})")]
    Syntax(String),
    #[error("{0}")]
    Content(SpecError),
}

/// `write` 가 한 일. 도중에 실패해도 그때까지 한 일이 남고, 이유는 `problems` 에 있다.
#[derive(Debug, Default)]
pub struct Written {
    pub made: Vec<String>,
    pub removed: Vec<String>,
    /// 커밋에 들어가지 않아 문서에 넣지 않은 소스. 소스 루트 기준이다.
    pub left_out: Vec<String>,
    pub problems: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Checked {
    /// bcode 가 만든 문서가 없다. 이 기능을 켜지 않은 레포다.
    Off,
    Same,
    Different(Vec<String>),
}

/// 포트를 꽂은 유스케이스. `config_file` 은 [`find_config`] 가 찾은 것이다.
pub struct Docs<'p> {
    pub repo: &'p dyn RepoPort,
    pub spec: &'p dyn SpecPort,
    pub layout: &'p dyn LayoutPort,
}

pub fn find_config(cwd: &RawPath) -> Result<Option<DiskFile>, FsError> {
    cwd.on_disk()?.find_config_upward()
}

/// 만든 문서와, 도메인 문서를 볼 때 다시 쓰는 것.
struct Built {
    layout: Layout,
    sources: Vec<RootSources>,
    pages: Vec<(String, String)>,
}

impl Built {
    fn has(&self, path: &str) -> bool {
        self.pages.iter().any(|(made, _)| made == path)
    }
}

impl Docs<'_> {
    /// 문서를 다시 만든다. 사람이 쓴 문서가 같은 자리에 하나라도 있으면 아무것도 만들지 않는다.
    pub fn write(&self, config_file: &DiskFile) -> Result<Written, DocsError> {
        let docs = self.repo.docs_folder().map_err(DocsError::Repo)?;
        let built = self.build(&docs, config_file)?;
        let mut taken = Vec::new();
        for (path, _) in &built.pages {
            if self.repo.exists(path).map_err(DocsError::Repo)? && !self.is_ours(path)? {
                taken.push(path.clone());
            }
        }
        if !taken.is_empty() {
            return Err(DocsError::Taken(taken));
        }
        let mut written = Written::default();
        if let Err(e) = self.carry_out(&docs, &built, &mut written) {
            written.problems.push(e.to_string());
        }
        Ok(written)
    }

    fn carry_out(&self, docs: &str, built: &Built, written: &mut Written) -> Result<(), DocsError> {
        for (path, text) in &built.pages {
            self.repo.write(path, text).map_err(DocsError::Repo)?;
            written.made.push(path.clone());
        }
        for path in self.generated_api(docs)? {
            if !built.has(&path) {
                self.repo.remove(&path).map_err(DocsError::Repo)?;
                written.removed.push(path);
            }
        }
        for root in &built.layout.roots {
            let names = self.repo.left_out(&root.dir).map_err(DocsError::Repo)?;
            written.left_out.extend(sources_among(root, &names).iter().map(Segments::joined));
        }
        written.problems = self.domain_problems(docs, built)?;
        Ok(())
    }

    /// 다시 만든 것과 커밋된 것을 견준다.
    pub fn check(&self, config_file: &DiskFile) -> Result<Checked, DocsError> {
        let docs = self.repo.docs_folder().map_err(DocsError::Repo)?;
        if !self.is_ours(&structure_file(&docs))? && self.generated_api(&docs)?.is_empty() {
            return Ok(Checked::Off);
        }
        let built = self.build(&docs, config_file)?;
        let mut problems = Vec::new();
        for (path, text) in &built.pages {
            if self.text(path)?.as_ref() != Some(text) {
                problems.push(format!("{path} 이 코드와 다르다"));
            }
        }
        let orphans = self.generated_api(&docs)?.into_iter().filter(|path| !built.has(path));
        problems.extend(orphans.map(|path| format!("{path} 을 만든 {SPEC_FILE} 이 없다")));
        if !problems.is_empty() {
            problems.push("바꾼 것을 git add 하고, docs 스킬의 write 명령으로 다시 만들어, 만든 문서도 git add 한다".to_owned());
        }
        problems.extend(self.domain_problems(&docs, &built)?);
        Ok(if problems.is_empty() {
            Checked::Same
        } else {
            Checked::Different(problems)
        })
    }

    fn build(&self, docs: &str, config_file: &DiskFile) -> Result<Built, DocsError> {
        let layout = self.layout.load(config_file).map_err(DocsError::Config)?;
        let mut sources = Vec::new();
        for root in &layout.roots {
            let names = self.repo.committed(&root.dir).map_err(DocsError::Repo)?;
            sources.push(RootSources {
                declared: root.declared.clone(),
                lang: root.lang,
                files: sources_among(root, &names),
            });
        }
        let mut pages = vec![(structure_file(docs), structure_page(&layout.contexts, &sources))];
        for path in self.documents(docs, "api")? {
            let (folder, name) = split(&path);
            if name == SPEC_FILE {
                let text = self.text(&path).map_err(|e| match e {
                    DocsError::NotUtf8(path) => DocsError::Spec(SPEC_FILE, SpecProblem::NotUtf8(path)),
                    other => other,
                })?;
                let texts = self.api_pages(&text.unwrap_or_default());
                let texts = texts.map_err(|e| DocsError::Spec(SPEC_FILE, e))?;
                pages.extend(API_FILES.iter().zip(texts).map(|(name, text)| (format!("{folder}/{name}"), text)));
            } else if name.to_lowercase() == SPEC_FILE {
                return Err(DocsError::SpecName(name.to_owned()));
            }
        }
        Ok(Built { layout, sources, pages })
    }

    fn api_pages(&self, text: &str) -> Result<[String; 3], SpecProblem> {
        let spec = self.spec.parse(text.strip_prefix('\u{feff}').unwrap_or(text));
        api_pages(&spec.map_err(SpecProblem::Syntax)?, &|c| self.spec.is_word(c)).map_err(SpecProblem::Content)
    }

    fn generated_api(&self, docs: &str) -> Result<Vec<String>, DocsError> {
        let mut out = Vec::new();
        for path in self.documents(docs, "api")? {
            if API_FILES.contains(&split(&path).1) && self.is_ours(&path)? {
                out.push(path);
            }
        }
        Ok(out)
    }

    fn domain_problems(&self, docs: &str, built: &Built) -> Result<Vec<String>, DocsError> {
        let mut pages: Vec<DomainPage> = Vec::new();
        for path in self.documents(docs, "domains")? {
            let (folder, name) = split(&path);
            let Some(name) = name
                .strip_suffix(".md")
                .filter(|name| !name.is_empty() && split(folder).1 == "domains")
            else {
                continue;
            };
            let text = self.text(&path)?.unwrap_or_default();
            match pages.iter_mut().find(|page| page.name == name) {
                Some(page) => page.text = text,
                None => pages.push(DomainPage {
                    name: name.to_owned(),
                    text,
                }),
            }
        }
        let committed = self.repo.committed(&built.layout.dir).map_err(DocsError::Repo)?;
        Ok(domain_problems(docs, &built.layout.contexts, &built.sources, &pages, &committed))
    }

    fn documents(&self, docs: &str, folder: &str) -> Result<Vec<String>, DocsError> {
        self.repo.documents(&format!("{docs}/{folder}")).map_err(DocsError::Repo)
    }

    fn text(&self, path: &str) -> Result<Option<String>, DocsError> {
        let Some(bytes) = self.repo.read(path).map_err(DocsError::Repo)? else {
            return Ok(None);
        };
        let text = String::from_utf8(bytes).map_err(|_| DocsError::NotUtf8(path.to_owned()))?;
        Ok(Some(text.replace("\r\n", "\n")))
    }

    /// UTF-8 이 아닌 파일은 사람이 쓴 것이다. 표시로 시작하면 만든 뒤에 깨진 것이라 여전히 bcode 의 것이다.
    fn is_ours(&self, path: &str) -> Result<bool, DocsError> {
        let bytes = self.repo.read(path).map_err(DocsError::Repo)?.unwrap_or_default();
        Ok(is_generated(&String::from_utf8_lossy(&bytes).replace("\r\n", "\n")))
    }
}

fn structure_file(docs: &str) -> String {
    format!("{docs}/structure.md")
}

/// 폴더와 이름.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn sources_among(root: &Root, names: &[String]) -> Vec<Segments> {
    let files = names.iter().map(|name| name.split('/').collect::<Segments>());
    files.filter(|file| (root.is_source)(file)).collect()
}
