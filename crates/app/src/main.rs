//! 실행 파일 bcode. 명령(check, docs, hook, review-verdict, new-service, version)을 컨텍스트의 조립 결과에 잇고, scaffold 와 docs 의 포트를 structure 의 유스케이스에 잇는다. 업무 판단을 두지 않는다.

mod version;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use core_platform::{DiskDir, DiskFile};
use core_types::CONFIG_NAME;
use docs_application::port::{Layout, LayoutPort, Root};
use scaffold_application::port::{ConfigRulePort, StructureCheckPort, Transcript};
use structure_application::{is_source, load, validate_config_text};
use structure_infrastructure::{Structure, on_parser_stack};

/// 실행하지 못했다.
const FAILED: u8 = 1;
/// 명령을 알아듣지 못했다. 훅에서는 Claude Code 가 이 값을 "막는다"로 읽는다.
const BAD_USAGE: u8 = 2;

const USAGE: &str = "쓰는 법:
  bcode check [--config PATH] [--lang LANG]... [FILE...]
  bcode docs write|check
  bcode hook session-start|prompt|guard|post-edit|post-bash    (stdin 으로 훅 이벤트 JSON)
  bcode hook merge-gate                                  (PreToolUse. 물을 때만 JSON 을 쓴다)
  bcode hook update-notice|update-refresh
  bcode review-verdict FILE
  bcode new-service DIR --name ... --summary ... --lang ... --root ... --context ...
  bcode version [--json]";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let code = match command.as_deref().and_then(|c| c.to_str()) {
        Some("check") => structure_infrastructure::check_command(args.collect()),
        Some("docs") => docs(&args.collect::<Vec<_>>()),
        Some("hook") => hook(args.next()),
        Some("review-verdict") => guard_infrastructure::review_verdict_command(args.collect()),
        Some("new-service") => new_service(args.collect()),
        Some("version") => match version::shown(&args.collect::<Vec<_>>()) {
            // 쓰지 못한 실행을 성공이라고 하지 않는다.
            Some(text) => match writeln!(std::io::stdout(), "{text}") {
                Ok(()) => 0,
                Err(_) => FAILED,
            },
            None => usage(),
        },
        _ => usage(),
    };
    ExitCode::from(code)
}

/// stderr 에 알린다. `eprintln!` 은 쓰지 못하면 패닉하고 종료 코드가 101 이 된다. 훅의 종료 코드는 알리지 못해도 남아야 한다.
fn tell(message: std::fmt::Arguments<'_>) {
    drop(writeln!(std::io::stderr(), "{message}"));
}

fn usage() -> u8 {
    tell(format_args!("{USAGE}"));
    BAD_USAGE
}

fn hook(name: Option<OsString>) -> u8 {
    let Some(name) = name.as_deref().and_then(|n| n.to_str()) else {
        return usage();
    };
    // 새 버전 알림의 두 훅은 이벤트를 쓰지 않는다. Python 판처럼 stdin 을 읽지 않는다.
    match name {
        "merge-gate" => return guard_infrastructure::merge_gate_command(),
        "update-notice" => return update_infrastructure::notice_command(),
        "update-refresh" => return update_infrastructure::refresh_command(),
        _ => {}
    }
    let mut event = Vec::new();
    if let Err(e) = std::io::stdin().lock().read_to_end(&mut event) {
        tell(format_args!("bcode: 훅 이벤트를 stdin 에서 읽지 못했다: {e}"));
        // 메시지를 보낼 때의 훅이 2 로 끝나면 사용자의 메시지가 지워진다.
        return if name == "prompt" { FAILED } else { BAD_USAGE };
    }
    match name {
        "guard" => guard_infrastructure::hook_command(&event),
        other => structure_infrastructure::hook_command(other, event).unwrap_or_else(usage),
    }
}

/// 새 레포를 만든 뒤의 구조 검사가 구문을 해석하므로 큰 스택에서 돌린다.
fn new_service(args: Vec<OsString>) -> u8 {
    let run = move || -> Result<u8, String> {
        let structure = Structure::new()?;
        Ok(scaffold_infrastructure::new_service_command(
            args,
            &ConfigRules(&structure),
            &RepoCheck(&structure),
        ))
    };
    match on_parser_stack(run) {
        Ok(Ok(code)) => code,
        Ok(Err(e)) | Err(e) => {
            tell(format_args!("bcode: {e}"));
            FAILED
        }
    }
}

fn docs(args: &[OsString]) -> u8 {
    match Structure::new() {
        Ok(structure) => docs_infrastructure::docs_command(args, &SourceLayout(&structure)),
        Err(e) => {
            tell(format_args!("bcode: {e}"));
            FAILED
        }
    }
}

/// docs 의 "소스가 어디에 있는가"를 structure 의 설정 읽기와 소스 판정으로 답한다.
struct SourceLayout<'s>(&'s Structure);

impl LayoutPort for SourceLayout<'_> {
    fn load(&self, config_file: &DiskFile) -> Result<Layout, String> {
        let workspace = load(self.0.checker().config, config_file, &[]).map_err(|e| e.to_string())?;
        let contexts = workspace.declared.contexts;
        let roots = workspace.declared.roots.into_iter().zip(workspace.roots).map(|(declared, dir)| {
            let contexts = contexts.clone();
            Root {
                dir,
                declared: declared.path,
                lang: declared.lang.lang(),
                is_source: Box::new(move |file| is_source(&declared.lang, &contexts, file)),
            }
        });
        Ok(Layout {
            dir: workspace.config_dir,
            roots: roots.collect(),
            contexts,
        })
    }
}

/// scaffold 의 "만들 설정이 규칙에 맞는가"를 structure 의 설정 검증으로 답한다.
struct ConfigRules<'s>(&'s Structure);

impl ConfigRulePort for ConfigRules<'_> {
    fn validate(&self, config_text: &str, dir: &DiskDir) -> Result<(), String> {
        validate_config_text(self.0.checker().config, config_text, dir, CONFIG_NAME).map_err(|e| e.to_string())
    }
}

/// scaffold 의 "만든 레포가 검사를 통과하는가"를 `bcode check --config` 한 번으로 답한다.
struct RepoCheck<'s>(&'s Structure);

impl StructureCheckPort for RepoCheck<'_> {
    fn check(&self, config_file: &Path) -> Transcript {
        let mut transcript = Transcript::default();
        let args = vec![OsString::from("--config"), config_file.as_os_str().to_owned()];
        let checked = std::env::current_dir().and_then(|cwd| self.0.check(args, cwd, &mut transcript.stdout, &mut transcript.stderr));
        transcript.exit = checked.unwrap_or_else(|e| {
            transcript
                .stderr
                .extend(format!("bcode: 구조 검사를 돌리지 못했다: {e}\n").into_bytes());
            FAILED
        });
        transcript
    }
}
