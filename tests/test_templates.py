"""새 레포에 복사하는 템플릿이 규칙과 맞는지 본다."""

import json
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent


class TemplateTest(unittest.TestCase):
    def test_permission_template_denies_every_protected_path(self):
        deny = json.loads((HARNESS / "templates/settings.json").read_text(encoding="utf-8"))["permissions"]["deny"]
        paths = tomllib.loads((HARNESS / "rules/rules.toml").read_text(encoding="utf-8"))["protected"]["paths"]
        self.assertTrue(paths)
        for pattern in paths:
            with self.subTest(pattern=pattern):
                self.assertIn(f"Read(./{pattern})", deny)
                self.assertIn(f"Edit(./{pattern})", deny)

    def test_config_template_is_valid(self):
        with tempfile.TemporaryDirectory() as d:
            shutil.copy(HARNESS / "templates/archcheck.toml", d)
            (Path(d) / "src").mkdir()
            r = subprocess.run([str(HARNESS / "bin/bcode"), "check"], cwd=d, capture_output=True, text=True)
            self.assertEqual((0, ""), (r.returncode, r.stderr))


if __name__ == "__main__":
    unittest.main()
