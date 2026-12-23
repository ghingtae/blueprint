#!/usr/bin/env python3
"""코드에서 문서를 만들고, 커밋된 문서가 코드와 같은지 본다.

    docs.py write    Docs/structure.md 와 Docs/api/ 의 문서를 다시 만든다
    docs.py check    다시 만든 것과 다르거나 도메인 문서가 빠졌으면 실패한다

Docs/structure.md 가 없는 레포는 이 기능을 켜지 않은 것으로 보고 check 가 지나간다.
도메인 문서(Docs/domains/<컨텍스트>.md)는 글이라 있는지와 가리키는 코드가 남아 있는지만 본다.
맞는 말인지는 리뷰가 본다.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "archcheck"))
import archcheck  # noqa: E402

MARK = "<!-- bcode 가 만든 문서다. 손으로 고치지 않는다. -->"
API_FILES = ("endpoints.md", "dtos.md", "errors.md")
METHODS = ("get", "post", "put", "patch", "delete", "head", "options", "trace")
FOLDERS = {
    "domain": "업무 규칙",
    "application": "유스케이스와 포트",
    "adapter": "바깥과 만나는 코드",
    "inbound": "바깥이 먼저 부르는 코드",
    "outbound": "바깥을 부르는 코드",
    "infrastructure": "설정과 조립",
}
TOP_FOLDERS = {"app": "여러 컨텍스트를 모으는 시작점", "core": "공통 기본 타입", "shared": "함께 쓰는 화면 부품"}
LIMITS = {
    "minLength": "{}자 이상",
    "maxLength": "{}자 이하",
    "minimum": "{} 이상",
    "maximum": "{} 이하",
    "multipleOf": "{}의 배수",
    "minItems": "{}개 이상",
    "maxItems": "{}개 이하",
}


class DocsError(Exception):
    pass


def docs_folder(top: Path) -> Path:
    found = sorted(p for p in top.iterdir() if p.is_dir() and p.name.lower() == "docs")
    return found[0] if found else top / "Docs"


def ours(path: Path) -> bool:
    try:
        return path.read_text(encoding="utf-8").startswith(MARK)
    except (OSError, ValueError):
        return False


def sources(cfg: archcheck.Config, root: archcheck.Root) -> list[Path]:
    """git 이 무시하는 파일은 뺀다. 이 컴퓨터에만 있는 것이 문서에 섞이면 CI 와 달라진다."""
    files = list(archcheck.iter_sources(root, cfg.contexts))
    listed = subprocess.run(
        ["git", "-C", str(root.path), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        capture_output=True,
    )
    if listed.returncode:
        return files
    known = {(root.path / name).resolve() for name in listed.stdout.decode("utf-8", "surrogateescape").split("\0") if name}
    return [f for f in files if f.resolve() in known]


def code_contexts(cfg: archcheck.Config) -> set[str]:
    heads = {f.relative_to(r.path).parts[0] for r in cfg.roots for f in sources(cfg, r)}
    return heads & cfg.contexts


def structure(cfg: archcheck.Config) -> str:
    out = [MARK, "", "# 구조", "", "소스 폴더에서 만든다. 폴더가 바뀌면 함께 바뀐다.", "", "## 업무 단위", ""]
    out += [f"- [{c}](domains/{c}.md)" for c in sorted(code_contexts(cfg))] or ["아직 코드가 없다."]
    for root in sorted(cfg.roots, key=lambda r: r.declared):
        folders = {
            parts[:n]
            for f in sources(cfg, root)
            for parts in [f.relative_to(root.path).parts[:-1]]
            for n in range(1, len(parts) + 1)
        }
        rows = []
        for folder in sorted(folders):
            name = folder[-1]
            if len(folder) == 1:
                about = "업무 단위" if name in cfg.contexts else TOP_FOLDERS.get(name, "")
            else:
                about = FOLDERS.get(name, "") if folder[0] in cfg.contexts and len(folder) < 4 else ""
            line = "  " * len(folder) + name + "/"
            rows.append(f"{line:<34}{about}".rstrip())
        out += ["", f"## `{root.declared}` ({root.lang})", "", "```text", f"{root.declared.rstrip('/')}/", *rows, "```"]
    return "\n".join(out) + "\n"


def cell(value: object) -> str:
    text = re.sub(r"\s+", " ", str(value)).strip()
    return text.replace("\\", "\\\\").replace("|", "\\|").replace("<", "&lt;")


def code(value: object) -> str:
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False)
    text = re.sub(r"\s+", " ", text).replace("|", "\\|")
    return f"`` {text} ``" if "`" in text else f"`{text}`"


def number(value: object) -> object:
    return int(value) if isinstance(value, float) and value.is_integer() else value


def table(head: tuple[str, ...], rows: list[tuple[str, ...]]) -> list[str]:
    return ["| " + " | ".join(r) + " |" for r in (head, ("---",) * len(head), *rows)]


class Api:
    def __init__(self, spec: dict):
        self.spec = spec
        self.schemas: dict = (spec.get("components") or {}).get("schemas") or {}
        self.anchors: dict[str, str] = {}
        used: set[str] = set()
        for name in self.schemas:
            slug = re.sub(r"[^\w\- ]", "", name.lower()).replace(" ", "-")
            unique, n = slug, 0
            while unique in used:
                n += 1
                unique = f"{slug}-{n}"
            used.add(unique)
            self.anchors[name] = unique

    def resolve(self, node: dict) -> dict:
        seen = set()
        while "$ref" in node:
            ref = node["$ref"]
            if ref in seen or not ref.startswith("#/"):
                raise DocsError(f"명세의 참조 {ref} 를 따라갈 수 없다")
            seen.add(ref)
            node = self.spec
            for part in ref[2:].split("/"):
                node = node[part.replace("~1", "/").replace("~0", "~")]
        return node

    def type_of(self, schema: dict | bool) -> str:
        if not isinstance(schema, dict):
            return "아무 값"
        if "$ref" in schema:
            name = schema["$ref"].rsplit("/", 1)[-1]
            return f"[{cell(name)}](dtos.md#{self.anchors[name]})" if name in self.anchors else code(schema["$ref"])
        if "const" in schema:
            return code(schema["const"])
        if "enum" in schema:
            return ", ".join(code(v) for v in schema["enum"])
        for key, word in (("oneOf", " 또는 "), ("anyOf", " 또는 "), ("allOf", " 그리고 ")):
            if schema.get(key):
                found = word.join(dict.fromkeys(self.type_of(s) for s in schema[key]))
                return found + (" 또는 null" if schema.get("nullable") else "")
        kinds = schema.get("type")
        kinds = list(kinds) if isinstance(kinds, list) else [kinds]
        if schema.get("nullable"):
            kinds.append("null")
        return " 또는 ".join(self.kind(schema, k) for k in kinds)

    def kind(self, schema: dict, kind: str | None) -> str:
        if kind == "array":
            item = self.type_of(schema.get("items", True))
            return f"({item}) 목록" if " 또는 " in item or " 그리고 " in item or ", " in item else f"{item} 목록"
        if kind == "object" or (kind is None and ("properties" in schema or "additionalProperties" in schema)):
            extra = schema.get("additionalProperties")
            return f"객체(값은 {self.type_of(extra)})" if isinstance(extra, dict) and extra else "객체"
        if kind is None:
            return "아무 값"
        return f"{kind}({cell(schema['format'])})" if schema.get("format") else kind

    def limits(self, schema: dict | bool) -> str:
        if not isinstance(schema, dict):
            return ""
        out = []
        for key, text in LIMITS.items():
            if key in schema:
                # 3.0 은 초과와 미만을 참, 거짓으로 적고 3.1 은 값으로 적는다.
                strict = {"minimum": "exclusiveMinimum", "maximum": "exclusiveMaximum"}.get(key)
                if strict and schema.get(strict) is True:
                    text = "{} 초과" if key == "minimum" else "{} 미만"
                out.append(text.format(number(schema[key])))
        for key, text in (("exclusiveMinimum", "{} 초과"), ("exclusiveMaximum", "{} 미만")):
            if key in schema and not isinstance(schema[key], bool):
                out.append(text.format(number(schema[key])))
        if schema.get("uniqueItems"):
            out.append("겹치지 않음")
        if "pattern" in schema:
            out.append(f"꼴 {code(schema['pattern'])}")
        if schema.get("default") is not None:
            out.append(f"기본값 {code(schema['default'])}")
        for key in ("anyOf", "oneOf", "allOf"):
            out += [found for s in schema.get(key) or [] if "$ref" not in s and (found := self.limits(s))]
        return ", ".join(out)

    def fields(self, schema: dict | bool, prefix: str = "") -> list[tuple[str, ...]]:
        """이름 없는 객체는 안쪽 필드까지 펼친다. 이름 있는 것은 링크로 잇고 들어가지 않는다."""
        if not isinstance(schema, dict) or "$ref" in schema:
            return []
        rows = []
        required = schema.get("required") or []
        for name, value in (schema.get("properties") or {}).items():
            about = value if isinstance(value, dict) else {}
            note = ("쓰지 않는다. " if about.get("deprecated") else "") + (about.get("description") or "")
            rows.append((code(prefix + name), self.type_of(value), "예" if name in required else "", self.limits(value), cell(note)))
            rows += self.fields(value, f"{prefix}{name}.")
        if isinstance(schema.get("items"), dict):
            rows += self.fields(schema["items"], f"{prefix.rstrip('.')}[].")
        for key in ("allOf", "anyOf", "oneOf"):
            for part in schema.get(key) or []:
                rows += self.fields(part, prefix)
        return rows

    def operations(self):
        for group in ("paths", "webhooks"):
            for path, item in (self.spec.get(group) or {}).items():
                item = self.resolve(item)
                for method in METHODS:
                    if method in item:
                        yield f"{method.upper()} {path}", item, item[method]

    def content(self, body: dict) -> list[tuple[str, dict]]:
        return [(kind, media.get("schema") or {}) for kind, media in (body.get("content") or {}).items()]

    def body_text(self, body: dict) -> str:
        return ", ".join(f"{self.type_of(s)} ({code(kind)})" for kind, s in self.content(body)) or "없음"

    def guard(self, op: dict) -> str:
        needs = op.get("security", self.spec.get("security")) or []
        names = [" 그리고 ".join(code(n) for n in need) or "없어도 됨" for need in needs]
        return " 또는 ".join(names) or "없음"

    def title(self, what: str) -> list[str]:
        name = cell((self.spec.get("info") or {}).get("title") or "API")
        return [MARK, "", f"# {name} {what}", "", "서버 코드에서 내보낸 `openapi.json` 으로 만든다.", ""]

    def endpoints(self) -> str:
        out, groups = self.title("엔드포인트"), {}
        for name, item, op in self.operations():
            groups.setdefault((op.get("tags") or ["기타"])[0], []).append((name, item, op))
        for tag, found in groups.items():
            out += [f"## {cell(tag)}", ""]
            for name, item, op in found:
                out += [f"### {code(name)}", ""]
                about = " ".join(cell(op[k]) for k in ("summary", "description") if op.get(k))
                if op.get("deprecated"):
                    about = f"**쓰지 않는다.** {about}".strip()
                out += [about, ""] if about else []
                out += [f"- 인증: {self.guard(op)}"]
                body = self.resolve(op["requestBody"]) if "requestBody" in op else {}
                if body:
                    out += [f"- 요청 본문: {self.body_text(body)}{'' if body.get('required') else ', 없어도 됨'}"]
                params = {}
                for raw in [*(item.get("parameters") or []), *(op.get("parameters") or [])]:
                    p = self.resolve(raw)
                    params[(p["in"], p["name"])] = p
                if params:
                    out += ["", *table(("이름", "자리", "타입", "필수", "조건", "설명"), [
                        (code(p["name"]), p["in"], self.type_of(s), "예" if p.get("required") else "", self.limits(s), cell(p.get("description") or ""))
                        for p in params.values()
                        for s in [p.get("schema") or dict(self.content(p)[:1]).popitem()[1] if p.get("schema") or p.get("content") else {}]
                    ])]
                replies = {str(k): self.resolve(v) for k, v in (op.get("responses") or {}).items()}
                out += ["", *table(("응답", "본문", "설명"), [(s, self.body_text(r), cell(r.get("description") or "")) for s, r in replies.items()]), ""]
                for label, holder in (("요청 본문", body), *((f"{s} 응답", r) for s, r in replies.items())):
                    for _, schema in self.content(holder):
                        if rows := self.fields(schema):
                            out += [f"{label}의 필드", "", *table(("필드", "타입", "필수", "조건", "설명"), rows), ""]
                            break
        return "\n".join(out).rstrip() + "\n"

    def dtos(self) -> str:
        out = self.title("요청과 응답의 타입")
        for name, schema in self.schemas.items():
            out += [f"## {cell(name)}", ""]
            about = schema if isinstance(schema, dict) else {}
            if about.get("description"):
                out += [cell(about["description"]), ""]
            rows = self.fields(schema)
            whole = self.type_of(schema)
            if whole != "객체" or not rows:
                limit = self.limits(schema)
                out += [whole + (f" ({limit})" if limit else ""), ""]
            if rows:
                out += [*table(("필드", "타입", "필수", "조건", "설명"), rows), ""]
        return "\n".join(out).rstrip() + "\n"

    def errors(self) -> str:
        rows, silent = [], []
        for name, _, op in self.operations():
            found = [(str(s), self.resolve(r)) for s, r in (op.get("responses") or {}).items() if str(s)[:1] in "45d"]
            rows += [(code(name), s, self.body_text(r), cell(r.get("description") or "")) for s, r in found]
            silent += [] if found else [f"- {code(name)}"]
        out = [*self.title("오류"), *(table(("엔드포인트", "상태", "본문", "언제"), rows) if rows else ["적힌 오류가 없다."])]
        if silent:
            out += ["", "## 오류를 적지 않은 엔드포인트", "", *silent]
        return "\n".join(out) + "\n"


def api_docs(path: Path) -> dict[Path, str]:
    try:
        spec = json.loads(path.read_text(encoding="utf-8-sig"))
        if not str(spec.get("openapi", "")).startswith("3."):
            raise DocsError("OpenAPI 3 명세가 아니다")
        api = Api(spec)
        return {path.with_name(n): t for n, t in zip(API_FILES, (api.endpoints(), api.dtos(), api.errors()))}
    except (OSError, ValueError, KeyError, TypeError, AttributeError, DocsError) as e:
        reason = e if isinstance(e, DocsError) else f"명세를 읽을 수 없다({type(e).__name__}: {e})"
        raise DocsError(f"{path.name}: {reason}")


def build(cfg: archcheck.Config, docs: Path) -> dict[Path, str]:
    made = {docs / "structure.md": structure(cfg)}
    for spec in sorted((docs / "api").rglob("openapi.json")):
        made |= api_docs(spec)
    return made


def leftovers(docs: Path, made: dict[Path, str]) -> list[Path]:
    return [p for p in sorted((docs / "api").rglob("*.md")) if p.name in API_FILES and p not in made and ours(p)]


def domain_problems(cfg: archcheck.Config, docs: Path) -> list[str]:
    folder = docs / "domains"
    out = []
    for name in sorted(code_contexts(cfg)):
        page = folder / f"{name}.md"
        if not page.is_file() or not page.read_text(encoding="utf-8").strip():
            out.append(f"{docs.name}/domains/{name}.md 가 없거나 비었다. '{name}' 의 용어와 규칙을 적는다")
    heads = {r.declared.strip("/").split("/")[0] for r in cfg.roots}
    for page in sorted(folder.glob("*.md")):
        for path in dict.fromkeys(re.findall(r"`([^`\s:]+/[^`\s:]+)`", page.read_text(encoding="utf-8"))):
            if path.split("/")[0] in heads and not (cfg.dir / path).exists():
                out.append(f"{docs.name}/domains/{page.name} 이 가리키는 {path} 가 없다. 바뀐 코드를 읽고 고친다")
        if page.stem not in cfg.contexts and page.stem.lower() not in ("index", "readme"):
            out.append(f"{docs.name}/domains/{page.name} 와 이름이 같은 컨텍스트가 archcheck.toml 에 없다. 이름을 맞추거나 지운다")
    return out


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="docs")
    ap.add_argument("action", choices=("write", "check"))
    action = ap.parse_args(argv).action
    found = archcheck.find_config(Path.cwd())
    if found is None:
        print("docs: archcheck.toml 을 찾지 못했다. new 스킬로 설정 파일을 만든다.", file=sys.stderr)
        return 3
    top = found.parent
    docs = docs_folder(top)
    if action == "check" and not ours(docs / "structure.md"):
        return 0
    try:
        cfg = archcheck.load_config(found)
        made = build(cfg, docs)
    except (archcheck.ConfigError, DocsError) as e:
        print(f"docs: {e}", file=sys.stderr)
        return 1
    stale = leftovers(docs, made)
    problems = []
    if action == "write":
        taken = [p for p in made if p.exists() and not ours(p)]
        if taken:
            names = ", ".join(str(p.relative_to(top)) for p in taken)
            print(f"docs: {names} 은 사람이 쓴 문서라 덮어쓰지 않았다. 이름을 바꾸거나 옮긴 뒤 다시 한다. 아무것도 만들지 않았다.", file=sys.stderr)
            return 1
        for path, text in made.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
            print(f"만듦 {path.relative_to(top)}")
        for path in stale:
            path.unlink()
            print(f"지움 {path.relative_to(top)} (openapi.json 이 없다)")
    else:
        for path, text in made.items():
            if not path.is_file() or path.read_text(encoding="utf-8") != text:
                problems.append(f"{path.relative_to(top)} 이 코드와 다르다")
        problems += [f"{p.relative_to(top)} 을 만든 openapi.json 이 없다" for p in stale]
        if problems:
            problems.append("docs 스킬의 write 명령으로 다시 만들어 함께 커밋한다")
    problems += domain_problems(cfg, docs)
    for p in problems:
        print(f"docs: {p}", file=sys.stderr)
    if problems:
        return 1
    if action == "check":
        print("docs: 문서가 코드와 같다")
    return 0


if __name__ == "__main__":
    sys.exit(main())
