"""스킬이 가리키는 파일과 다른 스킬이 정말 있는지 본다. 스킬을 합치거나 이름을 바꾸고 옛 이름을 남기면 실패한다."""

import re
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
SKILLS = {p.parent.name for p in (HARNESS / "skills").glob("*/SKILL.md")}


class SkillLinks(unittest.TestCase):
    def pages(self):
        return [*(HARNESS / "skills").rglob("*.md"), *(HARNESS / "agents").glob("*.md")]

    def test_files_named_in_a_skill_exist(self):
        for page in self.pages():
            for path in re.findall(r"`((?:\.\./|playbooks/|references/)[\w./-]+)`", page.read_text(encoding="utf-8")):
                with self.subTest(page=str(page.relative_to(HARNESS)), path=path):
                    self.assertTrue((page.parent / path).exists())

    def test_skills_named_in_a_skill_exist(self):
        for page in self.pages():
            for name in re.findall(r"([a-z]+(?:-[a-z]+)*) 스킬", page.read_text(encoding="utf-8")):
                with self.subTest(page=str(page.relative_to(HARNESS)), name=name):
                    self.assertIn(name, SKILLS | {"arch"})

    def test_the_plugin_folder_is_only_written_where_it_is_filled_in(self):
        for page in self.pages():
            if page.name != "SKILL.md":
                self.assertNotIn("CLAUDE_PLUGIN_ROOT", page.read_text(encoding="utf-8"), f"{page.name} 에서는 경로로 바뀌지 않는다")


if __name__ == "__main__":
    unittest.main()
