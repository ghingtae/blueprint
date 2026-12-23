// node launcher/smoke.mjs <bcode 경로>. 배포할 실행 파일을 이 장비에서 실행해 본다. Claude Code 의 훅처럼 셸 없이, 확장자 없는 경로로 부른다.
import { spawnSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const bcode = resolve(process.argv[2]);
// 비어 있는 PATH. 실행 파일을 고르는 데 PATH 를 쓰지 않아야 한다.
const env = { ...process.env, PATH: mkdtempSync(join(tmpdir(), "no-path-")) };
delete env.Path;

function run(args, input = "") {
  const r = spawnSync(bcode, args, { input, env, encoding: "utf8" });
  if (r.error) throw r.error;
  return r;
}

function expect(name, ok, r) {
  console.log(`${ok ? "통과" : "실패"}: ${name}`);
  if (ok) return;
  console.log(r);
  process.exitCode = 1;
}

const event = (tool, input) => JSON.stringify({ hook_event_name: "PreToolUse", tool_name: tool, cwd: process.cwd(), tool_input: input });

const version = run(["version", "--json"]);
expect(`버전을 말한다 ${version.stdout.trim()}`, version.status === 0 && JSON.parse(version.stdout).commit?.length === 40, version);
const secret = run(["hook", "guard"], event("Read", { file_path: ".env" }));
expect("비밀 파일을 막고 종료 코드 2 를 넘긴다", secret.status === 2 && secret.stderr.includes("[A10]"), secret);
const locked = run(["hook", "guard"], event("Edit", { file_path: "archcheck.toml" }));
expect("설정 파일은 사람에게 묻는다", locked.status === 0 && locked.stdout.includes('"ask"'), locked);
const checked = run(["check"]);
expect("이 레포의 구조 검사가 통과한다", checked.status === 0, checked);
