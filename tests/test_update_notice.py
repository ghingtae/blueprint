"""새 버전 알림이 옛 버전에서만 뜨고, 어떤 실패에도 세션을 막지 않는지 확인한다. 네트워크 대신 가짜 curl 을 PATH 에 둔다."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from pathlib import Path, PureWindowsPath

HARNESS = Path(__file__).resolve().parents[1]
MINE = json.loads((HARNESS / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8"))["version"]


@unittest.skipIf(os.name == "nt", "가짜 curl 이 셸 스크립트다")
class UpdateNoticeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)

    def run_hook(self, *args: str, plugin: Path = HARNESS, **env: str) -> str:
        base = {"PATH": f"{self.dir / 'bin'}:/usr/bin:/bin", "CLAUDE_PLUGIN_DATA": str(self.dir / "data")}
        r = subprocess.run([sys.executable, str(plugin / "hooks/update_notice.py"), *args], input="{}", capture_output=True, text=True, env=base | env)
        self.assertEqual((0, ""), (r.returncode, r.stderr))
        return json.loads(r.stdout)["systemMessage"] if r.stdout else ""

    def session(self, answer: str | None, plugin: Path = HARNESS, **env: str) -> str:
        """뒤에서 새로 받은 다음 세션의 알림. answer 는 curl 이 내는 글이고 None 이면 curl 이 실패한다."""
        (self.dir / "bin").mkdir(exist_ok=True)
        (self.dir / "answer").write_text(answer or "")
        curl = self.dir / "bin" / "curl"
        curl.write_text(f'#!/bin/sh\necho "$@" >> "{self.dir}/calls"\n' + ("exit 6\n" if answer is None else f'cat "{self.dir}/answer"\n'))
        curl.chmod(0o755)
        self.assertEqual("", self.run_hook("--refresh", plugin=plugin, **env))
        return self.run_hook(plugin=plugin, **env)

    def calls(self) -> list[str]:
        path = self.dir / "calls"
        return path.read_text().splitlines() if path.exists() else []

    def a_day_passes(self) -> None:
        old = time.time() - 25 * 3600
        for asked in (self.dir / "data").rglob("asked"):
            os.utime(asked, (old, old))

    def plugin(self, **manifest: object) -> Path:
        copy = Path(tempfile.mkdtemp(dir=self.dir))
        (copy / "hooks").mkdir()
        (copy / ".claude-plugin").mkdir()
        shutil.copy(HARNESS / "hooks/update_notice.py", copy / "hooks")
        (copy / ".claude-plugin/plugin.json").write_text(json.dumps({"repository": "https://github.com/ghingtae/tool-rust-blueprint-bcode"} | manifest))
        return copy

    def test_a_newer_version_is_announced_to_the_user(self):
        said = self.session('{"version": "99.10.0"}')
        self.assertIn("99.10.0", said)
        self.assertIn(MINE, said)
        self.assertLess(said.index("claude plugin marketplace update blueprint"), said.index("claude plugin update bcode@blueprint"))

    def test_the_same_or_an_older_version_says_nothing(self):
        for version in (MINE, "0.0.9"):
            with self.subTest(version):
                self.assertEqual("", self.session(json.dumps({"version": version})))
                self.a_day_passes()

    def test_versions_are_compared_as_numbers(self):
        self.assertIn("0.10.0", self.session('{"version": "0.10.0"}', plugin=self.plugin(version="0.9.0")))

    def test_an_unreadable_own_version_says_nothing(self):
        for version in ("0.2.4-rc.1", None, "1.0.0\nx"):
            with self.subTest(version):
                self.assertEqual("", self.session('{"version": "99.0.0"}', plugin=self.plugin(version=version)))

    def test_failures_and_broken_answers_say_nothing(self):
        for answer in (None, "", "<html>", "[]", '{"version": 3}', '{"version": "1.0.0\\u001b[31m"}'):
            with self.subTest(answer):
                self.assertEqual("", self.session(answer))
                self.a_day_passes()

    def test_the_session_never_waits_for_the_network(self):
        self.assertEqual("", self.run_hook())
        self.assertEqual([], self.calls())

    def test_asks_once_a_day_even_when_offline(self):
        self.session(None)
        self.session(None)
        self.assertEqual(1, len(self.calls()))
        self.a_day_passes()
        self.assertIn("99.0.0", self.session('{"version": "99.0.0"}'))
        self.assertEqual(2, len(self.calls()))

    def test_a_later_failure_keeps_the_earlier_answer(self):
        self.session('{"version": "99.0.0"}')
        self.a_day_passes()
        self.assertIn("99.0.0", self.session(None))

    def test_other_files_in_the_record_are_ignored(self):
        self.session(None)
        folder = self.dir / "data" / "versions" / "ghingtae@tool-rust-blueprint-bcode"
        for name in ("99.0", "v99.0.0", "99.0.0.tmp", ".DS_Store"):
            (folder / name).touch()
        self.assertEqual("", self.run_hook())

    def test_a_late_older_answer_does_not_replace_a_newer_one(self):
        self.session('{"version": "99.1.0"}')
        self.a_day_passes()
        self.assertIn("99.1.0", self.session('{"version": "99.0.0"}'))

    def test_a_missing_manifest_says_nothing(self):
        plugin = self.plugin(version="0.1.0")
        (plugin / ".claude-plugin/plugin.json").unlink()
        self.assertEqual("", self.session('{"version": "99.0.0"}', plugin=plugin))

    def test_a_fork_asks_its_own_repository_even_right_after_the_original_failed(self):
        self.session(None)
        fork = self.plugin(version="0.1.0", repository="https://github.com/acme/tool-rust-blueprint-bcode")
        self.assertIn("0.3.0", self.session('{"version": "0.3.0"}', plugin=fork))
        self.assertIn("/acme/tool-rust-blueprint-bcode/stable/", self.calls()[-1])

    def test_windows_runs_only_the_system_curl(self):
        sys.path.insert(0, str(HARNESS / "hooks"))
        self.addCleanup(sys.path.remove, str(HARNESS / "hooks"))
        import update_notice

        with unittest.mock.patch.object(update_notice.os, "name", "nt"), unittest.mock.patch.object(update_notice, "Path", PureWindowsPath), \
                unittest.mock.patch.dict(os.environ, {"SystemRoot": "D:\\Win"}):
            self.assertEqual("D:\\Win\\System32\\curl.exe", update_notice.curl())

    def test_ignores_the_users_curl_settings(self):
        self.session(None)
        self.assertTrue(self.calls()[0].startswith("-q "))

    def test_respects_the_setting_that_turns_off_extra_traffic(self):
        self.assertEqual("", self.session('{"version": "99.0.0"}', CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1"))
        self.assertEqual([], self.calls())

    def test_the_plugin_refreshes_in_the_background(self):
        groups = json.loads((HARNESS / "hooks/hooks.json").read_text(encoding="utf-8"))["hooks"]["SessionStart"]
        found = [(h["args"][1], h.get("async", False)) for g in groups for h in g["hooks"] if h.get("args", ["", ""])[1].startswith("update")]
        self.assertEqual([("update-notice", False), ("update-refresh", True)], found)


if __name__ == "__main__":
    unittest.main()
