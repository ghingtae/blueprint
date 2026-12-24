"""플러그인이 등록한 훅과 에이전트를 적힌 그대로 부른다. 훅마다의 판정은 crates/app/tests/ 가 본다."""

import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOOKS = HERE.parent / "hooks"
FX = HERE / "fixtures"


class RegisteredHooksTest(unittest.TestCase):
    """hooks.json 에 적힌 그대로, 셸 없이 부른다."""

    ROOT = HERE.parent

    def hooks(self):
        groups = json.loads((HOOKS / "hooks.json").read_text(encoding="utf-8"))["hooks"]
        return [(event, g.get("matcher", ""), h) for event, listed in groups.items() for g in listed for h in g["hooks"]]

    def call(self, hook, event, root):
        argv = [w.replace("${CLAUDE_PLUGIN_ROOT}", str(root)) for w in (hook["command"], *hook["args"])]
        return subprocess.run(argv, input=json.dumps(event), capture_output=True, text=True, env={"PATH": "/nonexistent", "HOME": str(HERE)})

    def test_no_hook_needs_python(self):
        for event, _, hook in self.hooks():
            self.assertNotIn("python", hook["command"], event)

    def test_every_registered_hook_is_one_the_binary_knows(self):
        for event, _, hook in self.hooks():
            if hook.get("args", ["", "update"])[1].startswith("update"):
                continue
            with self.subTest(hook=hook["args"]):
                r = self.call(hook, {"cwd": str(FX / "clean"), "tool_name": "Read", "tool_input": {"file_path": "a.txt"}}, self.ROOT)
                self.assertEqual((0, ""), (r.returncode, r.stderr))

    def test_shell_commands_are_watched_in_both_shells(self):
        """Git Bash 가 없는 Windows 에서는 셸 명령이 PowerShell 도구로 온다."""
        for event, matcher, hook in self.hooks():
            tools = matcher.split("|")
            self.assertEqual("Bash" in tools, "PowerShell" in tools, f"{event} {hook}")

    def test_only_the_guard_blocks_when_the_binary_is_missing(self):
        """메시지 훅이 2 로 끝나면 사용자의 메시지가 지워진다. 지원하지 않는 장비에서도 말은 할 수 있어야 한다."""
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "bin").mkdir()
            shutil.copy(self.ROOT / "bin/bcode", Path(tmp) / "bin/bcode")
            for _, _, hook in self.hooks():
                if "args" in hook:
                    with self.subTest(hook=hook["args"]):
                        self.assertEqual(2 if hook["args"][1] == "guard" else 1, self.call(hook, {}, tmp).returncode)

    def test_a_new_version_is_asked_for_in_the_background(self):
        """세션이 네트워크를 기다리지 않는다."""
        found = [(h["args"][1], h.get("async", False)) for _, _, h in self.hooks() if h.get("args", ["", ""])[1].startswith("update")]
        self.assertEqual([("update-notice", False), ("update-refresh", True)], found)

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "권한으로 막는 폴더를 만들 수 없다")
    def test_a_folder_that_cannot_be_read_never_shows_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            service = Path(tmp)
            shutil.copy(FX / "clean/archcheck.toml", service)
            (service / "loop").symlink_to(service / "loop")
            locked = service / "locked"
            (locked / "inner").mkdir(parents=True)
            for name, target in (("above-locked", locked / "x"), ("above-long", service / ("a" * 300))):
                (service / name / "sub").mkdir(parents=True)
                (service / name / "archcheck.toml").symlink_to(target)
            locked.chmod(0)
            try:
                for cwd in ("loop", "loop/x", "locked", "locked/inner", "locked/..", "no/../loop", "no/../locked/inner", "above-locked/sub", "above-long/sub", "a" * 300, "a/" * 3000, "a\0b"):
                    event = json.dumps({"cwd": f"{service}/{cwd}"})
                    r = subprocess.run([str(self.ROOT / "bin/bcode"), "hook", "prompt"], input=event, capture_output=True, text=True)
                    self.assertEqual((0, ""), (r.returncode, r.stderr), cwd[:40])
            finally:
                locked.chmod(0o700)


class AgentNameTest(unittest.TestCase):
    def test_every_agent_a_skill_calls_exists_under_that_name(self):
        """이름을 바꾸다 한쪽을 빠뜨리면 리뷰를 맡길 에이전트를 찾지 못한다."""
        root = HERE.parent
        names = {re.search(r"^name: (.+)$", p.read_text(encoding="utf-8"), re.M)[1] for p in (root / "agents").glob("*.md")}
        self.assertEqual({p.stem for p in (root / "agents").glob("*.md")}, names)
        called = {n for p in (root / "skills").rglob("*.md") for n in re.findall(r"`([a-z-]+)` 에이전트", p.read_text(encoding="utf-8"))}
        self.assertIn("reviewer", called)
        self.assertEqual(set(), called - names)


if __name__ == "__main__":
    unittest.main()
