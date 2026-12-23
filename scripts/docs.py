#!/usr/bin/env python3
"""코드에서 문서를 만들고, 커밋된 문서가 코드와 같은지 본다.

    docs.py write    Docs/structure.md 와 Docs/api/ 의 문서를 다시 만든다
    docs.py check    다시 만든 것과 다르거나 도메인 문서가 빠졌으면 실패한다

이 스크립트가 만든 문서가 하나도 없는 레포는 이 기능을 켜지 않은 것으로 보고 check 가 지나간다.
도메인 문서(Docs/domains/<컨텍스트>.md)는 글이라 있는지와 가리키는 코드가 남아 있는지만 본다.
맞는 말인지는 리뷰가 본다.
"""
from __future__ import annotations

import argparse
import functools
import json
import os
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "archcheck"))
import archcheck  # noqa: E402

MARK = "<!-- bcode 가 만든 문서다. 손으로 고치지 않는다. -->"
SPEC_FILE = "openapi.json"
API_FILES = ("endpoints.md", "dtos.md", "errors.md")
METHODS = ("get", "post", "put", "patch", "delete", "head", "options", "trace")
LAYERS = {
    "domain": "업무 규칙",
    "application": "유스케이스와 포트",
    "adapter": "바깥과 만나는 코드",
    "infrastructure": "설정과 조립",
}
SIDES = {"inbound": "바깥이 먼저 부르는 코드", "outbound": "바깥을 부르는 코드"}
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


class Files:
    """커밋되는 것만 본다. 이 컴퓨터에만 있는 파일로 통과하면 CI 에서 실패한다.

    커밋 전 훅(.githooks/run.sh)은 만들고 있는 커밋의 인덱스를 BCODE_INDEX 로 준다. 그때는 글도 폴더가 아니라 거기서 읽는다.
    """

    def __init__(self, top: Path):
        self.top = top
        self.index = os.environ.get("BCODE_INDEX")

    def git(self, *args: str, at: Path | None = None) -> bytes | None:
        env = os.environ | ({"GIT_INDEX_FILE": self.index} if self.index else {})
        r = subprocess.run(["git", "-C", str(at or self.top), *args], stdin=subprocess.DEVNULL, capture_output=True, env=env)
        return None if r.returncode else r.stdout

    @functools.cached_property
    def nothing(self) -> str:
        """빈 tree 의 이름. 레포의 해시 방식에 따라 다르다."""
        return (self.git("hash-object", "-t", "tree", "--stdin") or b"").decode().strip()

    def listed(self, folder: Path, *command: str) -> set[str] | None:
        """git 이 준 이름을 그대로 쓴다. macOS 는 디스크의 한글 이름을 풀어 적기도 한다."""
        out = self.git(*command, "-z", at=folder)
        return None if out is None else set(out.decode("utf-8", "surrogateescape").split("\0")) - {""}

    def tracked(self, folder: Path) -> list[str]:
        """folder 아래에서 커밋에 들어가는 경로. ls-files 는 `git add -N` 으로 이름만 올린 파일도 내므로, 인덱스를 빈 tree 와 견준다."""
        if not folder.is_dir():
            return []
        found = self.listed(folder, "diff-index", "--cached", "--ita-invisible-in-index", "--ignore-submodules=none", "--relative", "--name-only", self.nothing)
        if found is None:
            return sorted(p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file())
        return sorted(found)

    def left_out(self, folder: Path) -> list[str]:
        """folder 아래에 있지만 커밋에 들어가지 않는 경로. .gitignore 가 고른 것은 뺀다."""
        named = self.listed(folder, "ls-files", "--cached", "--others", "--exclude-standard") or set()
        return sorted(named - set(self.tracked(folder)))

    def under(self, folder: Path) -> list[Path]:
        if self.index:
            return [folder / name for name in self.tracked(folder)]
        return sorted(p for p in folder.rglob("*") if p.is_file())

    def raw(self, path: Path) -> bytes | None:
        if self.index:
            return self.git("show", f":./{path.relative_to(self.top).as_posix()}")
        return path.read_bytes() if path.is_file() else None

    def text(self, path: Path) -> str | None:
        try:
            raw = self.raw(path)
            return None if raw is None else raw.decode("utf-8").replace("\r\n", "\n")
        except UnicodeDecodeError:
            raise DocsError(f"{path.relative_to(self.top)} 이 UTF-8 이 아니다")

    def ours(self, path: Path) -> bool:
        """UTF-8 이 아닌 파일은 사람이 쓴 것이다. 표시로 시작하면 만든 뒤에 깨진 것이라 여전히 bcode 의 것이다."""
        text = (self.raw(path) or b"").decode("utf-8", "replace")
        return text.replace("\r\n", "\n").lstrip("\ufeff \n").startswith(MARK)


def sources(cfg: archcheck.Config, root: archcheck.Root, names: list[str]) -> list[tuple[str, ...]]:
    found = [root.path / name for name in names]
    return [p.relative_to(root.path).parts for p in found if archcheck.is_source(p, root) and not archcheck.skipped(p, root, cfg.contexts)]


def code_contexts(cfg: archcheck.Config, files: Files) -> set[str]:
    return {parts[0] for r in cfg.roots for parts in sources(cfg, r, files.tracked(r.path))} & cfg.contexts


def about_folder(folder: tuple[str, ...], contexts: frozenset[str]) -> str:
    if len(folder) == 1:
        return "업무 단위" if folder[0] in contexts else TOP_FOLDERS.get(folder[0], "")
    if folder == ("core", "platform"):
        return "공통 절차"
    if folder[0] in contexts and (len(folder) == 2 or (len(folder) == 3 and folder[1] == "adapter")):
        return (LAYERS if len(folder) == 2 else SIDES).get(folder[-1], "")
    return ""


def structure(cfg: archcheck.Config, files: Files) -> str:
    out = [MARK, "", "# 구조", "", "소스 폴더에서 만든다. 폴더가 바뀌면 함께 바뀐다.", "", "## 업무 단위", ""]
    out += [f"- [{c}](domains/{c}.md)" for c in sorted(code_contexts(cfg, files))] or ["아직 코드가 없다."]
    for root in sorted(cfg.roots, key=lambda r: r.declared):
        folders = {parts[:n] for parts in sources(cfg, root, files.tracked(root.path)) for n in range(1, len(parts))}
        rows = [f"{'  ' * len(p) + p[-1] + '/':<34}{about_folder(p, cfg.contexts)}".rstrip() for p in sorted(folders)]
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
        if kind == "array" and schema.get("prefixItems"):
            return f"[{', '.join(self.type_of(s) for s in schema['prefixItems'])}] 순서"
        if kind == "array":
            item = self.type_of(schema.get("items", True))
            return f"({item}) 목록" if " 또는 " in item or " 그리고 " in item or ", " in item else f"{item} 목록"
        if kind == "object" or (kind is None and ("properties" in schema or "additionalProperties" in schema)):
            extra = schema.get("additionalProperties")
            return f"객체(값은 {self.type_of(extra)})" if isinstance(extra, dict) and extra else "객체"
        if kind is None:
            return "아무 값"
        return f"{kind}({cell(schema['format'])})" if schema.get("format") and kind != "null" else kind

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
        items = schema.get("items")
        if isinstance(items, dict) and "$ref" not in items and (item := self.limits(items)):
            out.append(f"항목은 {item}")
        for key in ("anyOf", "oneOf", "allOf"):
            out += [found for s in schema.get(key) or [] if isinstance(s, dict) and "$ref" not in s and (found := self.limits(s))]
        return ", ".join(out)

    def fields(self, schema: dict | bool, prefix: str = "") -> list[tuple[str, ...]]:
        """이름 없는 객체는 안쪽 필드까지 펼친다. 이름 있는 것은 링크로 잇고 들어가지 않는다.

        여러 모양 가운데 하나면 (1), (2) 로 나눠 적는다. 합치면 모두 있어야 하는 것처럼 읽힌다.
        """
        if not isinstance(schema, dict) or "$ref" in schema:
            return []
        rows = []
        required = schema.get("required") or []
        for name, value in (schema.get("properties") or {}).items():
            about = value if isinstance(value, dict) else {}
            marks = [text for key, text in (("deprecated", "쓰지 않는다."), ("readOnly", "응답에만 있다."), ("writeOnly", "요청에만 있다.")) if about.get(key)]
            note = " ".join([*marks, about.get("description") or ""])
            rows.append((code(prefix + name), self.type_of(value), "예" if name in required else "", self.limits(value), cell(note)))
            rows += self.fields(value, f"{prefix}{name}.")
        outer = prefix.rstrip(".")
        rows += self.fields(schema.get("items"), f"{outer}[].")
        rows += self.fields(schema.get("additionalProperties"), f"{outer}{{이름}}.")
        for part in schema.get("allOf") or []:
            rows += self.fields(part, prefix)
        for key in ("anyOf", "oneOf"):
            shapes = [p for p in schema.get(key) or [] if p != {"type": "null"}]
            inner = [self.fields(p, f"{outer}({n})." if len(shapes) > 1 else prefix) for n, p in enumerate(shapes, 1)]
            if len(shapes) == 1:
                rows += inner[0]
            elif any(inner):
                for n, (shape, found) in enumerate(zip(shapes, inner), 1):
                    about = shape.get("description") if isinstance(shape, dict) else ""
                    rows.append((code(f"{outer}({n})"), self.type_of(shape), "", self.limits(shape), cell(f"가운데 하나. {about or ''}")))
                    rows += found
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
        names = [
            " 그리고 ".join(code(n) + (f"({', '.join(code(s) for s in scopes)})" if scopes else "") for n, scopes in need.items()) or "없어도 됨"
            for need in needs
        ]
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
            if whole != "객체" or not rows or about.get("oneOf") or about.get("anyOf"):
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
            # FastAPI 는 적지 않아도 422 를 넣는다. 그것만 있으면 적지 않은 것이다.
            silent += [f"- {code(name)}"] if all("HTTPValidationError" in self.body_text(r) for _, r in found) else []
        out = [*self.title("오류"), *(table(("엔드포인트", "상태", "본문", "언제"), rows) if rows else ["적힌 오류가 없다."])]
        if silent:
            out += ["", "## 오류를 적지 않은 엔드포인트", "", *silent]
        return "\n".join(out) + "\n"


def api_docs(path: Path, files: Files) -> dict[Path, str]:
    try:
        spec = json.loads((files.text(path) or "").removeprefix("\ufeff"))
        if not str(spec.get("openapi", "")).startswith("3."):
            raise DocsError("OpenAPI 3 명세가 아니다")
        api = Api(spec)
        return {path.with_name(n): t for n, t in zip(API_FILES, (api.endpoints(), api.dtos(), api.errors()))}
    except (ValueError, KeyError, TypeError, AttributeError, RecursionError, DocsError) as e:
        reason = e if isinstance(e, DocsError) else f"명세를 읽을 수 없다({type(e).__name__}: {e})"
        raise DocsError(f"{path.name}: {reason}")


def build(cfg: archcheck.Config, docs: Path, files: Files) -> dict[Path, str]:
    made = {docs / "structure.md": structure(cfg, files)}
    for spec in files.under(docs / "api"):
        if spec.name == SPEC_FILE:
            made |= api_docs(spec, files)
        elif spec.name.lower() == SPEC_FILE:
            raise DocsError(f"{spec.name}: 이름을 {SPEC_FILE} 으로 적는다")
    return made


def generated_api(docs: Path, files: Files) -> list[Path]:
    return [p for p in files.under(docs / "api") if p.name in API_FILES and files.ours(p)]


def domain_problems(cfg: archcheck.Config, docs: Path, files: Files) -> list[str]:
    pages = {p.stem: files.text(p) or "" for p in files.under(docs / "domains") if p.suffix == ".md" and p.parent.name == "domains"}
    out = [
        f"{docs.name}/domains/{name}.md 가 없거나 비었다. '{name}' 의 용어와 규칙을 적는다"
        for name in sorted(code_contexts(cfg, files))
        if not pages.get(name, "").strip()
    ]
    known = {"/".join(parts[:n]) for name in files.tracked(cfg.dir) for parts in [name.split("/")] for n in range(1, len(parts) + 1)}
    heads = {r.declared.strip("/").split("/")[0] for r in cfg.roots}
    for name, text in pages.items():
        if name not in cfg.contexts and name.lower() not in ("index", "readme"):
            out.append(f"{docs.name}/domains/{name}.md 와 이름이 같은 컨텍스트가 archcheck.toml 에 없다. 이름을 맞추거나 지운다")
        for path in dict.fromkeys(re.findall(r"`([^`\s:*<>{}]+/[^`\s:*<>{}]*)`", text)):
            if path.split("/")[0] in heads and path.rstrip("/") not in known:
                out.append(f"{docs.name}/domains/{name}.md 가 가리키는 {path} 가 git 에 없다. 바뀐 코드를 읽고 고친다")
    return out


def write(cfg: archcheck.Config, docs: Path, files: Files) -> list[str]:
    top = files.top
    made = build(cfg, docs, files)
    taken = [str(p.relative_to(top)) for p in made if p.exists() and not files.ours(p)]
    if taken:
        raise DocsError(f"{', '.join(taken)} 은 사람이 쓴 문서라 덮어쓰지 않았다. 이름을 바꾸거나 옮긴 뒤 다시 한다. 아무것도 만들지 않았다")
    for path, text in made.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
        print(f"만듦 {path.relative_to(top)}")
    for path in generated_api(docs, files):
        if path not in made:
            path.unlink()
            print(f"지움 {path.relative_to(top)} ({SPEC_FILE} 이 없다)")
    if files.git("rev-parse") is not None:
        left = ["/".join(p) for r in cfg.roots for p in sources(cfg, r, files.left_out(r.path))]
        if left:
            print(f"docs: git add 하지 않은 {', '.join(left[:3])}{' 등' if len(left) > 3 else ''} 은 문서에 넣지 않았다. 더한 뒤 다시 만든다", file=sys.stderr)
    return domain_problems(cfg, docs, files)


def check(cfg: archcheck.Config, docs: Path, files: Files) -> list[str]:
    top = files.top
    made = build(cfg, docs, files)
    problems = [f"{p.relative_to(top)} 이 코드와 다르다" for p, text in made.items() if files.text(p) != text]
    problems += [f"{p.relative_to(top)} 을 만든 {SPEC_FILE} 이 없다" for p in generated_api(docs, files) if p not in made]
    if problems:
        problems.append("바꾼 것을 git add 하고, docs 스킬의 write 명령으로 다시 만들어, 만든 문서도 git add 한다")
    return problems + domain_problems(cfg, docs, files)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="docs")
    ap.add_argument("action", choices=("write", "check"))
    action = ap.parse_args(argv).action
    found = archcheck.find_config(Path.cwd())
    if found is None:
        print("docs: archcheck.toml 을 찾지 못했다. new 스킬로 설정 파일을 만든다.", file=sys.stderr)
        return 3
    docs = docs_folder(found.parent)
    files = Files(found.parent)
    try:
        if action == "check" and not files.ours(docs / "structure.md") and not generated_api(docs, files):
            return 0
        problems = (write if action == "write" else check)(archcheck.load_config(found), docs, files)
    except (archcheck.ConfigError, DocsError) as e:
        problems = [str(e)]
    for p in problems:
        print(f"docs: {p}", file=sys.stderr)
    if problems:
        return 1
    if action == "check":
        print("docs: 문서가 코드와 같다")
    return 0


if __name__ == "__main__":
    sys.exit(main())
