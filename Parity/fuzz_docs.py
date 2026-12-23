#!/usr/bin/env python3
"""무작위로 고친 OpenAPI 명세에서 두 판의 docs 가 같은 문서를 만드는지 본다.

    cargo build -p bcode               먼저 실행 파일을 만든다
    fuzz_docs.py                       씨앗 1 로 명세 1000개를 본다
    fuzz_docs.py --seed N --count M    씨앗과 개수를 정한다
    fuzz_docs.py --bin PATH            비교할 실행 파일(기본: target/debug/bcode)

아래 SPEC 의 값을 한 곳에서 네 곳까지 무작위로 바꾸거나 지운다. 두 판이 다 만들면 세 문서가 바이트까지 같아야 하고, 한 판만 실패하면 어긋난 것이다.
두 판이 다 실패하면 이유의 글은 견주지 않고 다른 것의 수만 적는다. 타입이 틀린 명세의 이유는 Python 이 낸 예외의 글이라 Python 버전마다 다르다.
SPEC 은 diff_cli.py 의 docs 시나리오도 쓴다.
종료 코드: 0 어긋남 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import copy
import json
import os
import random
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "scripts"))
import docs  # noqa: E402

ORDER = {"$ref": "#/components/schemas/Order"}
RICH = {"$ref": "#/components/schemas/Rich"}
TEXT = {"type": "string"}


def body(schema: object, kind: str = "application/json") -> dict:
    return {"content": {kind: {"schema": schema}}}


SPEC = {
    "openapi": "3.1.0",
    "info": {"title": "주문 | API <1>", "version": "1"},
    "security": [{"bearer": []}],
    "paths": {
        "/orders/{id}": {
            "parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "string", "format": "uuid"}}],
            "get": {"tags": ["주문"], "summary": "주문 하나", "responses": {"200": {"description": "찾음", **body(ORDER)}, "404": {"$ref": "#/components/responses/NotFound"}}},
            "delete": {"security": [], "responses": {"204": {"description": "지웠다"}}},
        },
        "/orders": {"post": {
            "tags": ["주문"],
            "requestBody": {"required": True, **body({"type": "object", "required": ["items"], "properties": {
                "items": {"type": "array", "minItems": 1, "items": {"type": "object", "properties": {"sku": {"type": "string", "pattern": "^a|b$"}}}},
            }})},
            "responses": {"default": {"description": "실패"}},
        }},
        "/x": {"$ref": "#/components/pathItems/X"},
    },
    "webhooks": {"hook": {"post": {"responses": {"200": {"description": "ok"}}}}},
    "components": {
        "responses": {"NotFound": {"description": "주문이 없다", **body({"$ref": "#/components/schemas/Error"})}},
        "parameters": {"P/q": {"name": "p", "in": "header"}},
        "pathItems": {"X": {"patch": {
            "tags": ["t|<"], "deprecated": True, "summary": "s", "description": "d", "security": [{"a": ["r", "w"], "b": []}, {}],
            "parameters": [
                {"name": "id", "in": "query", **body(TEXT)},
                {"name": "id", "in": "query", "required": True, "description": "나중 것", "schema": RICH},
                {"$ref": "#/components/parameters/P~1q"},
            ],
            "requestBody": {"content": {"a/b": {"schema": RICH}, "c/d": {"schema": {"type": "object", "properties": {"m": {"type": "integer"}}}}, "e/f": {}}},
            "responses": {"422": body({"$ref": "#/components/schemas/HTTPValidationError"}), "500": {"description": "e"}, "": {}},
        }}},
        "schemas": {
            "Order": {"type": "object", "required": ["id"], "properties": {
                "id": TEXT,
                "memo": {"anyOf": [{"type": "string", "maxLength": 20}, {"type": "null"}], "description": "첫 줄\n둘째 | 줄 <b>"},
                "parent": ORDER,
                "price": {"type": "integer", "exclusiveMinimum": 0.0, "default": 0, "maximum": 123456789012345678901234567890},
            }},
            "order": {"anyOf": [{"type": "object", "properties": {"a": TEXT}}, {"$ref": "#/components/schemas/Base"}, True]},
            "Error": {"allOf": [{"$ref": "#/components/schemas/Base"}, {"type": "object", "properties": {"code": {"type": ["string", "null"]}}}]},
            "Base": {"type": "object", "additionalProperties": {"type": "integer"}},
            "한글 이름!": True,
            "Rich": {"type": ["object", "null"], "description": "d", "required": ["a"], "properties": {
                "a": {"type": "array", "prefixItems": [{"type": "integer"}, True], "uniqueItems": True},
                "b": {"type": "string", "format": "date", "nullable": True, "readOnly": True, "deprecated": True, "description": " x\ty\u001f\u00a0z "},
                "c": {"type": "number", "minimum": 1.0, "exclusiveMinimum": True, "maximum": 1e16, "exclusiveMaximum": 3.5, "multipleOf": 1e-05, "default": [1, {"k": 1.5e300, "가": "나\"\u0001"}]},
                "d": {"nullable": True, "oneOf": [
                    {"type": "object", "properties": {"q": {"const": 1}}, "description": "D"},
                    {"type": "object", "additionalProperties": {"type": "object", "properties": {"z": {"enum": [1, None, True, "x`y"]}}}},
                    {"type": "null"},
                ]},
                "e": {"allOf": [ORDER, {"type": "string", "minLength": 2, "pattern": "a  b"}]},
                "f": {"items": {"anyOf": [TEXT, {"type": "null"}], "minItems": 3}},
                "g": {"properties": {}},
                "h": {},
            }},
        },
    },
}

VALUES = [
    None, True, False, 0, 1, -3, 2.0, 1e22, 1.5e-7, 12345678901234567890123, 1608882928643910.25, "", "a", "get", "$ref", "3.1", "it's \"q\"\n\\\x01\x7f",
    "\u2028x\x1fy", "\u00c0B \u3131-_ \u03a3", [], [1], ["a", "id"], [[1]], [None], {}, {"a": 1}, ORDER, {"$ref": "#/x"}, {"$ref": "other"}, {"$ref": 5},
    {"type": "null"}, {"get": {}}, [TEXT],
]
KEYS = [
    "$ref", "anyOf", "oneOf", "allOf", "items", "properties", "type", "format", "nullable", "default", "enum", "const", "required", "minimum",
    "exclusiveMinimum", "description", "additionalProperties", "parameters", "requestBody", "tags", "security", "deprecated", "content", "schema",
    "prefixItems", "pattern",
]


def places(value: object) -> list[tuple[dict | list, object]]:
    """값을 바꿀 수 있는 자리 모두."""
    keys = list(value) if isinstance(value, dict) else range(len(value)) if isinstance(value, list) else []
    return [place for key in keys for place in [(value, key), *places(value[key])]]


def changed(rng: random.Random) -> dict:
    spec = json.loads(json.dumps(SPEC))
    for _ in range(rng.choice([1, 1, 1, 2, 4])):
        holder, key = rng.choice(places(spec))
        kind = rng.random()
        if kind < 0.1:
            del holder[key]
        elif kind < 0.25 and isinstance(holder, dict):
            holder[rng.choice(KEYS)] = copy.deepcopy(rng.choice(VALUES))
        else:
            holder[key] = copy.deepcopy(rng.choice(VALUES))
    return spec


def both(bcode: Path, top: Path, spec: dict) -> tuple[list[str] | str, list[str] | str]:
    """두 판이 만든 세 문서. 실패했으면 이유의 글이다."""
    (top / "Docs/api").mkdir(parents=True)
    (top / "src").mkdir()
    (top / "archcheck.toml").write_text('[[root]]\npath = "src"\nlang = "python"\n')
    source = top / "Docs/api/openapi.json"
    source.write_text(json.dumps(spec), encoding="utf-8")
    try:
        python = list(docs.api_docs(source, docs.Files(top)).values())
    except docs.DocsError as e:
        python = f"docs: {e}\n"
    r = subprocess.run([str(bcode), "docs", "write"], cwd=top, capture_output=True, text=True, encoding="utf-8")
    made = [source.with_name(name) for name in docs.API_FILES]
    return python, [page.read_bytes().decode("utf-8") for page in made] if r.returncode == 0 else r.stderr


def main() -> int:
    ap = argparse.ArgumentParser(description="무작위로 고친 명세에서 두 판의 docs 를 비교한다")
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "debug" / "bcode")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--count", type=int, default=1000)
    a = ap.parse_args()
    if not a.bin.is_file():
        print(f"fuzz_docs: 비교할 실행 파일이 없다: {a.bin}. 먼저 cargo build -p bcode 를 돌린다", file=sys.stderr)
        return 2
    rng = random.Random(a.seed)
    specs = [SPEC, *(changed(rng) for _ in range(a.count - 1))]
    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        found = list(pool.map(lambda at: both(a.bin.resolve(), Path(tmp).resolve() / str(at), specs[at]), range(len(specs))))
    made = sum(isinstance(python, list) for python, _ in found)
    other_words = sum(isinstance(python, str) and isinstance(rust, str) and python != rust for python, rust in found)
    wrong = [at for at, (python, rust) in enumerate(found) if python != rust and not (isinstance(python, str) and isinstance(rust, str))]
    for at in wrong[:5]:
        print(f"어긋남 {at}번째 명세: {json.dumps(specs[at], ensure_ascii=False)}")
        print(*(side if isinstance(side, str) else "만들었다" for side in found[at]), sep="\n")
    print(f"명세 {len(specs)}개: 두 판이 다 만든 것 {made}, 어긋난 것 {len(wrong)}, 다 실패했지만 이유의 글이 다른 것 {other_words}")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
