"""새 버전 알림이 옛 버전에서만 뜨고, 어떤 실패에도 세션을 막지 않는지 확인한다. 네트워크 대신 가짜 curl 을 PATH 에 둔다."""

import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
MINE = json.loads((HARNESS / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8"))["version"]


@unittest.skipIf(os.name == "nt", "가짜 curl 이 셸 스크립트다")
class UpdateNoticeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)

    def start(self, answer: str | None, **env: str) -> str:
        """answer 는 curl 이 내는 글이다. None 이면 curl 이 실패한다."""
        bin_dir = self.dir / "bin"
        bin_dir.mkdir(exist_ok=True)
        (self.dir / "answer").write_text(answer or "")
        curl = bin_dir / "curl"
        curl.write_text(f'#!/bin/sh\necho x >> "{self.dir}/calls"\n' + ("exit 6\n" if answer is None else f'cat "{self.dir}/answer"\n'))
        curl.chmod(0o755)
        base = {"PATH": f"{bin_dir}:/usr/bin:/bin", "CLAUDE_PLUGIN_DATA": str(self.dir / "data")}
        r = subprocess.run([sys.executable, str(HARNESS / "hooks/update_notice.py")], input="{}", capture_output=True, text=True, env=base | env)
        self.assertEqual((0, ""), (r.returncode, r.stderr))
        return json.loads(r.stdout)["systemMessage"] if r.stdout else ""

    def calls(self) -> int:
        path = self.dir / "calls"
        return len(path.read_text().splitlines()) if path.exists() else 0

    def test_a_newer_version_is_announced_to_the_user(self):
        said = self.start('{"version": "99.10.0"}')
        self.assertIn("99.10.0", said)
        self.assertIn(MINE, said)

    def test_the_same_or_an_older_version_says_nothing(self):
        for version in (MINE, "0.0.9"):
            with self.subTest(version):
                self.assertEqual("", self.start(json.dumps({"version": version})))
                (self.dir / "data" / "latest-version.json").unlink()

    def test_versions_are_compared_as_numbers(self):
        major, minor, patch = MINE.split(".")
        self.assertIn("bcode", self.start(json.dumps({"version": f"{major}.{int(minor) + 10}.0"})))

    def test_failures_and_broken_answers_say_nothing(self):
        for answer in (None, "", "<html>", "[]", '{"version": 3}', '{"version": "1.0.0\\u001b[31m"}'):
            with self.subTest(answer):
                self.assertEqual("", self.start(answer))
                (self.dir / "data" / "latest-version.json").unlink()

    def test_asks_once_a_day_even_when_offline(self):
        self.start(None)
        self.start(None)
        self.assertEqual(1, self.calls())
        old = {"checked": time.time() - 25 * 3600, "version": None}
        (self.dir / "data" / "latest-version.json").write_text(json.dumps(old))
        self.assertIn("99.0.0", self.start('{"version": "99.0.0"}'))
        self.assertEqual(2, self.calls())

    def test_a_broken_record_is_asked_again(self):
        (self.dir / "data").mkdir()
        for record in ("", "[]", '{"checked": "x", "version": "1.0.0"}', '{"checked": 9e99, "version": null}'):
            with self.subTest(record):
                (self.dir / "data" / "latest-version.json").write_text(record)
                self.assertIn("99.0.0", self.start('{"version": "99.0.0"}'))

    def test_respects_the_setting_that_turns_off_extra_traffic(self):
        self.assertEqual("", self.start('{"version": "99.0.0"}', CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1"))
        self.assertEqual(0, self.calls())

    def test_the_plugin_runs_it_at_session_start(self):
        hooks = json.loads((HARNESS / "hooks/hooks.json").read_text(encoding="utf-8"))["hooks"]["SessionStart"]
        self.assertTrue(any("update_notice.py" in h["command"] for group in hooks for h in group["hooks"]))


if __name__ == "__main__":
    unittest.main()
