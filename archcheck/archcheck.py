#!/usr/bin/env python3
"""팀 공통 아키텍처 검사기.

    archcheck.py                 레포 전체를 검사한다
    archcheck.py FILE...         주어진 파일만 검사한다(훅에서 쓴다)
    archcheck.py --config PATH   설정 파일을 직접 지정한다

종료 코드: 0 위반 없음, 1 위반 있음, 3 설정 파일을 찾지 못함.
"""
from __future__ import annotations

import argparse
import ast
import fnmatch
import json
import os
import re
import stat
import subprocess
import sys
import tomllib
import unicodedata
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

HARNESS = Path(__file__).resolve().parent.parent
RULES_FILE = HARNESS / "rules" / "rules.toml"
CONFIG_NAME = "archcheck.toml"

LAYERS = ("domain", "application", "inbound", "outbound", "infrastructure")
LAYER_DIRS = ("domain", "application", "adapter", "infrastructure")
SAME_CONTEXT_ALLOWED = {
    "domain": {"domain"},
    "application": {"domain", "application"},
    "inbound": {"domain", "application", "inbound"},
    "outbound": {"domain", "application", "outbound"},
    "infrastructure": set(LAYERS),
}
CONTEXT_NAME = re.compile(r"^[a-z][a-z0-9]*(_[a-z0-9]+)*$")

EXTENSIONS = {
    "python": (".py",),
    "typescript": (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs"),
    "rust": (".rs",),
    "kotlin": (".kt", ".kts"),
    "swift": (".swift",),
}
UI_LANGS = {"typescript", "kotlin", "swift"}
ROOT_LEVEL_FILES = {"python": ("__init__.py",), "typescript": ("*.d.ts",)}
SKIP_DIRS = {"node_modules", "__pycache__", "site-packages"}

CONFIG_KEYS = {"contexts", "generated", "root"}
ROOT_KEYS = {"path", "lang", "alias", "python"}


@dataclass(frozen=True)
class Place:
    zone: str
    context: str | None = None
    layer: str | None = None

    def label(self) -> str:
        if self.zone == "core" and self.layer == "platform":
            return "core/platform/"
        if self.zone != "context":
            return {"app": "app/", "core": "core/", "shared_ui": "shared/ui/"}[self.zone]
        return f"{self.context}/{self.layer}" if self.layer else f"{self.context}"


@dataclass(frozen=True)
class Violation:
    rule: str
    file: str
    line: int
    detail: str


@dataclass(frozen=True)
class Import:
    line: int
    raw: str
    segments: tuple[str, ...] | None
    external: str | None = None
    names_symbol: bool = True
    outside: tuple[str, ...] = ()


@dataclass
class Root:
    path: Path
    lang: str
    alias: dict[str, str] = field(default_factory=dict)
    python: tuple[int, int] | None = None
    declared: str = ""


@dataclass
class Config:
    dir: Path
    contexts: frozenset[str]
    generated: tuple[str, ...]
    roots: list[Root]
    kotlin_prefixes: list[tuple[str, ...]] | None = None
    tool_error: str | None = None
    typescript_unavailable: set[Path] = field(default_factory=set)
    ts_imports: dict[Path, tuple[list[tuple[int, str]], list[tuple[int, str]]]] = field(default_factory=dict)
    ts_empty_catches: dict[Path, list[int]] = field(default_factory=dict)


class ConfigError(Exception):
    pass


class ToolError(Exception):
    pass


class Unparseable(Exception):
    def __init__(self, line: int, message: str):
        super().__init__(message)
        self.line = line
        self.message = message


def load_rules() -> dict:
    data = tomllib.loads(RULES_FILE.read_text(encoding="utf-8"))
    data["by_id"] = {r["id"]: r for r in data["rule"]}
    return data


def find_config(start: Path) -> Path | None:
    for d in [start, *start.parents]:
        if (d / CONFIG_NAME).is_file():
            return d / CONFIG_NAME
    return None


def load_config(path: Path) -> Config:
    try:
        text = path.read_text(encoding="utf-8-sig")
    except (OSError, ValueError) as e:
        raise ConfigError(f"{path.name} 를 읽을 수 없다: {e}")
    return load_config_from_text(text, path)


def on_disk(path: Path) -> Path:
    """경로를 실제 경로로 풀고, 대소문자나 유니코드 정규화를 구분하지 않는 볼륨에서도 디스크에 적힌 표기로 바꾼다.
    문자열 비교가 실제 폴더 비교와 같아진다. 표기를 알 수 없는 요소(없는 경로, 목록을 볼 수 없는 폴더)는 그대로 둔다."""
    path = path.resolve()
    out = Path(path.anchor)
    for part in path.parts[1:]:
        out /= disk_name(out, part)
    return out


def on_disk_file(path: Path) -> Path:
    """파일 경로용 on_disk. 폴더 부분만 실제 경로로 풀고, 파일 이름은 심볼릭 링크를 풀지 않고 표기만 맞춘다. 링크는 놓인 자리로 검사한다."""
    parent = on_disk(path.parent)
    return parent / disk_name(parent, path.name)


def file_ends(path: Path) -> list[Path]:
    """파일 경로의 양 끝. 심볼릭 링크면 놓인 자리와 가리키는 대상이 둘 다 의미가 있다(보호는 둘 중 하나라도, 구조 검사는 둘 다)."""
    here = on_disk_file(path)
    try:
        there = on_disk(path)
    except (OSError, RuntimeError):  # 순환 링크. Python 3.12 이하는 RuntimeError 를 낸다. 가리키는 대상이 없다
        return [here]
    return [here] if here == there else [here, there]


def disk_name(parent: Path, part: str) -> str:
    """parent 안에서 part 의 디스크 표기. 확인하다 파일시스템 오류(없는 경로, 권한, 순환 링크, 경합)가 나면 part 를 그대로 쓴다."""
    try:
        if not os.path.lexists(parent / part):
            return part
        names = os.listdir(parent)
        if part in names:
            return part
        key = unicodedata.normalize("NFC", part).casefold()
        return next((n for n in names if unicodedata.normalize("NFC", n).casefold() == key and os.path.samefile(parent / n, parent / part)), part)
    except OSError:
        return part


def load_config_from_text(text: str, path: Path, require_roots: bool = True) -> Config:
    try:
        data = tomllib.loads(text)
    except (tomllib.TOMLDecodeError, ValueError) as e:
        raise ConfigError(f"{path.name} 를 읽을 수 없다: {e}")
    generated = data.get("generated", [])
    if not isinstance(generated, list) or not all(isinstance(g, str) for g in generated):
        raise ConfigError("generated 는 문자열 배열이다")
    unknown = set(data) - CONFIG_KEYS
    if unknown:
        raise ConfigError(f"{path.name} 에 알 수 없는 키가 있다: {', '.join(sorted(unknown))}")
    contexts = data.get("contexts", [])
    bad = [c for c in contexts if not CONTEXT_NAME.match(c) or c in ("app", "core", "shared")]
    if bad:
        raise ConfigError(f"컨텍스트 이름이 규칙에 맞지 않는다: {', '.join(bad)}")
    roots = []
    for r in data.get("root", []):
        unknown = set(r) - ROOT_KEYS
        if unknown:
            raise ConfigError(f"[[root]] 에 알 수 없는 키가 있다: {', '.join(sorted(unknown))}")
        if r.get("lang") not in EXTENSIONS:
            raise ConfigError(f"[[root]] lang 은 {', '.join(EXTENSIONS)} 중 하나다: {r.get('lang')}")
        root_path = on_disk(path.parent / r["path"])
        if require_roots and not root_path.is_dir():
            raise ConfigError(f"[[root]] path '{r['path']}' 폴더가 없다. 검사할 파일이 하나도 없으면 검사가 거짓으로 통과한다")
        python = None
        if "python" in r:
            m = re.fullmatch(r"3\.(\d+)", r["python"]) if isinstance(r["python"], str) else None
            if r["lang"] != "python" or not m:
                raise ConfigError("[[root]] python 은 Python 루트에만 \"3.12\" 같은 형식으로 적는다")
            python = (3, int(m.group(1)))
        roots.append(Root(root_path, r["lang"], dict(r.get("alias", {})), python, r["path"]))
    if not roots:
        raise ConfigError(f"{path.name} 에 [[root]] 가 없다")
    for a in roots:
        for b in roots:
            if a is not b and b.path.is_relative_to(a.path):
                raise ConfigError(f"[[root]] 루트 '{os.path.relpath(b.path, path.parent)}' 가 '{os.path.relpath(a.path, path.parent)}' 안에 겹친다. 언어가 달라도 공통 폴더(core, app) 판정이 섞인다")
    return Config(on_disk(path.parent), frozenset(contexts), tuple(generated), roots)


def glob_match(rel: str, pattern: str) -> bool:
    if fnmatch.fnmatch(rel, pattern):
        return True
    return pattern.startswith("**/") and fnmatch.fnmatch(rel, pattern[3:])


def locate_file(segs: tuple[str, ...], cfg: Config, lang: str) -> Place | Violation:
    name = "/".join(segs)
    if len(segs) == 1:
        if any(fnmatch.fnmatch(segs[0], p) for p in ROOT_LEVEL_FILES.get(lang, ())):
            return Place("app")
        return Violation("A01", name, 0, "소스 루트 바로 아래에 파일을 두었다")
    head = segs[0]
    if head == "core" and len(segs) > 2 and segs[1] == "platform":
        return Place("core", None, "platform")
    if head in ("app", "core"):
        return Place(head)
    if head == "shared":
        if lang in UI_LANGS and segs[1] == "ui" and len(segs) > 2:
            return Place("shared_ui")
        return Violation("A01", name, 0, "shared/ 아래에는 ui/ 만 둔다(웹과 앱)")
    if head not in cfg.contexts:
        return Violation("A02", name, 0, f"'{head}' 는 archcheck.toml 에 선언한 컨텍스트가 아니다")
    if len(segs) == 2:
        return Violation("A01", name, 0, f"컨텍스트 '{head}' 바로 아래에 파일을 두었다")
    layer = segs[1]
    if layer in ("domain", "application", "infrastructure"):
        return Place("context", head, layer)
    if layer == "adapter" and len(segs) > 3 and segs[2] in ("inbound", "outbound"):
        return Place("context", head, segs[2])
    return Violation("A01", name, 0, f"'{head}/{layer}' 는 계층 자리가 아니다")


def locate_target(segs: tuple[str, ...], cfg: Config) -> Place | None:
    if not segs:
        return None
    head = segs[0]
    if head == "core" and len(segs) > 1 and segs[1] == "platform":
        return Place("core", None, "platform")
    if head in ("app", "core"):
        return Place(head)
    if head == "shared":
        return Place("shared_ui") if len(segs) > 1 and segs[1] == "ui" else None
    if head not in cfg.contexts:
        return None
    if len(segs) > 1 and segs[1] in ("domain", "application", "infrastructure"):
        return Place("context", head, segs[1])
    if len(segs) > 2 and segs[1] == "adapter" and segs[2] in ("inbound", "outbound"):
        return Place("context", head, segs[2])
    return Place("context", head, None)


def words(raw: str) -> set[str]:
    spaced = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1 \2", raw)
    spaced = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", spaced)
    return {w.lower() for w in re.split(r"[^A-Za-z0-9]+", spaced) if w}


def names_a_port(raw: str) -> bool:
    return any(w in ("port", "ports") or w.startswith("repositor") for w in words(raw))


def edge_rule(src: Place, dst: Place, imp: Import) -> str | None:
    if src.zone == "app":
        return None
    if dst.zone == "app":
        return "A07"
    if src.zone == "core":
        return None if dst.zone == "core" else "A07"
    if src.zone == "shared_ui":
        return "A07" if dst.zone == "context" else None
    if dst.zone == "core":
        return "A03" if dst.layer == "platform" and src.layer == "domain" else None
    if dst.zone == "shared_ui":
        return None if src.layer == "inbound" else "A07"
    if dst.context != src.context:
        return "A04"
    if dst.layer is None:
        return None
    if {src.layer, dst.layer} == {"inbound", "outbound"}:
        return "A05"
    if dst.layer not in SAME_CONTEXT_ALLOWED[src.layer]:
        return "A03"
    if src.layer == "outbound" and dst.layer == "application" and imp.names_symbol and not names_a_port(imp.raw):
        return "A06"
    return None


def zone_heads(cfg: Config) -> set[str]:
    return set(cfg.contexts) | {"app", "core", "shared"}


def parse_python(text: str, file_segs: tuple[str, ...], cfg: Config, root: Root) -> list[Import]:
    try:
        tree = ast.parse(text, feature_version=root.python) if root.python else ast.parse(text)
    except SyntaxError as e:
        raise Unparseable(e.lineno or 0, e.msg)
    heads = zone_heads(cfg)

    def absolute(line: int, segs: tuple[str, ...], raw: str) -> Import:
        structural = len(segs) > 1 and segs[1] in LAYER_DIRS + ("ui",)
        stdlib = python_stdlib(segs[0], root.python)
        if segs[0] in heads and (structural or not stdlib):
            return Import(line, raw, segs)
        if not stdlib and len(segs) > 1 and segs[1] in heads:
            return Import(line, raw, segs[1:])
        return Import(line, raw, None, segs[0])

    out = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for a in node.names:
                out.append(absolute(node.lineno, tuple(a.name.split(".")), a.name))
        elif isinstance(node, ast.ImportFrom):
            module = tuple(node.module.split(".")) if node.module else ()
            if node.level:
                base = file_segs[:-1]
                base = base[: len(base) - (node.level - 1)] if node.level > 1 else base
                for a in node.names:
                    out.append(Import(node.lineno, "." * node.level + ".".join(module + (a.name,)), base + module + (a.name,)))
            else:
                for a in node.names:
                    out.append(absolute(node.lineno, module + (a.name,), ".".join(module + (a.name,))))
    return out


LINE_START_BLOCK_COMMENT = re.compile(r"^[ \t]*/\*.*?\*/", re.M | re.S)


def blank_block_comments(text: str) -> str:
    """Kotlin, Swift 에서 줄 처음에서 시작하는 블록 주석만 공백으로 바꾼다.

    import 는 줄 처음에서 시작할 때만 인정하므로 한 줄 주석 안의 import 는 저절로 무시된다.
    줄 중간에서 시작한 블록 주석 안의 import 줄은 실제 import 로 보고 막는다(놓치는 것보다 낫다).
    """
    return LINE_START_BLOCK_COMMENT.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)


# TypeScript 컴파일러로 파일을 읽는 스크립트. Rust 판(bcode)이 같은 파일을 실행 파일에 넣어 쓴다. 두 판의 스크립트는 하나다.
# TypeScript 를 읽을 때 처음 한 번 읽는다. 읽지 못해도 TypeScript 와 무관한 훅은 일한다.
_ts_reader: str | None = None


def ts_reader() -> str:
    global _ts_reader
    if _ts_reader is None:
        path = HARNESS / "crates" / "structure" / "adapter" / "outbound" / "src" / "ts_reader.js"
        try:
            _ts_reader = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as e:
            raise ToolError(f"TypeScript 컴파일러를 돌릴 스크립트를 읽지 못해 TypeScript 파일을 검사할 수 없다: {e}")
    return _ts_reader


# ts_reader.js 의 출력 꼴. 꼴은 그 스크립트 머리 주석에 적었고, Rust 판(tsc.rs)도 같은 꼴로 검사한다.
# str 은 글, int 는 0 이상 2^32 미만의 정수(bool 은 아니다), [x] 는 x 의 배열, (a, b) 는 그 길이의 배열,
# dict 는 키가 똑같은 객체, 그 밖의 값은 그 값 자체다.
TS_PAIRS = [(int, str)]
TS_READ = {"imports": TS_PAIRS, "diagnostics": TS_PAIRS, "emptyCatches": [int]}
TS_UNREADABLE = {"error": str}
TS_GARBLED = "TypeScript 컴파일러의 출력이 약속한 꼴이 아니다"


def fits(value: object, shape: object) -> bool:
    if shape is str:
        return type(value) is str
    if shape is int:
        return type(value) is int and 0 <= value < 2**32
    if type(shape) is list:
        return type(value) is list and all(fits(v, shape[0]) for v in value)
    if type(shape) is tuple:
        return type(value) is list and len(value) == len(shape) and all(fits(v, s) for v, s in zip(value, shape))
    if type(shape) is dict:
        return type(value) is dict and value.keys() == shape.keys() and all(fits(value[k], s) for k, s in shape.items())
    return type(value) is type(shape) and value == shape


def well_formed(value: object) -> bool:
    """어느 글에도 짝 없는 서로게이트가 없다. Rust 판의 문자열은 그 값을 담지 못한다."""
    if type(value) is str:
        return not any("\ud800" <= c <= "\udfff" for c in value)
    if type(value) is list:
        return all(well_formed(v) for v in value)
    if type(value) is dict:
        return all(well_formed(v) for v in value.values())
    return True


def unique_keys(pairs: list[tuple[str, object]]) -> dict:
    """같은 객체에 같은 키가 두 번 나오면 약속한 꼴이 아니다. json.loads 는 뒤의 값으로 덮어쓴다."""
    out = dict(pairs)
    if len(out) != len(pairs):
        raise ValueError("같은 키가 두 번 나온다")
    return out


def load_typescript_imports(files: list[Path], cfg: Config, root: Root) -> None:
    todo = [p for p in files if p not in cfg.ts_imports]
    if not todo:
        return
    if root.path in cfg.typescript_unavailable:
        raise ToolError(cfg.tool_error or "TypeScript 컴파일러를 쓸 수 없다")
    bases = [str(HARNESS), str(cfg.dir), str(root.path)]
    try:
        reader = ts_reader()
    except ToolError:
        cfg.typescript_unavailable.add(root.path)
        raise
    sent = {str(p) for p in todo}
    try:
        r = subprocess.run(["node", "-e", reader, *bases], input=json.dumps(sorted(sent)).encode(), capture_output=True)
    except OSError:
        cfg.typescript_unavailable.add(root.path)
        raise ToolError("node 를 찾지 못해 TypeScript 파일을 검사할 수 없다. Node.js 를 설치한다")
    if r.returncode != 0:
        stderr = r.stderr.decode("utf-8", "replace").replace("\r\n", "\n").replace("\r", "\n")
        # 줄바꿈은 " | " 로 접어 한 줄로 낸다. Rust 판도 같다.
        raise ToolError(f"TypeScript import 를 읽지 못했다: {stderr.strip()[:300].replace(chr(10), ' | ')}")
    try:
        # -0 은 Rust 판(serde_json)이 정수로 읽지 않는다. 너무 깊이 중첩된 값은 RecursionError 를 낸다. 둘 다 약속한 꼴이 아니다.
        data = json.loads(r.stdout.decode("utf-8"), parse_int=lambda t: -0.0 if t == "-0" else int(t), object_pairs_hook=unique_keys)
    except (ValueError, RecursionError):
        raise ToolError(TS_GARBLED)
    if fits(data, {"error": "missing"}) or (fits(data, {"error": "load", "message": str}) and well_formed(data["message"])):
        cfg.typescript_unavailable.add(root.path)
        if data["error"] == "missing":
            raise ToolError("typescript 패키지를 찾지 못해 TypeScript 파일을 검사할 수 없다. 서비스에서 npm install 을 하거나 blueprint 에서 npm ci 를 한다")
        raise ToolError(f"typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: {data['message']}")
    if not (
        type(data) is dict
        and data.keys() == {"version", "files"}
        and fits(data["version"], str)
        and well_formed(data["version"])
        and type(data["files"]) is dict
        and data["files"].keys() == sent
        and all(fits(result, TS_READ) or fits(result, TS_UNREADABLE) for result in data["files"].values())
    ):
        raise ToolError(TS_GARBLED)
    for f, result in data["files"].items():
        # 응답 전체가 꼴에 맞을 때만 여기 온다. 짝 없는 서로게이트가 든 파일은 Rust 판과 같이 그 파일만 읽지 못한 것으로 둔다.
        if not well_formed(result):
            cfg.ts_imports[Path(f)] = ([], [(0, "TypeScript 컴파일러의 결과를 옮기지 못했다. 문자열에 짝 없는 서로게이트가 있으면 옮기지 못한다")])
            continue
        if "error" in result:
            cfg.ts_imports[Path(f)] = ([], [(0, f"파일을 읽을 수 없다: {result['error']}")])
            continue
        diagnostics = [(line, f"{msg} (TypeScript {data['version']})") for line, msg in result["diagnostics"]]
        cfg.ts_imports[Path(f)] = ([(line, spec) for line, spec in result["imports"]], diagnostics)
        cfg.ts_empty_catches[Path(f)] = result["emptyCatches"]


def tidy(parts: list[str]) -> tuple[str, ...]:
    """경로 조각의 `.` 과 `..` 을 정리한다. 처음보다 위로 올라간 만큼은 `..` 로 남긴다."""
    out: list[str] = []
    for p in parts:
        if p == ".." and out and out[-1] != "..":
            out.pop()
        elif p not in (".", ""):
            out.append(p)
    return tuple(out)


def script_import(line: int, spec: str, paths: list[list[str]], cfg: Config) -> Import:
    """paths 는 설정 폴더 기준으로 가리킬 수 있는 경로다. 어느 TypeScript 루트의 안이면 그 루트의 자리이고, 아니면 소스 루트 밖이다."""
    targets = [tidy(parts) for parts in paths]
    for target in targets:
        for r in cfg.roots:
            base = tidy(r.declared.split("/"))
            inside = target[len(base):]
            if r.lang == "typescript" and target[: len(base)] == base and inside[:1] != ("..",):
                return Import(line, spec, inside)
    return Import(line, spec, None, outside=tuple("/".join(target) for target in targets))


# 소스 루트 밖에 있어도 되는 것. 코드가 아닌 자료다. 여기 없는 확장자와 확장자 없는 이름은 코드로 본다.
DATA_EXTENSIONS = frozenset(
    "json json5 yaml yml toml xml md txt csv html css scss sass less svg png jpg jpeg gif webp avif ico woff woff2 ttf otf mp3 mp4 webm wav ogg m4a flac pdf graphql gql glsl vert frag wgsl glb gltf hdr".split()
)
CODE_BEHIND = tuple(f"{tail}.{ext}" for tail in ("", "/index") for ext in "ts tsx js jsx mts cts mjs cjs".split())


def without_query(spec: str) -> str:
    return re.split(r"[?#]", spec)[0]


def hides_code(imp: Import, cfg: Config) -> bool:
    """`rate.json` 이라고 적어도 `rate.json.ts` 나 `rate.json/index.ts` 가 있으면 TypeScript 는 그 코드를 읽는다."""
    for at in imp.outside:
        for tail in CODE_BEHIND:
            path = cfg.dir / f"{at}{tail}"
            try:
                if stat.S_ISREG(os.stat(path).st_mode):
                    return True
            except (FileNotFoundError, NotADirectoryError):
                continue
            except (OSError, ValueError) as e:
                cfg.tool_error = f"{at} 를 확인하지 못했다: {getattr(e, 'strerror', None) or e}"
                break
    return False


def names_code(spec: str) -> bool:
    name = without_query(spec).rsplit("/", 1)[-1]
    return "." not in name or name.rsplit(".", 1)[-1].lower() not in DATA_EXTENSIONS


def parse_typescript(text: str, file_segs: tuple[str, ...], cfg: Config, root: Root, path: Path) -> list[Import]:
    load_typescript_imports([path], cfg, root)
    specs, diagnostics = cfg.ts_imports[path]
    if diagnostics:
        line, msg = diagnostics[0]
        raise Unparseable(line, msg)
    aliases = sorted(root.alias, key=len, reverse=True)
    out = []
    for line, spec in specs:
        root_parts = root.declared.split("/")
        if spec.startswith("."):
            out.append(script_import(line, spec, [[*root_parts, *file_segs[:-1], *without_query(spec).split("/")]], cfg))
            continue
        alias = next((a for a in aliases if spec.startswith(a)), None)
        if alias is not None:
            rest = root.alias[alias].strip("/") + "/" + spec[len(alias):]
            out.append(script_import(line, spec, [[*root_parts, *without_query(rest).split("/")]], cfg))
            continue
        if spec.startswith("/"):
            # 번들러는 `/` 를 프로젝트 폴더로 읽는다. 소스 루트의 바로 위부터 설정 폴더까지 가운데 어느 것인지는 모른다.
            above = tidy(root_parts)[:-1]
            out.append(script_import(line, spec, [[*above[:n], *without_query(spec).split("/")] for n in range(len(above), -1, -1)], cfg))
            continue
        pkg = "/".join(spec.split("/")[:2]) if spec.startswith("@") else spec.split("/")[0]
        out.append(Import(line, spec, None, pkg))
    return out


def rust_crate_target(name: str, cfg: Config) -> tuple[str, ...] | None:
    norm = name.replace("-", "_")
    for layer in LAYERS:
        suffix = "_" + layer
        if norm.endswith(suffix) and norm[: -len(suffix)] in cfg.contexts:
            ctx = norm[: -len(suffix)]
            return (ctx, "adapter", layer) if layer in ("inbound", "outbound") else (ctx, layer)
    if norm == "app" and any((r.path / "app").is_dir() for r in cfg.roots if r.lang == "rust"):
        return ("app",)
    return None


def cargo_workspace_deps(crate_dir: Path, manifest: dict) -> tuple[Path, dict]:
    if "workspace" in manifest:
        return crate_dir, manifest["workspace"].get("dependencies", {})
    explicit = manifest.get("package", {}).get("workspace")
    candidates = [(crate_dir / explicit).resolve()] if explicit else list(crate_dir.parents)
    for d in candidates:
        path = d / "Cargo.toml"
        if path.is_file():
            try:
                data = tomllib.loads(path.read_text(encoding="utf-8-sig"))
            except tomllib.TOMLDecodeError:
                continue
            if "workspace" in data:
                return d, data["workspace"].get("dependencies", {})
    return crate_dir, {}


def parse_cargo(text: str, crate_dir: Path, cfg: Config, root: Root) -> list[Import]:
    data = tomllib.loads(text)
    def dep_tables(t: dict) -> list[tuple[dict, bool]]:
        return [
            (t.get("dependencies", {}), False),
            (t.get("build-dependencies", t.get("build_dependencies", {})), False),
            (t.get("dev-dependencies", t.get("dev_dependencies", {})), True),
        ]

    tables = dep_tables(data)
    for t in data.get("target", {}).values():
        tables += dep_tables(t)
    ws_dir, ws_deps = cargo_workspace_deps(crate_dir, data)
    lines = text.splitlines()
    out = []
    for deps, dev in tables:
        for key, spec in deps.items():
            line = next(
                (i for i, l in enumerate(lines, 1) if re.match(rf"\s*({re.escape(key)}(\.workspace)?\s*=|\[.*dependencies\.{re.escape(key)}\])", l)),
                0,
            )
            spec = spec if isinstance(spec, dict) else {}
            base = crate_dir
            if spec.get("workspace"):
                inherited = ws_deps.get(key, {})
                spec = {**(inherited if isinstance(inherited, dict) else {}), **{k: v for k, v in spec.items() if k != "workspace"}}
                base = ws_dir
            package = spec.get("package", key)
            if "path" in spec:
                dep_dir = on_disk(base / spec["path"])
                owner = next((r for r in cfg.roots if r.lang == "rust" and dep_dir.is_relative_to(r.path)), None)
                segs = dep_dir.relative_to(owner.path).parts if owner else ()
                if owner and not skipped(dep_dir / "Cargo.toml", owner, cfg.contexts) and internal_place(segs, cfg) is not None:
                    out.append(Import(line, package, segs, names_symbol=False))
                    continue
            target = None if ("git" in spec or "registry" in spec) else rust_crate_target(package, cfg)
            if target:
                out.append(Import(line, package, target, names_symbol=False))
            elif not dev:
                out.append(Import(line, package, None, package.replace("-", "_")))
    return out


def internal_place(segs: tuple[str, ...], cfg: Config) -> Place | None:
    place = locate_target(segs, cfg)
    if place is None or (place.zone == "context" and place.layer is None):
        return None
    return place


def kotlin_package(code: str) -> tuple[str, ...] | None:
    depth = 0
    for line in code.splitlines():
        stripped = line.strip()
        bare = re.sub(r"//.*$", "", re.sub(r"/\*.*?\*/", "", re.sub(r'"(?:\\.|[^"\\])*"', '""', stripped)))
        if depth:
            depth = max(0, depth + bare.count("(") - bare.count(")"))
            continue
        if not stripped or stripped.startswith("//"):
            continue
        if stripped.startswith("@file:"):
            depth = max(0, bare.count("(") - bare.count(")"))
            continue
        m = re.match(r"package\s+([\w.`]+)", stripped)
        return tuple(p.strip("`") for p in m.group(1).split(".")) if m else None
    return None


def kotlin_prefix(code: str, dirs: tuple[str, ...]) -> tuple[str, ...] | None:
    pkg = kotlin_package(code)
    if pkg is None:
        return None
    if dirs and pkg[-len(dirs):] != dirs:
        return None
    return pkg[: len(pkg) - len(dirs)]


def kotlin_prefixes(cfg: Config) -> list[tuple[str, ...]]:
    if cfg.kotlin_prefixes is None:
        found = set()
        for r in cfg.roots:
            if r.lang != "kotlin":
                continue
            for p in iter_sources(r, cfg.contexts):
                try:
                    text = p.read_text(encoding="utf-8-sig")
                except (OSError, ValueError):
                    continue
                prefix = kotlin_prefix(blank_block_comments(text), p.relative_to(r.path).parts[:-1])
                if prefix is not None:
                    found.add(prefix)
        cfg.kotlin_prefixes = sorted(found, key=len, reverse=True)
    return cfg.kotlin_prefixes


def kotlin_segments(parts: tuple[str, ...], prefixes: list[tuple[str, ...]], cfg: Config) -> tuple[str, ...] | None:
    for prefix in prefixes:
        if len(parts) > len(prefix) and parts[: len(prefix)] == prefix:
            rest = parts[len(prefix):]
            if internal_place(rest, cfg):
                return rest
    for i, s in enumerate(parts[:-1]):
        if s in cfg.contexts and parts[i + 1] in LAYER_DIRS:
            return parts[i:]
        if s == "shared" and parts[i + 1] == "ui":
            return parts[i:]
    return None


KT_IMPORT = re.compile(r"^\s*import\s+([\w.`]+)", re.M)


def parse_kotlin(text: str, file_segs: tuple[str, ...], cfg: Config, root: Root) -> list[Import]:
    code = blank_block_comments(text)
    prefixes = list(kotlin_prefixes(cfg))
    own = kotlin_prefix(code, file_segs[:-1])
    if own is not None and own not in prefixes:
        prefixes = sorted(prefixes + [own], key=len, reverse=True)
    out = []
    for m in KT_IMPORT.finditer(code):
        name = m.group(1).replace("`", "")
        line = code.count("\n", 0, m.start(1)) + 1
        segs = kotlin_segments(tuple(name.split(".")), prefixes, cfg)
        out.append(Import(line, name, segs) if segs else Import(line, name, None, name))
    return out


SW_IMPORT = re.compile(
    r"^\s*(?:@\w+\s+)*import\s+(?:(?:struct|class|enum|protocol|func|var|let|typealias)\s+)?([\w.]+)", re.M
)
SW_LAYER = {"Domain": "domain", "Application": "application", "Inbound": "inbound", "Outbound": "outbound", "Infrastructure": "infrastructure"}


def camel_to_snake(s: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "_", s).lower()


def parse_swift(text: str, file_segs: tuple[str, ...], cfg: Config, root: Root) -> list[Import]:
    code = blank_block_comments(text)
    out = []
    for m in SW_IMPORT.finditer(code):
        raw = m.group(1)
        module = raw.split(".")[0]
        line = code.count("\n", 0, m.start(1)) + 1
        target = None
        if module == "App":
            target = ("app",)
        elif module == "CoreTypes" and any((r.path / "core").is_dir() for r in cfg.roots if r.lang == "swift"):
            target = ("core",)
        elif module == "CorePlatform" and any((r.path / "core" / "platform").is_dir() for r in cfg.roots if r.lang == "swift"):
            target = ("core", "platform")
        elif module in ("SharedUi", "SharedUI"):
            target = ("shared", "ui")
        else:
            for suffix, layer in SW_LAYER.items():
                ctx = camel_to_snake(module[: -len(suffix)]) if module.endswith(suffix) else None
                if ctx in cfg.contexts:
                    target = (ctx, "adapter", layer) if layer in ("inbound", "outbound") else (ctx, layer)
                    break
        out.append(Import(line, raw, target, names_symbol="." in raw) if target else Import(line, raw, None, module))
    return out


PARSERS = {
    "python": parse_python,
    "kotlin": parse_kotlin,
    "swift": parse_swift,
}


PYTHON_STDLIB_REMOVED = {
    (3, 12): {"asynchat", "asyncore", "distutils", "imp", "smtpd"},
    (3, 13): {
        "aifc", "audioop", "cgi", "cgitb", "chunk", "crypt", "imghdr", "lib2to3", "mailcap", "msilib", "nis",
        "nntplib", "ossaudiodev", "pipes", "sndhdr", "spwd", "sunau", "telnetlib", "uu", "xdrlib",
    },
}


def python_stdlib(name: str, version: tuple[int, int] | None) -> bool:
    if name in sys.stdlib_module_names:
        return True
    return version is not None and any(version < removed_in and name in mods for removed_in, mods in PYTHON_STDLIB_REMOVED.items())


def domain_allows(external: str, lang: str, allowed: list[str], python: tuple[int, int] | None = None) -> bool:
    if lang == "python" and python_stdlib(external, python):
        return True
    for a in allowed:
        if a.endswith(".") and external.startswith(a):
            return True
        if external == a:
            return True
    return False


def check_imports(place: Place, imports: list[Import], rel: str, cfg: Config, root: Root, allowed: list[str]) -> list[Violation]:
    found = []
    for imp in imports:
        if imp.outside:
            if names_code(imp.raw) or hides_code(imp, cfg):
                found.append(Violation("A01", rel, imp.line, f"소스 루트 밖의 코드 {imp.raw} 를 import 한다"))
        elif imp.segments is not None:
            dst = locate_target(imp.segments, cfg)
            if dst is None:
                continue
            if dst.zone == "core" and dst.layer == "platform" and not any((r.path / "core" / "platform").is_dir() for r in cfg.roots if r.lang == root.lang):
                dst = Place("core")
            rule = edge_rule(place, dst, imp)
            if rule:
                found.append(Violation(rule, rel, imp.line, f"{imp.raw} 를 import 한다 ({place.label()} → {dst.label()})"))
        elif place.layer == "domain" and not domain_allows(imp.external, root.lang, allowed, root.python):
            found.append(Violation("A08", rel, imp.line, f"domain 이 외부 라이브러리 {imp.external} 를 import 한다"))
    return found


def rust_crate_dir(path: Path, root: Root) -> Path | None:
    segs = path.relative_to(root.path).parts
    depth = 3 if len(segs) > 2 and segs[1] == "adapter" else 2
    return root.path.joinpath(*segs[:depth]) if len(segs) > depth else None


def check_file(path: Path, root: Root, cfg: Config, rules: dict) -> list[Violation]:
    rel_cfg = path.relative_to(cfg.dir).as_posix()
    allowed = rules.get("domain_allowed", {}).get(root.lang, [])
    if root.lang == "rust" and path.name == "Cargo.toml":
        segs = path.parent.relative_to(root.path).parts
        place = locate_target(segs, cfg)
        if place is None or (place.zone == "context" and place.layer is None):
            return []
        try:
            imports = parse_cargo(path.read_text(encoding="utf-8-sig"), path.parent, cfg, root)
        except (tomllib.TOMLDecodeError, OSError, ValueError) as e:
            return [Violation("A12", rel_cfg, 0, f"Cargo.toml 을 읽을 수 없다: {e}")]
        return check_imports(place, imports, rel_cfg, cfg, root, allowed)
    segs = path.relative_to(root.path).parts
    place = locate_file(segs, cfg, root.lang)
    if isinstance(place, Violation):
        return [Violation(place.rule, rel_cfg, 0, place.detail)]
    if root.lang == "rust":
        crate = rust_crate_dir(path, root)
        if place.zone == "context" and (crate is None or not (crate / "Cargo.toml").is_file()):
            return [Violation("A01", rel_cfg, 0, "Rust 는 컨텍스트와 계층마다 crate 를 둔다. 이 계층 폴더에 Cargo.toml 이 없다")]
        return []
    try:
        text = path.read_text(encoding="utf-8-sig")
    except (UnicodeDecodeError, OSError) as e:
        return [Violation("A12", rel_cfg, 0, f"파일을 읽을 수 없다: {e}")]
    if root.lang == "kotlin" and kotlin_prefix(blank_block_comments(text), segs[:-1]) is None:
        return [Violation("A01", rel_cfg, 0, "Kotlin 의 package 선언이 폴더 경로와 다르다. package 는 <접두사>.<컨텍스트>.<계층> 이다")]
    try:
        if root.lang == "typescript":
            imports = parse_typescript(text, segs, cfg, root, path)
        else:
            imports = PARSERS[root.lang](text, segs, cfg, root)
    except Unparseable as e:
        return [Violation("A12", rel_cfg, e.line, f"구문을 해석하지 못했다: {e.message}")]
    except ToolError as e:
        cfg.tool_error = str(e)
        return []
    swallowed = [Violation("L01", rel_cfg, line, "비어 있는 catch 가 실패를 삼킨다") for line in cfg.ts_empty_catches.get(path, [])]
    return swallowed + check_imports(place, imports, rel_cfg, cfg, root, allowed)


def skipped(path: Path, root: Root, contexts: frozenset[str]) -> bool:
    dirs = path.relative_to(root.path).parts[:-1]
    if dirs and dirs[0] in contexts:
        dirs = dirs[1:]
    return any(d in SKIP_DIRS or d.startswith(".") for d in dirs)


def is_source(path: Path, root: Root) -> bool:
    if root.lang == "rust" and path.name == "Cargo.toml":
        return True
    return path.suffix in EXTENSIONS[root.lang]


def iter_sources(root: Root, contexts: frozenset[str] = frozenset()):
    for p in sorted(root.path.rglob("*")):
        if p.is_file() and is_source(p, root) and not skipped(p, root, contexts):
            yield p


def root_of(path: Path, cfg: Config) -> Root | None:
    for r in cfg.roots:
        if path.is_relative_to(r.path) and is_source(path, r) and not skipped(path, r, cfg.contexts):
            return r
    return None


def prefetch_typescript(files: list[Path], cfg: Config, root: Root) -> None:
    try:
        load_typescript_imports(files, cfg, root)
    except ToolError as e:
        cfg.tool_error = str(e)


def run(cfg: Config, rules: dict, files: list[Path] | None) -> list[Violation]:
    """위반 목록을 돌려준다. 일부 파일을 검사하지 못했으면 cfg.tool_error 에 이유를 남긴다."""
    cfg.tool_error = None
    cfg.typescript_unavailable = set()
    found: list[Violation] = []
    if files is not None:
        files = list(dict.fromkeys(files))  # 링크와 원본이 같은 파일로 풀리면 한 번만 검사한다
    if files is None:
        for r in cfg.roots:
            sources = list(iter_sources(r, cfg.contexts))
            if r.lang == "typescript":
                prefetch_typescript(sources, cfg, r)
            for p in sources:
                found += check_file(p, r, cfg, rules)
    else:
        targets = [(p, root_of(p, cfg)) for p in files if p.is_file()]
        targets = [(p, r) for p, r in targets if r]
        for r in cfg.roots:
            if r.lang == "typescript":
                prefetch_typescript([p for p, pr in targets if pr is r], cfg, r)
        for p, r in targets:
            found += check_file(p, r, cfg, rules)
    return found


def format_violation(v: Violation, rules: dict) -> str:
    r = rules["by_id"][v.rule]
    where = f"{v.file}:{v.line}" if v.line else v.file
    return (
        f"위반 [{v.rule}] {r['title']}: {where} {v.detail}\n"
        f"  규칙: {r['rule']} (근거: {r['doc']})\n"
        f"  고치는 법: {r['fix']}"
    )


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="archcheck")
    ap.add_argument("files", nargs="*", type=Path)
    ap.add_argument("--config", type=Path)
    a = ap.parse_args(argv)
    rules = load_rules()
    files = [e for f in a.files for e in file_ends(f)] or None
    start = files[0].parent if files else Path.cwd()
    cfg_path = a.config.resolve() if a.config else find_config(start)
    if cfg_path is None:
        print(f"archcheck: {CONFIG_NAME} 를 찾지 못했다. new-service 스킬로 설정 파일을 만든다.", file=sys.stderr)
        return 3
    try:
        cfg = load_config(cfg_path)
    except ConfigError as e:
        print(format_violation(Violation("A11", CONFIG_NAME, 0, str(e)), rules), file=sys.stderr)
        return 1
    found = run(cfg, rules, files)
    for v in sorted(found, key=lambda v: (v.file, v.line, v.rule)):
        print(format_violation(v, rules), file=sys.stderr)
    if found:
        print(f"archcheck: 위반 {len(found)}건", file=sys.stderr)
    if cfg.tool_error:
        print(f"archcheck: 일부 파일을 검사하지 못했다. {cfg.tool_error}", file=sys.stderr)
    if found or cfg.tool_error:
        return 1
    if files is None:
        print("archcheck: 위반 없음")
    return 0


if __name__ == "__main__":
    sys.exit(main())
