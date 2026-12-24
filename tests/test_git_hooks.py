"""커밋·푸시 전 검사를 실제 git 으로 확인한다."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
SCRIPT = HARNESS / "scripts" / "git_hooks.sh"


class GitHooks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        # 사용자의 git 설정과, 이 시험을 부른 훅의 GIT_DIR 이 섞이지 않게 한다.
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") and k != "CLAUDE_CONFIG_DIR"}
        self.env |= {"HOME": str(self.home), "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "BCODE_HOME": str(HARNESS)}
        self.env |= {f"GIT_{who}_{what}": "t@example.com" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}
        self.repo = self.home / "내 레포"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "main")
        (self.repo / "archcheck.toml").write_text('contexts = ["ordering"]\n[[root]]\npath = "src"\nlang = "typescript"\n')
        (self.repo / "src").mkdir()
        (self.repo / "src/.gitkeep").write_text("")

    def run_in(self, *args, cwd=None, **env):
        return subprocess.run(args, cwd=cwd or self.repo, env=self.env | env, capture_output=True, text=True)

    def git(self, *args, **kw):
        return self.run_in("git", *args, **kw)

    def script(self, *args, **kw):
        return self.run_in("sh", str(SCRIPT), *args, **kw)

    def install(self, *args):
        r = self.script("install", str(self.repo), *args)
        self.assertEqual(0, r.returncode, r.stderr)
        return r

    def package(self, folder, **scripts):
        (folder / "package.json").write_text(json.dumps({"scripts": scripts}))

    def commit(self, name="a.txt", text="x"):
        (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
        (self.repo / name).write_text(text)
        self.git("add", "-A")
        return self.git("commit", "-q", "-m", name)

    def test_commit_runs_lint_and_tests_and_push_also_builds(self):
        self.install("--lint", "echo L >> ../log", "--test", "echo T >> ../log", "--build", "echo B >> ../log")
        log = self.home / "log"
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("L\nT\n", log.read_text())
        log.unlink()
        self.git("init", "-q", "--bare", str(self.home / "remote.git"))
        r = self.git("push", "-q", str(self.home / "remote.git"), "main")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("L\nT\nB\n", log.read_text())
        log.unlink()
        r = self.git("push", "-q", str(self.home / "remote.git"), "main:other")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertFalse(log.exists(), "원격에 이미 있는 커밋은 다시 검사하지 않는다")
        r = self.git("push", "-q", str(self.home / "remote.git"), ":other")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertFalse(log.exists(), "지우기만 하는 푸시는 검사하지 않는다")

    def push(self, ref="main", remote=None):
        return self.git("push", "-q", remote or "origin", ref)

    def with_remote(self):
        self.install("--lint", "true", "--test", "true", "--build", "echo B >> ../log")
        self.commit()
        self.git("init", "-q", "--bare", str(self.home / "remote.git"))
        self.git("remote", "add", "origin", str(self.home / "remote.git"))
        r = self.push()
        self.assertEqual(0, r.returncode, r.stderr)

    def test_a_push_stops_when_the_folder_is_not_what_is_pushed(self):
        """검사하는 것은 폴더다. 폴더에만 있는 파일로 통과하면 깨진 커밋이 올라간다."""
        self.with_remote()
        self.commit("b.txt")
        for name, text in (("새 파일.txt", "x"), ("a.txt", "고침")):
            before = (self.repo / name).read_text() if (self.repo / name).exists() else None
            (self.repo / name).write_text(text)
            r = self.push()
            self.assertNotEqual(0, r.returncode, name)
            self.assertIn(name, r.stderr)
            (self.repo / name).unlink() if before is None else (self.repo / name).write_text(before)
        (self.repo / "src/.DS_Store").write_text("")
        self.assertEqual(0, self.push().returncode, "Finder 가 만드는 파일은 코드가 아니다")

    def test_a_push_of_another_commit_than_the_one_checked_out_stops(self):
        self.with_remote()
        self.git("switch", "-q", "-c", "other")
        self.commit("b.txt")
        self.git("switch", "-q", "main")
        r = self.push("other")
        self.assertNotEqual(0, r.returncode)
        self.assertIn("꺼내", r.stderr)

    def test_a_push_without_new_commits_is_not_checked(self):
        """배포할 때 이미 올린 커밋에 태그를 붙이거나 stable 을 옮긴다. 다른 일을 하던 폴더에서도 할 수 있어야 한다."""
        self.with_remote()
        self.git("tag", "v1.0.0")
        self.commit("b.txt")
        (self.repo / "c.txt").write_text("하던 일")
        (self.home / "log").unlink()
        for ref in ("refs/tags/v1.0.0", "v1.0.0^{}:refs/heads/stable"):
            r = self.push(ref)
            self.assertEqual(0, r.returncode, r.stderr)
        # 배포 도구가 태그로만 올린 커밋으로 stable 을 옮긴다. 주소로 올려도 같다.
        remote = str(self.home / "remote.git")
        made = self.git("commit-tree", "v1.0.0^{tree}", "-p", "v1.0.0", "-m", "배포", cwd=remote).stdout.strip()
        self.git("tag", "v2.0.0", made, cwd=remote)
        self.git("fetch", "-q", "--tags")
        for to in ("origin", remote):
            r = self.push("v2.0.0^{}:refs/heads/stable" if to == "origin" else "v2.0.0^{}:refs/heads/again", to)
            self.assertEqual(0, r.returncode, r.stderr)
        self.assertFalse((self.home / "log").exists())
        # PR 의 커밋은 브랜치에 들어온 것이 아니다. 훅 없이 올라왔을 수 있다.
        pull = self.git("commit-tree", "v1.0.0^{tree}", "-p", "v1.0.0", "-m", "PR", cwd=remote).stdout.strip()
        self.git("update-ref", "refs/pull/1/head", pull, cwd=remote)
        self.git("fetch", "-q", "origin", "refs/pull/1/head")
        self.assertNotEqual(0, self.push("FETCH_HEAD:refs/heads/from-pr").returncode)

    def test_a_failure_in_any_line_stops_the_commit_and_says_which_step(self):
        self.install("--lint", "true", "--test", "false", "--test", "true", "--build", "true")
        r = self.commit()
        self.assertNotEqual(0, r.returncode)
        self.assertIn("'테스트' 에서 멈췄다", r.stderr)
        self.assertNotEqual(0, self.git("rev-parse", "-q", "--verify", "HEAD").returncode)

    def test_a_structure_violation_stops_the_commit(self):
        self.install("--lint", "true", "--test", "true", "--build", "true")
        for layer, code in {"domain": 'import { b } from "../application/b";\nexport const a = b;\n', "application": "export const b = 1;\n"}.items():
            folder = self.repo / "src/ordering" / layer
            folder.mkdir(parents=True)
            (folder / ("a.ts" if layer == "domain" else "b.ts")).write_text(code)
        r = self.commit()
        self.assertNotEqual(0, r.returncode)
        self.assertIn("[A03]", r.stderr)
        self.assertIn("'구조 검사' 에서 멈췄다", r.stderr)

    def test_a_document_that_no_longer_matches_the_code_stops_the_commit(self):
        self.install("--lint", "true", "--test", 'test -z "${BCODE_INDEX:-}${GIT_INDEX_FILE:-}"', "--build", "true")
        r = self.run_in(str(HARNESS / "bin/bcode"), "docs", "write")
        self.assertEqual(0, r.returncode, r.stderr)
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        r = self.commit("src/ordering/domain/order.ts", "export const x = 1;\n")
        self.assertNotEqual(0, r.returncode)
        self.assertIn("structure.md 이 코드와 다르다", r.stderr)
        self.assertIn("domains/ordering.md", r.stderr)
        (self.repo / "Docs/domains").mkdir()
        (self.repo / "Docs/domains/ordering.md").write_text("# 주문\n")
        r = self.run_in(str(HARNESS / "bin/bcode"), "docs", "write")
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertNotEqual(0, self.git("commit", "-q", "-m", "문서를 넣지 않음").returncode)
        self.git("add", "Docs/domains")
        r = self.git("commit", "-q", "-a", "-m", "모두")
        self.assertEqual(0, r.returncode, r.stderr)

    def test_tests_that_use_git_do_not_touch_this_repo(self):
        self.install("--lint", "true", "--test", "git init -q ../inner && git -C ../inner commit -q --allow-empty -m inner", "--build", "true")
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("a.txt", self.git("log", "--format=%s").stdout.strip())

    def test_an_empty_new_repo_can_commit_and_starts_checking_when_code_appears(self):
        self.install()
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertIn("src 에 코드가 아직 없어", r.stderr)
        r = self.commit("src/ordering/domain/a.ts", "export const a = 1;\n")
        self.assertNotEqual(0, r.returncode, "코드가 있는데 돌릴 것을 못 찾으면 통과가 아니다")
        self.assertIn("package.json 을 찾지 못해", r.stderr)
        self.package(self.repo, lint="exit 3")
        self.assertNotEqual(0, self.commit("b.txt").returncode)
        self.package(self.repo, lint="true", test="true")
        self.assertEqual(0, self.commit("b.txt").returncode)

    def test_settings_alone_are_not_code_whatever_the_root_is_called(self):
        for root in (".", "소스"):
            with self.subTest(root=root):
                (self.repo / "archcheck.toml").write_text(f'contexts = ["ordering"]\n[[root]]\nlang = "typescript"\npath = "{root}"\n')
                (self.repo / root).mkdir(exist_ok=True)
                (self.repo / root / ".gitkeep").write_text("")
                shutil.rmtree(self.repo / ".githooks", ignore_errors=True)
                self.install()
                r = self.commit(f"{root}.txt" if root != "." else "a.txt")
                self.assertEqual(0, r.returncode, r.stderr)
                self.assertIn("코드가 아직 없어", r.stderr)
                r = self.commit(f"{root}/ordering/domain/a.ts", "export const a = 1;\n")
                self.assertNotEqual(0, r.returncode)
                self.assertIn("package.json 을 찾지 못해", r.stderr)
                self.git("rm", "-q", "-f", "--", f"{root}/ordering/domain/a.ts")

    def test_a_project_in_a_subfolder_is_found_and_run_once_there(self):
        (self.repo / "archcheck.toml").write_text(
            'contexts = ["ordering"]\n' + "".join(f'[[root]]\nlang = "typescript"\npath = "{p}"\n' for p in ("web/src", "web/lib/", "admin/src"))
        )
        for root in ("web/src", "web/lib", "admin/src"):
            (self.repo / root / "ordering/domain").mkdir(parents=True)
            (self.repo / root / "ordering/domain/a.ts").write_text("export const a = 1;\n")
        log = self.home / "log"
        for name in ("web", "admin"):
            self.package(self.repo / name, lint=f"echo {name} >> '{log}'", test="true")
        self.install()
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("web\nadmin\n", log.read_text())
        self.package(self.repo / "admin", lint="exit 3", test="true")
        self.assertNotEqual(0, self.commit("b.txt").returncode)

    def test_every_language_gets_commands_the_shell_can_read(self):
        langs = ["rust", "python", "typescript", "java", "kotlin", "swift"]
        roots = "".join(f'[[root]]\npath = "{lang}"\nlang = "{lang}"\n' for lang in langs)
        (self.repo / "archcheck.toml").write_text('contexts = ["ordering"]\n' + roots)
        self.install()
        commands = (self.repo / ".githooks/commands.sh").read_text()
        for word in ("cargo clippy", "ruff check", "npm test", "./gradlew check -x test", "./gradlew assemble", "swift build"):
            self.assertIn(word, commands)
        self.assertEqual(0, self.run_in("sh", "-n", ".githooks/commands.sh").returncode)

    def test_reinstall_keeps_the_commands_and_a_fresh_clone_only_needs_turning_on(self):
        self.install("--lint", "echo mine", "--test", "true", "--build", "true")
        self.assertEqual(1, self.script("install", str(self.repo), "--lint", "echo other").returncode, "옵션을 조용히 버리지 않는다")
        self.install()
        self.assertIn("echo mine", (self.repo / ".githooks/commands.sh").read_text())
        self.commit()
        clone = self.home / "clone"
        self.git("clone", "-q", str(self.repo), str(clone))
        self.assertIn(" on ", self.script("notice", CLAUDE_PROJECT_DIR=str(clone)).stdout)
        self.assertTrue(os.access(clone / ".githooks/pre-commit", os.X_OK))
        r = self.script("on", str(clone))
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual("", self.script("notice", CLAUDE_PROJECT_DIR=str(clone)).stdout)
        self.assertIn("mine", self.git("commit", "--allow-empty", "-m", "x", cwd=clone).stderr)

    def test_hooks_the_repo_made_itself_in_the_same_folder_are_kept(self):
        own = self.repo / ".githooks/pre-commit"
        own.parent.mkdir()
        own.write_text("#!/bin/sh\necho 내 훅\n")
        own.chmod(0o755)
        for turned_on in (False, True):
            with self.subTest(turned_on=turned_on):
                if turned_on:
                    self.git("config", "core.hooksPath", ".githooks")
                self.assertEqual("", self.script("notice", CLAUDE_PROJECT_DIR=str(self.repo)).stdout)
                self.assertEqual(1, self.script("install", str(self.repo)).returncode)
                self.assertIn("내 훅", own.read_text())
        replace = ("--replace", "--lint", "true", "--test", "true", "--build", "true")
        blocked = [own.with_name("pre-push"), own.with_name("pre-push.old")]
        for path in blocked:
            path.write_text("")
        self.assertEqual(1, self.script("install", str(self.repo), *replace).returncode)
        self.assertIn("내 훅", own.read_text(), "멈추면 아무것도 옮기지 않는다")
        for path in blocked:
            path.unlink()
        self.install(*replace)
        self.assertIn("내 훅", (self.repo / ".githooks/pre-commit.old").read_text())
        self.assertEqual(0, self.commit().returncode)

    def test_other_hook_tools_are_noticed_before_they_are_installed(self):
        for name, text in {"lefthook.toml": "", ".lefthook.yaml": "", ".overcommit.yml": "", "package.json": '{"simple-git-hooks": {}}'}.items():
            with self.subTest(name=name):
                (self.repo / name).write_text(text)
                r = self.script("install", str(self.repo))
                self.assertEqual(1, r.returncode)
                self.assertIn(name, r.stderr)
                (self.repo / name).unlink()

    def test_an_ignored_folder_is_told_and_nothing_is_left_behind(self):
        (self.repo / ".gitignore").write_text(".githooks\n")
        r = self.script("install", str(self.repo))
        self.assertEqual(1, r.returncode)
        self.assertIn(".gitignore", r.stderr)
        self.assertFalse((self.repo / ".githooks").exists())

    def test_a_merge_commit_is_checked_too(self):
        self.install("--lint", "test ! -e bad", "--test", "true", "--build", "true")
        self.commit("a.txt")
        self.git("switch", "-q", "-c", "other")
        self.commit("b.txt")
        self.git("switch", "-q", "main")
        self.commit("c.txt")
        (self.repo / "bad").write_text("")
        self.assertNotEqual(0, self.git("merge", "--no-edit", "other").returncode)

    def test_another_hook_tool_is_not_replaced_without_being_told(self):
        (self.repo / ".husky").mkdir()
        r = self.script("install", str(self.repo))
        self.assertEqual(1, r.returncode)
        self.assertIn(".husky", r.stderr)
        self.assertFalse((self.repo / ".githooks").exists())
        self.assertEqual("", self.script("notice", CLAUDE_PROJECT_DIR=str(self.repo)).stdout)
        self.install("--replace")
        shutil.rmtree(self.repo / ".husky")
        self.git("config", "--unset", "core.hooksPath")
        own = self.repo / ".git/hooks/pre-commit"
        own.parent.mkdir(exist_ok=True)
        own.write_text("#!/bin/sh\n")
        own.chmod(0o755)
        shutil.copy(own, own.with_name("commit-msg"))
        self.assertEqual(1, self.script("on", str(self.repo)).returncode)
        self.assertIn("commit-msg", self.install("--replace").stdout, "꺼지는 훅을 모두 알린다")

    def test_notice_speaks_only_in_a_service_without_hooks(self):
        self.assertIn("setup 스킬", self.script("notice", CLAUDE_PROJECT_DIR=str(self.repo)).stdout)
        (self.repo / "archcheck.toml").unlink()
        self.assertEqual("", self.script("notice", CLAUDE_PROJECT_DIR=str(self.repo)).stdout)
        self.assertEqual("", self.script("notice", CLAUDE_PROJECT_DIR=str(self.home)).stdout)

    def test_a_computer_without_the_plugin_says_the_structure_was_not_checked(self):
        self.install("--lint", "true", "--test", "true", "--build", "true")
        del self.env["BCODE_HOME"]
        r = self.commit()
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertIn("구조 검사를 하지 못했다", r.stderr)
        self.git("init", "-q", "--bare", str(self.home / "remote.git"))
        self.assertNotEqual(0, self.push(remote=str(self.home / "remote.git")).returncode, "대신 보는 곳이 없으면 올리지 않는다")
        ci = self.repo / ".github/workflows/arch.yml"
        ci.parent.mkdir(parents=True)
        ci.write_text("# uses: ghingtae/tool-rust-blueprint-bcode/.github/workflows/arch.yml@v0.2.9 는 지웠다\n")
        self.commit("a.txt", "주석")
        self.assertNotEqual(0, self.push(remote=str(self.home / "remote.git")).returncode)
        ci.write_text((HARNESS / "templates/arch.yml").read_text())
        self.commit("a.txt", "y")
        r = self.push(remote=str(self.home / "remote.git"))
        self.assertEqual(0, r.returncode, r.stderr)
        plugin = self.home / ".claude/plugins/cache/blueprint/bcode"
        for folder in (plugin / "0.2.9", plugin / "0.2.10", self.home / ".claude/plugins/cache/zfork/bcode/0.2.9"):
            (folder / "scripts").mkdir(parents=True)
            (folder / "scripts/git_hooks.sh").write_text(f"echo plugin {folder.name}\n")
        self.assertIn("plugin 0.2.10", self.commit("b.txt").stderr)


if __name__ == "__main__":
    unittest.main()
