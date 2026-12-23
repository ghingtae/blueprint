"""빌드를 막는 라이브러리를 진짜 빌드로 돌려 본다. AI 도 플러그인도 없이 구조를 어긴 코드가 빌드되지 않아야 한다."""

import json
import re
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
CONFIG = 'contexts = ["ordering"]\n[[root]]\npath = "src"\nlang = "%s"\n'
# Vite 가 플러그인을 부르는 순서와 this.error 만 흉내 낸다.
CALL = """
import { bcode } from %s;
const plugin = bcode();
plugin.configResolved({ root: process.argv[1] });
plugin.buildStart.call({ error(message) { console.error(message); process.exit(1); } });
"""


class BuildLibraries(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name).resolve() / "내 레포"

    def write(self, name, text):
        file = self.repo / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
        return file

    def vite(self):
        entry = json.loads((HARNESS / "package.json").read_text(encoding="utf-8"))["exports"]["./vite"]["default"]
        code = CALL % json.dumps((HARNESS / entry).as_uri())
        return subprocess.run(["node", "--input-type=module", "-e", code, str(self.repo)], capture_output=True, text=True)

    def test_a_vite_build_stops_on_a_violation(self):
        self.write("archcheck.toml", CONFIG % "typescript")
        self.write("src/ordering/domain/order.ts", "export const a = 1;\n")
        r = self.vite()
        self.assertEqual(0, r.returncode, r.stderr)
        self.write("src/ordering/domain/order.ts", 'import React from "react";\nexport const a = React;\n')
        r = self.vite()
        self.assertEqual(1, r.returncode)
        self.assertIn("[A08]", r.stderr)

    def test_a_vite_build_stops_when_nothing_can_be_checked(self):
        self.repo.mkdir()
        self.assertEqual(1, self.vite().returncode)

    def cargo(self):
        return subprocess.run(["cargo", "build", "--offline"], cwd=self.repo, capture_output=True, text=True)

    def test_a_cargo_build_stops_until_the_violation_is_gone(self):
        self.write("archcheck.toml", CONFIG % "rust")
        self.write("Cargo.toml", '[workspace]\nresolver = "3"\nmembers = ["src/app"]\n')
        self.write("src/app/Cargo.toml", '[package]\nname = "order-api"\nversion = "0.1.0"\nedition = "2024"\n'
                   f"[build-dependencies]\nbcode-build = {{ path = {json.dumps(str(HARNESS / 'libraries/rust'))} }}\n")
        self.write("src/app/build.rs", "fn main() { bcode_build::check(); }\n")
        self.write("src/app/src/main.rs", "fn main() {}\n")
        r = self.cargo()
        self.assertEqual(0, r.returncode, r.stderr)
        # 이 crate 밖의 파일이라 cargo 가 스스로는 다시 보지 않는다.
        self.write("src/billing/domain/src/lib.rs", "")
        for _ in range(2):
            r = self.cargo()
            self.assertNotEqual(0, r.returncode)
            self.assertIn("[A02]", r.stderr)
        shutil.rmtree(self.repo / "src/billing")
        self.assertEqual(0, self.cargo().returncode)
        self.assertNotIn("Compiling", self.cargo().stderr, "바뀐 것이 없으면 다시 돌지 않는다")

    def test_every_place_that_names_the_version_names_the_same_one(self):
        toml = lambda name: tomllib.loads((HARNESS / name).read_text(encoding="utf-8"))
        version = json.loads((HARNESS / ".claude-plugin/plugin.json").read_text(encoding="utf-8"))["version"]
        self.assertEqual(version, toml("Cargo.toml")["workspace"]["package"]["version"])
        self.assertEqual(version, toml("libraries/rust/Cargo.toml")["package"]["version"])
        self.assertEqual(version, json.loads((HARNESS / "package.json").read_text(encoding="utf-8"))["version"])
        for name in ("templates/arch.yml", "Docs/harness/install.md", "Docs/methodology/01-clean-architecture.md"):
            named = set(re.findall(r"(?:bcode(?:/[\w./-]+)?[@#]|harness_ref: |tag = \")v(\d+\.\d+\.\d+)", (HARNESS / name).read_text(encoding="utf-8")))
            self.assertEqual({version}, named, name)


if __name__ == "__main__":
    unittest.main()
