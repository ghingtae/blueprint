import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
SCRIPT = [sys.executable, str(HARNESS / "scripts" / "new_service.py")]
ARGS = ["--name", "demo", "--summary", "시험 서비스", "--lang", "typescript", "--root", "src", "--context", "ordering=주문", "--alias", "@/="]


class NewServiceTest(unittest.TestCase):
    def test_new_repo_passes_the_structure_check_before_any_code_exists(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(0, r.returncode, r.stderr)
            self.assertIn("위반 없음", r.stdout)
            for rel in ("archcheck.toml", "CLAUDE.md", ".claude/settings.json", ".github/workflows/arch.yml", "src/.gitkeep"):
                self.assertTrue((Path(d) / rel).is_file(), rel)
            self.assertIn("`ordering`: 주문", (Path(d) / "CLAUDE.md").read_text())

    def test_never_overwrites_an_existing_repo(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "CLAUDE.md").write_text("기존 내용")
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(1, r.returncode)
            self.assertEqual("기존 내용", (Path(d) / "CLAUDE.md").read_text())
            self.assertFalse((Path(d) / "archcheck.toml").exists())

    def test_rejects_a_context_name_that_breaks_the_naming_rule(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(SCRIPT + [d, "--name", "x", "--summary", "x", "--lang", "python", "--root", "src", "--context", "Ordering"], capture_output=True, text=True)
            self.assertEqual(1, r.returncode)
            self.assertFalse((Path(d) / "archcheck.toml").exists())


if __name__ == "__main__":
    unittest.main()
