"""코드에서 만든 문서와, 문서가 코드와 달라졌을 때의 실패를 진짜 레포에서 돌려 본다."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
import unicodedata
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent

SPEC = {
    "openapi": "3.1.0",
    "info": {"title": "주문 API", "version": "1"},
    "security": [{"bearer": []}],
    "paths": {
        "/orders/{id}": {
            "parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "string", "format": "uuid"}}],
            "get": {
                "tags": ["주문"],
                "summary": "주문 하나",
                "responses": {
                    "200": {"description": "찾음", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Order"}}}},
                    "404": {"$ref": "#/components/responses/NotFound"},
                },
            },
        },
        "/health": {"get": {"security": [], "responses": {"204": {"description": "켜져 있음"}}}},
        "/orders": {
            "post": {
                "tags": ["주문"],
                "requestBody": {
                    "required": True,
                    "content": {"application/json": {"schema": {
                        "type": "object",
                        "required": ["items"],
                        "properties": {"items": {"type": "array", "minItems": 1, "items": {
                            "type": "object", "properties": {"sku": {"type": "string", "pattern": "^a|b$"}}}}},
                    }}},
                },
                "responses": {"default": {"description": "실패"}},
            }
        },
    },
    "components": {
        "responses": {"NotFound": {"description": "주문이 없다", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}}},
        "schemas": {
            "Order": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": {"type": "string"},
                    "status": {"enum": ["paid", "sent"]},
                    "memo": {"anyOf": [{"type": "string", "maxLength": 20}, {"type": "null"}], "description": "첫 줄\n둘째 | 줄 <b>"},
                    "parent": {"$ref": "#/components/schemas/Order"},
                    "price": {"type": "integer", "exclusiveMinimum": 0.0, "default": 0},
                    "where": {"type": "array", "title": "Where", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}},
                },
            },
            "Error": {"allOf": [{"$ref": "#/components/schemas/Base"}, {"type": "object", "properties": {"code": {"type": ["string", "null"]}}}]},
            "Base": {"type": "object", "additionalProperties": {"type": "integer"}},
        },
    },
}


class DocsTest(unittest.TestCase):
    def setUp(self):
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.top = Path(holder.name).resolve()
        subprocess.run(["git", "init", "-q", str(self.top)], check=True)
        self.put("archcheck.toml", 'contexts = ["ordering", "payment"]\n[[root]]\npath = "src"\nlang = "python"\n')
        self.put("src/ordering/domain/order.py", "x = 1\n")
        self.put("src/ordering/adapter/inbound/http.py", "x = 1\n")
        self.put(".gitignore", "local/\n")
        self.put("src/ordering/domain/local/mine.py", "x = 1\n")

    def put(self, name: str, text: str) -> Path:
        path = self.top / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def add(self):
        subprocess.run(["git", "-C", str(self.top), "add", "-A"], check=True)

    def docs(self, action: str) -> subprocess.CompletedProcess:
        self.add()
        return subprocess.run(
            [sys.executable, str(HARNESS / "scripts" / "docs.py"), action], cwd=self.top, capture_output=True, text=True, encoding="utf-8"
        )

    def read(self, name: str) -> str:
        return (self.top / "Docs" / name).read_text(encoding="utf-8")

    def ready(self, spec: dict | None = None):
        self.put("Docs/domains/ordering.md", "# 주문\n")
        if spec:
            self.put("Docs/api/openapi.json", json.dumps(spec))
        r = self.docs("write")
        self.assertEqual(0, r.returncode, r.stderr)
        r = self.docs("check")
        self.assertEqual(0, r.returncode, r.stderr)

    def test_a_repo_that_did_not_turn_it_on_is_left_alone(self):
        self.assertEqual(0, self.docs("check").returncode)
        self.put("Docs/structure.md", "# 사람이 쓴 구조\n")
        self.assertEqual(0, self.docs("check").returncode)
        r = self.docs("write")
        self.assertEqual(1, r.returncode)
        self.assertIn("덮어쓰지 않았다", r.stderr)
        self.assertEqual("# 사람이 쓴 구조\n", self.read("structure.md"))

    def test_a_page_in_another_encoding_was_not_made_by_bcode(self):
        old = "# 구조\n".encode("cp949")
        for name in ("structure.md", "api/errors.md"):
            with self.subTest(name=name):
                page = self.put(f"Docs/{name}", "")
                page.write_bytes(old)
                r = self.docs("check")
                self.assertEqual((0, "", ""), (r.returncode, r.stdout, r.stderr))
        self.put("Docs/api/openapi.json", json.dumps(SPEC))
        r = self.docs("write")
        self.assertEqual(1, r.returncode)
        self.assertIn("Docs/structure.md, Docs/api/errors.md 은 사람이 쓴 문서라 덮어쓰지 않았다", r.stderr)
        self.assertEqual([old, old], [(self.top / "Docs" / n).read_bytes() for n in ("structure.md", "api/errors.md")])
        self.assertFalse((self.top / "Docs/api/dtos.md").exists())

    def test_a_made_page_that_broke_later_does_not_turn_it_off(self):
        self.ready()
        page = self.top / "Docs/structure.md"
        page.write_bytes(page.read_bytes() + b"\xff")
        r = self.docs("check")
        self.assertEqual(1, r.returncode)
        self.assertIn("Docs/structure.md 이 UTF-8 이 아니다", r.stderr)
        self.assertEqual(0, self.docs("write").returncode)
        self.assertEqual(0, self.docs("check").returncode)

    def test_structure_follows_the_folders_and_ignores_local_files(self):
        self.ready()
        text = self.read("structure.md")
        self.assertIn("inbound/", text)
        self.assertNotIn("local", text)
        self.assertNotIn("payment", text, "아직 코드가 없는 컨텍스트")
        self.put("src/ordering/application/pay.py", "x = 1\n")
        r = self.docs("check")
        self.assertEqual(1, r.returncode)
        self.assertIn("structure.md 이 코드와 다르다", r.stderr)

    def test_every_context_needs_its_own_page(self):
        self.ready()
        self.put("src/payment/domain/card.py", "x = 1\n")
        r = self.docs("write")
        self.assertEqual(1, r.returncode)
        self.assertIn("domains/payment.md", r.stderr)
        self.put("Docs/domains/payment.md", "# 결제\n")
        self.assertEqual(0, self.docs("check").returncode)
        self.put("Docs/domains/coupon.md", "# 쿠폰\n")
        self.assertIn("coupon.md", self.docs("check").stderr)

    def test_a_rule_that_points_at_missing_code_is_caught(self):
        self.ready()
        page = "| 규칙 | `src/ordering/domain/order.py` | `GET /orders` | `a/b` | `src/ordering/**` | `src/ordering/` |\n"
        self.put("Docs/domains/ordering.md", page)
        self.assertEqual(0, self.docs("check").returncode)
        self.put("Docs/domains/ordering.md", page + "`src/ordering/domain/gone.py`\n")
        r = self.docs("check")
        self.assertEqual(1, r.returncode)
        self.assertIn("src/ordering/domain/gone.py 가 git 에 없다", r.stderr)
        self.put("Docs/domains/ordering.md", "`src/ordering/domain/Order.py`\n")
        self.assertEqual(1, self.docs("check").returncode, "대소문자가 다르면 Linux 에서는 없는 파일이다")
        (self.top / "Docs/domains/ordering.md").write_bytes(b"\xff\xfe")
        r = self.docs("check")
        self.assertIn("UTF-8", r.stderr)
        self.assertNotIn("Traceback", r.stderr)

    def test_api_documents_say_what_the_server_says(self):
        self.ready(SPEC)
        endpoints, dtos, errors = (self.read(f"api/{n}.md") for n in ("endpoints", "dtos", "errors"))
        for text in (
            "### `GET /orders/{id}`",
            "| `id` | path | string(uuid) | 예 |",
            "| 200 | [Order](dtos.md#order) (`application/json`) | 찾음 |",
            "- 인증: `bearer`",
            "- 인증: 없음",
            "| `items` | 객체 목록 | 예 | 1개 이상 |",
            r"| `items[].sku` | string |  | 꼴 `^a\|b$` |",
        ):
            self.assertIn(text, endpoints)
        for text in (
            "| `id` | string | 예 |",
            '| `status` | `paid`, `sent` |',
            r"| `memo` | string 또는 null |  | 20자 이하 | 첫 줄 둘째 \| 줄 &lt;b> |",
            "| `parent` | [Order](dtos.md#order) |",
            "0 초과, 기본값 `0`",
            "| `where` | (string 또는 integer) 목록 |  |  |  |",
            "[Base](dtos.md#base) 그리고 객체",
            "| `code` | string 또는 null |",
            "객체(값은 integer)",
        ):
            self.assertIn(text, dtos)
        self.assertIn("| `GET /orders/{id}` | 404 | [Error](dtos.md#error) (`application/json`) | 주문이 없다 |", errors)
        self.assertIn("| `POST /orders` | default |", errors)
        self.assertIn("## 오류를 적지 않은 엔드포인트\n\n- `GET /health`", errors)

    def test_an_edited_page_a_changed_spec_or_a_removed_spec_is_caught(self):
        self.ready(SPEC)
        page = self.top / "Docs/api/dtos.md"
        page.write_text(page.read_text(encoding="utf-8") + "손으로 더함\n", encoding="utf-8")
        self.assertIn("dtos.md 이 코드와 다르다", self.docs("check").stderr)
        self.docs("write")
        changed = json.loads(json.dumps(SPEC))
        changed["components"]["schemas"]["Order"]["properties"]["id"]["type"] = "integer"
        self.put("Docs/api/openapi.json", json.dumps(changed))
        self.assertEqual(1, self.docs("check").returncode)
        (self.top / "Docs/api/openapi.json").unlink()
        self.assertIn("openapi.json 이 없다", self.docs("check").stderr)
        self.assertEqual(0, self.docs("write").returncode)
        self.assertFalse(page.exists())

    def test_only_what_is_committed_counts(self):
        """로컬에서 통과한 커밋은 새로 받은 사본에서도 통과한다."""
        self.ready(SPEC)
        script = [sys.executable, str(HARNESS / "scripts" / "docs.py")]
        env = os.environ | {"BCODE_INDEX": str(self.top / ".git/index")}
        run = lambda action, **kw: subprocess.run([*script, action], cwd=self.top, capture_output=True, text=True, encoding="utf-8", **kw)
        self.add()
        self.assertEqual(0, run("check", env=env).returncode)
        self.put("src/ordering/domain/scratch/try.py", "x = 1\n")
        r = run("write")
        self.assertIn("scratch/try.py 은 문서에 넣지 않았다", r.stderr)
        self.assertNotIn("scratch", self.read("structure.md"))
        subprocess.run(["git", "-C", str(self.top), "add", "src"], check=True)
        self.assertEqual(0, run("write").returncode)
        self.assertEqual(0, run("check").returncode)
        r = run("check", env=env)
        self.assertEqual(1, r.returncode, "다시 만들었지만 커밋에 넣지 않았다")
        self.assertIn("git add", r.stderr)
        self.add()
        self.assertEqual(0, run("check", env=env).returncode)

    def test_a_file_whose_name_alone_was_added_is_not_in_the_commit(self):
        self.ready()
        script = [sys.executable, str(HARNESS / "scripts" / "docs.py")]
        git = lambda *args: subprocess.run(["git", "-C", str(self.top), *args], check=True)
        run = lambda action, env=None: subprocess.run([*script, action], cwd=self.top, capture_output=True, text=True, encoding="utf-8", env=env)
        self.add()
        self.put("src/payment/domain/card.py", "x = 1\n")
        self.put("src/ordering/domain/empty/__init__.py", "")
        git("add", "src/ordering")
        git("add", "-N", "src/payment")
        r = run("write")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertIn("git add 하지 않은 payment/domain/card.py 은 문서에 넣지 않았다", r.stderr)
        self.assertNotIn("payment", self.read("structure.md"))
        self.assertIn("empty/", self.read("structure.md"), "빈 파일은 커밋에 들어간다")
        git("add", "Docs")
        for env in (None, os.environ | {"BCODE_INDEX": str(self.top / ".git/index")}):
            self.assertEqual(0, run("check", env).returncode)
        self.put("Docs/domains/ordering.md", "`src/payment/domain/card.py`\n")
        self.assertIn("card.py 가 git 에 없다", run("check").stderr)

    def test_folder_names_do_not_depend_on_the_computer(self):
        self.put(unicodedata.normalize("NFD", "src/ordering/domain/쿠폰/c.py"), "x = 1\n")
        self.ready()
        if sys.platform == "darwin":
            self.assertIn(unicodedata.normalize("NFC", "쿠폰/"), self.read("structure.md"))

    def test_one_of_several_shapes_is_not_merged_into_one(self):
        def shape(name, **props):
            return {"type": "object", "required": [name], "properties": props}

        schemas = {
            "Pay": {"oneOf": [shape("Card", Card={"type": "object", "properties": {"number": {"type": "string"}}}), shape("Bank", Bank={"type": "string"}), {"enum": ["Cash"]}]},
            "Maybe": {"type": "object", "properties": {
                "at": {"type": ["string", "null"], "format": "date-time"},
                "one": {"anyOf": [{"type": "object", "properties": {"x": {"type": "integer"}}}, {"type": "null"}]},
                "codes": {"type": "array", "items": {"type": "string", "maxLength": 5}},
                "pair": {"type": "array", "prefixItems": [{"type": "integer"}, {"type": "string"}]},
            }},
        }
        self.ready({"openapi": "3.1.0", "paths": {}, "components": {"schemas": schemas}})
        text = self.read("api/dtos.md")
        for line in (
            "| `(1)` | 객체 |  |  | 가운데 하나. |",
            "| `(1).Card.number` | string |",
            "| `(2).Bank` | string | 예 |",
            "| `(3)` | `Cash` |  |  | 가운데 하나. |",
            "| `at` | string(date-time) 또는 null |",
            "| `one.x` | integer |",
            "| `codes` | string 목록 |  | 항목은 5자 이하 |",
            "| `pair` | [integer, string] 순서 |",
        ):
            self.assertIn(line, text)

    def test_a_true_schema_means_any_value(self):
        """3.1 은 스키마 자리에 true 를 허용한다."""
        props = {
            "any": {"anyOf": [True, {"type": "string", "maxLength": 3}]},
            "all": {"allOf": [True]},
            "one": {"oneOf": [{"type": "object", "properties": {"x": True}}, True]},
            "list": {"type": "array", "items": True},
        }
        body = {"content": {"application/json": {"schema": {"anyOf": [True, {"type": "null"}]}}}}
        self.ready({
            "openapi": "3.1.0",
            "paths": {"/a": {"post": {"requestBody": body, "responses": {}}}},
            "components": {"schemas": {"Loose": {"type": "object", "properties": props}, "Any": True}},
        })
        text = self.read("api/dtos.md")
        for line in (
            "| `any` | 아무 값 또는 string |  | 3자 이하 |  |",
            "| `all` | 아무 값 |  |  |  |",
            "| `one` | 객체 또는 아무 값 |  |  |  |",
            "| `one(1).x` | 아무 값 |",
            "| `one(2)` | 아무 값 |  |  | 가운데 하나. |",
            "| `list` | 아무 값 목록 |  |  |  |",
            "## Any\n\n아무 값\n",
        ):
            self.assertIn(line, text)
        self.assertIn("- 요청 본문: 아무 값 또는 null (`application/json`)", self.read("api/endpoints.md"))

    def test_breaking_the_mark_or_removing_the_page_does_not_turn_it_off(self):
        self.ready(SPEC)
        page = self.top / "Docs/structure.md"
        page.write_text("\ufeff\n" + page.read_text(encoding="utf-8"), encoding="utf-8")
        self.assertEqual(1, self.docs("check").returncode)
        page.unlink()
        self.assertEqual(1, self.docs("check").returncode)
        self.assertEqual(0, self.docs("write").returncode)
        self.assertEqual(0, self.docs("check").returncode)

    def test_two_servers_in_one_repo_each_get_their_own(self):
        self.put("Docs/api/admin/openapi.json", json.dumps({"openapi": "3.0.3", "paths": {}}))
        self.ready(SPEC)
        self.assertIn("적힌 오류가 없다", self.read("api/admin/errors.md"))

    def test_a_broken_spec_is_an_error_and_not_an_empty_page(self):
        self.ready()
        for text in ("{", "[]", '{"swagger": "2.0"}', '{"openapi": "3.0.0", "paths": {"/a": {"get": {"parameters": [{"$ref": "#/nope"}]}}}}'):
            with self.subTest(text=text):
                self.put("Docs/api/openapi.json", text)
                for action in ("write", "check"):
                    r = self.docs(action)
                    self.assertEqual(1, r.returncode)
                    self.assertIn("openapi.json:", r.stderr)
                    self.assertNotIn("Traceback", r.stderr)

    def test_windows_line_endings_and_a_lowercase_folder_do_not_matter(self):
        self.put("docs/domains/ordering.md", "# 주문\n")
        self.assertEqual(0, self.docs("write").returncode)
        page = self.top / "docs/structure.md"
        page.write_bytes(page.read_bytes().replace(b"\n", b"\r\n"))
        self.assertEqual(0, self.docs("check").returncode)
        self.assertEqual(["docs"], [p.name for p in self.top.iterdir() if p.name.lower() == "docs"])


if __name__ == "__main__":
    unittest.main()
