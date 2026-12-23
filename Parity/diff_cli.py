#!/usr/bin/env python3
"""Python 판과 Rust 판(bcode)을 같은 입력으로 돌려 종료 코드, stdout, stderr 를 바이트 그대로 비교한다(설계 9절의 3층과 4층).

    cargo build -p bcode                    먼저 실행 파일을 만든다
    diff_cli.py                             fixture, 훅, new-service, docs 시나리오를 전부 비교한다
    diff_cli.py REPO...                     4층. 주어진 레포에서 check 만 비교한다
    diff_cli.py --bin PATH                  비교할 실행 파일(기본: target/debug/bcode)
    diff_cli.py --expected FILE             의도된 차이 목록(기본: Parity/expected_diffs.toml)
    diff_cli.py --min-scenarios N           비교한 시나리오가 N개보다 적으면 실패한다(기본 1)
    diff_cli.py --only TEXT                 이름에 TEXT 가 든 시나리오만 돌린다. 쓰이지 않은 예외는 보지 않는다
    diff_cli.py --suggest                   예외에 없는 차이를 expected_diffs.toml 에 붙일 수 있는 꼴로 찍는다
    diff_cli.py --unapproved                두 판을 돌리지 않고 expected_diffs.toml 의 미승인 예외만 센다. 하나라도 있으면 1 로 끝난다

시나리오 하나는 두 판을 같은 입력으로 돌린 것이다. 판마다 실행(단계)마다 (종료 코드, stdout 바이트, stderr 바이트)를 받아
바이트 그대로 비교한다. 출력을 풀거나 줄로 쪼개거나 자르거나 순서를 무시하지 않는다. 출력 글을 해석하는 정규화는 모듈 이름 같은
입력에 끌려 실제 차이를 숨겼다(17~20차 리뷰). new-service 는 판마다 새로 만든 실행 폴더 전체에서 단계마다 남은 파일의 내용, 폴더,
링크가 가리키는 곳, 특수 파일의 종류까지 바이트로 비교한다.

바꾸는 것은 하나다. 그 시나리오가 실행 때 만든 임시 폴더의 정확한 경로(바이트)를 TOKEN 으로 바꾼다. 바꾸기 전 출력에 TOKEN 이
이미 있으면 그 시나리오는 실패다(바꾼 것과 원래 있던 것을 가리지 못한다). TOKEN 이 없는 출력에서 이 치환은 되돌릴 수 있다(TOKEN 은
앞부분과 뒷부분이 겹치지 않아 바꾼 자리만 TOKEN 이 된다). 두 판은 같은 임시 폴더에서 돌므로 두 판에 같은 치환이 걸리고, 판끼리의
비교는 바꾸기 전 바이트의 비교와 같다. 경로 뒤에 무엇이 붙든(repo 와 repo-old) 판정이 달라지지 않는다(21차 리뷰 1번).

시나리오 이름에는 파일과 레포 이름이 들어간다. UTF-8 로 쓸 수 없는 이름은 원래 바이트로 다룬다. 출력에는 그 바이트를 쓰고
expected_diffs.toml 에는 { base64 = "..." } 로 적는다(21차 리뷰 3번).

두 판이 다르면 expected_diffs.toml 에 그 시나리오의 [[diff]] 가 있고, 거기 적힌 두 판의 단계별 출력이 실제와 바이트까지 같아야
설명된 차이다. 바이트는 UTF-8 글이면 TOML 문자열로, 아니면 { base64 = "..." } 로 적는다. --suggest 가 그 꼴을 그대로 낸다.

[[diff]] 의 approved 는 둘 중 하나다. `false` 면 승인을 기다리는 예외이고, `{ on = 2026-12-28, by = "계정" }` 이면 승인 기록이다.
on 은 TOML 의 날짜 값이고 by 는 GitHub 계정 이름의 꼴이어야 한다. 글은 받지 않는다. 사정을 적는 글은 note 에 둔다.
여기서 보는 것은 형식뿐이다. by 에 적힌 계정이 승인할 자격이 있는지는 보지 않는다. 레포 안의 스크립트는 그것을 확인할 수 없다
(PR 은 이 스크립트도 워크플로도 고친다). 승인의 통제는 GitHub 의 브랜치 보호("Require review from Code Owners")와
`.github/CODEOWNERS` 이고, 그 파일의 해석은 GitHub 이 한다(설계 9.3절).
미승인 예외로 설명되는 차이는 "예외 밖의 차이"는 아니지만 승인된 차이도 아니다. 따로 세어 알리고,
--unapproved 가 그 수로 실패한다. 미승인 예외를 통과로 바꾸는 옵션은 없다.
종료 코드: 0 예외 밖의 차이도 쓰이지 않은 예외도 없음(--unapproved 에서는 미승인 예외가 없음), 1 있음, 2 비교하지 못함.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import tomllib
import unicodedata
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from datetime import date
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "Parity"))
from fuzz_docs import SPEC  # noqa: E402

FX = HARNESS / "tests" / "fixtures"
TOKEN = b"<TMP>"

# 의도된 차이의 분류(설계 9.3절). 여기 없는 분류는 예외로 받지 않는다.
CLASSES = {
    "py-version-strict", "fs-error-not-absent", "cargo-ancestor-broken", "python-crash-to-a12", "py-version-range",
    "toml-newer", "a12-wording", "os-error-wording", "stdlib-table",
    "shell-comment", "shell-operator", "guard-case-fold", "guard-path-spelling", "git-names-exact", "shell-flat", "json-wording",
}

HOOK_SCRIPTS = {"guard": "guard.py", "post-edit": "post_edit.py", "post-bash": "post_bash.py", "session-start": "session_start.py", "prompt": "prompt.py"}
NEW_SERVICE_ARGS = ["--name", "demo", "--summary", "시험 서비스", "--lang", "typescript", "--root", "src", "--context", "ordering=주문", "--alias", "@/=", "--org", "acme"]


def stop(message: str) -> None:
    print(f"diff_cli: {message}", file=sys.stderr)
    sys.exit(2)


@dataclass(frozen=True)
class Step:
    """실행 하나의 결과. stdout, stderr 는 받은 바이트 그대로다(임시 폴더 경로만 TOKEN 으로 바꾼 것)."""

    code: int
    stdout: bytes
    stderr: bytes


@dataclass(frozen=True)
class Outcome:
    steps: tuple[Step, ...]
    trees: tuple[tuple[tuple[str, str, bytes], ...], ...] = ()  # new-service 가 단계마다 실행 폴더에 남긴 것. (경로, 종류, 파일 내용이나 링크가 가리키는 곳)
    token_was_there: bool = False  # 바꾸기 전 출력에 TOKEN 이 이미 있었다


@dataclass
class Scenario:
    name: str
    run: object  # (판 이름) -> Outcome
    results: dict[str, Outcome] | None = None


def execute(cmd: list[str], cwd: Path, stdin: bytes | None = None, env: dict | None = None) -> Step:
    try:
        r = subprocess.run(cmd, cwd=cwd, input=stdin, env=env, capture_output=True, timeout=300)
    except (OSError, subprocess.TimeoutExpired) as e:
        stop(f"실행하지 못했다: {' '.join(map(str, cmd))}: {e}")
    return Step(r.returncode, r.stdout, r.stderr)


def outcome(steps: list[Step], temp: Path, trees: tuple = ()) -> Outcome:
    """temp 는 그 시나리오가 그 판을 위해 만든 임시 폴더다. 출력 속의 그 경로(바이트)만 TOKEN 으로 바꾼다."""
    path = os.fsencode(temp)
    clash = any(TOKEN in s.stdout or TOKEN in s.stderr for s in steps)
    swapped = tuple(Step(s.code, s.stdout.replace(path, TOKEN), s.stderr.replace(path, TOKEN)) for s in steps)
    return Outcome(swapped, trees, clash)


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

    def docs(self, side: str, args: list[str]) -> list[str]:
        return [sys.executable, str(HARNESS / "scripts" / "docs.py"), *args] if side == "python" else [self.bcode, "docs", *args]


def check_scenario(sides: Sides, name: str, cwd: Path, args: list[str], temp: Path, env: dict | None = None) -> Scenario:
    return Scenario(name, lambda side: outcome([execute(sides.check(side, args), cwd, env=env)], temp))


def hook_scenario(sides: Sides, name: str, hook: str, event: dict, temp: Path, env: dict | None = None) -> Scenario:
    # 경로는 운영체제가 준 바이트 그대로 보낸다. UTF-8 로 쓸 수 없는 경로도 이벤트에 들어간다(20차 리뷰 5번).
    stdin = json.dumps(event, ensure_ascii=False).encode("utf-8", "surrogateescape")
    return Scenario(f"hook:{hook}:{name}", lambda side: outcome([execute(sides.hook(side, hook), HARNESS, stdin, env)], temp))


def entry_of(p: Path) -> tuple[str, bytes]:
    """링크는 따라가지 않고 가리키는 곳을 적는다. 일반 파일만 열어 내용을 읽는다. FIFO 같은 특수 파일은 열면 멈출 수 있어 종류만 적는다."""
    mode = p.lstat().st_mode
    if stat.S_ISLNK(mode):
        return "link", os.fsencode(os.readlink(p))
    if stat.S_ISDIR(mode):
        return "dir", b""
    if not stat.S_ISREG(mode):
        return "special", stat.filemode(mode)[:1].encode()
    # 확인한 뒤 바뀐 경우까지 막는다. 막히지 않게 열고, 연 것이 일반 파일일 때만 읽는다.
    fd = os.open(p, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    with open(fd, "rb") as f:
        mode = os.fstat(fd).st_mode
        return ("file", f.read()) if stat.S_ISREG(mode) else ("special", stat.filemode(mode)[:1].encode())


def tree_of(top: Path) -> tuple[tuple[str, str, bytes], ...]:
    """top 아래에 있는 것 전부. 파일은 내용, 링크는 가리키는 곳, 폴더는 있다는 사실, 특수 파일은 종류. 읽지 못한 것이 있으면 비교하지 않는다."""
    found = []
    failed: list[str] = []
    for folder, dirs, names in os.walk(top, onerror=lambda e: failed.append(f"{e.filename}: {e.strerror}")):
        for n in dirs + names:
            p = Path(folder) / n
            try:
                entry = entry_of(p)
            except OSError as e:
                failed.append(f"{p}: {e.strerror}")
                continue
            found.append((p.relative_to(top).as_posix(), *entry))
    if failed:
        stop("만든 결과를 읽지 못해 비교하지 않았다: " + "; ".join(failed[:5]))
    return tuple(sorted(found))


def new_service_scenario(sides: Sides, sandbox: Path, name: str, steps: list[list[str]], prepare=None) -> Scenario:
    """steps 를 차례로 돌린다. 판마다 같은 경로에 실행 폴더(root)를 통째로 새로 만들고 그 안에서 돈다. 단계마다의 출력과
    그 단계 뒤 root 전체에 남은 것을 비교한다. repo 밖(../shared)에 만든 것과 repo 가 링크로 바뀐 것도 차이로 나온다(22차 리뷰 1번).
    명령은 root/work 에서 돈다. 그 상위(../)에 남긴 것도 root 안이라 다음 판 전에 지워진다(22차 리뷰 2번).
    root 를 지우거나 만들지 못하면 앞 판의 것이 남을 수 있어 비교하지 않는다(22차 리뷰 7번)."""
    root = sandbox / "new-service" / name
    repo = root / "work" / "repo"

    def run(side: str) -> Outcome:
        try:
            if os.path.lexists(root):
                shutil.rmtree(root)
            repo.mkdir(parents=True)
        except OSError as e:
            stop(f"new-service:{name} 의 실행 폴더를 새로 만들지 못해 비교하지 않았다: {e}")
        if prepare:
            prepare(repo)
        done, trees = [], []
        for args in steps:
            done.append(execute(sides.new_service(side, [str(repo), *args]), repo.parent))
            trees.append(tree_of(root))
        return outcome(done, repo, tuple(trees))

    return Scenario(f"new-service:{name}", run)


def docs_scenario(sides: Sides, sandbox: Path, name: str, steps: list) -> Scenario:
    """steps 를 차례로 한다. 글은 docs 의 명령이고 함수는 레포를 고치는 일이다. `index` 를 붙인 명령은 커밋 전 훅처럼 레포의 인덱스를 BCODE_INDEX 로 준다.
    명령마다의 출력과 그 뒤 레포에 남은 것을 비교한다. `.git` 은 시각과 inode 가 들어 판마다 달라 뺀다."""
    root = sandbox / "docs" / name
    repo = root / "repo"

    def run(side: str) -> Outcome:
        try:
            if os.path.lexists(root):
                shutil.rmtree(root)
            repo.mkdir(parents=True)
        except OSError as e:
            stop(f"docs:{name} 의 실행 폴더를 새로 만들지 못해 비교하지 않았다: {e}")
        done, trees = [], []
        for step in steps:
            if callable(step):
                step(repo)
                continue
            action, _, index = step.partition(" ")
            env = {k: v for k, v in os.environ.items() if k != "BCODE_INDEX"} | ({"BCODE_INDEX": str(repo / ".git" / "index")} if index else {})
            done.append(execute(sides.docs(side, [action]), repo, env=env))
            trees.append(tuple(entry for entry in tree_of(root) if ".git" not in entry[0].split("/")))
        return outcome(done, root, tuple(trees))

    return Scenario(f"docs:{name}", run)


def docs_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    """tests/test_docs.py 의 시나리오와, 두 언어의 글자, 수, 이름의 차이가 드러나는 자리."""

    def put(name: str, data: str | bytes):
        def run(repo: Path) -> None:
            path = repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data if isinstance(data, bytes) else data.encode("utf-8"))
        return run

    def spec(data: object, name: str = "Docs/api/openapi.json"):
        return put(name, json.dumps(data))

    def remove(name: str):
        return lambda repo: (repo / name).unlink()

    def change(name: str, how):
        return lambda repo: (repo / name).write_bytes(how((repo / name).read_bytes()))

    def add(repo: Path) -> None:
        git(repo, "add", "-A")

    def service(repo: Path) -> None:
        git(repo, "init", "-q")
        put("archcheck.toml", 'contexts = ["ordering", "payment"]\n[[root]]\npath = "src"\nlang = "python"\n')(repo)
        for name in ("src/ordering/domain/order.py", "src/ordering/adapter/inbound/http.py", "src/core/platform/clock.py", "src/ordering/domain/local/mine.py", "src/node_modules/x/a.py"):
            put(name, "x = 1\n")(repo)
        put(".gitignore", "local/\n")(repo)

    page = put("Docs/domains/ordering.md", "# 주문\n")
    ready = [service, page, add, "write", add]
    with_api = [service, page, spec(SPEC), add, "write", add]
    old = "# 구조\n".encode("cp949")
    source = lambda name: put(name, "x = 1\n")
    named_only = lambda repo: git(repo, "add", "-N", "src")
    plans: dict[str, list] = {
        "off": [service, add, "check"],
        "off-other-encoding": [service, put("Docs/structure.md", old), put("Docs/api/errors.md", old), "check", spec(SPEC), "write", "check"],
        "page-by-a-person": [service, put("Docs/structure.md", "# 사람\n"), "check", "write"],
        "made-page-broken-later": [*ready, change("Docs/structure.md", lambda b: b + b"\xff"), "check", "write"],
        "structure": [*ready, "check", source("src/ordering/application/pay.py"), add, "check", "write", "check"],
        "no-code-yet": [service, lambda repo: shutil.rmtree(repo / "src" / "ordering"), add, "write", "check"],
        "domain-pages": [*ready, source("src/payment/domain/card.py"), put("Docs/domains/coupon.md", "# 쿠폰\n"), put("Docs/domains/README.md", "`src/none.py`\n"), put("Docs/domains/old/domains/deep.md", " "), add, "write", "check"],
        "domain-page-points-at-code": [*ready, put("Docs/domains/ordering.md", "`src/ordering/domain/order.py` `src/ordering/` `a/b` `src/x/**` `src/gone.py` `src/gone.py`\n`src/ordering/domain/Order.py` ``src/two.py`` `src/a\u3000b.py`"), add, "check", "write"],
        "domain-page-other-encoding": [*ready, put("Docs/domains/ordering.md", old), add, "check", "write"],
        "api": [*with_api, "check"],
        "api-page-edited": [*with_api, change("Docs/api/dtos.md", lambda b: b + b"x\n"), "check", "write", "check"],
        "api-spec-removed": [*with_api, remove("Docs/api/openapi.json"), "check", "write", "check"],
        "api-two-servers": [service, page, spec(SPEC), spec({"openapi": "3.0.3"}, "Docs/api/admin/openapi.json"), add, "write", "check"],
        "api-spec-with-bom": [service, page, put("Docs/api/openapi.json", "\ufeff" + json.dumps(SPEC)), add, "write", "check"],
        "api-spec-other-case": [service, spec(SPEC, "Docs/api/OpenAPI.json"), "write"],
        "api-spec-other-encoding": [service, put("Docs/api/openapi.json", old), "write"],
        "api-spec-not-json": [service, put("Docs/api/openapi.json", "{"), "write"],
        "api-spec-not-an-object": [service, spec([]), "write"],
        "api-spec-swagger": [service, spec({"swagger": "2.0"}), "write"],
        "api-spec-missing-reference": [service, spec({"openapi": "3.0.0", "paths": {"/a": {"get": {"parameters": [{"$ref": "#/nope"}]}}}}), "write"],
        "api-spec-outside-reference": [service, spec({"openapi": "3.0.0", "paths": {"/a": {"$ref": "other.json#/a"}}}), "write"],
        "api-spec-circular-reference": [service, spec({"openapi": "3.0.0", "paths": {"/a": {"$ref": "#/paths/~1a"}}}), "write"],
        "left-out": [*ready, *(source(f"src/ordering/domain/{n}.py") for n in "abcd"), "write", "check"],
        "name-added-only": [*ready, source("src/payment/domain/card.py"), put("src/ordering/domain/empty/__init__.py", ""), named_only, "write", "check", "check index", put("Docs/domains/ordering.md", "`src/payment/domain/card.py`"), "check"],
        "index": [*with_api, "check index", source("src/ordering/application/pay.py"), lambda repo: git(repo, "add", "src"), "write", "check", "check index", add, "check index"],
        "index-page-removed-from-folder": [*with_api, remove("Docs/structure.md"), "check index", "check"],
        "not-a-git-repo": [service, page, lambda repo: shutil.rmtree(repo / ".git"), "write", "check"],
        "no-config": ["check", "write"],
        "broken-config": [service, change("archcheck.toml", lambda b: b"ignore = []\n" + b), "check", "write"],
        "windows-line-endings": [*ready, change("Docs/structure.md", lambda b: b.replace(b"\n", b"\r\n")), "check"],
        "made-page-with-a-bom": [*ready, change("Docs/structure.md", lambda b: b"\xef\xbb\xbf\r\n" + b), "check"],
        "lowercase-folder": [service, put("docs/domains/ordering.md", "# 주문\n"), add, "write", "check"],
        "docs-is-a-link": [service, lambda repo: (repo / "Written").mkdir(), lambda repo: (repo / "Docs").symlink_to("Written"), spec(SPEC), "write", "check"],
        "names-in-other-normalization": [service, page, source(unicodedata.normalize("NFD", "src/ordering/domain/쿠폰/c.py")), source("src/ordering/domain/e\u0301/\u3000.py"), add, "write", "check"],
        "several-roots": [service, page, put("archcheck.toml", 'contexts = ["ordering"]\n[[root]]\npath = "web/src"\nlang = "typescript"\n[[root]]\npath = "src/"\nlang = "python"\n'), put("web/src/ordering/adapter/inbound/a.d.ts", ""), put("web/src/app/Main.TSX", ""), put("web/src/shared/ui/b.tsx", ""), add, "write", "check"],
    }
    return [docs_scenario(sides, sandbox, name, steps) for name, steps in plans.items()]


def fixture_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    if not FX.is_dir():
        stop(f"fixture 폴더가 없다: {FX}")
    out = []
    for fx in sorted(p for p in FX.iterdir() if p.is_dir()):
        out.append(check_scenario(sides, f"fixture:{fx.name}/check-all", fx, [], sandbox))
        failed: list[str] = []
        files = [Path(folder) / n for folder, _, names in os.walk(fx, onerror=lambda e: failed.append(str(e))) for n in names]
        if failed:
            stop("읽지 못한 fixture 폴더가 있다: " + "; ".join(failed[:5]))
        for f in sorted(files):
            rel = f.relative_to(fx).as_posix()
            if rel != "expect.toml":
                out.append(check_scenario(sides, f"fixture:{fx.name}/check-file:{rel}", fx, [rel], sandbox))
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


def pin_backslash_name(svc: Path) -> Path:
    """28차 리뷰 1번. Unix 에서 `\\` 는 파일 이름의 글자다."""
    (svc / "src").mkdir(parents=True)
    (svc / "src" / "\\file.ts").write_text("")
    return svc / "src" / "\\file.ts"


def pin_loop_target(svc: Path) -> Path:
    """28차 리뷰 10번. 순환하는 링크를 가리키는 링크. Python 3.13 부터 `Path.resolve()` 가 순환하는 링크의 경로를 돌려준다."""
    svc.mkdir()
    (svc / "loop.ts").symlink_to("loop.ts")
    (svc / "notes.txt").symlink_to("loop.ts")
    return svc / "notes.txt"


def pin_long_chain(svc: Path) -> Path:
    """운영체제가 따라가는 한도보다 긴, 순환하지 않는 링크 사슬. Python 판은 한도 없이 끝까지 푼다."""
    svc.mkdir()
    (svc / "real.ts").write_text("")
    for at in range(46):
        (svc / f"l{at}.ts").symlink_to("real.ts" if at == 45 else f"l{at + 1}.ts")
    return svc / "l0.ts"


def pin_dangling_through_a_linked_folder(svc: Path) -> Path:
    """28차 리뷰 2번을 Unix 에서 본 것. 대상 없는 링크의 대상 경로가 링크인 폴더를 거친다."""
    (svc / "real").mkdir(parents=True)
    (svc / "conf").symlink_to("real")
    (svc / "entry.txt").symlink_to("conf/settings.ts")
    return svc / "entry.txt"


def pin_dotdot_name(svc: Path) -> Path:
    """pathlib 은 마지막 조각 `..` 을 이름으로 둔다."""
    (svc / "sub").mkdir(parents=True)
    return svc / "sub" / ".."


def pin_hard_links_alike(svc: Path) -> Path:
    """28차 리뷰 3번. 대소문자를 접으면 같은 두 이름이 한 파일의 하드 링크다. Python 판은 폴더 목록에서 먼저 나온 이름을 고른다."""
    svc.mkdir()
    (svc / "STRASSE.ts").write_text("")
    try:
        os.link(svc / "STRASSE.ts", svc / "stra\u00dfe.ts")
    except FileExistsError:  # 두 이름을 같은 이름으로 보는 볼륨
        pass
    return svc / "Stra\u00dfe.ts"


PINNED = {
    "backslash-name": pin_backslash_name, "loop-target": pin_loop_target, "long-chain": pin_long_chain,
    "dangling-through-linked-folder": pin_dangling_through_a_linked_folder, "dotdot-name": pin_dotdot_name, "hard-links-alike": pin_hard_links_alike,
}


def pinned_patterns(probe: Path, build) -> list[str]:
    """Python 판이 판정하는 표기는 Rust 판의 후보에 언제나 있다(설계 부록 AB). 그것을 두 판의 실행으로 본다.
    Python 판의 `file_ends` 가 내는 표기마다 그 표기 하나에만 맞는 generated 패턴을 돌려준다. 시나리오는 그 패턴을 건 설정에서 두 판을 돌린다.
    Python 판은 그 표기로 A09 를 낸다. Rust 판의 후보에 그 표기가 없으면 Rust 판이 통과시키고 시나리오가 어긋난다."""
    sys.path.insert(0, str(HARNESS / "archcheck"))
    import archcheck

    top = archcheck.on_disk(probe)
    ends = archcheck.file_ends(build(probe))
    below = [end.relative_to(top).as_posix() for end in ends if end != top and end.is_relative_to(top)]
    return ["".join(f"[{c}]" if c in "*?[" else c for c in rel) for rel in below]


def hook_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    """tests/test_hooks.py 의 시나리오와, 두 판이 일부러 다른 자리를 보이는 시나리오."""
    out: list[Scenario] = []

    def file_event(tool: str, path: Path | str, cwd: Path = FX) -> dict:
        return {"hook_event_name": "X", "tool_name": tool, "cwd": str(cwd), "tool_input": {"file_path": str(path)}}

    def add(hook: str, name: str, event: dict, env: dict | None = None) -> None:
        out.append(hook_scenario(sides, name, hook, event, sandbox, env))

    def check(name: str, cwd: Path, args: list[str], env: dict | None = None) -> None:
        out.append(check_scenario(sides, name, cwd, args, sandbox, env))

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
        "hash-inside-parameter-default": "cat ${x:-;#} .env", "comment-without-a-secret": "ls # list the folder",
        "quoted-path-after-parameter-default": 'cat ${x:-;#} .e"nv"',
        # 25차 리뷰 4, 10번. 따옴표와 주석의 자리를 읽지 않고 가른 낱말로도 판정한다.
        "ansi-c-quoted-path": "cat ${x:-;#} .e$'nv'", "path-across-a-continued-line": 'cat ${x:-;#} .e\\\n"nv"',
        "whole-quoted-path-after-parameter-default": 'cat ${x:-;#} ".env"', "path-inside-backticks": "echo `cat .env`",
        "path-inside-braces": "cat {.env,x}", "path-after-equals": "docker run --env-file=.env app", "path-after-colon": "git show HEAD:.env",
        "path-in-quoted-text": 'git commit -m "fix .env loading"', "quoted-text-without-a-secret": 'git commit -m "fix: env loading, see a#b"',
    }
    for name, command in commands.items():
        add("guard", f"bash-{name}", {"tool_name": "Bash", "cwd": str(FX), "tool_input": {"command": command}})

    # 구조를 지키는 설정은 막지 않고 사람에게 묻는다(A13). 답은 stdout 의 JSON 이다.
    for name in ("archcheck.toml", "package.json", "web/vite.config.ts", ".github/workflows/arch.yml", ".github/CODEOWNERS"):
        add("guard", f"locked-edit-{Path(name).name}", file_event("Edit", FX / "clean" / name))
    add("guard", "locked-read", file_event("Read", FX / "clean/archcheck.toml"))
    inside = str(FX / "clean/archcheck.toml")
    add("guard", "locked-bash-from-outside", {"tool_name": "Bash", "cwd": str(sandbox), "tool_input": {"command": f"rm {inside}"}})
    for name, folder in {"long": "a" * 300, "nul": "\0"}.items():
        add("guard", f"locked-bash-unknowable-{name}", {"tool_name": "Bash", "cwd": str(sandbox), "tool_input": {"command": f"rm {folder}/package.json"}})
    locked_commands = {
        "git-hooks": "echo x > .githooks/commands.sh", "git-hooks-folder": "rm -rf .githooks",
        "boundary-0": "cat <<< \"$x\"\nrm archcheck.toml",
        "boundary-1": "grep -n \"<<<<<<<\" src/a.ts\nrm archcheck.toml",
        "boundary-2": "echo \"a << b\"\nrm archcheck.toml",
        "boundary-3": "git commit -m \"shift << fix\"\necho x > archcheck.toml",
        "boundary-4": "cat <<\\EOF\nx\nEOF\nrm archcheck.toml",
        "boundary-5": "cat << \"EOF 2\"\nx\nEOF 2\nrm archcheck.toml",
        "boundary-6": "python3 - <<EOF\nfile = \"archcheck.toml\"\nopen(file, \"w\").write(\"{}\")\nEOF",
        "boundary-7": "node -e \"const fs = require('fs'); file = 'archcheck.toml'; fs.writeFileSync(file, '{}')\"",
        "boundary-8": "cat <<EOF | python3 -\nfile = 'archcheck.toml'\nopen(file, 'w')\nEOF",
        "boundary-9": "cat a # don't\nrm archcheck.toml\necho 'x'",
        "boundary-10": "rm -f \\\n  archcheck.toml",
        "boundary-11": "git commit -m \"fix; rm archcheck.toml\"",
        "boundary-12": "git commit -m \"제목\n\nrm archcheck.toml\"",
        "boundary-13": "git tag -a v1 -m \"rm archcheck.toml\"",
        "boundary-14": "git -c user.name=a commit -m \"rm archcheck.toml\"",
        "boundary-15": "cd web && git commit -F - <<'E'\nrm archcheck.toml\nE",
        "find-exec": "find . -name package.json -exec rm {} +", "if": "if rm package.json; then echo gone; fi", "npx-write": "npx prettier --write package.json",
        "git-folder": "git -C . rm package.json", "message-heredoc": "git commit -F - <<'E'\nrm package.json\nE\nrm archcheck.toml",
        "test-then-commit": 'python3 -m pytest && git add package.json && git commit -m "rewrite deps"', "cat-heredoc": "cat <<EOF > archcheck.toml\nx\nEOF",
        "folder": "rm -rf .github/", "other-case": "echo x > ARCHCHECK.TOML", "clobber": "echo x >| archcheck.toml", "sudo": "sudo rm -f archcheck.toml",
        "word-in-a-search": "grep -n rm package.json", "read-into-tee": "tee /tmp/x < package.json", "commit": 'git add package.json && git commit -m "rewrite config"',
        "heredoc": "python3 - <<EOF\nopen('archcheck.toml').write(x)\nEOF", "control-character": "rm\u001fpackage.json",
        "redirect": "echo x > archcheck.toml", "append-glued": "echo x>>'archcheck.toml'", "tee": "cat a 2>&1 | tee -a archcheck.toml",
        "sed-in-place": "sed -i '' s/a/b/ archcheck.toml", "sed-print": "sed -n 1,5p archcheck.toml", "remove-two": "rm archcheck.toml package.json",
        "copy-over": "cp /tmp/a archcheck.toml", "copy-away": "cp archcheck.toml /tmp/a", "read": "cat archcheck.toml 2>/dev/null",
        "script": "python3 -c \"open('archcheck.toml', 'w')\"", "with-a-secret": "cat .env > archcheck.toml",
    }
    for name, command in locked_commands.items():
        add("guard", f"locked-bash-{name}", {"tool_name": "Bash", "cwd": str(FX / "clean"), "tool_input": {"command": command}})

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
    # BOM 이 두 번 붙은 설정은 두 판 모두 읽지 못한다(23차 리뷰 8번).
    svc = copy(sandbox, "typescript", "guard-two-boms")
    (svc / "archcheck.toml").write_bytes(b"\xef\xbb\xbf\xef\xbb\xbf" + (svc / "archcheck.toml").read_bytes())
    add("guard", "config-with-two-boms", file_event("Edit", svc / "src/a.ts", svc))

    # 27차 리뷰 2번. 대상 없는 링크를 다른 대소문자로 가리키면 Python 판은 요청한 글자로 판정한다.
    svc = sandbox / "guard-dangling-link-other-case"
    svc.mkdir()
    (svc / "archcheck.toml").write_text('generated = ["[!A]*.ts"]\n')
    (svc / "AUTO.ts").symlink_to("missing.txt")
    if os.path.lexists(svc / "auto.ts"):  # 대소문자를 구분하지 않는 볼륨에서만
        add("guard", "dangling-link-in-other-case", file_event("Write", svc / "auto.ts", svc))

    for name, build in PINNED.items():
        for at, pattern in enumerate(pinned_patterns(sandbox / f"pin-probe-{name}", build)):
            svc = sandbox / f"pin-{name}-{at}"
            asked = build(svc)
            (svc / "archcheck.toml").write_text(f"generated = [{json.dumps(pattern)}]\n", encoding="utf-8")
            add("guard", f"pinned-{name}-{at}", file_event("Write", asked, svc))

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
    add("prompt", "inside-a-service", {"cwd": str(FX / "clean")})
    add("prompt", "outside", {"cwd": str(sandbox / "lone")})
    unreadable = copy(sandbox, "clean", "prompt-unreadable")
    (unreadable / "loop").symlink_to(unreadable / "loop")
    for name, below in {"link-loop": "loop", "below-a-link-loop": "loop/x", "name-too-long": "a" * 300, "path-too-long": "a/" * 3000, "not-there": "no-such-folder/x", "a-file": "archcheck.toml"}.items():
        add("prompt", name, {"cwd": f"{unreadable}/{below}"})

    svc = copy(sandbox, "python", "cli-link")
    (svc / "src/ordering/domain/notes.txt").symlink_to("order.py")
    check("cli:file-and-its-link-once", svc, ["src/ordering/domain/order.py", "src/ordering/domain/notes.txt"])
    check("cli:typescript-without-node", FX / "typescript", [], without_node)
    check("cli:typescript-file-without-node", FX / "typescript", ["src/ordering/domain/order.ts", "src/utils/format.ts"], without_node)
    # 아래 TypeScript 시나리오는 Rust 판이 컴파일러를 흉내 내던 때(5~13차 리뷰) 두 판이 갈린 꼴이다. 지금은 두 판이 같은 스크립트로
    # 같은 컴파일러를 돌리므로 전부 같아야 한다(설계 7.3절).
    # JSDoc: tsc 는 타입과 @import 의 모듈 자리만 읽는다. 설명 글과 @example 속의 import("x") 는 의존이 아니다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-prose")
    (svc / "src/ordering/domain/prose.ts").write_text('/**\n * @returns 저장은 import("../infrastructure/db") 가 맡는다.\n * @example\n * const pg = await import("pg");\n */\nexport const a = 1;\n', encoding="utf-8")
    check("cli:jsdoc-import-outside-a-type", svc, ["src/ordering/domain/prose.ts"])
    # 내보내는 이름, 템플릿 타입 안팎의 문자열, 이스케이프로 적은 모듈 이름.
    svc = copy(sandbox, "typescript", "cli-jsdoc-strings")
    strings = "/** @import { 'a-b' as A } from './order.js' */\nlet a;\n/** @type {`id-${import(\"../infrastructure/template.js\").ID}`} */\nlet b;\n/** @type {`${`}` | import('../infrastructure/nested.js').T}`} */\nlet c;\nexport { a, b, c };\n"
    (svc / "src/ordering/domain/strings.ts").write_text(strings, encoding="utf-8")
    escaped = "/** @type {import('\\u{2e}\\u002e/infrastructure/escape.js').T} */\nlet d;\n/** @import { E } from \"../infra\\u{0000073}tructure/escape.js\" */\nexport { d };\n"
    (svc / "src/ordering/domain/escaped.ts").write_text(escaped, encoding="utf-8")
    check("cli:jsdoc-string-that-is-not-a-module", svc, ["src/ordering/domain/strings.ts", "src/ordering/domain/escaped.ts"])
    # JSDoc 안의 빈 catch. tsc 가 빈 것으로 읽는 깨진 catch 는 L01 이고, tsc 가 읽지 않는 @example 의 빈 catch 는 아니다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-catch")
    (svc / "src/ordering/domain/broken.ts").write_text("/** @import X from () => { try {} catch (e) { private foo } } */\nexport const a = 1;\n", encoding="utf-8")
    (svc / "src/ordering/domain/example.ts").write_text("/**\n * @example\n * try { f() } catch (e) {}\n */\nexport const b = 1;\n", encoding="utf-8")
    check("cli:jsdoc-empty-catch", svc, ["src/ordering/domain/broken.ts", "src/ordering/domain/example.ts"])
    # tsc 는 JSDoc 하나를 같은 자리에서 시작하는 노드마다 붙인다(문장, 화살표 함수, 매개변수). 두 판 모두 붙은 수만큼 같은 위반을 낸다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-nodes")
    (svc / "src/ordering/domain/nodes.ts").write_text("/** @type {import('pg')} */\nx => 0;\n", encoding="utf-8")
    check("cli:jsdoc-on-several-nodes", svc, ["src/ordering/domain/nodes.ts"])
    # 이름을 이스케이프로 적은 코드. tsc 는 `\\u{...}` 앞의 글자를 버리고 읽는다.
    svc = copy(sandbox, "typescript", "cli-escaped-name")
    (svc / "src/ordering/domain/escaped_name.ts").write_text("re\\u0071bad\\u{75}ire('pg');\n", encoding="utf-8")
    check("cli:require-written-with-escapes", svc, ["src/ordering/domain/escaped_name.ts"])
    (svc / "src/ordering/domain/escaped_binding.ts").write_text("export const \\u0061 = 1;\n", encoding="utf-8")
    check("cli:name-written-with-escapes", svc, ["src/ordering/domain/escaped_binding.ts"])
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
        "cli:name-letter-tsc-does-not-know": ("new_letter.ts", "export const aᲉ = 1;\n"),
        "cli:name-letter-tsc-does-not-know-in-jsdoc": ("new_letter_in_jsdoc.js", "/** @type {AᲉ} */\nexport const a = 1;\n"),
    }
    for scenario, (name, text) in two_readings.items():
        (svc / "src/ordering/domain" / name).write_text(text, encoding="utf-8")
        check(scenario, svc, [f"src/ordering/domain/{name}"])
    # 태그가 1400개인 JSDoc 주석(32 KiB 초과). 길이 한도는 없다.
    svc = copy(sandbox, "typescript", "cli-jsdoc-long")
    (svc / "src/ordering/domain/long_comment.js").write_text("/**\n" + " * @param {string} a 설명\n" * 1400 + " */\nexport const a = 1;\n", encoding="utf-8")
    check("cli:jsdoc-comment-past-the-limit", svc, ["src/ordering/domain/long_comment.js"])
    # 컴파일러가 스택을 다 써서 죽는 파일은 여기서 비교하지 않는다. node 가 남기는 글이 실행마다 달라(같은 판을 두 번 돌려도 다르다)
    # 바이트 비교가 되지 않는다. 같은 계약을 두 판의 테스트가 본다(Rust crates/app/tests/check.rs, Python tests/test_archcheck.py).
    # 짝 없는 서로게이트가 든 모듈 이름. Rust 의 문자열은 그 값을 담지 못한다. 두 판 모두 그 파일만 A12 로 알린다.
    svc = copy(sandbox, "typescript", "cli-unpaired-surrogate")
    (svc / "src/ordering/domain/surrogate.ts").write_text("/** @type {import('pg/\\uD800/x')} */\nexport const a = 1;\n", encoding="utf-8")
    check("cli:unpaired-surrogate-in-a-module-name", svc, ["src/ordering/domain/surrogate.ts"])
    # 대상 버전(3.10)보다 뒤에 표준 라이브러리에 들어온 모듈(tomllib 은 3.11). Python 판은 돌리는 Python 의 표를 쓴다(23차 리뷰 5번).
    svc = copy(sandbox, "python_old", "cli-stdlib-newer")
    (svc / "src/ordering/domain/newer.py").write_text("import tomllib\n")
    check("cli:python-module-newer-than-the-target", svc, ["src/ordering/domain/newer.py"])
    # 버전을 적지 않은 루트에서 3.11 뒤에 들어온 모듈(profiling 은 3.15). Python 판은 3.11~3.14 로 돌리면 막았다(24차 리뷰 6번).
    svc = copy(sandbox, "python", "cli-stdlib-no-version")
    (svc / "src/ordering/domain/newer.py").write_text("import profiling\n")
    check("cli:python-module-newer-than-the-oldest-runtime", svc, ["src/ordering/domain/newer.py"])
    check("cli:config-from-another-folder", HARNESS / "tests", ["--config", str(FX / "python" / "archcheck.toml")])
    check("cli:no-config", sandbox / "lone", [])
    check("cli:self-check", HARNESS, [])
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
    return [new_service_scenario(sides, sandbox, *plan) for plan in plans]


def update_scenario(sides: Sides, sandbox: Path, name: str, steps: list[tuple], manifest: str | None = None, env: dict | None = None, prepare=None) -> Scenario:
    """새 버전 알림의 두 훅. 판마다 자기 플러그인 폴더(Python 은 hooks/update_notice.py, Rust 는 bin/bcode)를 두고, 같은 경로의
    실행 폴더를 새로 만들어 가짜 curl 로 돈다. 단계는 ("notice",), ("refresh", curl 이 낼 글 또는 None), ("age",) 다.
    기록 폴더와 curl 이 받은 인자도 단계마다 비교한다."""
    base = sandbox / "update" / name
    root = base / "run"
    for side in ("python", "rust"):
        plugin = base / side
        for folder in ("hooks", "bin", ".claude-plugin"):
            (plugin / folder).mkdir(parents=True)
        shutil.copy(HARNESS / "hooks" / "update_notice.py", plugin / "hooks")
        shutil.copy(sides.bcode, plugin / "bin" / "bcode")
        if manifest is not None:
            (plugin / ".claude-plugin" / "plugin.json").write_text(manifest, encoding="utf-8")

    def run(side: str) -> Outcome:
        if os.path.lexists(root):
            shutil.rmtree(root)
        (root / "bin").mkdir(parents=True)
        curl = root / "bin" / "curl"
        curl.write_text(f'#!/bin/sh\necho "$@" >> "{root}/calls"\n[ -f "{root}/answer" ] || exit 6\ncat "{root}/answer"\n')
        curl.chmod(0o755)
        if prepare:
            prepare(root)
        hook = [sys.executable, str(base / side / "hooks" / "update_notice.py")] if side == "python" else [str(base / side / "bin" / "bcode"), "hook"]
        variables = {"PATH": f"{root / 'bin'}:/usr/bin:/bin", "CLAUDE_PLUGIN_DATA": str(root / "data")} | (env or {})
        done, trees = [], []
        for kind, *value in steps:
            if kind == "age":
                old = time.time() - 25 * 3600
                for asked in (root / "data").rglob("asked"):
                    os.utime(asked, (old, old))
                continue
            if kind == "refresh":
                (root / "answer").unlink(missing_ok=True)
                if value[0] is not None:
                    (root / "answer").write_text(value[0], encoding="utf-8")
                cmd = [*hook, "--refresh"] if side == "python" else [*hook, "update-refresh"]
            else:
                cmd = hook if side == "python" else [*hook, "update-notice"]
            done.append(execute(cmd, root, b"{}", variables))
            trees.append(tree_of(root))
        return outcome(done, root, tuple(trees))

    return Scenario(f"update:{name}", run)


def update_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    repository = "https://github.com/ghingtae/tool-rust-blueprint-bcode"

    def manifest(**fields: object) -> str:
        return json.dumps({"version": "1.2.3", "repository": repository} | fields)

    def session(answer: str | None) -> list[tuple]:
        return [("refresh", answer), ("notice",), ("age",)]

    def version(text: str) -> str:
        return json.dumps({"version": text})

    def data_is_a_file(root: Path) -> None:
        (root / "data").write_text("")

    def data_is_a_dangling_link(root: Path) -> None:
        (root / "data").symlink_to("nowhere/at/all")

    def asked_is_a_folder(root: Path) -> None:
        asked = root / "data" / "versions" / "ghingtae@tool-rust-blueprint-bcode" / "asked"
        asked.mkdir(parents=True)
        os.utime(asked, (0, 0))

    plans = [
        ("newer-then-older-then-offline", [*session(version("99.10.0")), *session(version("99.0.0")), *session(None)], {}),
        ("same-and-older", [*session(version("1.2.3")), *session(version("0.0.9")), *session(version("01.2.3"))], {}),
        ("broken-answers", [s for a in ("", "<html>", "[]", "null", '{"version": 3}', '{"version": "1.0.0\\u001b[31m"}', '\ufeff{"version": "9.0.0"}', '{"version": "9.0.0"} x', '{"version": "9.0.0\\n"}') for s in session(a)], {}),
        ("leading-zero-is-shown-as-written", [("refresh", version("0099.000001.0")), ("notice",)], {}),
        ("once-a-day", [("refresh", None), ("refresh", version("9.9.9")), ("notice",)], {}),
        ("notice-without-a-record", [("notice",)], {}),
        ("own-version-unreadable", [("refresh", version("9.9.9")), ("notice",)], {"manifest": manifest(version="0.2.4-rc.1")}),
        ("own-version-missing", [("refresh", version("9.9.9")), ("notice",)], {"manifest": json.dumps({"repository": repository})}),
        ("another-repository-host", [("refresh", version("9.9.9")), ("notice",)], {"manifest": manifest(repository="https://example.com/a/b")}),
        ("repository-not-a-string", [("refresh", version("9.9.9")), ("notice",)], {"manifest": manifest(repository={"url": repository})}),
        ("manifest-is-not-json", [("refresh", version("9.9.9")), ("notice",)], {"manifest": "{"}),
        ("manifest-is-missing", [("refresh", version("9.9.9")), ("notice",)], {"manifest": None}),
        ("traffic-turned-off", [("refresh", version("9.9.9")), ("notice",)], {"env": {"CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}}),
        ("no-data-folder", [("refresh", version("9.9.9")), ("notice",)], {"env": {"CLAUDE_PLUGIN_DATA": ""}}),
        ("data-is-a-file", [("refresh", version("9.9.9")), ("notice",)], {"prepare": data_is_a_file}),
        ("data-is-a-dangling-link", [("refresh", version("9.9.9")), ("notice",)], {"prepare": data_is_a_dangling_link}),
        ("asked-cannot-be-written", [("refresh", version("9.9.9")), ("notice",)], {"prepare": asked_is_a_folder}),
    ]
    return [update_scenario(sides, sandbox, name, steps, **({"manifest": manifest()} | options)) for name, steps, options in plans]


def repo_scenarios(sides: Sides, repos: list[Path], sandbox: Path) -> list[Scenario]:
    out = []
    for repo in repos:
        if not (repo / "archcheck.toml").is_file():
            stop(f"archcheck.toml 이 없는 레포다: {repo}")
        head = subprocess.run(["git", "-C", str(repo), "rev-parse", "--short", "HEAD"], capture_output=True, text=True)
        commit = head.stdout.strip() if head.returncode == 0 else "커밋없음"
        out.append(check_scenario(sides, f"repo:{repo.resolve().name}@{commit}/check-all", repo, [], sandbox))
    return out


# test_evidence.py 의 명령. 병합 확인 훅(`evidence.sh gate`)과 `bcode hook merge-gate` 에 똑같이 넣는다.
MERGE_COMMANDS = [
    "gh pr merge", "gh  pr  merge 7 --squash", "gh\tpr\tmerge 7", "gh pr \\\n  merge 7", "gh 'pr' merge 7", "gh -R o/r pr merge 7", "gh pr -R o/r merge 7",
    "git fetch && gh pr merge 7", "set -e\ngh pr merge 7", "bash -c 'gh pr merge 7'", "GH_PAGER= gh pr merge 7", "if true; then gh pr merge 7; fi",
    "/opt/homebrew/bin/gh pr merge 7", "time gh pr merge 7", "timeout 120 gh pr merge 7", "! gh pr merge 7", "sudo env A=1 gh pr merge 7", "\\gh pr merge 7",
    'eval "gh pr merge 7"', "$(which gh) pr merge 7", 'echo "$(gh pr merge 7)"', "bash <<'EOF'\ngh pr merge 7\nEOF", "cat <<'EOF'\n글\nEOF\ngh pr merge 7",
    "gh pr merge 7 --body \"$(cat <<'EOF'\n그대로 합친다\nEOF\n)\"", "cat <<EOF | sh\ngh pr merge 1\nEOF", "sh -s -- a <<EOF\ngh pr merge 1\nEOF",
    "python3 -c \"import os; os.system('gh pr merge 1')\"", "echo 'gh pr merge 1' | sh", "sh <<< 'gh pr merge 1'", "bash <(echo 'gh pr merge 1')",
    "watch -n 5 'gh pr merge 1'", "alias m='gh pr merge'; m 1", "gh pr merge>out.txt", "gh pr m'erge' 1", "gh api -X PUT repos/o/r/pulls/$N/merge",
    "gh api graphql -f query='mutation { mergePullRequest(input: {}) { clientMutationId } }'",
    "git merge main", "gh pr view 7 --json mergeCommit", "gh pr list; git merge x", "ls", 'grep -rn "gh pr merge" Docs', 'git commit -m "gh pr merge 앞에서 묻는다"',
    'gh pr create --title "pr merge gate" --body x', "sh /x/scripts/evidence.sh merge 7 --merge", 'echo "a; gh pr merge 7"',
    "sh scripts/evidence.sh saw 'gh pr merge 를 막았다' '물었다'", "python3 - <<'EOF'\nprint('gh pr merge 를 적은 글')\nEOF",
    "bash tests/run.sh; git commit -m 'gh pr merge 를 막는다'", "echo '<<a ' " + "<<a " * 5000,
    "git commit -m \"$(cat <<'EOF'\n제목\n\ngh pr merge 를 바로 쓰면 묻는다\nEOF\n)\"", "cat > Docs/merge.md <<'EOF'\n```bash\ngh pr merge 7 --merge\n```\nEOF",
    "gh pr merge 7 --body 'cd 를 고쳤다. -R 도'", "cd ~nouser_zz && gh pr merge 1", "gh api graphql -f query='mutation { mergePullRequest }'", "env -C $BCODE gh pr merge 1",
]


def merge_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    """bcode 를 쓰는 레포, 쓰지 않는 레포, 레포가 아닌 폴더에서 같은 명령을 넣는다."""
    top = sandbox / "merge-gate"
    used, unused, outside = top / "내 레포", top / "남의 레포", top / "다른 곳"
    for folder in (used, unused, outside):
        folder.mkdir(parents=True)
    for repo in (used, unused):
        git(repo, "init", "-q")
    (used / "archcheck.toml").write_text("")

    def gate(name: str, stdin: bytes) -> Scenario:
        commands = {"python": ["sh", str(HARNESS / "scripts" / "evidence.sh"), "gate"], "rust": sides.hook("rust", "merge-gate")}
        return Scenario(f"hook:merge-gate:{name}", lambda side: outcome([execute(commands[side], HARNESS, stdin)], sandbox))

    def event(command: object, cwd: object) -> bytes:
        return json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": cwd}, ensure_ascii=False).encode()

    moves = [
        f"cd '{used}' && gh pr merge 7", "cd $REPO && gh pr merge 7", f'pushd "{used}"; gh pr merge 7', "gh pr merge 7 -R o/r", "GH_REPO=o/r gh pr merge 7",
        "gh pr merge https://github.com/o/r/pull/7", f"cd {str(used).replace(' ', chr(92) + ' ')} && gh pr merge 7", f"cd '{used.name}' && gh pr merge 7",
        "cd .. && gh pr merge 7", "cd ~ && gh pr merge 7", "cd -- . && gh pr merge 7", "cd no-such && gh pr merge 7", "git -C . log; gh pr merge 7",
    ]
    out = []
    for where, cwd in (("used", used), ("unused", unused), ("outside", outside), ("parent", top)):
        out += [gate(f"{where}-{n}", event(command, str(cwd))) for n, command in enumerate(MERGE_COMMANDS + moves)]
    unread = {
        "no-gh": b"not json", "bare-gh": b"gh", "input-is-text": b'{"tool_input": "gh"}', "command-is-list": b'{"tool_input": {"command": ["gh"]}}',
        "list": b'["gh"]', "bom": b"\xef\xbb\xbf" + event("gh pr view", str(used)),
        "escaped-gh": b'{"tool_input": {"command": "g\\u0068 pr merge"}}', "cwd-number": event("gh pr merge", 3), "cwd-null": event("gh pr merge", None),
        "cwd-zero": event("gh pr merge", 0), "cwd-empty": event("gh pr merge", ""), "cwd-missing-folder": event("gh pr merge", str(top / "no")),
        "cwd-ignored-without-a-merge": event("gh pr view", 3),
    }
    return out + [gate(name, stdin) for name, stdin in unread.items()]


# `evidence.sh` 의 passed() 만 떼어 돌린다. C 로케일이 Linux 와 Git Bash 의 tr, grep 이 하는 일이다.
PASSED = r'''eval "$(sed -n '/^passed()/,/^}/p' "$0")"; passed "$1"'''
REPORTS = [
    "결함이 없다\n\n머지해도 된다\n", "머지해도 된다고 보기 어렵다\n고치고 머지\n", "결함이 둘 있다\n\n머지해도 된다고 보기 어렵다\n",
    '결론: "머지해도 된다" 가 아니라 "고치고 머지" 다.\n', '"merge_ready": true 를 찾는다\n\n고치고 머지\n', '{"merge_ready": false, "why": "\\"merge_ready\\": true"}',
    '{ "merge_ready": true 를 찾는다\n\n고치고 머지\n', "", "**머지해도 된다**\n\n", "머지해도 된다.", '{"merge_ready": true, "findings": []}', ' \n\t{"merge_ready": true}\n',
    '{"merge_ready": 1}', '{"merge_ready": "true"}', '{"merge_ready": true} x', '{"merge_ready": false, "merge_ready": true}', "\ufeff머지해도 된다", "\ufeff{}",
    "머지해도 된다\r\n\r\n", "머지해도\u00a0된다", "머지해도 된다\n\u3000\n", "\u00a0{\"merge_ready\": true}", "머지해도 된다\n\v\f\n", "머지해도 된다\n\0\n",
    "\f{\"merge_ready\": true}", "고치고\r머지해도 된다", "머지 해도 . * 된다", "머지해도 된다!", "> 머지해도 된다",
]


def verdict_scenarios(sides: Sides, sandbox: Path) -> list[Scenario]:
    env = {**os.environ, "LC_ALL": "C"}
    out = []
    for n, text in enumerate([t.encode() for t in REPORTS] + [b"\xff\n\xeb\xa8\xb8\n", "머지해도 된다\n".encode() + b"\xff\n", b"\xff\n" + "머지해도 된다\n".encode()]):
        report = sandbox / f"report-{n}"
        report.write_bytes(text)
        commands = {"python": ["sh", "-c", PASSED, str(HARNESS / "scripts" / "evidence.sh"), str(report)], "rust": [sides.bcode, "review-verdict", str(report)]}
        out.append(Scenario(f"cli:review-verdict:{n}", lambda side, commands=commands: outcome([execute(commands[side], HARNESS, env=env)], sandbox)))
    return out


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


def toml_bytes(data: bytes) -> str:
    """바이트를 TOML 값으로. UTF-8 글이면 한 줄 문자열(제어 문자는 이스케이프), 아니면 base64. 읽으면 같은 바이트가 된다."""
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return f'{{ base64 = "{base64.b64encode(data).decode()}" }}'
    escapes = {'"': '\\"', "\\": "\\\\", "\n": "\\n", "\r": "\\r", "\t": "\\t"}
    return '"' + "".join(escapes.get(c) or (f"\\u{ord(c):04X}" if ord(c) < 0x20 or ord(c) == 0x7F else c) for c in text) + '"'


def bytes_of(value: object) -> bytes | None:
    if isinstance(value, str):
        return value.encode("utf-8")
    if isinstance(value, dict) and value.keys() == {"base64"} and isinstance(value["base64"], str):
        try:
            return base64.b64decode(value["base64"], validate=True)
        except ValueError:
            return None
    return None


def steps_of(value: object) -> tuple[Step, ...] | None:
    """[{ code = 0, stdout = "...", stderr = "..." }, ...] 를 단계 목록으로. 꼴이 아니면 None."""
    if not isinstance(value, list) or not value:
        return None
    out = []
    for s in value:
        if not isinstance(s, dict) or s.keys() != {"code", "stdout", "stderr"} or type(s["code"]) is not int:
            return None
        stdout, stderr = bytes_of(s["stdout"]), bytes_of(s["stderr"])
        if stdout is None or stderr is None:
            return None
        out.append(Step(s["code"], stdout, stderr))
    return tuple(out)


def load_expected(path: Path) -> list[dict]:
    """[[diff]] 목록. scenario 는 이름 글로, python, rust 는 Step 의 튜플로 바꿔 둔다. 꼴이 틀리면 한 문장으로 알리고 2 로 끝난다."""
    if not path.is_file():
        stop(f"의도된 차이 목록이 없다: {path}")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, RecursionError) as e:  # ValueError 는 TOML 문법, UTF-8, 정수 자릿수 한도를 함께 받는다
        stop(f"{path.name} 를 읽을 수 없다: {type(e).__name__}: {e}")
    if data.keys() - {"diff"}:
        stop(f"{path.name} 에는 [[diff]] 만 둔다: {sorted(data.keys() - {'diff'})}")
    diffs = data.get("diff", [])
    if not isinstance(diffs, list) or not all(isinstance(d, dict) for d in diffs):
        stop(f"{path.name} 의 diff 는 [[diff]] 표의 배열이다: {diffs!r}")
    for d in diffs:
        name = bytes_of(d.get("scenario"))
        if d.keys() != {"scenario", "class", "approved", "note", "python", "rust"} or not isinstance(d["class"], str) or d["class"] not in CLASSES or not isinstance(d["note"], str) or name is None:
            stop(f'{path.name} 의 [[diff]] 는 scenario, class, approved, note, python, rust 를 갖는다(scenario 는 글이거나 {{ base64 = "..." }}, class 는 정한 분류의 글, note 는 글): {d}')
        d["scenario"] = name.decode("utf-8", "surrogateescape")
        if not approval_is_well_formed(d["approved"]):
            stop(f'{path.name} 의 [[diff]] 의 approved 는 false 이거나 {{ on = 2026-12-28, by = "계정" }} 이다. on 은 날짜 값, by 는 GitHub 계정 이름이다. 사정은 note 에 글로 적는다: {d["scenario"]}')
        for side in ("python", "rust"):
            steps = steps_of(d[side])
            if steps is None:
                stop(f'{path.name} 의 [[diff]] {d["scenario"]} 의 {side} 는 [{{ code = 정수, stdout = 바이트, stderr = 바이트 }}, ...] 이다. 바이트는 UTF-8 글이거나 {{ base64 = "..." }} 다')
            d[side] = steps
        if d["python"] == d["rust"]:
            stop(f'{path.name} 의 [[diff]] {d["scenario"]} 는 두 판의 출력이 같다')
    names = Counter(d["scenario"] for d in diffs)
    if any(n > 1 for n in names.values()):
        stop(f"{path.name} 에 시나리오 하나에 [[diff]] 가 둘 이상이다: {[n for n, c in names.items() if c > 1]}")
    return diffs


def suggestion(s: Scenario) -> str:
    def side(steps: tuple[Step, ...]) -> str:
        return "[\n" + "".join(f"  {{ code = {x.code}, stdout = {toml_bytes(x.stdout)}, stderr = {toml_bytes(x.stderr)} }},\n" for x in steps) + "]"

    return f'[[diff]]\nscenario = {toml_bytes(s.name.encode("utf-8", "surrogateescape"))}\nclass = "?"\napproved = false\nnote = "?"\npython = {side(s.results["python"].steps)}\nrust = {side(s.results["rust"].steps)}\n'


def where_they_part(py: tuple[Step, ...], rs: tuple[Step, ...], left: str = "python", right: str = "rust") -> str:
    """사람이 읽을 차이 위치. 판정에는 쓰지 않는다."""
    if len(py) != len(rs):
        return f"단계 수가 다르다: {left} {len(py)}, {right} {len(rs)}"
    for number, (a, b) in enumerate(zip(py, rs), 1):
        if a.code != b.code:
            return f"단계 {number} 의 종료 코드: {left} {a.code}, {right} {b.code}"
        for stream in ("stdout", "stderr"):
            x, y = getattr(a, stream), getattr(b, stream)
            if x != y:
                at = next((i for i, (p, q) in enumerate(zip(x, y)) if p != q), min(len(x), len(y)))
                start = max(0, at - 40)
                return f"단계 {number} 의 {stream} {at}번째 바이트부터: {left} {x[start:at + 80]!r}, {right} {y[start:at + 80]!r}"
    return ""


def compare(s: Scenario, diffs: list[dict], used: set[int]) -> list[str]:
    """예외 밖의 차이를 돌려준다. 쓴 예외는 used 에 id 로 남긴다."""
    py, rs = s.results["python"], s.results["rust"]
    problems = [f"{side} 판의 출력에 원래 {TOKEN.decode()} 가 있어 임시 폴더 경로를 바꾼 것과 가리지 못한다" for side, o in (("python", py), ("rust", rs)) if o.token_was_there]
    if py.trees != rs.trees:
        number = next(i for i, (a, b) in enumerate(zip(py.trees, rs.trees), 1) if a != b)
        problems.append(f"단계 {number} 뒤에 남은 파일, 폴더, 링크가 다르다")
    if py.steps != rs.steps:
        hit = next((d for d in diffs if d["scenario"] == s.name), None)
        if hit is None:
            problems.append(where_they_part(py.steps, rs.steps))
        elif (hit["python"], hit["rust"]) != (py.steps, rs.steps):
            for side, written, actual in (("python", hit["python"], py.steps), ("rust", hit["rust"], rs.steps)):
                if written != actual:
                    problems.append(f"[[diff]] 에 적힌 {side} 판의 출력이 실제와 바이트까지 같지 않다. " + where_they_part(written, actual, "적힌 것", "실제"))
        else:
            used.add(id(hit))
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description="두 판의 CLI 와 훅 출력을 바이트 그대로 비교한다")
    ap.add_argument("repos", nargs="*", type=Path)
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "debug" / "bcode")
    ap.add_argument("--expected", type=Path, default=HARNESS / "Parity" / "expected_diffs.toml")
    ap.add_argument("--min-scenarios", type=int, default=1)
    ap.add_argument("--only")
    ap.add_argument("--suggest", action="store_true")
    ap.add_argument("--unapproved", action="store_true")
    a = ap.parse_args()
    # 이름은 UTF-8 바이트를 surrogateescape 로 푼 글이다. 출력도 그 방식으로 되돌려 로케일, PYTHONIOENCODING 과 무관하게 원래 바이트를 쓴다(22차 리뷰 3번).
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="surrogateescape")
    if a.unapproved:
        waiting = unapproved(load_expected(a.expected))
        for d in waiting:
            print(f"미승인 예외 {d['scenario']} ({d['class']})")
        print(f"미승인 예외 {len(waiting)}건. 승인하면 approved 를 {{ on = 날짜, by = \"GitHub 계정\" }} 으로 고쳐 적는다. 누가 승인할 수 있는지는 브랜치 보호와 CODEOWNERS 가 정한다(설계 9.3절).")
        return 1 if waiting else 0
    if not a.bin.is_file():
        stop(f"비교할 실행 파일이 없다: {a.bin}. 먼저 cargo build -p bcode 를 돌린다")
    if os.name == "nt":
        stop("이 비교는 macOS 와 Linux 에서만 돌린다. 시나리오가 심볼릭 링크를 만든다")
    if not shutil.which("node") or not (HARNESS / "node_modules" / "typescript").is_dir() or not shutil.which("git"):
        stop("Python 판이 TypeScript 를 읽으려면 node 와 node_modules/typescript 가, 훅 시나리오에는 git 이 필요하다(npm ci)")
    diffs = load_expected(a.expected)
    sides = Sides(a.bin.resolve())

    with tempfile.TemporaryDirectory() as tmp:
        sandbox = Path(tmp).resolve()
        if a.repos:
            scenarios = repo_scenarios(sides, a.repos, sandbox)
        else:
            scenarios = fixture_scenarios(sides, sandbox) + hook_scenarios(sides, sandbox) + new_service_scenarios(sides, sandbox) + docs_scenarios(sides, sandbox)
            scenarios += merge_scenarios(sides, sandbox) + verdict_scenarios(sides, sandbox)
            scenarios += update_scenarios(sides, sandbox)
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
        problems = compare(s, diffs, used)
        if problems:
            failed += 1
            print(f"다르다 {s.name}")
            for p in problems:
                print(f"    {p}")
            if s.results["python"].steps != s.results["rust"].steps:
                suggestions.append(suggestion(s))
        elif hit := next((d for d in diffs if id(d) in used and d["scenario"] == s.name), None):
            if is_approved(hit):
                approved += 1
            else:
                waiting += 1
                print(f"미승인 차이 {s.name}")
    ran = {s.name for s in scenarios}
    stale = [d for d in diffs if id(d) not in used and (not a.only and not a.repos or d["scenario"] in ran)]
    for d in stale:
        print(f"쓰이지 않은 예외 {d['scenario']}")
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
