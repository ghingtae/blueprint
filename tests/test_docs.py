"""코드에서 만든 문서와, 문서가 코드와 달라졌을 때의 실패를 진짜 레포에서 돌려 본다."""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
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

    def docs(self, action: str) -> subprocess.CompletedProcess:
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
        page = "| 규칙 | `src/ordering/domain/order.py` | `GET /orders` | `a/b` |\n"
        self.put("Docs/domains/ordering.md", page)
        self.assertEqual(0, self.docs("check").returncode)
        self.put("Docs/domains/ordering.md", page + "`src/ordering/domain/gone.py`\n")
        r = self.docs("check")
        self.assertEqual(1, r.returncode)
        self.assertIn("src/ordering/domain/gone.py 가 없다", r.stderr)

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
