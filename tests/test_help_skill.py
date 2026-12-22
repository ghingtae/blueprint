"""help 스킬과 설치 문서가 모든 스킬을 안내하는지 확인한다. 스킬을 더하고 안내를 빠뜨리면 실패한다."""

import re
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
SKILLS = {p.parent.name for p in (HARNESS / "skills").glob("*/SKILL.md")}


def named_in_tables(rel: str) -> set[str]:
    text = (HARNESS / rel).read_text(encoding="utf-8")
    rows = [line for line in text.splitlines() if line.lstrip().startswith("|")]
    return {name for row in rows for name in re.findall(r"`(?:/bcode:)?([a-z-]+)`", row)}


class HelpSkill(unittest.TestCase):
    def test_help_screen_lists_exactly_the_commands_that_exist(self):
        text = (HARNESS / "skills/help/SKILL.md").read_text(encoding="utf-8")
        screen = text.split("## 화면", 1)[1].split("\n## ", 1)[0]
        rows = [[c.strip() for c in line.strip("|").split("|")] for line in screen.splitlines() if line.startswith("| `/bcode:")]
        self.assertEqual(sorted(SKILLS), sorted(row[0].strip("`").removeprefix("/bcode:") for row in rows))
        for name, does, example in rows:
            self.assertTrue(does and re.fullmatch(r'".+"', example), f"{name} 에 하는 일과 말하는 예가 있어야 한다")

    def test_install_page_names_every_skill(self):
        self.assertEqual(set(), SKILLS - named_in_tables("Docs/harness/install.md"))


if __name__ == "__main__":
    unittest.main()
