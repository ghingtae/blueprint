"""빌드를 막는 라이브러리를 진짜 빌드로 돌려 본다. AI 도 플러그인도 없이 구조를 어긴 코드가 빌드되지 않아야 한다."""

import contextlib
import functools
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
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

# pytest 가 플러그인을 부르는 것과 pytest.exit 만 흉내 낸다.
PYTEST = """
import importlib, sys, types
from pathlib import Path
def stop(message, returncode):
    print(message, file=sys.stderr)
    sys.exit(returncode)
sys.modules["pytest"] = types.SimpleNamespace(exit=stop)
config = types.SimpleNamespace(rootpath=Path(sys.argv[2]), **({"workerinput": {}} if sys.argv[3:] else {}))
importlib.import_module(sys.argv[1]).pytest_sessionstart(types.SimpleNamespace(config=config))
"""
VERSION = json.loads((HARNESS / ".claude-plugin/plugin.json").read_text(encoding="utf-8"))["version"]
PYPROJECT = tomllib.loads((HARNESS / "pyproject.toml").read_text(encoding="utf-8"))


def documented(title):
    """설치 문서의 예시. 사람과 setup 스킬이 그대로 옮겨 적으므로 이 글로 빌드해 본다."""
    guide = (HARNESS / "Docs/harness/install.md").read_text(encoding="utf-8")
    return re.search(rf'^```\w+ title="{re.escape(title)}"\n(.*?)^```$', guide, re.S | re.M).group(1)


class QuietFiles(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


class BuildLibraries(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name).resolve()
        self.repo = self.tmp / "내 레포"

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

    def test_an_npm_build_stops_on_a_violation(self):
        """Next.js 와 Node.js 서버는 package.json 의 build 가 막는다. 배포 태그를 npm 으로 받았을 때와 같은 모양으로 놓는다."""
        package = json.loads((HARNESS / "package.json").read_text(encoding="utf-8"))
        installed = self.repo / "node_modules/bcode"
        for name in package["files"]:
            shutil.copytree(HARNESS / name, installed / name)
        (self.repo / "node_modules/typescript").symlink_to(HARNESS / "node_modules/typescript")
        command = self.repo / "node_modules/.bin/bcode"
        command.parent.mkdir()
        command.symlink_to(installed / package["bin"]["bcode"])
        command.chmod(0o755)
        self.write("package.json", documented("package.json").replace("next build", "node -p 6*7"))
        build = lambda: subprocess.run(["npm", "run", "build"], cwd=self.repo, capture_output=True, text=True)
        r = build()
        self.assertNotEqual(0, r.returncode, "설정 파일이 없다")
        self.write("archcheck.toml", (CONFIG % "typescript") + 'framework = "next"\n')
        self.write("src/proxy.ts", "export function proxy() {}\n")
        file = self.write("src/ordering/domain/order.ts", "export const a = 1;\n")
        r = build()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertIn("\n42\n", r.stdout)
        file.write_text('import { headers } from "next/headers";\nexport const a = headers;\n', encoding="utf-8")
        r = build()
        self.assertNotEqual(0, r.returncode)
        self.assertIn("[A08]", r.stderr)
        self.assertNotIn("\n42\n", r.stdout)
        shutil.rmtree(installed / "bin")
        r = build()
        self.assertNotEqual(0, r.returncode, "실행 파일이 없다")
        self.assertIn("bcode 를 실행하지 못했습니다", r.stderr)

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

    def test_a_build_does_not_need_the_other_languages(self):
        """웹과 서버가 한 레포에 있어도, 서버를 빌드하는 곳에는 웹의 폴더와 node 가 없을 수 있다."""
        web = '[[root]]\npath = "web/src"\nlang = "typescript"\n'
        self.write("archcheck.toml", (CONFIG % "rust") + web)
        self.service("", "src/app")
        cargo = lambda: subprocess.run(["cargo", "build", "--offline"], cwd=self.repo, capture_output=True, text=True)
        r = cargo()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertNotIn("Compiling", cargo().stderr, "없는 폴더 때문에 빌드할 때마다 다시 돌지 않는다")
        self.write("archcheck.toml", (CONFIG % "python") + web)
        r = self.pytest()
        self.assertEqual(0, r.returncode, r.stderr)
        self.write("archcheck.toml", (CONFIG % "typescript") + web.replace("typescript", "swift"))
        r = self.vite()
        self.assertEqual(0, r.returncode, r.stderr)

    def installed(self):
        """pyproject.toml 이 적은 대로 패키지를 펼친다. setuptools 를 내려받지 않고도 빠진 파일과 이름을 알 수 있다."""
        site, tool = self.tmp / "site", PYPROJECT["tool"]["setuptools"]
        for package in tool["packages"]:
            target = site.joinpath(*package.split("."))
            target.mkdir(parents=True, exist_ok=True)
            for pattern in ["*.py", *tool["package-data"].get(package, [])]:
                for file in (HARNESS / tool["package-dir"][package]).glob(pattern):
                    shutil.copy(file, target)
        return site

    def python(self, code, *args):
        env = os.environ | {"PYTHONPATH": str(self.installed()), "PYTHONDONTWRITEBYTECODE": "1"}
        return subprocess.run([sys.executable, "-c", code, *args], cwd=self.repo, env=env, capture_output=True, text=True)

    def pytest(self, *worker):
        return self.python(PYTEST, PYPROJECT["project"]["entry-points"]["pytest11"]["bcode"], str(self.repo), *worker)

    def test_pytest_stops_on_a_violation(self):
        self.write("archcheck.toml", CONFIG % "python")
        file = self.write("src/ordering/domain/order.py", "X = 1\n")
        r = self.pytest()
        self.assertEqual(0, r.returncode, r.stderr)
        file.write_text("import fastapi\n", encoding="utf-8")
        r = self.pytest()
        self.assertEqual(1, r.returncode)
        self.assertIn("[A08]", r.stderr)
        self.assertEqual(0, self.pytest("xdist 의 일꾼").returncode, "검사는 일꾼을 띄운 쪽이 한 번만 한다")
        module, function = PYPROJECT["project"]["scripts"]["bcode"].split(":")
        r = self.python(f"import sys, {module}; sys.exit({module}.{function}())", "check")
        self.assertEqual(1, r.returncode)
        self.assertIn("[A08]", r.stderr)

    def test_pytest_stops_when_nothing_can_be_checked(self):
        self.repo.mkdir()
        self.assertEqual(1, self.pytest().returncode, "설정 파일이 없다")
        self.write("archcheck.toml", CONFIG % "python")
        self.write("src/ordering/domain/order.py", "")
        gone = PYTEST.replace("import importlib,", "import bcode; bcode.BCODE = bcode.BCODE.with_name('gone')\nimport importlib,")
        r = self.python(gone, PYPROJECT["project"]["entry-points"]["pytest11"]["bcode"], str(self.repo))
        self.assertEqual(1, r.returncode, "실행 파일이 없다")
        self.assertIn("구조를 검사하지 못했습니다", r.stderr)

    def released(self, *names):
        """배포 태그와 같은 모양의 폴더."""
        release = self.tmp / "tool-rust-blueprint-bcode"
        for name in ("bin", *names):
            target = release / name
            target.parent.mkdir(parents=True, exist_ok=True)
            (shutil.copytree if (HARNESS / name).is_dir() else shutil.copy)(HARNESS / name, target)
        return release

    @unittest.skipUnless(shutil.which("swift"), "swift 가 없다")
    def test_a_swift_build_stops_until_the_violation_is_gone(self):
        """패키지가 레포의 하위 폴더에 있고, 웹이 함께 있고, 고친 파일이 플러그인을 붙인 target 밖에 있다."""
        release = self.released("Package.swift", "libraries/swift")
        git = ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        for command in (["init", "-q"], ["add", "--force", "."], ["commit", "-q", "-m", "배포"], ["tag", f"v{VERSION}"]):
            subprocess.run([*git, *command], cwd=release, check=True)
        example = documented("Package.swift").replace("https://github.com/ghingtae/tool-rust-blueprint-bcode", release.as_uri())
        self.assertIn(release.as_uri(), example)
        self.write("ios/Package.swift", f'// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: "Shop",\n{example.rstrip().rstrip(",")})\n')
        self.write("archcheck.toml", (CONFIG % "swift").replace('"src"', '"ios/Sources"') + '[[root]]\npath = "web"\nlang = "typescript"\n')
        self.write("web/ordering/domain/order.ts", "export const a = 1;\n")
        self.write("ios/Sources/ordering/domain/Order.swift", "public struct Order {}\n")
        build = ["swift", "build", "--cache-path", str(self.tmp / "cache")]
        swift = lambda: subprocess.run(build, cwd=self.repo / "ios", capture_output=True, text=True)
        r = swift()
        self.assertEqual(0, r.returncode, r.stdout + r.stderr)
        self.write("ios/Sources/ordering/service/a.swift", "")
        r = swift()
        self.assertNotEqual(0, r.returncode)
        self.assertIn("[A01]", r.stdout + r.stderr)
        shutil.rmtree(self.repo / "ios/Sources/ordering/service")
        self.assertEqual(0, swift().returncode)
        (self.repo / "archcheck.toml").unlink()
        r = swift()
        self.assertNotEqual(0, r.returncode)
        self.assertIn("archcheck.toml 이 없습니다", r.stdout + r.stderr)

    @contextlib.contextmanager
    def served(self, folder):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(QuietFiles, directory=folder))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()
            server.server_close()

    @contextlib.contextmanager
    def gradle_release(self):
        """배포 태그의 파일을 이 컴퓨터가 내준다. 문서의 예제에 적힌 주소를 그 주소로 바꿔 주는 함수를 넘긴다."""
        source = "https://raw.githubusercontent.com/ghingtae/tool-rust-blueprint-bcode"
        release = self.released("libraries/gradle").rename(self.tmp / f"v{VERSION}")
        with self.served(self.tmp) as address:

            def local(text):
                self.assertEqual(1, text.count(source))
                text = text.replace(f'ivy("{source}") {{', f'ivy("{address}") {{ isAllowInsecureProtocol = true')
                return text.replace(f"url = '{source}'", f"url = '{address}'; allowInsecureProtocol = true")

            script = release / "libraries/gradle/bcode.gradle"
            script.write_text(local(script.read_text(encoding="utf-8")), encoding="utf-8")
            yield local

    def gradle(self, *task):
        env = os.environ | {"GRADLE_USER_HOME": str(self.tmp / "gradle")}
        return subprocess.run(["gradle", "--no-daemon", "--console=plain", *task], cwd=self.repo, env=env, capture_output=True, text=True)

    @unittest.skipUnless(shutil.which("gradle"), "gradle 이 없다")
    def test_a_gradle_build_stops_until_the_violation_is_gone(self):
        """한 번 받은 뒤에는 GitHub 에 닿지 않아도 된다. 어느 모듈을 컴파일해도 막고, 모듈마다 불러도 된다."""
        roots = '[[root]]\npath = "server/src/main/java"\nlang = "java"\n[[root]]\npath = "web/src"\nlang = "typescript"\n'
        self.write("archcheck.toml", (CONFIG % "kotlin").replace('"src"', '"app/src/main/java"') + roots)
        # 새 Android 프로젝트의 기본 설정이다. 모듈에 저장소를 더하는 플러그인을 거절한다.
        strict = "dependencyResolutionManagement { repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS) }\n"
        self.write("settings.gradle.kts", strict + 'include("app", "server")\n')
        for module in ("app", "server"):
            self.write(f"{module}/build.gradle.kts", "plugins { java }\n")
            self.write(f"{module}/src/main/java/ordering/domain/Order.java", "package ordering.domain; class Order {}\n")
        with self.gradle_release() as local:
            example = local(documented("build.gradle.kts"))
            self.write("build.gradle.kts", example)
            r = self.gradle("assemble")
            self.assertEqual(0, r.returncode, r.stderr)
        for violation in ("app/src/main/java/ordering/service/a.kt", "server/src/main/java/ordering/service/A.java"):
            self.write(violation, "package ordering.service")
            r = self.gradle(":app:compileJava")
            self.assertNotEqual(0, r.returncode)
            self.assertIn(f"{violation} 'ordering/service'", r.stdout + r.stderr)
            shutil.rmtree((self.repo / violation).parent)
        self.write("app/src/main/java/ordering/service/a.kt", "")
        r = self.gradle("clean")
        self.assertEqual(0, r.returncode, r.stderr)
        shutil.rmtree(self.repo / "app/src/main/java/ordering/service")
        again = "val again = buildscript.configurations.detachedConfiguration(bcode).singleFile\nsubprojects { apply(from = again) }\n"
        self.write("build.gradle.kts", example + again)
        r = self.gradle("assemble")
        self.assertEqual(0, r.returncode, r.stderr)

    @unittest.skipUnless(shutil.which("gradle"), "gradle 이 없다")
    def test_a_java_project_with_one_module_and_a_groovy_script_is_stopped_too(self):
        """Spring Initializr 가 만드는 모양이다."""
        self.write("archcheck.toml", (CONFIG % "java").replace('"src"', '"src/main/java/com/team/shop"'))
        self.write("settings.gradle", "rootProject.name = 'shop'\n")
        order = "src/main/java/com/team/shop/ordering/domain/Order.java"
        self.write(order, "package com.team.shop.ordering.domain;\n\npublic record Order(@Deprecated String id) {}\n")
        with self.gradle_release() as local:
            self.write("build.gradle", local(documented("build.gradle")).replace("plugins {", "plugins {\n    id 'java'"))
            r = self.gradle("assemble")
            self.assertEqual(0, r.returncode, r.stderr)
        self.write(order, (self.repo / order).read_text(encoding="utf-8").replace("@Deprecated", "@org.springframework.lang.NonNull"))
        r = self.gradle("classes")
        self.assertNotEqual(0, r.returncode)
        self.assertIn(f"{order}:3 domain 이 외부 라이브러리 org.springframework.lang.NonNull 를", r.stdout + r.stderr)

    def test_the_gradle_script_asks_for_files_that_a_release_has(self):
        """다른 운영체제의 이름은 여기서 받아 볼 수 없다. 배포가 확인하는 목록과 견준다."""
        script = (HARNESS / "libraries/gradle/bcode.gradle").read_text(encoding="utf-8")
        listed = (HARNESS / "scripts/verify_release.sh").read_text(encoding="utf-8")
        released = re.findall(r"^100\d{3} bin/(bcode-\S+)$", listed, re.M)
        self.assertEqual(6, len(released))
        self.assertEqual(sorted(released), sorted(re.findall(r"'(bcode-[A-Z][\w.-]+)'", script)))

    def test_every_place_that_names_the_version_names_the_same_one(self):
        toml = lambda name: tomllib.loads((HARNESS / name).read_text(encoding="utf-8"))
        self.assertEqual(VERSION, toml("Cargo.toml")["workspace"]["package"]["version"])
        self.assertEqual(VERSION, toml("libraries/rust/Cargo.toml")["package"]["version"])
        self.assertEqual(VERSION, PYPROJECT["project"]["version"])
        self.assertEqual(VERSION, json.loads((HARNESS / "package.json").read_text(encoding="utf-8"))["version"])
        self.assertIn(f"def version = '{VERSION}'\n", (HARNESS / "libraries/gradle/bcode.gradle").read_text(encoding="utf-8"))
        for name in ("templates/arch.yml", "Docs/harness/install.md", "Docs/methodology/01-clean-architecture.md"):
            named = re.findall(r"(?:bcode(?:/[\w./-]+)?[@#]v|harness_ref: v|tag = \"v|exact: \"|ghingtae:bcode:)(\d+\.\d+\.\d+)", (HARNESS / name).read_text(encoding="utf-8"))
            self.assertEqual({VERSION}, set(named), name)
            self.assertEqual({"Docs/harness/install.md": 6}.get(name, 2), len(named), name)


if __name__ == "__main__":
    unittest.main()
