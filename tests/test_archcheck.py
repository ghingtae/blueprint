import json
import os
import shutil
import subprocess
import sys
import tomllib
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
HARNESS = HERE.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

FIXTURES = sorted(p for p in (HERE / "fixtures").iterdir() if (p / "expect.toml").is_file())
CLI = [sys.executable, str(HARNESS / "archcheck" / "archcheck.py")]


class FixtureTest(unittest.TestCase):
    def test_each_fixture_reports_exactly_the_expected_violations(self):
        rules = ac.load_rules()
        for fx in FIXTURES:
            with self.subTest(fixture=fx.name):
                expect = tomllib.loads((fx / "expect.toml").read_text())
                if "config_error" in expect:
                    with self.assertRaises(ac.ConfigError) as caught:
                        ac.load_config(fx / "archcheck.toml")
                    self.assertIn(expect["message"], str(caught.exception))
                    continue
                cfg = ac.load_config(fx / "archcheck.toml")
                got = {(v.rule, v.file, v.line) for v in ac.run(cfg, rules, None)}
                want = {tuple(v) for v in expect["violations"]}
                self.assertEqual(want, got)

    def test_case_insensitive_volume_catches_nested_roots(self):
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "crates" / "core").mkdir(parents=True)
            if not (Path(d) / "CRATES").exists():
                self.skipTest("대소문자를 구분하는 파일시스템")
            text = 'contexts = ["ordering"]\n[[root]]\npath = "crates"\nlang = "rust"\n[[root]]\npath = "Crates/core"\nlang = "rust"\n'
            with self.assertRaises(ac.ConfigError):
                ac.load_config_from_text(text, Path(d) / "archcheck.toml")

    def test_case_insensitive_volume_reads_path_dependencies_by_their_real_names(self):
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            root = Path(d) / "contexts"
            for crate in ("core/platform", "core/node_modules/reqwest", "ordering/domain"):
                (root / crate / "src").mkdir(parents=True)
                (root / crate / "src" / "lib.rs").write_text("")
                (root / crate / "Cargo.toml").write_text(f'[package]\nname = "{crate.rsplit("/", 1)[-1]}"\n')
            if not (Path(d) / "CONTEXTS").exists():
                self.skipTest("대소문자를 구분하는 파일시스템")
            (root / "ordering/domain/Cargo.toml").write_text(
                '[package]\nname = "ordering-domain"\n\n[dependencies]\n'
                'a = { path = "../../../Contexts/core/platform" }\n'
                'b = { package = "reqwest", path = "../../core/NODE_MODULES/reqwest" }\n'
                'c = { path = "../../core/Platform" }\n'
            )
            (Path(d) / "archcheck.toml").write_text('contexts = ["ordering"]\n[[root]]\npath = "contexts"\nlang = "rust"\n')
            cfg = ac.load_config(Path(d) / "archcheck.toml")
            got = {(v.rule, v.line) for v in ac.run(cfg, ac.load_rules(), None) if v.file.endswith("ordering/domain/Cargo.toml")}
            self.assertEqual({("A03", 5), ("A08", 6), ("A03", 7)}, got)

    def test_every_rule_id_used_in_fixtures_exists(self):
        ids = set(ac.load_rules()["by_id"])
        for fx in FIXTURES:
            expect = tomllib.loads((fx / "expect.toml").read_text())
            for v in expect.get("violations", []):
                self.assertIn(v[0], ids, fx.name)

    def test_every_checker_rule_has_a_fixture(self):
        covered = set()
        for fx in FIXTURES:
            expect = tomllib.loads((fx / "expect.toml").read_text())
            covered |= {v[0] for v in expect.get("violations", [])}
            covered |= {expect["config_error"]} if "config_error" in expect else set()
        checker_rules = {r["id"] for r in ac.load_rules()["rule"] if "archcheck" in r["enforced_by"]}
        self.assertEqual(set(), checker_rules - covered)


class TemplateTest(unittest.TestCase):
    def test_permission_template_denies_every_protected_path(self):
        import json

        deny = set(json.loads((HARNESS / "templates" / "settings.json").read_text())["permissions"]["deny"])
        rules = ac.load_rules()["protected"]
        for pattern in rules["paths"]:
            with self.subTest(pattern=pattern):
                self.assertIn(f"Read(./{pattern})", deny)
                self.assertIn(f"Edit(./{pattern})", deny)

    def test_config_template_is_valid(self):
        import shutil
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            shutil.copy(HARNESS / "templates" / "archcheck.toml", Path(d) / "archcheck.toml")
            (Path(d) / "src").mkdir()
            ac.load_config(Path(d) / "archcheck.toml")


class CliTest(unittest.TestCase):
    def run_cli(self, fixture, *args):
        return subprocess.run(CLI + list(args), cwd=HERE / "fixtures" / fixture, capture_output=True, text=True)

    def test_clean_repo_exits_zero(self):
        r = self.run_cli("clean")
        self.assertEqual(0, r.returncode, r.stderr)

    def test_violation_exits_one_and_explains_the_fix(self):
        r = self.run_cli("python")
        self.assertEqual(1, r.returncode)
        self.assertIn("위반 [A08]", r.stderr)
        self.assertIn("고치는 법:", r.stderr)
        self.assertIn("근거: 1편", r.stderr)

    def test_exception_list_in_config_is_rejected(self):
        r = self.run_cli("config_exception")
        self.assertEqual(1, r.returncode)
        self.assertIn("위반 [A11]", r.stderr)

    def test_single_file_mode_checks_only_that_file(self):
        r = self.run_cli("python", "src/ordering/application/place_order.py")
        self.assertEqual(1, r.returncode)
        self.assertIn("[A04]", r.stderr)
        self.assertNotIn("[A08]", r.stderr)

    def test_without_node_placement_is_still_checked_and_the_gap_is_reported(self):
        import os
        import tempfile

        with tempfile.TemporaryDirectory() as empty:
            env = {**os.environ, "PATH": empty}
            r = subprocess.run(CLI, cwd=HERE / "fixtures" / "typescript", capture_output=True, text=True, env=env)
        self.assertEqual(1, r.returncode)
        self.assertIn("[A02]", r.stderr)
        self.assertIn("검사하지 못했다", r.stderr)

    def test_a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged(self):
        """node 가 남기는 글은 넘친 자리에 따라 실행마다 달라 Parity/diff_cli.py 가 바이트로 비교하지 못한다. 그 계약을 여기서 본다.
        Rust 판은 crates/app/tests/check.rs 의 같은 이름 테스트가 같은 것을 본다."""
        import tempfile

        clean = "src/ordering/application/placeOrder.ts"
        with tempfile.TemporaryDirectory() as d:
            web = Path(d) / "typescript"
            shutil.copytree(HERE / "fixtures" / "typescript", web)
            runs = [subprocess.run([*CLI, *args], cwd=web, capture_output=True) for args in ([], [clean])]
            (web / "src/ordering/domain/deep.ts").write_text("x = " + "(" * 200_000 + "1" + ")" * 200_000 + ";\n")
            runs += [subprocess.run([*CLI, *args], cwd=web, capture_output=True) for args in ([], [clean, "src/ordering/domain/deep.ts"])]
        whole, alone, whole_after, alone_after = [(r.returncode, r.stdout, r.stderr) for r in runs]
        # 크래시 파일이 없으면 기존 위반 다섯 건으로 1, 위반 없는 파일만이면 0 이다. 크래시 파일을 더하면 둘 다 1 이다.
        self.assertEqual((1, b""), whole[:2], whole[2].decode())
        # 22차 리뷰 8번. 크래시 전의 출력이 기존 위반 다섯 건을 정확히 낸다. 비어 있으면 아래 비교가 아무것도 보지 않는다.
        expect = tomllib.loads((HERE / "fixtures" / "typescript" / "expect.toml").read_text())["violations"]
        heads = [line for line in whole[2].decode().splitlines() if line.startswith("위반 [")]
        self.assertEqual(5, len(expect))
        self.assertEqual(len(expect), len(heads), whole[2].decode())
        for rule, path, number in expect:
            place = f": {path}:{number} " if number else f": {path} "
            self.assertEqual(1, sum(h.startswith(f"위반 [{rule}] ") and place in h for h in heads), (rule, path, number))
        self.assertTrue(whole[2].endswith("archcheck: 위반 5건\n".encode()), whole[2].decode())
        self.assertEqual((0, b"", b""), alone)
        gap = "archcheck: 일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: ".encode()
        for (code, stdout, stderr), was in ((whole_after, whole[2]), (alone_after, b"")):
            shown = stderr.decode(errors="replace")
            self.assertEqual((1, b""), (code, stdout), shown)
            line = stderr.removeprefix(was)
            # 전과 같은 stderr 뒤에 안내 한 줄만 붙는다. 그 줄 뒤에는 아무것도 없다.
            self.assertTrue(stderr.startswith(was) and line.startswith(gap), shown)
            self.assertEqual((1, b"\n"), (line.count(b"\n"), line[-1:]), shown)

    def test_missing_config_exits_three(self):
        r = subprocess.run(CLI, cwd="/", capture_output=True, text=True)
        self.assertEqual(3, r.returncode)


class TypeScriptCompilerTest(unittest.TestCase):
    def run_with_harness(self, harness):
        original = ac.HARNESS
        ac.HARNESS = harness
        try:
            cfg = ac.load_config(HERE / "fixtures" / "typescript" / "archcheck.toml")
            ac.run(cfg, ac.load_rules(), None)
        finally:
            ac.HARNESS = original
        return cfg.tool_error

    def test_a_package_that_fails_to_load_is_reported_not_skipped(self):
        """14차 리뷰 1번. 먼저 찾은 typescript 패키지를 불러오지 못하면 다음 자리의 것으로 넘어가지 않는다."""
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            package = Path(d) / "node_modules" / "typescript"
            package.mkdir(parents=True)
            (package / "package.json").write_text('{"name":"typescript","main":"index.js"}')
            (package / "index.js").write_text("throw new Error('boom');\n")
            (Path(d) / "crates" / "structure" / "adapter" / "outbound" / "src").mkdir(parents=True)
            shutil.copy(HARNESS / "crates/structure/adapter/outbound/src/ts_reader.js", Path(d) / "crates/structure/adapter/outbound/src")
            error = self.run_with_harness(Path(d))
        self.assertIsNotNone(error)
        self.assertIn("불러오지 못해", error)
        self.assertIn("boom", error)

    def load_failure(self, index: str | None, manifest: dict | None = None, below: str = "") -> str:
        """typescript 패키지가 이렇게 깨진 자리를 blueprint 로 두고 돌린 도구 오류. below 는 찾기 시작할 하위 폴더다."""
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            package = Path(d) / "node_modules" / "typescript"
            package.mkdir(parents=True)
            (package / "package.json").write_text(json.dumps({"name": "typescript", **(manifest or {"main": "index.js"})}))
            if index is not None:
                (package / "index.js").write_text(index)
            harness = Path(d) / below
            (harness / "crates" / "structure" / "adapter" / "outbound" / "src").mkdir(parents=True)
            shutil.copy(HARNESS / "crates/structure/adapter/outbound/src/ts_reader.js", harness / "crates/structure/adapter/outbound/src")
            error = self.run_with_harness(harness)
            self.assertIsNotNone(error)
            return error.replace(str(package.resolve()), "<package>").replace(str(package), "<package>")

    def service_with_packages(self, d: str, packages: dict[str, str]) -> tuple[list[str], str | None]:
        """blueprint 에는 typescript 가 없고 서비스에 packages(이름: index.js)만 있을 때의 위반 규칙과 도구 오류."""
        # 플러그인과 서비스는 형제 폴더다. 한쪽을 다른 쪽 아래에 두면 node 가 상위 폴더에서 찾아내 서비스 폴더를 넘기지 않아도 통과한다.
        service = Path(d) / "service"
        src = service / "src" / "ordering" / "domain"
        src.mkdir(parents=True)
        (src / "order.ts").write_text('import { api } from "../adapter/outbound/api";\n')
        (service / "archcheck.toml").write_text('contexts = ["ordering"]\n[[root]]\npath = "src"\nlang = "typescript"\n')
        for name, index in packages.items():
            package = service / "node_modules" / name
            package.mkdir(parents=True)
            (package / "package.json").write_text(json.dumps({"name": name, "main": "index.js"}))
            (package / "index.js").write_text(index)
        reader = Path(d) / "harness" / "crates/structure/adapter/outbound/src"
        reader.mkdir(parents=True)
        shutil.copy(HARNESS / "crates/structure/adapter/outbound/src/ts_reader.js", reader)
        original, ac.HARNESS = ac.HARNESS, Path(d) / "harness"
        node_path = os.environ.pop("NODE_PATH", None)
        try:
            cfg = ac.load_config(service / "archcheck.toml")
            return [v.rule for v in ac.run(cfg, ac.load_rules(), None)], cfg.tool_error
        finally:
            ac.HARNESS = original
            if node_path is not None:
                os.environ["NODE_PATH"] = node_path

    TYPESCRIPT_7 = "module.exports = { version: '7.1.2', versionMajorMinor: '7.1' };\n"

    def test_typescript_7_is_read_through_the_compatibility_package(self):
        """TypeScript 7 은 파서를 내보내지 않는다. 서비스에 함께 깐 6 으로 읽는다."""
        import tempfile

        compiler = json.dumps(str(HARNESS / "node_modules" / "typescript"))
        for name in ("typescript6", "@typescript/typescript6"):
            with self.subTest(name), tempfile.TemporaryDirectory() as d:
                packages = {"typescript": self.TYPESCRIPT_7, name: f"module.exports = require({compiler});\n"}
                self.assertEqual((["A03"], None), self.service_with_packages(d, packages))

    def test_typescript_7_alone_tells_what_to_install(self):
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            _, error = self.service_with_packages(d, {"typescript": self.TYPESCRIPT_7})
        self.assertIn("npm install -D typescript6@npm:typescript@6 을 하고 이어서 npm rebuild typescript 를 한다", error or "")

    def test_a_load_error_with_an_unpaired_surrogate_keeps_its_cause(self):
        """16차 리뷰 5번. 원인의 짝 없는 서로게이트는 U+FFFD 로 바꿔 Rust 판과 같은 말을 낸다."""
        error = self.load_failure("throw new Error('oops\\ud800');\n")
        self.assertEqual("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: <package>/index.js: oops\ufffd", error)

    def test_a_thrown_value_that_cannot_become_text_is_still_a_load_failure(self):
        """16차 리뷰 6번."""
        error = self.load_failure("throw Object.create(null);\n")
        self.assertTrue(error.startswith("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: <package>/index.js: "), error)

    def test_a_package_that_fails_to_resolve_is_reported_the_same_from_any_base(self):
        """16차 리뷰 4번, 17차 리뷰 5번. 찾기 시작한 폴더(두 판이 다르다)나 짐작한 자리가 아니라 고정 표기를 붙인다. 패키지의 자리는 node 의 말에 있다."""
        for manifest in ({"main": "./missing_entry.js"}, {"exports": "./missing.js"}, {"exports": {"./other": "./other.js"}}):
            with self.subTest(manifest=manifest):
                error = self.load_failure(None, manifest=manifest, below="below")
                self.assertTrue(error.startswith("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: require.resolve('typescript'): "), error)
                self.assertIn("<package>/", error)
                self.assertNotIn("below", error)

    GARBLED = "TypeScript 컴파일러의 출력이 약속한 꼴이 아니다"
    OK = '{"imports":[[1,"pg"]],"diagnostics":[],"emptyCatches":[2]}'

    def fixture_file(self):
        cfg = ac.load_config(HERE / "fixtures" / "typescript" / "archcheck.toml")
        root = cfg.roots[0]
        return cfg, root, next(ac.iter_sources(root, cfg.contexts))

    def load_from(self, stdout: bytes, stderr: bytes = b"", code: int = 0):
        """node 가 이 출력을 낼 때 load_typescript_imports 가 낸 ToolError 의 말(없으면 None)과 그 뒤의 cfg."""
        import os
        import tempfile

        cfg, root, f = self.fixture_file()
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "out").write_bytes(stdout)
            (Path(d) / "err").write_bytes(stderr)
            node = Path(d) / "node"
            node.write_text(f'#!/bin/sh\ncat >/dev/null\ncat "{d}/out"\ncat "{d}/err" >&2\nexit {code}\n')
            node.chmod(0o755)
            with unittest.mock.patch.dict(os.environ, {"PATH": f"{d}:{os.environ['PATH']}"}):
                try:
                    ac.load_typescript_imports([f], cfg, root)
                except ac.ToolError as e:
                    return str(e), cfg
        return None, cfg

    def test_any_reply_of_another_shape_is_one_tool_error(self):
        """15차 리뷰 2, 3, 4, 7, 8, 9번. 응답 전체가 약속한 꼴이어야 한다. 아니면 어느 경우든 Rust 판과 같은 말의 도구 오류다."""
        _, _, f = self.fixture_file()
        name, other = json.dumps(str(f)), json.dumps(str(f.with_name("other.ts")))

        def files(inner: str) -> str:
            return f'{{"version":"6.0.3","files":{{{inner}}}}}'

        replies = [
            files(f'{name}:{{"imports":[],"diagnostics":[[2,"x"],false],"emptyCatches":[]}}'),
            files(f'{name}:{{"diagnostics":[[2,"x"]]}}'),
            files(f'{name}:{{"imports":{{}},"diagnostics":[],"emptyCatches":[]}}'),
            files(f'{name}:{{"imports":[],"diagnostics":"","emptyCatches":[]}}'),
            files(f'{name}:{{"imports":[],"diagnostics":[],"emptyCatches":[true]}}'),
            files(f'{name}:{{"imports":[[1,"pg",3]],"diagnostics":[],"emptyCatches":[]}}'),
            files(f'{name}:{{"imports":[],"diagnostics":[],"emptyCatches":[],"more":[]}}'),
            files(f'{name}:{{"error":"x","imports":[]}}'),
            files(f'{name}:{{"error":null}}'),
            files(f"{name}:{self.OK},{other}:{self.OK}"),
            files(""),
            f'{{"version":"6.0.3","files":{{{name}:{self.OK}}},"more":1}}',
            f'{{"version":null,"files":{{{name}:{self.OK}}}}}',
            '{"error":"missing","message":null}',
            '{"error":"missing","message":"x"}',
            '{"error":"load"}',
            '{"error":"other"}',
            "[]",
            "",
            # 16차 리뷰 1번. Rust 판과 같이 객체만 받는다.
            f'["6.0.3",{{{name}:{self.OK}}}]',
            '["missing"]',
            '["load","boom"]',
            files(f'{name}:[[[1,"pg"]],[],[2]]'),
            files(f'{name}:["x"]'),
            # 16차 리뷰 7번. -0 은 줄 번호가 아니다. Rust 판도 거절한다.
            files(f'{name}:{{"imports":[[-0,"pg"]],"diagnostics":[],"emptyCatches":[]}}'),
            # 16차 리뷰 3번. 깊이 중첩된 값은 traceback 이 아니라 같은 말의 도구 오류다.
            "[" * 200_000 + "]" * 200_000,
            # 16차 리뷰 5번. 짝 없는 서로게이트는 ts_reader.js 가 내지 않는다. Rust 판은 담지 못해 꼴 오류다.
            '{"error":"load","message":"oops\\ud800"}',
            f'{{"version":"6.0.3\\udc00","files":{{{name}:{self.OK}}}}}',
            # 17차 리뷰 1, 4번. 같은 객체에 같은 키가 두 번 나오면 어느 자리든 꼴이 아니다. Rust 판도 거절한다.
            files(f'{name}:{{"imports":[]}},{name}:{self.OK}'),
            files(f'{name}:{{"error":"EACCES"}},{name}:{self.OK}'),
            files(f'{name}:{{"imports":[[1,"pg"]],"imports":[],"diagnostics":[],"emptyCatches":[]}}'),
            files(f'{name}:{{"error":"x","error":"y"}}'),
            f'{{"version":"6.0.3","version":"6.0.3","files":{{{name}:{self.OK}}}}}',
            '{"error":"load","message":"a","message":"b"}',
            '{"error":"missing","error":"missing"}',
            # 17차 리뷰 2번. 짝 없는 서로게이트가 있어도 그 밖의 꼴 오류가 있으면 꼴 오류다.
            files(f'{name}:{{"imports":[[-0,"\\ud800"]],"diagnostics":[],"emptyCatches":[]}}'),
            files(f'{name}:{{"imports":[[1,"\\ud800"]],"diagnostics":[[2,"x"],false],"emptyCatches":[]}}'),
            files(f'{name}:{{"error":"\\ud800","imports":[]}}'),
        ]
        cases = [r.encode() for r in replies]
        cases.append(f'{{"version":"6.0.3\xff","files":{{{name}:{self.OK}}}}}'.encode("latin-1"))
        cases.append(f'{{"version":"6.0.3","files":{{{name}:'.encode() + b"\xff}}")
        for stdout in cases:
            with self.subTest(stdout=stdout[:120]):
                error, cfg = self.load_from(stdout)
                self.assertEqual(self.GARBLED, error)
                self.assertEqual({}, cfg.ts_imports)

    def test_an_unpaired_surrogate_in_a_well_formed_reply_fails_only_that_file(self):
        """17차 리뷰 2번. 응답 전체가 꼴에 맞고 파일 결과에 짝 없는 서로게이트만 있으면 Rust 판과 같이 그 파일만 읽지 못한 것(A12)이다."""
        _, _, f = self.fixture_file()
        for result in ('{"imports":[[1,"pg/\\ud800/x"]],"diagnostics":[],"emptyCatches":[]}', '{"error":"\\udc00"}', '{"imports":[],"diagnostics":[[3,"\\ud800"]],"emptyCatches":[1]}'):
            with self.subTest(result=result):
                error, cfg = self.load_from(f'{{"version":"6.0.3","files":{{{json.dumps(str(f))}:{result}}}}}'.encode())
                self.assertIsNone(error)
                self.assertEqual(([], [(0, self.SURROGATE)]), cfg.ts_imports[f])

    SURROGATE = "TypeScript 컴파일러의 결과를 옮기지 못했다. 문자열에 짝 없는 서로게이트가 있으면 옮기지 못한다"

    def test_node_stderr_that_is_not_utf8_is_still_a_tool_error(self):
        """15차 리뷰 7번. 비정상 종료한 node 의 stderr 를 UTF-8 로 읽지 못해도 검사 실패로 알린다."""
        error, _ = self.load_from(b"", b"bad \xff byte\r\n", 1)
        self.assertEqual("TypeScript import 를 읽지 못했다: bad � byte", error)

    def test_node_stderr_is_folded_into_one_line(self):
        """17차 리뷰 3, 6번. Rust 판과 같이 자른 글의 줄바꿈을 " | " 로 접는다. 비교 도구가 그 줄만 덤프로 본다."""
        self.assertEqual("TypeScript import 를 읽지 못했다: a | b", self.load_from(b"", b"\r\na\rb\r\n", 1)[0])
        self.assertEqual("TypeScript import 를 읽지 못했다: " + "가 | " * 150, self.load_from(b"", "가\r\n".encode() * 200, 1)[0])


if __name__ == "__main__":
    unittest.main()
