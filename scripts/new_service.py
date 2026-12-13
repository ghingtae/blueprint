#!/usr/bin/env python3
"""새 서비스 레포를 팀 공통 구조로 시작한다.

    new_service.py DIR --name slc-web --summary "학원 콘솔" --lang typescript --root src \
        --context academy=학원과 소속 --context report=리포트 [--alias @/=] [--python 3.12] \
        [--generated "src/*/adapter/outbound/generated/**"] [--org <조직>] [--harness-ref v0.1.0]

archcheck.toml, CLAUDE.md, .claude/settings.json, .github/workflows/arch.yml 을 만들고
소스 루트에 .gitkeep 을 둔다. 이미 있는 파일은 덮어쓰지 않는다. 끝에 구조 검사를 돌린다.
"""
from __future__ import annotations

import argparse
import json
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


def render_claude(a: argparse.Namespace, contexts: list[tuple[str, str]]) -> str:
    build, test = COMMANDS[a.lang]
    ctx_lines = "\n".join(f"- `{name}`: {desc}" if desc else f"- `{name}`" for name, desc in contexts)
    return f"""# {a.name}

{a.summary}

이 레포는 팀 공통 아키텍처를 쓴다. 코드를 쓰기 전에 dev-harness 의 arch 스킬을 읽는다.
규칙은 서비스 크기와 관계없이 같고, 예외를 두지 않는다.

## 컨텍스트

소스 루트는 `{a.root}` 다. 컨텍스트를 더하면 `archcheck.toml` 에도 더한다.

{ctx_lines}

## 명령

- 빌드: `{build}`
- 테스트: `{test}`
- 구조 검사: `python3 <dev-harness>/archcheck/archcheck.py`
"""


def render_template(name: str, org: str, ref: str) -> str:
    text = (HARNESS / "templates" / name).read_text(encoding="utf-8")
    return text.replace("<조직>", org).replace("v0.1.0", ref)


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
    ap.add_argument("--org", default="<조직>")
    ap.add_argument("--harness-ref", default="v0.1.0")
    a = ap.parse_args(argv)

    contexts = [(c.split("=", 1) + [""])[:2] for c in a.context]
    files = {
        "archcheck.toml": render_config(a, [n for n, _ in contexts]),
        "CLAUDE.md": render_claude(a, contexts),
        ".claude/settings.json": render_template("settings.json", a.org, a.harness_ref),
        ".github/workflows/arch.yml": render_template("arch.yml", a.org, a.harness_ref),
        f"{a.root}/.gitkeep": "",
    }
    existing = [p for p in files if (a.dir / p).exists()]
    if existing:
        print(f"new_service: 이미 있는 파일이 있어 아무것도 만들지 않았다: {', '.join(existing)}", file=sys.stderr)
        return 1
    try:
        ac.load_config_from_text(files["archcheck.toml"], a.dir / "archcheck.toml", require_roots=False)
    except ac.ConfigError as e:
        print(f"new_service: 설정이 규칙에 맞지 않는다: {e}", file=sys.stderr)
        return 1
    for rel, text in files.items():
        path = a.dir / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        print(f"만듦 {path}")
    return ac.main(["--config", str(a.dir / "archcheck.toml")])


if __name__ == "__main__":
    sys.exit(main())
