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
PAGES = sorted(p for p in LANGUAGES.glob("*.md") if p.name != "index.md")
TITLED = re.compile(r'^( *)```\w+ title="([^"]+)"\n(.*?)^\1```$', re.M | re.S)
TREE = re.compile(r"^## 폴더\n.*?^```text\n(.*?)^```$", re.M | re.S)
BRANCH = re.compile(r"^((?:│   |    )*)(?:├── |└── )(\S+)")


def example_files(page: Path) -> dict[str, str]:
    return {path: textwrap.dedent(body) for _, path, body in TITLED.findall(page.read_text(encoding="utf-8"))}


def tree_files(page: Path) -> set[str]:
    top, *lines = TREE.search(page.read_text(encoding="utf-8")).group(1).splitlines()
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
    def test_examples_pass_the_checker(self):
        rules = ac.load_rules()
        for page in PAGES:
            with self.subTest(page=page.name), tempfile.TemporaryDirectory() as d:
                write(example_files(page), Path(d))
                cfg = ac.load_config(Path(d) / "archcheck.toml")
                self.assertEqual([], [ac.format_violation(v, rules) for v in ac.run(cfg, rules, None)])
                self.assertIsNone(cfg.tool_error)

    def test_folder_tree_lists_exactly_the_example_files(self):
        for page in PAGES:
            with self.subTest(page=page.name):
                files = example_files(page)
                root = tomllib.loads(files["archcheck.toml"])["root"][0]["path"]
                self.assertEqual({f for f in files if f.startswith(f"{root}/")}, tree_files(page))

    def test_every_checked_language_has_a_page_the_skill_points_to(self):
        langs = {
            root["lang"]: page.name
            for page in PAGES
            for root in tomllib.loads(example_files(page)["archcheck.toml"])["root"]
        }
        self.assertEqual(set(ac.EXTENSIONS), set(langs))
        skill = (HARNESS / "skills" / "arch" / "SKILL.md").read_text(encoding="utf-8")
        nav = (HARNESS / "mkdocs.yml").read_text(encoding="utf-8")
        for page in PAGES:
            self.assertIn(f"../../Docs/languages/{page.name}", skill)
            self.assertIn(f"languages/{page.name}", nav)


if __name__ == "__main__":
    unittest.main()
