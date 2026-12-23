"""빌드를 막는 라이브러리를 진짜 빌드로 돌려 본다. AI 도 플러그인도 없이 구조를 어긴 코드가 빌드되지 않아야 한다."""

import json
import os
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

    def vite(self, root="."):
        entry = json.loads((HARNESS / "package.json").read_text(encoding="utf-8"))["exports"]["./vite"]["default"]
        code = CALL % json.dumps((HARNESS / entry).as_uri())
        return subprocess.run(["node", "--input-type=module", "-e", code, str(self.repo / root)], capture_output=True, text=True)

    def test_a_vite_build_stops_on_a_violation(self):
        self.write("archcheck.toml", CONFIG % "typescript")
        self.write("src/ordering/domain/order.ts", "export const a = 1;\n")
        r = self.vite()
        self.assertEqual(0, r.returncode, r.stderr)
        self.write("src/ordering/domain/order.ts", 'import React from "react";\nexport const a = React;\n')
        r = self.vite()
        self.assertEqual(1, r.returncode)
        self.assertIn("[A08]", r.stderr)

    def test_a_vite_app_in_a_subfolder_uses_the_settings_above_it(self):
        self.write("archcheck.toml", (CONFIG % "typescript").replace('"src"', '"web/src"'))
        file = self.write("web/src/ordering/domain/order.ts", "export const a = 1;\n")
        r = self.vite("web")
        self.assertEqual(0, r.returncode, r.stderr)
        file.write_text('import React from "react";\nexport const a = React;\n', encoding="utf-8")
        self.assertIn("[A08]", self.vite("web").stderr)

    def test_a_vite_build_stops_when_nothing_can_be_checked(self):
        self.repo.mkdir()
        self.assertEqual(1, self.vite().returncode)

    def test_a_cargo_build_stops_until_the_violation_is_gone(self):
        """cargo workspace 가 레포의 하위 폴더에 있어도, 빌드 폴더의 이름이 달라도 같다."""
        for base, target, made in ((".", "target", False), (".", "target", True), ("backend", "target", False), ("backend", "out/build", True)):
            with self.subTest(base=base, target=target, made=made):
                shutil.rmtree(self.repo, ignore_errors=True)
                self.check_cargo(base, target, made)

    def test_a_new_folder_next_to_the_build_folder_is_checked(self):
        """검사하는 폴더 안에 빌드 폴더가 있으면 cargo 는 그 옆에 새로 생긴 폴더를 알지 못한다."""
        absolute = json.dumps(str(self.repo / "backend"), ensure_ascii=False)
        for path in ('"backend"', "'./backend' # 서버", '"backend/../backend"', absolute, r'"back\u0065nd"', '"""\nbackend"""'):
            with self.subTest(path=path):
                shutil.rmtree(self.repo, ignore_errors=True)
                self.write("archcheck.toml", (CONFIG % "rust").replace('"src"', path))
                self.service("backend/")
                cargo = lambda: subprocess.run(["cargo", "build", "--offline"], cwd=self.repo / "backend", capture_output=True, text=True)
                r = cargo()
                self.assertEqual(0, r.returncode, r.stderr)
                self.write("backend/billing/domain/src/lib.rs", "")
                self.assertIn("[A02]", cargo().stderr)
                shutil.rmtree(self.repo / "backend/billing")
                self.assertEqual(0, cargo().returncode)

    def service(self, base, app="app"):
        self.write(f"{base}Cargo.toml", f'[workspace]\nresolver = "3"\nmembers = ["{app}"]\n')
        self.write(f"{base}{app}/Cargo.toml", '[package]\nname = "order-api"\nversion = "0.1.0"\nedition = "2024"\n'
                   f"[build-dependencies]\nbcode-build = {{ path = {json.dumps(str(HARNESS / 'libraries/rust'))} }}\n")
        self.write(f"{base}{app}/build.rs", "fn main() { bcode_build::check(); }\n")
        self.write(f"{base}{app}/src/main.rs", "fn main() {}\n")

    def check_cargo(self, base, target, made):
        repo = self.repo
        self.write("archcheck.toml", (CONFIG % "rust").replace('"src"', json.dumps(f"{base}/src".removeprefix("./"))))
        self.repo = repo / base
        self.addCleanup(setattr, self, "repo", repo)
        if made:
            (self.repo / target).mkdir(parents=True)
        env = os.environ | {"CARGO_TARGET_DIR": str(self.repo / target)}
        cargo = lambda: subprocess.run(["cargo", "build", "--offline"], cwd=self.repo, env=env, capture_output=True, text=True)
        self.service("", "src/app")
        r = cargo()
        self.assertEqual(0, r.returncode, r.stderr)
        # 이 crate 밖의 파일이라 cargo 가 스스로는 다시 보지 않는다.
        self.write("src/billing/domain/src/lib.rs", "")
        for _ in range(2):
            r = cargo()
            self.assertNotEqual(0, r.returncode)
            self.assertIn("[A02]", r.stderr)
        shutil.rmtree(self.repo / "src/billing")
        self.assertEqual(0, cargo().returncode)
        self.assertNotIn("Compiling", cargo().stderr, "바뀐 것이 없으면 다시 돌지 않는다")
        self.repo = repo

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
