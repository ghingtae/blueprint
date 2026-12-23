"""Docs/languages 의 예제를 책에 적힌 그대로 꺼내 검사기로 돌린다. 책과 검사기가 어긋나면 실패한다."""

import re
import sys
import tempfile
import textwrap
import tomllib
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

LANGUAGES = HARNESS / "Docs" / "languages"
OUTWARD_IMPORT = {
    "kotlin.md": (
        "domain/src/main/kotlin/com/team/shop/ordering/domain/OrderDraft.kt",
        "class OrderDraft",
        "import com.team.shop.ordering.adapter.outbound.RetrofitOrderApi",
    ),
    "python.md": (
        "src/recommendation/domain/ranking.py",
        "def top_products",
        "from recommendation.adapter.outbound.onnx_score_adapter import OnnxScoreAdapter",
    ),
    "react.md": (
        "src/ordering/domain/order.ts",
        "export type OrderDraft",
        'import "@/ordering/adapter/outbound/httpOrderApi";',
    ),
    "rust.md": (
        "crates/ordering/domain/Cargo.toml",
        "[dependencies]",
        '[dependencies.ordering-outbound]\npath = "../adapter/outbound"\n',
    ),
    "swift.md": ("Sources/ordering/domain/OrderDraft.swift", "public struct OrderDraft", "import OrderingOutbound"),
}
PAGES = sorted(p for p in LANGUAGES.glob("*.md") if p.name != "index.md")
TITLED = re.compile(r'^( *)```\w+ title="([^"]+)"\n(.*?)^\1```$', re.M | re.S)
FOLDERS = re.compile(r"^## 폴더\n(.*?)^## ", re.M | re.S)
TREE = re.compile(r"^```text\n(.*?)^```$", re.M | re.S)
SKILL_ROW = re.compile(r"^\| `(\w+)`.*\| `\.\./\.\./Docs/languages/(\S+)` \|$", re.M)
BRANCH = re.compile(r"^((?:│   |    )*)(?:├── |└── )(\S+)")


def example_files(page: Path) -> dict[str, str]:
    return {path: textwrap.dedent(body) for _, path, body in TITLED.findall(page.read_text(encoding="utf-8"))}


def tree_files(page: Path) -> set[str]:
    folders = FOLDERS.search(page.read_text(encoding="utf-8")).group(1)
    return {f for tree in TREE.findall(folders) for f in files_in(tree)}


def files_in(tree: str) -> set[str]:
    top, *lines = tree.splitlines()
    parents, files = [top.strip().rstrip("/")], set()
    for line in lines:
        indent, name = BRANCH.match(line).groups()
        parents = parents[: len(indent) // 4 + 1]
        if name.endswith("/"):
            parents.append(name.rstrip("/"))
        else:
            files.add("/".join([*parents, name]))
    return files


def write(files: dict[str, str], top: Path) -> None:
    for rel, body in files.items():
        path = top / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")


class LanguageDocsTest(unittest.TestCase):
    def test_every_file_in_the_tree_is_checked_and_passes(self):
        rules = ac.load_rules()
        for page in PAGES:
            with self.subTest(page=page.name), tempfile.TemporaryDirectory() as d:
                files = example_files(page)
                self.assertEqual({f for f in files if "/" in f}, tree_files(page))
                write(files, Path(d))
                cfg = ac.load_config(Path(d) / "archcheck.toml")
                checked = {
                    p.relative_to(cfg.dir).as_posix() for r in cfg.roots for p in ac.iter_sources(r, cfg.contexts)
                }
                self.assertEqual(tree_files(page), checked)
                self.assertEqual([], [ac.format_violation(v, rules) for v in ac.run(cfg, rules, None)])
                self.assertIsNone(cfg.tool_error)

    def test_domain_importing_outbound_is_rejected_in_every_example(self):
        rules = ac.load_rules()
        for page in PAGES:
            with self.subTest(page=page.name), tempfile.TemporaryDirectory() as d:
                files = example_files(page)
                path, declaration, line = OUTWARD_IMPORT[page.name]
                self.assertIn(declaration, files[path])
                files[path] = files[path].replace(declaration, f"{line}\n{declaration}", 1)
                write(files, Path(d))
                cfg = ac.load_config(Path(d) / "archcheck.toml")
                self.assertEqual([("A03", path)], [(v.rule, v.file) for v in ac.run(cfg, rules, None)])

    def test_every_checked_language_has_a_page_the_skill_points_to(self):
        langs = {
            root["lang"]: page.name
            for page in PAGES
            for root in tomllib.loads(example_files(page)["archcheck.toml"])["root"]
        }
        self.assertEqual(set(ac.EXTENSIONS), set(langs))
        skill = (HARNESS / "skills" / "mode" / "SKILL.md").read_text(encoding="utf-8")
        nav = (HARNESS / "mkdocs.yml").read_text(encoding="utf-8")
        self.assertEqual(langs, dict(SKILL_ROW.findall(skill)))
        for page in PAGES:
            self.assertIn(f"languages/{page.name}", nav)


if __name__ == "__main__":
    unittest.main()
