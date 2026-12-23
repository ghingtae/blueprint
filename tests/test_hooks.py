import json
import os
import re
import shutil
import subprocess
import tempfile
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOOKS = HERE.parent / "hooks"
FX = HERE / "fixtures"


def hook(name, tool, file_path, cwd=FX):
    event = {"hook_event_name": name, "tool_name": tool, "cwd": str(cwd), "tool_input": {"file_path": str(file_path)}}
    script = {"PreToolUse": "guard.py", "PostToolUse": "post_edit.py", "SessionStart": "session_start.py", "UserPromptSubmit": "prompt.py"}[name]
    return subprocess.run([sys.executable, str(HOOKS / script)], input=json.dumps(event), capture_output=True, text=True)


class GuardTest(unittest.TestCase):
    def test_blocks_writing_a_secret_file(self):
        r = hook("PreToolUse", "Write", FX / "python" / ".env")
        self.assertEqual(2, r.returncode)
        self.assertIn("[A10]", r.stderr)

    def test_blocks_reading_a_signing_key(self):
        r = hook("PreToolUse", "Read", FX / "swift" / "dist.p12")
        self.assertEqual(2, r.returncode)

    def test_blocks_editing_generated_contract_code(self):
        r = hook("PreToolUse", "Edit", FX / "typescript/src/ordering/adapter/outbound/generated/types.ts")
        self.assertEqual(2, r.returncode)
        self.assertIn("[A09]", r.stderr)

    def test_blocks_generated_edit_when_config_is_malformed(self):
        r = hook("PreToolUse", "Edit", FX / "config_generated_string/src/ordering/adapter/outbound/generated/types.ts")
        self.assertEqual(2, r.returncode)
        self.assertIn("[A09]", r.stderr)

    def test_allows_reading_generated_contract_code(self):
        r = hook("PreToolUse", "Read", FX / "typescript/src/ordering/adapter/outbound/generated/types.ts")
        self.assertEqual(0, r.returncode, r.stderr)

    def test_allows_ordinary_source_edit(self):
        r = hook("PreToolUse", "Edit", FX / "python/src/ordering/domain/order.py")
        self.assertEqual(0, r.returncode, r.stderr)


class BashGuardTest(unittest.TestCase):
    def bash(self, command):
        event = {"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": str(FX), "tool_input": {"command": command}}
        return subprocess.run([sys.executable, str(HOOKS / "guard.py")], input=json.dumps(event), capture_output=True, text=True)

    def test_blocks_shell_access_to_secrets(self):
        for command in ("cat .env", "cat .env.example", "cp ios/dist.p12 /tmp/x", "grep KEY 'app/keystore.properties'", "echo x > .claude/settings.json"):
            with self.subTest(command=command):
                r = self.bash(command)
                self.assertEqual(2, r.returncode)
                self.assertIn("[A10]", r.stderr)

    def test_allows_ordinary_commands(self):
        for command in ("ls -la", "python3 -m pytest", "git status", "cat env.example"):
            with self.subTest(command=command):
                self.assertEqual(0, self.bash(command).returncode)


class LockedConfigTest(unittest.TestCase):
    """구조를 지키는 설정은 사람에게 묻는다(A13). 막지 않는다."""

    def shell(self, command, cwd=FX / "clean"):
        event = {"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": str(cwd), "tool_input": {"command": command}}
        return subprocess.run([sys.executable, str(HOOKS / "guard.py")], input=json.dumps(event), capture_output=True, text=True)

    def assert_asks(self, r):
        self.assertEqual(0, r.returncode, r.stderr)
        decision = json.loads(r.stdout)["hookSpecificOutput"]
        self.assertEqual("ask", decision["permissionDecision"])
        self.assertIn("[A13]", decision["permissionDecisionReason"])

    def test_editing_asks(self):
        for name in ("archcheck.toml", "package.json", "vite.config.ts", "src/app/build.rs", ".github/workflows/arch.yml", ".github/CODEOWNERS"):
            with self.subTest(name=name):
                self.assert_asks(hook("PreToolUse", "Edit", FX / "clean" / name))

    def test_shell_writes_ask(self):
        for command in ("echo x > archcheck.toml", "sed -i '' s/a/b/ archcheck.toml", "rm archcheck.toml", "echo x > .githooks/commands.sh", "rm -rf .github", "echo x > ARCHCHECK.TOML", "echo x >| archcheck.toml", "python3 -c \"open('archcheck.toml', 'w')\""):
            with self.subTest(command=command):
                self.assert_asks(self.shell(command))

    def test_a_shell_outside_the_repo_asks_about_a_file_inside_it(self):
        with tempfile.TemporaryDirectory() as d:
            self.assert_asks(self.shell(f"echo x > {FX / 'clean/archcheck.toml'}", cwd=d))
            shutil.copytree(FX / "clean", Path(d) / "clean")
            self.assert_asks(self.shell("rm clean/package.json", cwd=d))

    def test_a_path_that_cannot_be_looked_at_does_not_break_the_guard(self):
        with tempfile.TemporaryDirectory() as d:
            for name in ("a" * 300, "\0"):
                r = self.shell(f"rm {name}/package.json", cwd=d)
                self.assertEqual((0, "", ""), (r.returncode, r.stdout, r.stderr))
                r = self.shell(f"cat .env > {name}/package.json", cwd=d)
                self.assertEqual(2, r.returncode)
                self.assertIn("[A10]", r.stderr)

    def test_reading_and_other_repos_do_not_ask(self):
        with tempfile.TemporaryDirectory() as d:
            for r in (
                hook("PreToolUse", "Read", FX / "clean/archcheck.toml"),
                self.shell("cat archcheck.toml 2>/dev/null"),
                self.shell("sed -n 1,5p archcheck.toml"),
                hook("PreToolUse", "Write", Path(d) / "package.json", cwd=d),
                self.shell("rm package.json", cwd=d),
                self.shell("grep -n rm package.json"),
                self.shell("tee /tmp/x < package.json"),
                self.shell('git add package.json && git commit -m "rewrite config"'),
            ):
                self.assertEqual((0, ""), (r.returncode, r.stdout), r.stderr)


class SymlinkGuardTest(unittest.TestCase):
    """심볼릭 링크는 놓인 자리와 가리키는 대상을 모두 검사한다."""

    def copy(self, d, name):
        dst = Path(d) / name
        shutil.copytree(FX / name, dst, symlinks=True)
        return dst

    def test_a_link_to_a_secret_file_is_blocked(self):
        with tempfile.TemporaryDirectory() as d:
            svc = self.copy(d, "python")
            (svc / ".env").write_text("X=1\n")
            (svc / "notes.txt").symlink_to(".env")
            r = hook("PreToolUse", "Read", svc / "notes.txt", cwd=svc)
            self.assertEqual(2, r.returncode, r.stderr)
            self.assertIn("[A10]", r.stderr)

    def test_editing_generated_code_through_a_link_is_blocked(self):
        with tempfile.TemporaryDirectory() as d:
            svc = self.copy(d, "typescript")
            (svc / "src/ordering/adapter/outbound/model.ts").symlink_to("generated/types.ts")
            r = hook("PreToolUse", "Edit", svc / "src/ordering/adapter/outbound/model.ts", cwd=svc)
            self.assertEqual(2, r.returncode, r.stderr)
            self.assertIn("[A09]", r.stderr)

    def test_editing_through_a_link_checks_the_file_it_points_to(self):
        with tempfile.TemporaryDirectory() as d:
            svc = self.copy(d, "python")
            (svc / "src/ordering/infrastructure/db.py").symlink_to("../domain/order.py")
            r = hook("PostToolUse", "Edit", svc / "src/ordering/infrastructure/db.py", cwd=svc)
            self.assertEqual(2, r.returncode, r.stderr)
            self.assertIn("[A08]", r.stderr)

    def test_a_file_and_a_link_to_it_report_each_violation_once(self):
        cli = [sys.executable, str(HOOKS.parent / "archcheck" / "archcheck.py")]
        with tempfile.TemporaryDirectory() as d:
            svc = self.copy(d, "python")
            order = svc / "src/ordering/domain/order.py"
            (svc / "src/ordering/domain/notes.txt").symlink_to("order.py")
            alone = subprocess.run(cli + [str(order)], capture_output=True, text=True, cwd=svc)
            both = subprocess.run(cli + [str(order), str(svc / "src/ordering/domain/notes.txt")], capture_output=True, text=True, cwd=svc)
            self.assertEqual(alone.stderr.count("위반 [A"), both.stderr.count("위반 [A"), both.stderr)
            self.assertGreater(alone.stderr.count("위반 [A"), 0)

    def test_a_broken_config_can_be_fixed_through_its_real_file(self):
        with tempfile.TemporaryDirectory() as d:
            svc = self.copy(d, "config_generated_string")
            (svc / "archcheck.toml").rename(svc / "service.toml")
            (svc / "archcheck.toml").symlink_to("service.toml")
            r = hook("PreToolUse", "Edit", svc / "service.toml", cwd=svc)
            self.assertEqual(0, r.returncode, r.stderr)


class PostEditTest(unittest.TestCase):
    def test_reports_violation_back_to_claude(self):
        r = hook("PostToolUse", "Edit", FX / "python/src/ordering/domain/order.py")
        self.assertEqual(2, r.returncode)
        self.assertIn("[A08]", r.stderr)
        self.assertIn("mode 스킬", r.stderr)

    def test_reports_violation_when_the_path_is_typed_in_other_case(self):
        p = FX / "python/src/ordering/application/place_order.py"
        upper = Path(str(p).replace("/tests/fixtures/", "/TESTS/fixtures/"))
        if not upper.exists():
            self.skipTest("대소문자를 구분하는 파일시스템")
        r = hook("PostToolUse", "Edit", upper)
        self.assertEqual(2, r.returncode, r.stderr)
        self.assertIn("[A04]", r.stderr)

    def test_unicode_normalization_of_the_path_does_not_crash(self):
        import unicodedata

        with tempfile.TemporaryDirectory() as d:
            nfc = Path(d) / unicodedata.normalize("NFC", "새서비스")
            shutil.copytree(FX / "python", nfc)
            nfd = Path(d) / unicodedata.normalize("NFD", "새서비스")
            if not nfd.exists():
                self.skipTest("유니코드 정규화를 구분하는 파일시스템")
            r = hook("PostToolUse", "Edit", nfd / "src/ordering/application/place_order.py", cwd=nfd)
            self.assertEqual(2, r.returncode, r.stderr)
            self.assertIn("[A04]", r.stderr)

    def test_reports_typescript_violation_through_the_compiler(self):
        r = hook("PostToolUse", "Edit", FX / "typescript/src/ordering/domain/order.ts")
        self.assertEqual(2, r.returncode, r.stderr)
        self.assertIn("[A08]", r.stderr)
        self.assertIn("[A03]", r.stderr)

    def test_clean_file_passes_silently(self):
        r = hook("PostToolUse", "Write", FX / "clean/src/ordering/domain/order.py")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("", r.stderr)

    def test_file_outside_any_service_is_ignored(self):
        # 위로 올라가도 archcheck.toml 이 없는 자리여야 "설정 없음" 분기를 탄다. 이 레포 안의 파일은 최상위 archcheck.toml 에 걸린다.
        with tempfile.TemporaryDirectory() as d:
            lone = Path(d).resolve() / "ordering" / "domain" / "order.py"
            lone.parent.mkdir(parents=True)
            lone.write_text("import requests\n")
            if any((up / "archcheck.toml").is_file() for up in lone.parents):
                self.skipTest("임시 폴더 위에 archcheck.toml 이 있다")
            r = hook("PostToolUse", "Write", lone, cwd=d)
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("", r.stderr)

    def test_file_outside_every_root_of_a_service_is_ignored(self):
        r = hook("PostToolUse", "Write", HERE / "test_hooks.py")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("", r.stderr)

    def test_adding_an_exception_to_config_is_reported(self):
        r = hook("PostToolUse", "Edit", FX / "config_exception/archcheck.toml")
        self.assertEqual(2, r.returncode)
        self.assertIn("[A11]", r.stderr)


class PostBashTest(unittest.TestCase):
    def test_catches_a_violation_written_through_the_shell(self):
        with tempfile.TemporaryDirectory() as d:
            repo = Path(d) / "svc"
            shutil.copytree(FX / "clean", repo)
            git = lambda *a: subprocess.run(["git", "-C", str(repo), *a], capture_output=True, check=True)
            git("init", "-q")
            git("add", "-A")
            git("-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "init")
            event = {"hook_event_name": "PostToolUse", "tool_name": "Bash", "cwd": str(repo), "tool_input": {"command": "cat > f"}}
            run = lambda: subprocess.run([sys.executable, str(HOOKS / "post_bash.py")], input=json.dumps(event), capture_output=True, text=True)
            self.assertEqual(0, run().returncode)
            (repo / "src/ordering/domain/order.py").write_text("import pymongo\n")
            r = run()
            self.assertEqual(2, r.returncode)
            self.assertIn("[A08]", r.stderr)


    def test_shell_symlink_is_checked_where_it_sits_and_a_loop_does_not_stop_the_check(self):
        with tempfile.TemporaryDirectory() as d:
            repo = Path(d) / "svc"
            shutil.copytree(FX / "clean", repo)
            git = lambda *a: subprocess.run(["git", "-C", str(repo), *a], capture_output=True, check=True)
            git("init", "-q")
            git("add", "-A")
            git("-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "init")
            infra = repo / "src/ordering/infrastructure"
            infra.mkdir(exist_ok=True)
            (infra / "mongo.py").write_text("import pymongo\n")
            (repo / "src/ordering/domain/db.py").symlink_to("../infrastructure/mongo.py")
            (repo / "src/ordering/domain/loop.py").symlink_to("loop.py")
            event = {"hook_event_name": "PostToolUse", "tool_name": "Bash", "cwd": str(repo), "tool_input": {"command": "ln -s"}}
            r = subprocess.run([sys.executable, str(HOOKS / "post_bash.py")], input=json.dumps(event), capture_output=True, text=True)
            self.assertEqual(2, r.returncode, r.stderr)
            self.assertIn("domain/db.py", r.stderr)
            self.assertIn("[A08]", r.stderr)


class PostBashWithoutCommitTest(unittest.TestCase):
    def test_new_repo_without_commits_still_gets_checked(self):
        with tempfile.TemporaryDirectory() as d:
            repo = Path(d) / "svc"
            shutil.copytree(FX / "clean", repo)
            subprocess.run(["git", "-C", str(repo), "init", "-q"], check=True)
            (repo / "src/ordering/domain/order.py").write_text("import pymongo\n")
            subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
            event = {"hook_event_name": "PostToolUse", "tool_name": "Bash", "cwd": str(repo), "tool_input": {"command": "x"}}
            r = subprocess.run([sys.executable, str(HOOKS / "post_bash.py")], input=json.dumps(event), capture_output=True, text=True)
            self.assertEqual(2, r.returncode)
            self.assertIn("[A08]", r.stderr)


class SessionStartTest(unittest.TestCase):
    def test_injects_guidance_only_inside_a_service(self):
        inside = hook("SessionStart", "", "", cwd=FX / "clean")
        outside = hook("SessionStart", "", "", cwd="/")
        self.assertIn("mode 스킬", inside.stdout)
        self.assertEqual("", outside.stdout)


class PromptTest(unittest.TestCase):
    def test_every_message_points_at_mode_only_inside_a_service(self):
        inside = hook("UserPromptSubmit", "", "", cwd=FX / "clean")
        outside = hook("UserPromptSubmit", "", "", cwd="/")
        said = json.loads(inside.stdout)["hookSpecificOutput"]
        self.assertEqual("UserPromptSubmit", said["hookEventName"])
        self.assertIn("bcode:mode", said["additionalContext"])
        self.assertEqual((0, "", 0), (inside.returncode, outside.stdout, outside.returncode))

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "권한으로 막는 폴더를 만들 수 없다")
    def test_a_folder_that_cannot_be_read_never_shows_an_error(self):
        """읽지 못하는 자리에서 안내가 나오는지는 Python 버전마다 다르다. 어느 쪽이든 오류를 보이지 않고 0 으로 끝나야 한다."""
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
                    r = hook("UserPromptSubmit", "", "", cwd=f"{service}/{cwd}")
                    self.assertEqual((0, ""), (r.returncode, r.stderr), cwd[:40])
            finally:
                locked.chmod(0o700)

    def test_a_failure_never_blocks_the_message(self):
        """이 이벤트에서 2 로 끝나면 사용자의 메시지가 지워진다."""
        for broken in ("", "{", "[]"):
            r = subprocess.run([sys.executable, str(HOOKS / "prompt.py")], input=broken, capture_output=True, text=True)
            self.assertNotEqual(2, r.returncode, broken)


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


class AgentNameTest(unittest.TestCase):
    def test_every_agent_a_skill_calls_exists_under_that_name(self):
        """이름을 바꾸다 한쪽을 빠뜨리면 리뷰를 맡길 에이전트를 찾지 못한다."""
        root = HERE.parent
        names = {re.search(r"^name: (.+)$", p.read_text(encoding="utf-8"), re.M)[1] for p in (root / "agents").glob("*.md")}
        self.assertEqual({p.stem for p in (root / "agents").glob("*.md")}, names)
        called = {n for p in (root / "skills").rglob("*.md") for n in re.findall(r"`([a-z-]+)` 에이전트", p.read_text(encoding="utf-8"))}
        self.assertIn("reviewer", called)
        self.assertEqual(set(), called - names)


# 공유 스크립트 ts_reader.js 를 읽으면 PermissionError 가 나는 환경에서 훅을 돌린다.
WITHOUT_TS_READER = """
import pathlib, runpy, sys
real = pathlib.Path.read_text
def read_text(self, *args, **kwargs):
    if self.name == "ts_reader.js":
        raise PermissionError(13, "Permission denied", str(self))
    return real(self, *args, **kwargs)
pathlib.Path.read_text = read_text
sys.argv = sys.argv[1:]
sys.path.insert(0, str(pathlib.Path(sys.argv[0]).parent))
runpy.run_path(sys.argv[0], run_name="__main__")
"""


class UnreadableTsReaderTest(unittest.TestCase):
    """14차 리뷰 2번. 공유 스크립트를 읽지 못해도 TypeScript 와 무관한 훅은 그대로 일하고, TypeScript 루트만 검사하지 못했다고 알린다."""

    def hook(self, name, tool, file_path):
        event = {"hook_event_name": name, "tool_name": tool, "cwd": str(FX), "tool_input": {"file_path": str(file_path)}}
        script = {"PreToolUse": "guard.py", "PostToolUse": "post_edit.py"}[name]
        return subprocess.run([sys.executable, "-c", WITHOUT_TS_READER, str(HOOKS / script)], input=json.dumps(event), capture_output=True, text=True)

    def test_guard_still_blocks_a_secret_file(self):
        r = self.hook("PreToolUse", "Write", FX / "python" / ".env")
        self.assertEqual(2, r.returncode, r.stderr)
        self.assertIn("[A10]", r.stderr)

    def test_python_file_is_still_checked(self):
        r = self.hook("PostToolUse", "Edit", FX / "python/src/ordering/application/place_order.py")
        self.assertEqual(2, r.returncode, r.stderr)
        self.assertIn("[A04]", r.stderr)

    def test_typescript_file_is_reported_unchecked(self):
        r = self.hook("PostToolUse", "Edit", FX / "typescript/src/ordering/domain/order.ts")
        self.assertNotIn("Traceback", r.stderr)
        self.assertIn("검사하지 못했다", r.stderr)
        self.assertIn("ts_reader.js", r.stderr)


if __name__ == "__main__":
    unittest.main()
