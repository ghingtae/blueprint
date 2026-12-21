import json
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

    GARBLED = "TypeScript 컴파일러의 출력이 약속한 꼴이 아니다"
    OK = '{"imports":[[1,"pg"]],"diagnostics":[],"emptyCatches":[2]}'

    def fixture_file(self):
        cfg = ac.load_config(HERE / "fixtures" / "typescript" / "archcheck.toml")
        root = cfg.roots[0]
        return cfg, root, next(ac.iter_sources(root, cfg.contexts))

    def tool_error_from(self, stdout: bytes, stderr: bytes = b"", code: int = 0):
        """node 가 이 출력을 내면 load_typescript_imports 가 내는 ToolError 와 그 뒤의 캐시."""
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
                with self.assertRaises(ac.ToolError) as caught:
                    ac.load_typescript_imports([f], cfg, root)
        return str(caught.exception), cfg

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
        ]
        cases = [r.encode() for r in replies]
        cases.append(f'{{"version":"6.0.3\xff","files":{{{name}:{self.OK}}}}}'.encode("latin-1"))
        cases.append(f'{{"version":"6.0.3","files":{{{name}:'.encode() + b"\xff}}")
        for stdout in cases:
            with self.subTest(stdout=stdout):
                error, cfg = self.tool_error_from(stdout)
                self.assertEqual(self.GARBLED, error)
                self.assertEqual({}, cfg.ts_imports)

    def test_node_stderr_that_is_not_utf8_is_still_a_tool_error(self):
        """15차 리뷰 7번. 비정상 종료한 node 의 stderr 를 UTF-8 로 읽지 못해도 검사 실패로 알린다."""
        error, _ = self.tool_error_from(b"", b"bad \xff byte\r\n", 1)
        self.assertEqual("TypeScript import 를 읽지 못했다: bad � byte", error)


if __name__ == "__main__":
    unittest.main()
