#!/usr/bin/env python3
"""새 서비스 레포를 팀 공통 구조로 시작한다.

    new_service.py DIR --name shop-web --summary "온라인 상점 웹" --lang typescript --root src \
        --context academy=학원과 소속 --context report=리포트 [--alias @/=] [--python 3.12] \
        [--generated "src/*/adapter/outbound/generated/**"] [--org ghingtae] [--harness-ref v0.2.1] \
        [--with-claude-settings]

archcheck.toml, CLAUDE.md, .github/workflows/arch.yml 을 만들고 소스 루트에 .gitkeep 을 둔다.
.claude/settings.json(권한 규칙)은 --with-claude-settings 를 줄 때만 만든다. 이 파일은 보호 파일(A10)
이므로 사람이 직접 이 옵션을 준다. 이미 있는 파일은 덮어쓰지 않고, 중간에 실패하면 이번에 만든 파일을 지운다.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

COMMANDS = {
    "rust": ("cargo build --workspace", "cargo test --workspace"),
    "python": ("python -m build", "python -m pytest"),
    "typescript": ("npm run build", "npm test"),
    "kotlin": ("./gradlew assemble", "./gradlew test"),
    "swift": ("swift build", "swift test"),
}


def toml_list(items: list[str]) -> str:
    return "[" + ", ".join(json.dumps(i, ensure_ascii=False) for i in items) + "]"


def render_config(a: argparse.Namespace, contexts: list[str]) -> str:
    lines = [f"contexts = {toml_list(contexts)}"]
    if a.generated:
        lines.append(f"generated = {toml_list(a.generated)}")
    lines += ["", "[[root]]", f'path = "{a.root}"', f'lang = "{a.lang}"']
    if a.python:
        lines.append(f'python = "{a.python}"')
    if a.alias:
        pairs = ", ".join(f"{json.dumps(k)} = {json.dumps(v)}" for k, v in (p.split("=", 1) for p in a.alias))
        lines.append(f"alias = {{ {pairs} }}")
    return "\n".join(lines) + "\n"


class TemplateError(Exception):
    """플러그인에 든 템플릿이 기대한 꼴이 아니다. 사용자의 입력이 아니라 bcode 의 결함이다."""


def folder_names() -> str:
    """templates/CLAUDE.md 의 `## 폴더 이름` 절. 제목 줄부터 다음 `## ` 제목 앞까지이고 끝의 빈 줄은 뺀다."""
    text = (HARNESS / "templates" / "CLAUDE.md").read_text(encoding="utf-8")
    start = text.find("\n## 폴더 이름\n") + 1
    if not start:
        raise TemplateError("templates/CLAUDE.md 에 ## 폴더 이름 절이 없다")
    end = text.find("\n## ", start)
    return text[start : end if end != -1 else len(text)].rstrip()


def render_claude(a: argparse.Namespace, contexts: list[tuple[str, str]]) -> str:
    build, test = COMMANDS[a.lang]
    ctx_lines = "\n".join(f"- `{name}`: {desc}" if desc else f"- `{name}`" for name, desc in contexts)
    return f"""# {a.name}

{a.summary}

이 레포는 팀 공통 아키텍처를 쓴다. 코드를 쓰기 전에 bcode 의 arch 스킬을 읽는다.
규칙은 서비스 크기와 관계없이 같고, 예외를 두지 않는다.

## 컨텍스트

소스 루트는 `{a.root}` 다. 컨텍스트를 더하면 `archcheck.toml` 에도 더한다.

{ctx_lines}

{folder_names()}

## 명령

- 빌드: `{build}`
- 테스트: `{test}`
- 구조 검사: `python3 <blueprint>/archcheck/archcheck.py`
"""


SAFE_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
SAFE_REF = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._/-]*$")
SAFE_PATH = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$")


def render_workflow(org: str, ref: str) -> str:
    text = (HARNESS / "templates" / "arch.yml").read_text(encoding="utf-8")
    return text.replace("<조직>", org).replace("v0.2.1", ref)


def render_settings(org: str, ref: str) -> str:
    data = json.loads((HARNESS / "templates" / "settings.json").read_text(encoding="utf-8"))
    source = data["extraKnownMarketplaces"]["blueprint"]["source"]
    source["repo"] = f"{org}/blueprint"
    source["ref"] = ref
    return json.dumps(data, ensure_ascii=False, indent=2) + "\n"


def check_inputs(a: argparse.Namespace) -> str | None:
    if not SAFE_NAME.match(a.org) or not SAFE_NAME.match(a.name):
        return "--org 와 --name 은 영문, 숫자, ., _, - 만 쓴다"
    if not SAFE_REF.match(a.harness_ref):
        return "--harness-ref 는 영문, 숫자, ., _, /, - 만 쓴다"
    for path in [a.root, *a.generated]:
        if not SAFE_PATH.match(path.replace("*", "x")) or ".." in path.split("/") or path.startswith("/"):
            return f"경로 '{path}' 는 레포 안의 상대 경로여야 하고 영문, 숫자, _, ., /, - 만 쓴다"
    return None


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="new_service")
    ap.add_argument("dir", type=Path)
    ap.add_argument("--name", required=True)
    ap.add_argument("--summary", required=True)
    ap.add_argument("--lang", required=True, choices=sorted(COMMANDS))
    ap.add_argument("--root", required=True)
    ap.add_argument("--context", action="append", required=True, help="이름=설명")
    ap.add_argument("--python")
    ap.add_argument("--alias", action="append", default=[])
    ap.add_argument("--generated", action="append", default=[])
    ap.add_argument("--org", default="ghingtae", help="blueprint 레포를 가진 GitHub 계정. 포크해 쓸 때만 바꾼다")
    ap.add_argument("--harness-ref", default="v0.2.1")
    ap.add_argument("--with-claude-settings", action="store_true")
    a = ap.parse_args(argv)
    for stream in (s for s in (sys.stdout, sys.stderr) if hasattr(s, "reconfigure")):
        stream.reconfigure(errors="backslashreplace")
    problem = check_inputs(a)
    if problem:
        print(f"new_service: {problem}", file=sys.stderr)
        return 1

    contexts = [(c.split("=", 1) + [""])[:2] for c in a.context]
    try:
        guide = render_claude(a, contexts)
    except TemplateError as e:
        print(f"new_service: 템플릿을 읽지 못했다. bcode 의 결함이다: {e}", file=sys.stderr)
        return 1
    files = {
        "archcheck.toml": render_config(a, [n for n, _ in contexts]),
        "CLAUDE.md": guide,
        ".github/workflows/arch.yml": render_workflow(a.org, a.harness_ref),
        f"{a.root}/.gitkeep": "",
    }
    if a.with_claude_settings:
        files[".claude/settings.json"] = render_settings(a.org, a.harness_ref)
    try:
        ac.load_config_from_text(files["archcheck.toml"], a.dir / "archcheck.toml", require_roots=False)
    except ac.ConfigError as e:
        print(f"new_service: 설정이 규칙에 맞지 않는다: {e}", file=sys.stderr)
        return 1
    try:
        encoded = {rel: text.encode("utf-8") for rel, text in files.items()}
    except UnicodeEncodeError as e:
        print(f"new_service: 입력에 UTF-8 로 쓸 수 없는 문자가 있어 아무것도 만들지 않았다: {e}", file=sys.stderr)
        return 1
    # 같은 입력으로 만든 파일은 그대로 두고(다시 돌려도 같은 결과), 내용이 다른 파일이 하나라도 있으면 아무것도 만들지 않는다.
    try:
        same = {rel for rel, data in encoded.items() if (a.dir / rel).is_file() and (a.dir / rel).read_bytes() == data}
    except OSError as e:
        print(f"new_service: 이미 있는 파일을 읽지 못해 아무것도 만들지 않았다: {e}", file=sys.stderr)
        return 1
    differ = [rel for rel in encoded if rel not in same and (a.dir / rel).exists()]
    if differ:
        print(f"new_service: 내용이 다른 파일이 이미 있어 아무것도 만들지 않았다: {', '.join(differ)}", file=sys.stderr)
        return 1
    created: list[Path] = []
    try:
        for rel, data in ((r, d) for r, d in encoded.items() if r not in same):
            path = a.dir / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            with open(path, "xb") as f:
                created.append(path)
                f.write(data)
    except OSError as e:
        left = []
        for path in reversed(created):
            try:
                path.unlink(missing_ok=True)
            except OSError:
                left.append(str(path))
        print(f"new_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: {e}", file=sys.stderr)
        if left:
            print(f"new_service: 지우지 못해 남은 파일: {', '.join(left)}", file=sys.stderr)
        return 1
    for path in created:
        print(f"만듦 {path}")
    if not a.with_claude_settings:
        print("남은 일: .claude/settings.json 은 보호 파일이라 사람이 만든다. 이 스크립트를 --with-claude-settings 로 다시 돌리거나 templates/settings.json 을 복사한다.")
    return ac.main(["--config", str(a.dir / "archcheck.toml")])


if __name__ == "__main__":
    sys.exit(main())
