#!/usr/bin/env python3
"""Python 판과 Rust 판(bcode)을 같은 입력으로 돌려 종료 코드, stdout, stderr 를 비교한다(설계 9절의 3층과 4층).

    cargo build -p bcode                    먼저 실행 파일을 만든다
    diff_cli.py                             fixture, 훅, new-service 시나리오를 전부 비교한다
    diff_cli.py REPO...                     4층. 주어진 레포에서 check 만 비교한다
    diff_cli.py --bin PATH                  비교할 실행 파일(기본: target/debug/bcode)
    diff_cli.py --expected FILE             승인된 차이 목록(기본: parity/expected_diffs.toml)
    diff_cli.py --min-scenarios N           비교한 시나리오가 N개보다 적으면 실패한다(기본 1)
    diff_cli.py --only TEXT                 이름에 TEXT 가 든 시나리오만 돌린다. 쓰이지 않은 예외는 보지 않는다
    diff_cli.py --suggest                   예외에 없는 차이를 expected_diffs.toml 에 붙일 수 있는 꼴로 찍는다
    diff_cli.py --unapproved                두 판을 돌리지 않고 expected_diffs.toml 의 미승인 예외만 센다. 하나라도 있으면 1 로 끝난다

시나리오 하나는 두 판을 같은 입력으로 한 번씩 돌린 것이다. stderr 는 기록으로 쪼갠다. 위반 하나(머리 줄부터 고치는 법 줄까지)가 기록 하나이고,
그 밖의 줄(맺음 줄, 안내 줄)도 줄마다 기록 하나다. 기록을 가리는 열쇠는 (규칙, 파일, 줄, 상세)이고 같은 열쇠는 개수까지 맞춘다.

정규화는 셋뿐이고 전부 여기 규칙으로 고정돼 있다. 파일마다 예외를 두지 않는다.
  1. 훅 시나리오는 기록의 순서를 보지 않는다. CLI 시나리오는 순서까지 본다.
  2. 다른 도구가 지은 문장이 붙는 꼬리(TAILS)는 앞부분의 한국어 문구까지만 비교한다. tomllib, ast 대신 toml, ruff 의 문장이,
     운영체제의 오류 문장 대신 Rust 의 문장이 붙는다. TypeScript, JavaScript 파일의 "구문을 해석하지 못했다"는 자르지 않는다. 두 판이 같은 스크립트로
     같은 컴파일러를 돌려 그 문장을 옮기므로 글자까지 같아야 한다. "일부 파일을 검사하지 못했다" 줄도 자르지 않는다. 이유와 사용자에게 알리라는 말이 그 뒤에 있다.
  3. new-service 시나리오는 판마다 다른 임시 폴더에 만들므로 출력 속의 그 폴더 경로를 <DIR> 로 바꾼다. 만든 파일은 내용까지,
     폴더와 링크는 있는지까지 비교한다. 여러 번 돌리는 시나리오는 실행마다의 종료 코드를 기록으로 남겨 비교한다.

이 밖의 차이는 expected_diffs.toml 의 [[diff]] 하나가 기록 하나와 정확히 맞아야 인정한다. 종료 코드나 stdout 이 다르면
그 시나리오의 [[exit]] 가 양쪽 값을 그대로 적어야 하고, 그 시나리오에 [[diff]] 가 있어야 한다.

[[diff]] 의 approved 는 둘 중 하나다. `false` 면 승인을 기다리는 예외이고, `{ on = 2026-12-28, by = "계정" }` 이면 승인 기록이다.
on 은 TOML 의 날짜 값이고 by 는 GitHub 계정 이름의 꼴이어야 한다. 글은 받지 않는다. 사정을 적는 글은 note 에 둔다.
여기서 보는 것은 형식뿐이다. by 에 적힌 계정이 승인할 자격이 있는지는 보지 않는다. 레포 안의 스크립트는 그것을 확인할 수 없다
(PR 은 이 스크립트도 워크플로도 고친다). 승인의 통제는 GitHub 의 브랜치 보호("Require review from Code Owners")와
`.github/CODEOWNERS` 이고, 그 파일의 해석은 GitHub 이 한다(설계 9.3절. 9차의 CODEOWNERS 흉내는 10차 리뷰에서 여섯 건을 낳아 지웠다).
미승인 예외로 설명되는 차이는 "예외 밖의 차이"는 아니지만 승인된 차이도 아니다. 따로 세어 알리고,
--unapproved 가 그 수로 실패한다. 미승인 예외를 통과로 바꾸는 옵션은 없다.
종료 코드: 0 예외 밖의 차이도 쓰이지 않은 예외도 없음(--unapproved 에서는 미승인 예외가 없음), 1 있음, 2 비교하지 못함.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unicodedata
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from datetime import date
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
FX = HARNESS / "tests" / "fixtures"
RULES = {r["id"]: r for r in tomllib.loads((HARNESS / "rules" / "rules.toml").read_text(encoding="utf-8"))["rule"]}

# 의도된 차이의 분류(설계 9.3절). 여기 없는 분류는 예외로 받지 않는다.
CLASSES = {
    "py-version-strict", "fs-error-not-absent", "cargo-ancestor-broken", "python-crash-to-a12", "py-version-range",
    "toml-newer", "depth-limit", "stdlib-table",
    "shell-comment", "shell-operator", "guard-case-fold", "guard-path-spelling", "git-names-exact",
}

# 꼬리에 다른 도구의 문장이 붙는 문구. 이 앞부분까지만 비교한다.
SCRIPT_SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs")
COMPILER_SAID = "구문을 해석하지 못했다: "
VIOLATION_TAILS = ("구문을 해석하지 못했다: ", "파일을 읽을 수 없다: ", "Cargo.toml 을 읽을 수 없다: ", "archcheck.toml 를 읽을 수 없다: ")
LINE_TAILS = (
    "new_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: ",
    "new_service: 이미 있는 파일을 읽지 못해 아무것도 만들지 않았다: ",
    "new_service: 설정이 규칙에 맞지 않는다: archcheck.toml 를 읽을 수 없다: ",
)

HOOK_SCRIPTS = {"guard": "guard.py", "post-edit": "post_edit.py", "post-bash": "post_bash.py", "session-start": "session_start.py"}
NEW_SERVICE_ARGS = ["--name", "demo", "--summary", "시험 서비스", "--lang", "typescript", "--root", "src", "--context", "ordering=주문", "--alias", "@/=", "--org", "acme"]


def stop(message: str) -> None:
    print(f"diff_cli: {message}", file=sys.stderr)
    sys.exit(2)


@dataclass(frozen=True)
class Record:
    rule: str  # 규칙 번호. 위반이 아닌 줄은 "line", 만든 파일은 "tree"
    file: str
    line: int
    detail: str

    def toml(self) -> str:
        return f"rule = {json.dumps(self.rule)}\nfile = {json.dumps(self.file, ensure_ascii=False)}\nline = {self.line}\ndetail = {json.dumps(self.detail, ensure_ascii=False)}"


@dataclass
class Result:
    code: int
    stdout: str
    records: list[Record]
    wording: dict[Record, set[str]]  # 위반의 규칙, 고치는 법 줄. 두 판이 글자까지 같아야 한다


@dataclass
class Scenario:
    name: str
    ordered: bool
    run: object  # (판 이름) -> Result
    results: dict[str, Result] = field(default_factory=dict)


# 비정상 종료한 node 의 stderr. 컴파일러가 스택을 다 써서 죽으면 넘친 자리가 node 를 띄운 argv 와 환경의 크기에 따라
# 달라진다. 두 판은 첫 base 가 달라(blueprint 폴더, 실행 파일 폴더) 같은 자리에서 넘친다는 보장이 없다. 그 글만 비교하지 않는다.
# 두 판은 그 글의 앞 300자를 줄바꿈을 " | " 로 접어 한 줄로 낸다. 그래서 뺄 곳은 위반 기록 밖의 줄 가운데 이 말로 시작하는 줄의
# 이 말 뒤, 그 줄 끝까지(훅이면 사용자에게 알리라는 말 앞까지)다. 줄바꿈을 넘지 않고, 그런 줄이 몇 개든 모두 뺀다.
NODE_SAID = re.compile(r"(?:archcheck|bcode): 일부 파일을 검사하지 못했다\. TypeScript import 를 읽지 못했다: ")
TELL_THE_USER = ". 이 사실을 사용자에게 알린다."


def without_node_dump(line: str) -> str:
    m = NODE_SAID.match(line)
    if not m:
        return line
    end = len(line) - len(TELL_THE_USER) if line.endswith(TELL_THE_USER) else len(line)
    return line[: m.end()] + "<node 의 stderr>" + line[end:]


def records_of(stderr: str) -> tuple[list[Record], dict[Record, set[str]]]:
    """위반 하나는 머리 줄부터 규칙, 고치는 법 줄까지다. 상세(모듈 이름 등)에 줄바꿈이 있으면 그 줄들도 상세다."""
    lines = stderr.split("\n")
    out: list[Record] = []
    wording: dict[Record, set[str]] = {}
    i = 0
    while i < len(lines):
        line = lines[i]
        m = re.match(r"^위반 \[(\w+)\] ", line)
        title = f"{RULES[m[1]]['title']}: " if m and m[1] in RULES else None
        rest = line[m.end():] if m else ""
        end = None
        if title and rest.startswith(title):
            end = next((j for j in range(i + 1, len(lines) - 1) if lines[j].startswith("  규칙: ") and lines[j + 1].startswith("  고치는 법: ")), None)
        if end is not None:
            where, _, detail = rest[len(title):].partition(" ")
            detail = "\n".join([detail, *lines[i + 1 : end]])
            at = re.fullmatch(r"(.*):(\d+)", where)
            file, number = (at[1], int(at[2])) if at else (where, 0)
            if m[1] in ("A11", "A12") and not (file.endswith(SCRIPT_SUFFIXES) and detail.startswith(COMPILER_SAID)):
                detail = next((p for p in VIOLATION_TAILS if detail.startswith(p)), detail)
            record = Record(m[1], file, number, detail)
            wording.setdefault(record, set()).add(lines[end] + "\n" + lines[end + 1])
            out.append(record)
            i = end + 2
            continue
        if line:
            out.append(Record("line", "", 0, next((p for p in LINE_TAILS if line.startswith(p)), without_node_dump(line))))
        i += 1
    return out, wording


def execute(cmd: list[str], cwd: Path, stdin: str | None = None, env: dict | None = None) -> tuple[int, str, str]:
    try:
        r = subprocess.run(cmd, cwd=cwd, input=stdin, env=env, capture_output=True, text=True, encoding="utf-8", errors="backslashreplace", timeout=300)
    except (OSError, subprocess.TimeoutExpired) as e:
        stop(f"실행하지 못했다: {' '.join(map(str, cmd))}: {e}")
    return r.returncode, r.stdout, r.stderr


def result(code: int, stdout: str, stderr: str) -> Result:
    records, wording = records_of(stderr)
    return Result(code, stdout, records, wording)


class Sides:
    """두 판의 명령. 같은 일을 하는 명령을 짝으로 돌려준다."""

    def __init__(self, bcode: Path):
        self.bcode = str(bcode)

    def check(self, side: str, args: list[str]) -> list[str]:
        return [sys.executable, str(HARNESS / "archcheck" / "archcheck.py"), *args] if side == "python" else [self.bcode, "check", *args]

    def hook(self, side: str, name: str) -> list[str]:
        return [sys.executable, str(HARNESS / "hooks" / HOOK_SCRIPTS[name])] if side == "python" else [self.bcode, "hook", name]

    def new_service(self, side: str, args: list[str]) -> list[str]:
        return [sys.executable, str(HARNESS / "scripts" / "new_service.py"), *args] if side == "python" else [self.bcode, "new-service", *args]


def check_scenario(sides: Sides, name: str, cwd: Path, args: list[str], env: dict | None = None) -> Scenario:
    return Scenario(name, True, lambda side: result(*execute(sides.check(side, args), cwd, env=env)))


def hook_scenario(sides: Sides, name: str, hook: str, event: dict, env: dict | None = None) -> Scenario:
    text = json.dumps(event, ensure_ascii=False)
    return Scenario(f"hook:{hook}:{name}", False, lambda side: result(*execute(sides.hook(side, hook), HARNESS, text, env)))


def tree_records(top: Path) -> list[Record]:
    """top 아래에 있는 것 전부. 파일은 내용의 해시, 링크는 가리키는 곳, 폴더는 있다는 사실. 읽지 못한 것이 있으면 비교하지 않는다."""
    found = []
    failed: list[str] = []
    for folder, dirs, names in os.walk(top, onerror=lambda e: failed.append(f"{e.filename}: {e.strerror}")):
        for n in dirs + names:
            p = Path(folder) / n
            try:
                detail = f"link:{os.readlink(p)}" if p.is_symlink() else "dir" if p.is_dir() else f"file:{hashlib.sha256(p.read_bytes()).hexdigest()}"
            except OSError as e:
                failed.append(f"{p}: {e.strerror}")
                continue
            found.append(Record("tree", p.relative_to(top).as_posix(), 0, detail))
    if failed:
        stop("만든 결과를 읽지 못해 비교하지 않았다: " + "; ".join(failed[:5]))
    return sorted(found, key=lambda r: r.file)


def new_service_scenario(sides: Sides, sandbox: Path, name: str, steps: list[list[str]], prepare=None) -> Scenario:
    """steps 를 차례로 돌린다. 판마다 새 폴더에 만들고, 출력 속의 그 경로를 <DIR> 로 바꿔 비교한다."""

    def run(side: str) -> Result:
        repo = sandbox / "new-service" / name / side / "repo"
        repo.mkdir(parents=True)
        if prepare:
            prepare(repo)
        code, out, err = 0, "", ""
        codes = []
        for args in steps:
            code, o, e = execute(sides.new_service(side, [str(repo), *args]), repo.parent)
            out, err = out + o, err + e
            codes.append(code)
        r = result(code, out.replace(str(repo), "<DIR>"), err.replace(str(repo), "<DIR>"))
        # 마지막 실행의 종료 코드는 Result.code 가 비교한다. 그 앞 실행의 것은 기록으로 남긴다.
        r.records += [Record("step", "", number, f"종료 코드 {c}") for number, c in enumerate(codes[:-1], 1)]
        r.records += tree_records(repo)
        return r

    return Scenario(f"new-service:{name}", True, run)


def fixture_scenarios(sides: Sides) -> list[Scenario]:
    if not FX.is_dir():
        stop(f"fixture 폴더가 없다: {FX}")
    out = []
    for fx in sorted(p for p in FX.iterdir() if p.is_dir()):
        out.append(check_scenario(sides, f"fixture:{fx.name}/check-all", fx, []))
        failed: list[str] = []
        files = [Path(folder) / n for folder, _, names in os.walk(fx, onerror=lambda e: failed.append(str(e))) for n in names]
        if failed:
            stop("읽지 못한 fixture 폴더가 있다: " + "; ".join(failed[:5]))
        for f in sorted(files):
            rel = f.relative_to(fx).as_posix()
            if rel != "expect.toml":
                out.append(check_scenario(sides, f"fixture:{fx.name}/check-file:{rel}", fx, [rel]))
    return out


def git(repo: Path, *args: str) -> None:
    subprocess.run(["git", "-C", str(repo), "-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false", *args], capture_output=True, check=True)


def copy(sandbox: Path, fixture: str, name: str) -> Path:
    dst = sandbox / name
    shutil.copytree(FX / fixture, dst, symlinks=True)
    return dst


def committed(sandbox: Path, name: str) -> Path:
    repo = copy(sandbox, "clean", name)
    git(repo, "init", "-q")
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", "init")
    return repo


def hook_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    """tests/test_hooks.py 의 시나리오와, 두 판이 일부러 다른 자리를 보이는 시나리오."""
    out: list[Scenario] = []

    def file_event(tool: str, path: Path | str, cwd: Path = FX) -> dict:
        return {"hook_event_name": "X", "tool_name": tool, "cwd": str(cwd), "tool_input": {"file_path": str(path)}}

    def add(hook: str, name: str, event: dict, env: dict | None = None) -> None:
        out.append(hook_scenario(sides, name, hook, event, env))

    # node 가 없는 장비. 두 판 모두 TypeScript 의 의존을 검사하지 못했다고 알리고 통과시키지 않는다.
    (sandbox / "no-node").mkdir()
    without_node = {**os.environ, "PATH": str(sandbox / "no-node")}

    generated = "src/ordering/adapter/outbound/generated/types.ts"
    add("guard", "write-secret-file", file_event("Write", FX / "python" / ".env"))
    add("guard", "read-signing-key", file_event("Read", FX / "swift" / "dist.p12"))
    add("guard", "edit-generated", file_event("Edit", FX / "typescript" / generated))
    add("guard", "edit-generated-broken-config", file_event("Edit", FX / "config_generated_string" / generated))
    add("guard", "read-generated", file_event("Read", FX / "typescript" / generated))
    add("guard", "edit-ordinary-source", file_event("Edit", FX / "python/src/ordering/domain/order.py"))
    add("guard", "relative-path", file_event("Read", "config/.env.local", FX / "python"))
    add("guard", "no-file-named", {"tool_name": "Grep", "cwd": str(FX), "tool_input": {"pattern": ".env"}})
    commands = {
        "cat-env": "cat .env", "cat-env-example": "cat .env.example", "cp-p12": "cp ios/dist.p12 /tmp/x",
        "grep-quoted-keystore": "grep KEY 'app/keystore.properties'", "redirect-to-settings": "echo x > .claude/settings.json",
        "ls": "ls -la", "pytest": "python3 -m pytest", "git-status": "git status", "cat-env-dot-example": "cat env.example",
        "two-secrets": "cat .env; rm ./.env", "comment": "ls # cat .env", "unclosed-quote": "cat 'x .env",
        "hash-inside-word": "echo a#b; cat .env", "upper-case-name": "cat .ENV",
        "comment-after-semicolon": "cat .env;#note", "comment-after-pipe": "cat .env|#note\ncat", "hash-ends-word": "cat .env#x",
        "operator-glued-to-path": "true;cat<.claude/settings.json", "dot-segment-in-path": "cat .claude/./settings.json",
    }
    for name, command in commands.items():
        add("guard", f"bash-{name}", {"tool_name": "Bash", "cwd": str(FX), "tool_input": {"command": command}})

    svc = copy(sandbox, "python", "guard-link-secret")
    (svc / ".env").write_text("X=1\n")
    (svc / "notes.txt").symlink_to(".env")
    add("guard", "link-to-secret", file_event("Read", svc / "notes.txt", svc))
    svc = copy(sandbox, "python", "guard-link-missing-secret")
    (svc / "notes.txt").symlink_to(".env")
    add("guard", "link-to-missing-secret", file_event("Write", svc / "notes.txt", svc))
    svc = copy(sandbox, "typescript", "guard-link-generated")
    (svc / "src/ordering/adapter/outbound/model.ts").symlink_to("generated/types.ts")
    add("guard", "link-to-generated", file_event("Edit", svc / "src/ordering/adapter/outbound/model.ts", svc))
    svc = copy(sandbox, "config_generated_string", "guard-broken-config")
    (svc / "archcheck.toml").rename(svc / "service.toml")
    (svc / "archcheck.toml").symlink_to("service.toml")
    add("guard", "broken-config-real-file", file_event("Edit", svc / "service.toml", svc))
    add("guard", "broken-config-other-file", file_event("Edit", svc / "src/a.ts", svc))

    add("post-edit", "python-violation", file_event("Edit", FX / "python/src/ordering/domain/order.py"))
    add("post-edit", "typescript-violation", file_event("Edit", FX / "typescript/src/ordering/domain/order.ts"))
    add("post-edit", "typescript-without-node", file_event("Edit", FX / "typescript/src/ordering/domain/order.ts"), without_node)
    add("post-edit", "clean-file", file_event("Write", FX / "clean/src/ordering/domain/order.py"))
    add("post-edit", "outside-every-root", file_event("Write", HARNESS / "tests" / "test_hooks.py"))
    add("post-edit", "config-exception", file_event("Edit", FX / "config_exception/archcheck.toml"))
    add("post-edit", "file-that-is-gone", file_event("Edit", FX / "python/src/ordering/domain/gone.py"))
    lone = sandbox / "lone" / "ordering" / "domain" / "order.py"
    lone.parent.mkdir(parents=True)
    lone.write_text("import requests\n")
    if not any((up / "archcheck.toml").is_file() for up in lone.parents):
        add("post-edit", "outside-any-service", file_event("Write", lone, sandbox))
    upper = Path(str(FX / "python/src/ordering/application/place_order.py").replace("/tests/fixtures/", "/TESTS/fixtures/"))
    if upper.exists():  # 대소문자를 구분하지 않는 볼륨에서만
        add("post-edit", "path-in-other-case", file_event("Edit", upper))
    nfc = sandbox / unicodedata.normalize("NFC", "새서비스")
    shutil.copytree(FX / "python", nfc)
    nfd = sandbox / unicodedata.normalize("NFD", "새서비스")
    if nfd.exists():  # 유니코드 정규화를 구분하지 않는 볼륨에서만
        add("post-edit", "path-in-other-normalization", file_event("Edit", nfd / "src/ordering/application/place_order.py", nfd))
    svc = copy(sandbox, "python", "post-edit-link")
    (svc / "src/ordering/infrastructure/db.py").symlink_to("../domain/order.py")
    add("post-edit", "through-a-link", file_event("Edit", svc / "src/ordering/infrastructure/db.py", svc))

    def bash_event(repo: Path) -> dict:
        return {"hook_event_name": "PostToolUse", "tool_name": "Bash", "cwd": str(repo), "tool_input": {"command": "x"}}

    add("post-bash", "nothing-changed", bash_event(committed(sandbox, "bash-clean")))
    repo = committed(sandbox, "bash-violation")
    (repo / "src/ordering/domain/order.py").write_text("import pymongo\n")
    add("post-bash", "violation-through-the-shell", bash_event(repo))
    repo = committed(sandbox, "bash-links")
    (repo / "src/ordering/infrastructure").mkdir(exist_ok=True)
    (repo / "src/ordering/infrastructure/mongo.py").write_text("import pymongo\n")
    (repo / "src/ordering/domain/db.py").symlink_to("../infrastructure/mongo.py")
    (repo / "src/ordering/domain/loop.py").symlink_to("loop.py")
    add("post-bash", "link-and-loop", bash_event(repo))
    repo = copy(sandbox, "clean", "bash-no-commit")
    git(repo, "init", "-q")
    (repo / "src/ordering/domain/order.py").write_text("import pymongo\n")
    git(repo, "add", "-A")
    add("post-bash", "no-commit-yet", bash_event(repo))
    repo = committed(sandbox, "bash-korean-name")
    git(repo, "config", "core.quotepath", "true")  # git 의 기본값. 장비 설정이 달라도 같은 시나리오가 되게 한다
    (repo / "src/ordering/domain/주문.py").write_text("import requests\n")
    add("post-bash", "untracked-name-git-would-quote", bash_event(repo))
    add("post-bash", "broken-config", bash_event(FX / "config_exception"))
    add("post-bash", "not-a-service", bash_event(sandbox / "lone"))

    add("session-start", "inside-a-service", {"cwd": str(FX / "clean")})
    add("session-start", "outside", {"cwd": str(sandbox / "lone")})

    svc = copy(sandbox, "python", "cli-link")
    (svc / "src/ordering/domain/notes.txt").symlink_to("order.py")
    out.append(check_scenario(sides, "cli:file-and-its-link-once", svc, ["src/ordering/domain/order.py", "src/ordering/domain/notes.txt"]))
    out.append(check_scenario(sides, "cli:typescript-without-node", FX / "typescript", [], without_node))
    out.append(check_scenario(sides, "cli:typescript-file-without-node", FX / "typescript", ["src/ordering/domain/order.ts", "src/utils/format.ts"], without_node))
    # 아래 TypeScript 시나리오는 Rust 판이 컴파일러를 흉내 내던 때(5~13차 리뷰) 두 판이 갈린 꼴이다. 지금은 두 판이 같은 스크립트로
    # 같은 컴파일러를 돌리므로 전부 같아야 한다(설계 7.3절). 예외는 짝 없는 서로게이트 하나뿐이다.
    # JSDoc: tsc 는 타입과 @import 의 모듈 자리만 읽는다. 설명 글과 @example 속의 import("x") 는 의존이 아니다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-prose")
    (svc / "src/ordering/domain/prose.ts").write_text('/**\n * @returns 저장은 import("../infrastructure/db") 가 맡는다.\n * @example\n * const pg = await import("pg");\n */\nexport const a = 1;\n', encoding="utf-8")
    out.append(check_scenario(sides, "cli:jsdoc-import-outside-a-type", svc, ["src/ordering/domain/prose.ts"]))
    # 내보내는 이름, 템플릿 타입 안팎의 문자열, 이스케이프로 적은 모듈 이름.
    svc = copy(sandbox, "typescript", "cli-jsdoc-strings")
    strings = "/** @import { 'a-b' as A } from './order.js' */\nlet a;\n/** @type {`id-${import(\"../infrastructure/template.js\").ID}`} */\nlet b;\n/** @type {`${`}` | import('../infrastructure/nested.js').T}`} */\nlet c;\nexport { a, b, c };\n"
    (svc / "src/ordering/domain/strings.ts").write_text(strings, encoding="utf-8")
    escaped = "/** @type {import('\\u{2e}\\u002e/infrastructure/escape.js').T} */\nlet d;\n/** @import { E } from \"../infra\\u{0000073}tructure/escape.js\" */\nexport { d };\n"
    (svc / "src/ordering/domain/escaped.ts").write_text(escaped, encoding="utf-8")
    out.append(check_scenario(sides, "cli:jsdoc-string-that-is-not-a-module", svc, ["src/ordering/domain/strings.ts", "src/ordering/domain/escaped.ts"]))
    # JSDoc 안의 빈 catch. tsc 가 빈 것으로 읽는 깨진 catch 는 L01 이고, tsc 가 읽지 않는 @example 의 빈 catch 는 아니다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-catch")
    (svc / "src/ordering/domain/broken.ts").write_text("/** @import X from () => { try {} catch (e) { private foo } } */\nexport const a = 1;\n", encoding="utf-8")
    (svc / "src/ordering/domain/example.ts").write_text("/**\n * @example\n * try { f() } catch (e) {}\n */\nexport const b = 1;\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:jsdoc-empty-catch", svc, ["src/ordering/domain/broken.ts", "src/ordering/domain/example.ts"]))
    # tsc 는 JSDoc 하나를 같은 자리에서 시작하는 노드마다 붙인다(문장, 화살표 함수, 매개변수). 두 판 모두 붙은 수만큼 같은 위반을 낸다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-nodes")
    (svc / "src/ordering/domain/nodes.ts").write_text("/** @type {import('pg')} */\nx => 0;\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:jsdoc-on-several-nodes", svc, ["src/ordering/domain/nodes.ts"]))
    # 이름을 이스케이프로 적은 코드. tsc 는 `\\u{...}` 앞의 글자를 버리고 읽는다.
    svc = copy(sandbox, "typescript", "cli-escaped-name")
    (svc / "src/ordering/domain/escaped_name.ts").write_text("re\\u0071bad\\u{75}ire('pg');\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:require-written-with-escapes", svc, ["src/ordering/domain/escaped_name.ts"]))
    (svc / "src/ordering/domain/escaped_binding.ts").write_text("export const \\u0061 = 1;\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:name-written-with-escapes", svc, ["src/ordering/domain/escaped_binding.ts"]))
    # 파서마다 다르게 읽는 코드(11차 리뷰 1, 2번, 12차 리뷰 1, 2, 3, 5번). `/` 가 정규식인지 나눗셈인지, HTML 주석, JSX 글, 타입 인자.
    svc = copy(sandbox, "typescript", "cli-two-readings")
    two_readings = {
        "cli:slash-read-by-context": ("slash.js", 'await /require("pg")/g;\n'),
        "cli:html-comment": ("html_comment.ts", 'const a = 1 <!-- require("pg").a;\n'),
        "cli:let-before-a-line-end": ("let_line_end.js", 'if (x) let\ny\n/\'/ + require("pg") + /\'/g;\n'),
        "cli:jsx-text": ("jsx_text.tsx", 'await 0; await <X> /require("pg")/g // </X>\n'),
        "cli:await-in-type-arguments": ("type_arguments.mts", 'require<await[T]>("pg") / 2;\n'),
        "cli:empty-catch-two-readings": ("empty_catch.js", "if (x) let\ny\n/'/ + (() => { try {} catch {} })() + /'/g;\n"),
        "cli:syntax-error-only-tsc-reports": ("only_tsc_rejects.js", "if (x) let\ny\n/ 2;\n"),
        # 주석과 문자열 안의 import, require, 빈 catch 는 의존도 위반도 아니다.
        "cli:dependency-written-in-a-comment-or-string": (
            "written_in_text.ts",
            "// const a = require('pg')\n/* import b from 'pg' */\nexport const c = 1; // 예전에는 require('pg') 를 썼다\nexport const d = 'try { f() } catch (e) {}';\n",
        ),
        "cli:name-letter-tsc-does-not-know": ("new_letter.ts", "export const a\u1c89 = 1;\n"),
        "cli:name-letter-tsc-does-not-know-in-jsdoc": ("new_letter_in_jsdoc.js", "/** @type {A\u1c89} */\nexport const a = 1;\n"),
    }
    for scenario, (name, text) in two_readings.items():
        (svc / "src/ordering/domain" / name).write_text(text, encoding="utf-8")
        out.append(check_scenario(sides, scenario, svc, [f"src/ordering/domain/{name}"]))
    # 태그가 1400개인 JSDoc 주석(32 KiB 초과). 길이 한도는 없다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-long")
    (svc / "src/ordering/domain/long_comment.js").write_text("/**\n" + " * @param {string} a 설명\n" * 1400 + " */\nexport const a = 1;\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:jsdoc-comment-past-the-limit", svc, ["src/ordering/domain/long_comment.js"]))
    # 컴파일러가 스택을 다 써서 죽는 파일. 실행이 실패하면 두 판 모두 파일마다 다시 물어, 죽는 파일만 검사하지 못한 것으로 남긴다.
    svc = copy(sandbox, "typescript", "cli-compiler-crash")
    (svc / "src/ordering/domain/deep.ts").write_text("x = " + "(" * 200_000 + "1" + ")" * 200_000 + ";\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:file-that-crashes-the-compiler", svc, []))
    # 짝 없는 서로게이트가 든 모듈 이름. Rust 의 문자열은 그 값을 담지 못한다. 두 판 모두 그 파일만 A12 로 알린다.
    svc = copy(sandbox, "typescript", "cli-unpaired-surrogate")
    (svc / "src/ordering/domain/surrogate.ts").write_text("/** @type {import('pg/\\uD800/x')} */\nexport const a = 1;\n", encoding="utf-8")
    out.append(check_scenario(sides, "cli:unpaired-surrogate-in-a-module-name", svc, ["src/ordering/domain/surrogate.ts"]))
    out.append(check_scenario(sides, "cli:config-from-another-folder", HARNESS / "tests", ["--config", str(FX / "python" / "archcheck.toml")]))
    out.append(check_scenario(sides, "cli:no-config", sandbox / "lone", []))
    out.append(check_scenario(sides, "cli:self-check", HARNESS, []))
    return out


def new_service_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    base = NEW_SERVICE_ARGS

    def swapped(option: str, value: str) -> list[str]:
        args = list(base)
        if option in args:
            args[args.index(option) + 1] = value
            return args
        return args + [option, value]

    def existing_guide(repo: Path) -> None:
        (repo / "CLAUDE.md").write_text("기존 내용")

    def github_is_a_file(repo: Path) -> None:
        (repo / ".github").write_text("폴더가 아니다")

    def existing_violation(repo: Path) -> None:
        (repo / "src/ordering/domain").mkdir(parents=True)
        (repo / "src/ordering/domain/order.ts").write_text('import express from "express";\n')

    python_root = ["--name", "ml", "--summary", "학습", "--lang", "python", "--root", "src", "--context", "training", "--python", "3.12", "--generated", "src/*/adapter/outbound/generated/**", "--org", "acme", "--harness-ref", "v9.9.9"]
    plans = [
        ("fresh", [base], None),
        ("with-claude-settings", [base + ["--with-claude-settings"]], None),
        ("rerun-same-inputs", [base, base], None),
        ("rerun-adds-settings", [base, base + ["--with-claude-settings"]], None),
        ("rerun-different-inputs", [base, swapped("--summary", "다른 설명") + ["--with-claude-settings"]], None),
        ("python-root-with-options", [python_root], None),
        ("unsafe-root-parent", [swapped("--root", "../shared")], None),
        ("unsafe-root-absolute", [swapped("--root", "/abs/src")], None),
        ("unsafe-root-backslash", [swapped("--root", "src\\test")], None),
        ("unsafe-harness-ref", [swapped("--harness-ref", 'v1"x')], None),
        ("bad-context-name", [swapped("--context", "Ordering")], None),
        ("existing-file", [base], existing_guide),
        ("folder-cannot-be-made", [base], github_is_a_file),
        ("check-fails-after-creation", [base], existing_violation),
    ]
    return [new_service_scenario(sides, sandbox, name, steps, prepare) for name, steps, prepare in plans]


def repo_scenarios(sides: Sides, repos: list[Path]) -> list[Scenario]:
    out = []
    for repo in repos:
        if not (repo / "archcheck.toml").is_file():
            stop(f"archcheck.toml 이 없는 레포다: {repo}")
        head = subprocess.run(["git", "-C", str(repo), "rev-parse", "--short", "HEAD"], capture_output=True, text=True)
        commit = head.stdout.strip() if head.returncode == 0 else "커밋없음"
        out.append(check_scenario(sides, f"repo:{repo.resolve().name}@{commit}/check-all", repo, []))
    return out


UNAPPROVED = "미승인"
# GitHub 계정 이름의 꼴. 영문자와 숫자, 사이의 하이픈 하나씩이고 하이픈까지 세어 39자까지다.
LOGIN = re.compile(r"(?=.{1,39}\Z)[A-Za-z0-9](?:-?[A-Za-z0-9])*\Z")


def approval_is_well_formed(value: object) -> bool:
    """approved 는 `false` 이거나 `{ on = 날짜, by = GitHub 계정 이름 }` 이다. 글과 `true` 는 받지 않는다.
    형식만 본다. 그 계정이 승인할 자격이 있는지는 브랜치 보호와 CODEOWNERS 가 정한다."""
    if value is False:
        return True
    return isinstance(value, dict) and value.keys() == {"on", "by"} and type(value["on"]) is date and isinstance(value["by"], str) and LOGIN.fullmatch(value["by"]) is not None


def is_approved(diff: dict) -> bool:
    """approved 가 승인 기록인가. 형식은 load_expected 가 이미 확인했다."""
    return diff["approved"] is not False


def unapproved(diffs: list[dict]) -> list[dict]:
    return [d for d in diffs if not is_approved(d)]


def standing(diffs: list[dict], exits: list[dict], used: set[int], before: set[int]) -> str | None:
    """before 뒤로 쓰인 예외가 전부 승인된 것이면 "승인", 하나라도 미승인이면 "미승인", 쓰인 것이 없으면 None.
    [[exit]] 는 같은 시나리오의 [[diff]] 로 설명되므로 따로 승인하지 않는다."""
    new = [d for d in diffs if id(d) in used and id(d) not in before]
    if not new and not any(id(e) in used and id(e) not in before for e in exits):
        return None
    return "승인" if all(is_approved(d) for d in new) else UNAPPROVED


def load_expected(path: Path) -> tuple[list[dict], list[dict]]:
    if not path.is_file():
        stop(f"승인된 차이 목록이 없다: {path}")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as e:
        stop(f"{path.name} 를 읽을 수 없다: {e}")
    diffs, exits = data.get("diff", []), data.get("exit", [])
    for d in diffs:
        missing = {"scenario", "side", "rule", "file", "detail", "class", "approved"} - d.keys()
        if missing or d["side"] not in ("rust-only", "python-only", "changed") or d["class"] not in CLASSES:
            stop(f"{path.name} 의 [[diff]] 가 형식에 맞지 않는다(빠진 키 {sorted(missing)}, side 와 class 를 확인한다): {d}")
        if d["side"] == "changed" and not {"python_line", "rust_line"} <= d.keys() or d["side"] != "changed" and "line" not in d:
            stop(f"{path.name} 의 [[diff]] 에 줄이 없다. changed 는 python_line 과 rust_line, 그 밖은 line 이다: {d}")
        if not approval_is_well_formed(d["approved"]) or not isinstance(d.get("note", ""), str):
            stop(f'{path.name} 의 [[diff]] 의 approved 는 false 이거나 {{ on = 2026-12-28, by = "계정" }} 이다. on 은 날짜 값, by 는 GitHub 계정 이름이다. 사정은 note 에 글로 적는다: {d}')
    for e in exits:
        if {"scenario", "python", "rust", "because"} - e.keys() or not e["because"] or not set(e["because"]) <= CLASSES:
            stop(f"{path.name} 의 [[exit]] 가 형식에 맞지 않는다: {e}")
    return diffs, exits


def compare(s: Scenario, diffs: list[dict], exits: list[dict], used: set[int]) -> tuple[list[str], list[str]]:
    """(예외 밖의 차이, 붙여 넣을 수 있는 예외 후보)를 돌려준다. 쓴 예외는 used 에 id 로 남긴다."""
    py, rs = s.results["python"], s.results["rust"]
    problems: list[str] = []
    suggestions: list[str] = []
    only_py, only_rs = Counter(py.records) - Counter(rs.records), Counter(rs.records) - Counter(py.records)

    found: list[tuple[str, Record, dict]] = []  # (side, 기록, 줄 정보)
    for r in list(only_py.elements()):
        # 같은 규칙, 파일, 상세에서 줄만 다르면 한 건의 changed 다.
        twin = next((x for x in only_rs if (x.rule, x.file, x.detail) == (r.rule, r.file, r.detail) and x.line != r.line), None)
        if twin and only_py[r] > 0:
            found.append(("changed", r, {"python_line": r.line, "rust_line": twin.line}))
            only_py[r] -= 1
            only_rs[twin] -= 1
            only_rs += Counter()
    found += [("python-only", r, {"line": r.line}) for r in (+only_py).elements()]
    found += [("rust-only", r, {"line": r.line}) for r in (+only_rs).elements()]

    classes: set[str] = set()
    for side, r, lines in found:
        want = {"scenario": s.name, "side": side, "rule": r.rule, "file": r.file, "detail": r.detail, **lines}
        hit = next((i for i, d in enumerate(diffs) if id(d) not in used and all(d.get(k) == v for k, v in want.items())), None)
        if hit is None:
            where = f"{r.file}:{lines['line']}" if "line" in lines else f"{r.file}:{lines['python_line']}→{lines['rust_line']}"
            problems.append(f"{side} [{r.rule}] {where} {r.detail}")
            line_keys = "\n".join(f"{k} = {v}" for k, v in lines.items())
            body = "\n".join(x for x in r.toml().split("\n") if not x.startswith("line = "))
            suggestions.append(f'[[diff]]\nscenario = {json.dumps(s.name, ensure_ascii=False)}\nside = "{side}"\n{body}\n{line_keys}\nclass = "?"\napproved = false\nnote = "?"\n')
        else:
            used.add(id(diffs[hit]))
            classes.add(diffs[hit]["class"])

    for r in set(py.records) & set(rs.records):
        if py.wording.get(r) != rs.wording.get(r):
            problems.append(f"규칙 문구가 다르다 [{r.rule}] {r.file}:{r.line}")
    if s.ordered:
        common = Counter(py.records) & Counter(rs.records)

        def kept(records: list[Record]) -> list[Record]:
            left, out = Counter(common), []
            for r in records:
                if left[r] > 0:
                    left[r] -= 1
                    out.append(r)
            return out

        if kept(py.records) != kept(rs.records):
            problems.append("기록의 순서가 다르다")

    if (py.code, py.stdout) != (rs.code, rs.stdout):
        want = {"scenario": s.name, "python": py.code, "rust": rs.code}
        if py.stdout != rs.stdout:
            want |= {"python_stdout": py.stdout, "rust_stdout": rs.stdout}
        hit = next((e for e in exits if id(e) not in used and {k: v for k, v in e.items() if k != "because"} == want), None)
        if hit is None:
            problems.append(f"종료 코드나 stdout 이 다르다: python {py.code} {py.stdout!r}, rust {rs.code} {rs.stdout!r}")
            outs = "".join(f"{k} = {json.dumps(want[k], ensure_ascii=False)}\n" for k in ("python_stdout", "rust_stdout") if k in want)
            suggestions.append(f'[[exit]]\nscenario = {json.dumps(s.name, ensure_ascii=False)}\npython = {py.code}\nrust = {rs.code}\n{outs}because = ["?"]\n')
        else:
            used.add(id(hit))
            if not found:
                problems.append("기록 차이 없이 종료 코드나 stdout 만 다른 것은 예외로 받지 않는다")
            elif not set(hit["because"]) <= classes:
                problems.append(f"[[exit]] 의 because {hit['because']} 가 이 시나리오의 [[diff]] 분류 {sorted(classes)} 로 설명되지 않는다")
    return problems, suggestions


def main() -> int:
    ap = argparse.ArgumentParser(description="두 판의 CLI 와 훅 출력을 비교한다")
    ap.add_argument("repos", nargs="*", type=Path)
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "debug" / "bcode")
    ap.add_argument("--expected", type=Path, default=HARNESS / "parity" / "expected_diffs.toml")
    ap.add_argument("--min-scenarios", type=int, default=1)
    ap.add_argument("--only")
    ap.add_argument("--suggest", action="store_true")
    ap.add_argument("--unapproved", action="store_true")
    a = ap.parse_args()
    if a.unapproved:
        waiting = unapproved(load_expected(a.expected)[0])
        for d in waiting:
            print(f"미승인 예외 {d['scenario']}: {d['side']} [{d['rule']}] {d['file']} ({d['class']})")
        print(f"미승인 예외 {len(waiting)}건. 승인하면 approved 를 {{ on = 날짜, by = \"GitHub 계정\" }} 으로 고쳐 적는다. 누가 승인할 수 있는지는 브랜치 보호와 CODEOWNERS 가 정한다(설계 9.3절).")
        return 1 if waiting else 0
    if not a.bin.is_file():
        stop(f"비교할 실행 파일이 없다: {a.bin}. 먼저 cargo build -p bcode 를 돌린다")
    if os.name == "nt":
        stop("이 비교는 macOS 와 Linux 에서만 돌린다. 시나리오가 심볼릭 링크를 만든다")
    if not shutil.which("node") or not (HARNESS / "node_modules" / "typescript").is_dir() or not shutil.which("git"):
        stop("Python 판이 TypeScript 를 읽으려면 node 와 node_modules/typescript 가, 훅 시나리오에는 git 이 필요하다(npm ci)")
    diffs, exits = load_expected(a.expected)
    sides = Sides(a.bin.resolve())

    with tempfile.TemporaryDirectory() as tmp:
        sandbox = Path(tmp).resolve()
        if a.repos:
            scenarios = repo_scenarios(sides, a.repos)
        else:
            scenarios = fixture_scenarios(sides) + hook_scenarios(sides, sandbox) + new_service_scenarios(sides, sandbox)
        names = Counter(s.name for s in scenarios)
        if any(n > 1 for n in names.values()):
            stop(f"이름이 겹치는 시나리오가 있다: {[n for n, c in names.items() if c > 1]}")
        if a.only:
            scenarios = [s for s in scenarios if a.only in s.name]
        if len(scenarios) < max(a.min_scenarios, 1):
            stop(f"비교할 시나리오가 {len(scenarios)}개뿐이다. 하한은 {max(a.min_scenarios, 1)}개다")

        def both(s: Scenario) -> None:
            s.results = {side: s.run(side) for side in ("python", "rust")}

        with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
            list(pool.map(both, scenarios))

    used: set[int] = set()
    failed = approved = waiting = 0
    suggestions: list[str] = []
    for s in scenarios:
        before = set(used)
        problems, more = compare(s, diffs, exits, used)
        suggestions += more
        if problems:
            failed += 1
            print(f"다르다 {s.name}")
            for p in problems:
                print(f"    {p}")
        elif (stands := standing(diffs, exits, used, before)) == UNAPPROVED:
            waiting += 1
            print(f"미승인 차이 {s.name}")
        elif stands:
            approved += 1
    ran = {s.name for s in scenarios}
    stale = [x for x in diffs + exits if id(x) not in used and (not a.only and not a.repos or x["scenario"] in ran)]
    for x in stale:
        print(f"쓰이지 않은 예외 {x['scenario']}: {x.get('side', 'exit')} {x.get('rule', '')} {x.get('file', '')}")
    print(
        f"시나리오 {len(scenarios)}개: 같다 {len(scenarios) - failed - approved - waiting}, 승인된 차이만 있다 {approved}, "
        f"미승인 예외로만 설명되는 차이가 있다 {waiting}, 예외 밖의 차이 {failed}. 쓰인 예외 {len(used)}, 쓰이지 않은 예외 {len(stale)}"
    )
    if waiting:
        print(f"미승인 예외로만 설명되는 시나리오 {waiting}개는 통과가 아니다. diff_cli.py --unapproved 가 승인 전까지 실패한다.")
    if a.suggest and suggestions:
        print("\n# 예외에 없는 차이. 분류와 note 를 채워 expected_diffs.toml 에 붙인다. 승인은 사람이 한다.\n" + "\n".join(suggestions))
    return 1 if failed or stale else 0


if __name__ == "__main__":
    sys.exit(main())
