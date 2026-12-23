"""실행과 리뷰의 기록, 기록이 있어야 합치는 명령, 그 명령을 거치지 않으면 묻는 훅을 진짜 git 레포에서 돌려 본다. gh 는 가짜다."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/evidence.sh"
BCODE = SCRIPT.parents[1] / "bin/bcode"
GH = """#!/bin/sh
echo "$*" >> "$GH_LOG"
[ "$2" = merge ] && exit 0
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

    def gate(self, event, **env):
        return subprocess.run([str(BCODE), "hook", "merge-gate"], cwd=self.dir, env=self.env | env, input=event, capture_output=True, text=True)

    def asked(self, command, cwd=None, **env):
        event = json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": str(cwd or self.repo)}, ensure_ascii=False)
        r = self.gate(event, **env)
        self.assertEqual((0, ""), (r.returncode, r.stderr))
        if not r.stdout:
            return None
        answer = json.loads(r.stdout)["hookSpecificOutput"]
        self.assertEqual("ask", answer["permissionDecision"])
        return answer["permissionDecisionReason"]

    def merged(self, *args, head):
        """합쳤으면 gh 에 넘긴 인자, 합치지 않았으면 None."""
        log = self.dir / "gh.log"
        log.write_text("")
        r = self.sh("merge", *args, GH_HEAD=head)
        calls = log.read_text().splitlines()
        done = [c for c in calls if c.startswith("pr merge")]
        self.assertEqual(bool(done), r.returncode == 0, r.stderr)
        self.said = r.stderr + calls[0]
        return done[0] if done else None

    def test_a_pr_is_merged_only_with_both_records_for_exactly_this_code(self):
        head = self.git("rev-parse", "HEAD")
        self.assertIsNone(self.merged("7", "--merge", head=head))
        self.assertIn("실행해서 확인한 기록, 통과한 독립 리뷰", self.said)
        self.ok("run", "echo", "됐다")
        self.assertIsNone(self.merged("7", "--merge", head=head))
        self.assertNotIn("실행해서", self.said)
        self.ok("reviewed", "Claude Fable", self.review())
        self.assertEqual(f"pr merge 7 --merge --match-head-commit {head}", self.merged("7", "--merge", head=head))
        self.assertIsNone(self.merged("7", "--merge", head=self.commit("둘")), "코드가 바뀌면 옛 기록은 쓰지 않는다")
        self.assertIsNone(self.merged("7", head="1" * 40), "받지 않은 커밋")
        self.assertIsNone(self.merged("7", head=""))

    def test_records_survive_when_only_the_commit_changes(self):
        self.ok("saw", "화면을 열었다", "목록이 나온다")
        self.ok("reviewed", "Codex", self.review('{"merge_ready": true, "findings": []}'))
        self.git("commit", "-q", "--amend", "-m", "다른 글")
        self.assertIsNotNone(self.merged(head=self.git("rev-parse", "HEAD")))

    def test_the_right_pr_is_looked_up(self):
        for args, looked in (
            (["--squash", "--body", "고친 것 7 가지", "9"], "pr view 9 --json"),
            (["-t", "제목 둘", "-R", "o/r", "feature/쿠폰"], "pr view feature/쿠폰 -R o/r --json"),
            (["--squash", "--repo=o/r"], "pr view -R o/r --json"),
        ):
            with self.subTest(args=args):
                self.merged(*args, head=self.git("rev-parse", "HEAD"))
                self.assertIn(looked, self.said)

    def test_a_merge_around_the_records_is_asked(self):
        other = self.dir / "다른 곳"
        other.mkdir()
        for command in (
            "gh pr merge",
            "gh  pr  merge 7 --squash",
            "gh\tpr\tmerge 7",
            "gh pr \\\n  merge 7",
            "gh 'pr' merge 7",
            "gh -R o/r pr merge 7",
            "gh pr -R o/r merge 7",
            "git fetch && gh pr merge 7",
            "set -e\ngh pr merge 7",
            "bash -c 'gh pr merge 7'",
            "GH_PAGER= gh pr merge 7",
            "if true; then gh pr merge 7; fi",
            "/opt/homebrew/bin/gh pr merge 7",
            "time gh pr merge 7",
            "timeout 120 gh pr merge 7",
            "! gh pr merge 7",
            "sudo env A=1 gh pr merge 7",
            "\\gh pr merge 7",
            'eval "gh pr merge 7"',
            "$(which gh) pr merge 7",
            'echo "$(gh pr merge 7)"',
            "bash <<'EOF'\ngh pr merge 7\nEOF",
            "cat <<'EOF'\n글\nEOF\ngh pr merge 7",
            "gh pr merge 7 --body \"$(cat <<'EOF'\n그대로 합친다\nEOF\n)\"",
            "cat <<EOF | sh\ngh pr merge 1\nEOF",
            "sh -s -- a <<EOF\ngh pr merge 1\nEOF",
            "python3 -c \"import os; os.system('gh pr merge 1')\"",
            "echo 'gh pr merge 1' | sh",
            "sh <<< 'gh pr merge 1'",
            "bash <(echo 'gh pr merge 1')",
            "watch -n 5 'gh pr merge 1'",
            "alias m='gh pr merge'; m 1",
            "gh pr merge>out.txt",
            "gh pr m'erge' 1",
            "gh api -X PUT repos/o/r/pulls/$N/merge",
            "gh api graphql -f query='mutation { mergePullRequest(input: {}) { clientMutationId } }'",
        ):
            with self.subTest(command=command):
                self.assertIsNotNone(self.asked(command))
        for command in (f"cd '{self.repo}' && gh pr merge 7", "cd $REPO && gh pr merge 7", f"pushd \"{self.repo}\"; gh pr merge 7", "gh pr merge 7 -R o/r",
                        "GH_REPO=o/r gh pr merge 7", "gh pr merge https://github.com/o/r/pull/7", f"cd {str(self.repo).replace(' ', chr(92) + ' ')} && gh pr merge 7"):
            with self.subTest(command=command):
                self.assertIsNotNone(self.asked(command, cwd=other), "어느 레포인지 모르면 묻는다")

    def test_other_commands_and_other_repos_are_left_alone(self):
        for command in (
            "git merge main",
            "gh pr view 7 --json mergeCommit",
            "gh pr list; git merge x",
            "ls",
            'grep -rn "gh pr merge" Docs',
            'git commit -m "gh pr merge 앞에서 묻는다"',
            'gh pr create --title "pr merge gate" --body x',
            "sh /x/scripts/evidence.sh merge 7 --merge",
            'echo "a; gh pr merge 7"',
            "sh scripts/evidence.sh saw 'gh pr merge 를 막았다' '물었다'",
            "python3 - <<'EOF'\nprint('gh pr merge 를 적은 글')\nEOF",
            "bash tests/run.sh; git commit -m 'gh pr merge 를 막는다'",
            "echo '<<a ' " + "<<a " * 5000,
            "git commit -m \"$(cat <<'EOF'\n제목\n\ngh pr merge 를 바로 쓰면 묻는다\nEOF\n)\"",
            "cat > Docs/merge.md <<'EOF'\n```bash\ngh pr merge 7 --merge\n```\nEOF",
        ):
            with self.subTest(command=command):
                self.assertIsNone(self.asked(command))
        (self.repo / "archcheck.toml").unlink()
        for command, cwd in (
            ("gh pr merge 7", self.repo),
            (f"cd '{self.repo}' && gh pr merge 7", self.repo),
            (f"cd '{self.repo.name}' && gh pr merge 7", self.repo.parent),
            ("gh pr merge 7 --body 'cd 를 고쳤다. -R 도'", self.repo),
        ):
            with self.subTest(command=command):
                self.assertIsNone(self.asked(command, cwd=cwd), "bcode 를 쓰지 않는 레포")
        for command in ("cd ~nouser_zz && gh pr merge 1", "gh api graphql -f query='mutation { mergePullRequest }'", "env -C $BCODE gh pr merge 1"):
            with self.subTest(command=command):
                self.assertIsNotNone(self.asked(command), "어느 레포인지 모르면 묻는다")
        for event in ("gh", '{"tool_input": "gh"}', '{"tool_input": {"command": ["gh"]}}'):
            self.assertIn('"ask"', self.gate(event).stdout, "읽지 못하면 묻는다")
        self.assertEqual(1, self.sh("merge", "7", "-R", "o/r").returncode, "기록을 볼 수 없는 다른 레포")
        self.assertEqual("pr merge 7", self.merged("7", head=""))
        self.assertFalse((self.dir / "gh.log").read_text().startswith("pr view"))

    def test_only_a_clear_pass_is_recorded(self):
        for report in (
            "머지해도 된다고 보기 어렵다\n고치고 머지\n",
            "결함이 둘 있다\n\n머지해도 된다고 보기 어렵다\n",
            '결론: "머지해도 된다" 가 아니라 "고치고 머지" 다.\n',
            '"merge_ready": true 를 찾는다\n\n고치고 머지\n',
            '{"merge_ready": false, "why": "\\"merge_ready\\": true"}',
            '{ "merge_ready": true 를 찾는다\n\n고치고 머지\n',
            "",
        ):
            with self.subTest(report=report):
                self.assertEqual(1, self.sh("reviewed", "x", self.review(report)).returncode)
        for report in ("**머지해도 된다**\n\n", "머지해도 된다."):
            self.ok("reviewed", "x", self.review(report))

    def test_a_failure_or_a_dirty_folder_is_not_recorded(self):
        self.assertEqual(3, self.sh("run", "sh", "-c", "exit 3").returncode)
        r = self.sh("run", "sh", "-c", "echo x >> a.txt")
        self.assertEqual(1, r.returncode)
        self.assertIn("커밋된 파일을 바꿔", r.stderr)
        self.git("checkout", "-q", "a.txt")
        (self.repo / "a.txt").write_text("커밋하지 않음")
        self.assertEqual(1, self.sh("run", "true").returncode)
        for args in ([], ["A=1"], ["-u", "A"]):
            r = self.sh("run", *args)
            self.assertEqual((1, ""), (r.returncode, r.stdout), "환경 변수를 내보내지 않는다")
        self.assertEqual(1, self.sh("saw", "a", "b").returncode)
        self.assertIn("git 레포가 아니", self.sh("run", "true", cwd=self.dir).stderr)
        shown = self.sh("show").stdout
        self.assertEqual(2, shown.count("- 없음"), shown)

    def test_what_was_run_and_seen_is_shown(self):
        self.ok("run", "echo", "263 passed")
        self.assertEqual("쿠폰\n", self.ok("run", "WORD=쿠폰", "sh", "-c", 'echo "$WORD"').stdout)
        self.ok("saw", "주문 화면을 열었다", "합계가 3,000원이다")
        self.ok("reviewed", "Claude Fable", self.review())
        shown = self.sh("show").stdout
        for text in ("echo 263 passed", "합계가 3,000원이다", "Claude Fable"):
            self.assertIn(text, shown)


if __name__ == "__main__":
    unittest.main()
