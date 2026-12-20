import subprocess
import sys
import tomllib
import unittest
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


if __name__ == "__main__":
    unittest.main()
