"""실행과 리뷰의 기록, 기록 없이 합치려 할 때 묻는 훅을 진짜 git 레포에서 돌려 본다. gh 는 가짜다."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/evidence.sh"
GH = """#!/bin/sh
echo "$*" >> "$GH_LOG"
[ -n "$GH_HEAD" ] && echo "$GH_HEAD"
"""


class Evidence(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name).resolve()
        gh = self.dir / "bin/gh"
        gh.parent.mkdir()
        gh.write_text(GH)
        gh.chmod(0o755)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env |= {"PATH": f"{gh.parent}:{os.environ['PATH']}", "GIT_CONFIG_GLOBAL": os.devnull, "GH_LOG": str(self.dir / "gh.log"), "GH_HEAD": ""}
        for who in ("AUTHOR", "COMMITTER"):
            self.env |= {f"GIT_{who}_NAME": "t", f"GIT_{who}_EMAIL": "t@example.com"}
        self.repo = self.dir / "내 레포"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "main")
        (self.repo / "archcheck.toml").write_text("")
        self.commit("하나")

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.repo, env=self.env, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, text):
        (self.repo / "a.txt").write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", text)
        return self.git("rev-parse", "HEAD")

    def sh(self, *args, stdin="", cwd=None, **env):
        return subprocess.run(["sh", str(SCRIPT), *args], cwd=cwd or self.repo, env=self.env | env, input=stdin, capture_output=True, text=True)

    def ok(self, *args):
        r = self.sh(*args)
        self.assertEqual(0, r.returncode, r.stderr)
        return r

    def review(self, text="결함이 없다\n\n머지해도 된다\n"):
        report = self.dir / "report"
        report.write_text(text)
        return str(report)

    def asked(self, command, cwd=None, **env):
        event = json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": str(cwd or self.repo)}, ensure_ascii=False)
        r = self.sh("gate", stdin=event, cwd=self.dir, **env)
        self.assertEqual((0, ""), (r.returncode, r.stderr))
        if not r.stdout:
            return None
        answer = json.loads(r.stdout)["hookSpecificOutput"]
        self.assertEqual("ask", answer["permissionDecision"])
        return answer["permissionDecisionReason"]

    def test_merging_asks_until_both_records_exist_for_exactly_this_code(self):
        head = self.git("rev-parse", "HEAD")
        merge = f"gh pr merge 7 --merge --match-head-commit {head}"
        self.assertIn("실행해서 확인한 기록, 통과한 독립 리뷰", self.asked(merge))
        self.ok("run", "echo", "됐다")
        self.assertNotIn("실행해서", self.asked(merge))
        self.ok("reviewed", "Claude Fable", self.review())
        self.assertIsNone(self.asked(merge))
        self.assertIsNone(self.asked("gh pr merge 7 --merge", GH_HEAD=head))
        changed = self.commit("둘")
        self.assertIsNotNone(self.asked("gh pr merge 7 --merge", GH_HEAD=changed), "코드가 바뀌면 옛 기록은 쓰지 않는다")

    def test_records_survive_when_only_the_commit_changes(self):
        self.ok("saw", "화면을 열었다", "목록이 나온다")
        self.ok("reviewed", "Codex", self.review('{"merge_ready": true, "findings": []}'))
        self.git("commit", "-q", "--amend", "-m", "다른 글")
        self.assertIsNone(self.asked("gh pr merge 7", GH_HEAD=self.git("rev-parse", "HEAD")))

    def test_ways_to_write_the_same_merge(self):
        head = self.git("rev-parse", "HEAD")
        for command in (
            "gh pr merge",
            "gh  pr  merge 7 --squash",
            "gh -R o/r pr merge 7",
            "git fetch && gh pr merge --merge 7 -R o/r",
            "set -e\ngh pr merge https://github.com/o/r/pull/7 --merge",
            "gh api -X PUT repos/o/r/pulls/7/merge",
            'echo "합친다"; gh pr merge 7',
        ):
            with self.subTest(command=command):
                log = self.dir / "gh.log"
                log.unlink(missing_ok=True)
                self.assertIsNotNone(self.asked(command, GH_HEAD=head))
                called = log.read_text()
                self.assertEqual("7" in command, "7 " in called, called)
                self.assertEqual("-R" in command, "-R o/r" in called, called)
        log.write_text("")
        self.asked("gh pr merge --subject 제목 feature/쿠폰 --merge", GH_HEAD=head)
        self.assertIn("pr view feature/쿠폰 --json", log.read_text(), "브랜치 이름으로도 합친다")
        self.ok("saw", "a", "b")
        self.ok("reviewed", "Codex", self.review())
        two = f"gh pr merge 7 --match-head-commit {head} && gh pr merge 8 --match-head-commit {self.commit('둘')}"
        self.assertIsNotNone(self.asked(two), "하나라도 기록이 없으면 묻는다")

    def test_other_commands_and_other_repos_are_left_alone(self):
        for command in ("git merge main", "gh pr view 7 --json mergeCommit", "gh pr list; git merge x", "ls"):
            self.assertIsNone(self.asked(command))
        self.assertFalse((self.dir / "gh.log").exists())
        self.assertIsNone(self.asked("gh pr merge 7", cwd=self.dir), "bcode 를 쓰지 않는 폴더")
        plain = self.dir / "plain"
        self.repo.rename(plain)
        self.repo = plain
        self.assertIsNotNone(self.asked(f"cd {plain} && gh pr merge 7", cwd=self.dir), "명령이 들어간 폴더를 본다")

    def test_an_unknown_target_is_asked(self):
        self.assertIn("찾지 못해", self.asked("gh pr merge 7"))
        self.assertIn("찾지 못해", self.asked("gh pr merge 7", GH_HEAD="1" * 40))

    def test_a_failure_or_a_dirty_folder_is_not_recorded(self):
        self.assertEqual(3, self.sh("run", "sh", "-c", "exit 3").returncode)
        self.assertEqual(1, self.sh("reviewed", "Codex", self.review("머지해도 된다고 보기 어렵다\n고치고 머지\n")).returncode)
        self.assertEqual(1, self.sh("reviewed", "Codex", self.review('{"merge_ready": false}')).returncode)
        (self.repo / "a.txt").write_text("커밋하지 않음")
        self.assertEqual(1, self.sh("run", "true").returncode)
        self.assertEqual(1, self.sh("saw", "a", "b").returncode)
        shown = self.sh("show").stdout
        self.assertEqual(2, shown.count("- 없음"), shown)

    def test_what_was_run_and_seen_is_shown(self):
        self.ok("run", "echo", "263 passed")
        self.ok("saw", "주문 화면을 열었다", "합계가 3,000원이다")
        self.ok("reviewed", "Claude Fable", self.review())
        shown = self.sh("show").stdout
        for text in ("echo 263 passed", "합계가 3,000원이다", "Claude Fable"):
            self.assertIn(text, shown)


if __name__ == "__main__":
    unittest.main()
