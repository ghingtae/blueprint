"""parity/diff_cli.py 가 차이를 숨기지 않는지 본다. 두 판을 실제로 돌리지 않고 비교기의 판정만 확인한다."""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "parity"))
import diff_cli  # noqa: E402

DIFF = """
[[diff]]
scenario = "hook:guard:x"
side = "rust-only"
rule = "A10"
file = ".env"
detail = "셸 명령이 보호된 파일을 다룬다"
line = 0
class = "shell-comment"
approved = {approved}
{note}
"""


def expected(approved: str, note: str = "", head: str = "") -> Path:
    path = Path(tempfile.mkdtemp()) / "expected_diffs.toml"
    path.write_text(head + DIFF.format(approved=approved, note=note), encoding="utf-8")
    return path


def owners(text: str | None = "/parity/expected_diffs.toml @kyeongtae-kim @ghingtae\n") -> set[str]:
    return diff_cli.approvers(text)


class Approval(unittest.TestCase):
    """4차 리뷰 13번. approved 키가 있기만 하면 승인된 차이로 쳤다."""

    def refused(self, approved: str, owned: str | None = None, **more: str) -> None:
        with self.assertRaises(SystemExit, msg=f"{approved} {owned}") as stopped:
            diff_cli.load_expected(expected(approved, **more), owners() if owned is None else owners(owned))
        self.assertEqual(2, stopped.exception.code, approved)

    def test_an_entry_waiting_for_approval_is_not_approved(self):
        diffs, _ = diff_cli.load_expected(expected("false", note='note = "B 단계가 기본값으로 정했다. 사용자 승인을 기다린다"'), owners())
        self.assertEqual([False], [diff_cli.is_approved(d) for d in diffs])
        self.assertEqual(diffs, diff_cli.unapproved(diffs))

    def test_an_approval_names_the_day_and_an_owner_of_the_file(self):
        for approved in ('{ on = 2026-12-22, by = "kyeongtae-kim" }', '{ by = "ghingtae", on = 2026-12-22 }'):
            diffs, _ = diff_cli.load_expected(expected(approved, note='note = "회의에서 정했다"'), owners())
            self.assertEqual([True], [diff_cli.is_approved(d) for d in diffs], approved)
            self.assertEqual([], diff_cli.unapproved(diffs))

    def test_text_is_never_an_approval(self):
        """7차 리뷰 17번. 글에서 승인 여부를 읽으면 미룬 기록이 승인으로 읽힌다. 4차, 5차, 6차 리뷰가 낸 글도 함께 둔다."""
        for text in ("2026-12-21 pending!", "2026-12-21 pending(review)", "2026-12-21 김경태 (미승인)", "2026-12-22 kyeongtae-kim", "2026-12-21 미승인", "2026-12-21 (미승인)", "미승인. 기다린다", "yes", "승인", "", "2026-12-22"):
            self.refused(f'"{text}"')

    def test_an_approval_that_is_not_a_day_and_an_owner_is_refused(self):
        for approved in (
            "true",
            "0",
            '{ on = 2026-12-22 }',
            '{ by = "kyeongtae-kim" }',
            '{ on = "2026-12-22", by = "kyeongtae-kim" }',
            '{ on = 2026-12-22T10:00:00, by = "kyeongtae-kim" }',
            '{ on = 2026-12-22, by = "someone-else" }',
            '{ on = 2026-12-22, by = "@kyeongtae-kim" }',
            '{ on = 2026-12-22, by = "pending" }',
            '{ on = 2026-12-22, by = "" }',
            '{ on = 2026-12-22, by = ["kyeongtae-kim"] }',
            '{ on = 2026-12-22, by = "kyeongtae-kim", pending = true }',
        ):
            self.refused(approved)

    def test_who_may_approve_is_not_written_in_the_file_of_exceptions(self):
        """8차 리뷰 9번. 예외 파일의 approvers 목록에 올린 말이 이름인지 글의 뜻으로 가렸고, `미승인.` `pending.` `²` 가 이름으로 통했다.
        승인할 수 있는 사람은 CODEOWNERS 에서 이 파일의 주인으로 적힌 GitHub 계정이다. 예외 파일에 적은 목록은 읽지 않는다."""
        for name in ("미승인.", "pending.", "²", "pending", "미승인", "TBD", "김경태"):
            approved = f'{{ on = 2026-12-21, by = "{name}" }}'
            self.refused(approved, head=f'approvers = ["{name}"]\n')
            self.refused(approved, owned=f"/parity/expected_diffs.toml @{name}.\n")
            self.refused(approved, owned=f"/parity/expected_diffs.toml {name}\n")

    def test_an_owner_is_a_github_account_on_the_last_line_that_matches_this_file(self):
        """9차 리뷰 3번. 경로를 그대로 적은 줄만 보면 뒤의 줄이 소유권을 풀거나 바꿔도 앞 줄의 계정이 남는다. GitHub 은 마지막으로 일치한 줄만 쓴다."""
        approved = '{ on = 2026-12-22, by = "kyeongtae-kim" }'
        mine = "/parity/expected_diffs.toml @kyeongtae-kim\n"
        for not_an_owner in (
            "",
            "/parity/expected_diffs.toml\n",
            "/parity/expected_diffs.toml kyeongtae-kim\n",
            "/parity/expected_diffs.toml @team/kyeongtae-kim kyeongtae-kim@example.com\n",
            "/parity/expected_diffs.toml @-kyeongtae-kim @kyeongtae-kim- @kyeongtae--kim\n",
            "# /parity/expected_diffs.toml @kyeongtae-kim\n",
            "/parity/expected_diffs.toml # @kyeongtae-kim\n",
            mine + "/parity/expected_diffs.toml @ghingtae\n",
            mine + "/parity/\n",
            mine + "/parity/* @bob\n",
            mine + "*\n",
            mine + "*.toml @bob\n",
            mine + "expected_diffs.toml @bob\n",
            mine + "**/expected_diffs.toml @bob\n",
            mine + "/parity/** @bob\n",
            mine + "/parity @bob\n",
            mine + "/par*/expected_diffs.to?l @bob\n",
            "/expected_diffs.toml @kyeongtae-kim\n",
            "/parity/expected_diffs.toml/ @kyeongtae-kim\n",
            "/parity/expected_diffs @kyeongtae-kim\n",
            "/parity/*/expected_diffs.toml @kyeongtae-kim\n",
            "parity/*.md @kyeongtae-kim\n",
            "docs/ @kyeongtae-kim\n",
            "diffs.toml @kyeongtae-kim\n",
            # GitHub 이 받지 않거나 이 검사가 뜻을 정하지 못하는 줄은 소유권을 푼 줄로 본다.
            mine + "/parity/[e]xpected_diffs.toml @bob\n",
            mine + "!/parity/other @bob\n",
            mine + "/parity/expected\\_diffs.toml @bob\n",
            mine + "/parity/***/x @bob\n",
        ):
            self.refused(approved, owned=not_an_owner)
        for an_owner in (
            mine,
            "* @kyeongtae-kim\n",
            "/parity/ @kyeongtae-kim\n",
            "parity/ @kyeongtae-kim\n",
            "/parity/* @kyeongtae-kim\n",
            "*.toml @kyeongtae-kim\n",
            "**/*.toml @kyeongtae-kim\n",
            "/** @kyeongtae-kim\n",
            "/parity/**/expected_diffs.toml @kyeongtae-kim\n",
            "expected_diffs.toml @kyeongtae-kim\n",
            "/parity @bob @kyeongtae-kim # 주석\n",
            "/parity/expected_diffs.toml @bob\n" + mine,
            mine + "/parity/[e]xpected_diffs.toml @bob\n" + mine,
            mine + "/parity/other.toml\n/docs/ @bob\n*.md @bob\n",
        ):
            diffs, _ = diff_cli.load_expected(expected(approved), owners(an_owner))
            self.assertEqual([], diff_cli.unapproved(diffs), an_owner)
        with self.assertRaises(SystemExit):
            diff_cli.load_expected(expected(approved), owners(None))
        diffs, _ = diff_cli.load_expected(expected("false"), owners(None))
        self.assertEqual(diffs, diff_cli.unapproved(diffs), "주인이 없어도 미승인 예외는 읽는다")

    def test_the_owners_are_read_from_the_base_branch_not_from_the_change(self):
        """9차 리뷰 2번. 승인자 목록을 작업 폴더에서 읽으면 한 PR 이 CODEOWNERS 에 자기를 올리고 예외를 스스로 승인할 수 있다."""
        repo = Path(tempfile.mkdtemp())

        def git(*args: str) -> None:
            subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.com", *args], check=True, capture_output=True)

        git("init", "-q", "-b", "main")
        git("commit", "-q", "--allow-empty", "-m", "base")
        self.assertIsNone(diff_cli.codeowners_at("main", repo), "기준 브랜치에 CODEOWNERS 가 없으면 승인할 수 있는 사람이 없다")
        (repo / ".github").mkdir()
        (repo / ".github/CODEOWNERS").write_text("/parity/expected_diffs.toml @ghingtae\n", encoding="utf-8")
        git("add", ".")
        git("commit", "-q", "-m", "owner")
        git("checkout", "-q", "-b", "pr")
        (repo / ".github/CODEOWNERS").write_text("/parity/expected_diffs.toml @mallory\n", encoding="utf-8")
        git("commit", "-q", "-am", "self")
        self.assertEqual({"ghingtae"}, diff_cli.approvers(diff_cli.codeowners_at("main", repo)))
        self.assertEqual(set(), diff_cli.approvers(diff_cli.codeowners_at("main~1", repo)))
        for unreadable in ("origin/main", "no-such-ref", "main:README.md", "--help", ""):
            with self.assertRaises(SystemExit, msg=unreadable) as stopped:
                diff_cli.codeowners_at(unreadable, repo)
            self.assertEqual(2, stopped.exception.code)
        with self.assertRaises(SystemExit):
            diff_cli.codeowners_at("main", Path(tempfile.mkdtemp()))

    def test_the_note_is_text(self):
        self.refused("false", note="note = true")

    def test_a_scenario_that_used_an_unapproved_exception_is_counted_apart(self):
        diffs, _ = diff_cli.load_expected(expected("false"), owners())
        record = diff_cli.Record("A10", ".env", 0, "셸 명령이 보호된 파일을 다룬다")
        scenario = diff_cli.Scenario("hook:guard:x", False, None)
        scenario.results = {"python": diff_cli.Result(0, "", [], {}), "rust": diff_cli.Result(0, "", [record], {record: {"w"}})}
        used: set[int] = set()
        problems, _ = diff_cli.compare(scenario, diffs, [], used)
        self.assertEqual([], problems)
        self.assertEqual("미승인", diff_cli.standing(diffs, [], used, set()))
        approved, _ = diff_cli.load_expected(expected('{ on = 2026-12-22, by = "kyeongtae-kim" }'), owners())
        used = set()
        diff_cli.compare(scenario, approved, [], used)
        self.assertEqual("승인", diff_cli.standing(approved, [], used, set()))


class Records(unittest.TestCase):
    def test_a_line_about_files_that_were_not_checked_is_compared_whole(self):
        """4차 리뷰 14번. 어느 파일을 왜 검사하지 못했는지, 사용자에게 알리라는 말이 있는지가 비교에서 빠졌다."""
        one, _ = diff_cli.records_of("bcode: 일부 파일을 검사하지 못했다. a.py 에 접근할 권한이 없다. 이 사실을 사용자에게 알린다.\n")
        other, _ = diff_cli.records_of("bcode: 일부 파일을 검사하지 못했다. b.py 를 읽지 못했다\n")
        self.assertNotEqual(one, other)

    def test_the_tail_written_by_another_tool_is_still_cut(self):
        one, _ = diff_cli.records_of("new_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: [Errno 20] Not a directory\n")
        other, _ = diff_cli.records_of("new_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: x 는 폴더가 아니다\n")
        self.assertEqual(one, other)


class NewService(unittest.TestCase):
    def run_steps(self, codes: dict[str, list[int]]) -> list[str]:
        """판마다 단계별 종료 코드만 다르게 해서 돌린다."""
        left = {side: list(values) for side, values in codes.items()}

        def execute(cmd, cwd, stdin=None):
            side = "python" if cmd[0] == sys.executable else "rust"
            return left[side].pop(0), "", ""

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(diff_cli, "execute", execute):
            scenario = diff_cli.new_service_scenario(diff_cli.Sides(Path("bcode")), Path(tmp), "rerun", [["a"], ["b"]])
            scenario.results = {side: scenario.run(side) for side in ("python", "rust")}
        return diff_cli.compare(scenario, [], [], set())[0]

    def test_an_exit_code_before_the_last_step_is_compared(self):
        """4차 리뷰 15번. 마지막 실행의 종료 코드만 남아 첫 실행의 실패가 가려졌다."""
        self.assertEqual([], self.run_steps({"python": [0, 0], "rust": [0, 0]}))
        self.assertNotEqual([], self.run_steps({"python": [0, 0], "rust": [1, 0]}))

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "권한으로 폴더를 잠글 수 없다")
    def test_a_folder_that_cannot_be_listed_stops_the_comparison(self):
        """4차 리뷰 16번. 만든 결과를 훑다 읽지 못한 폴더가 조용히 빠졌다."""
        with tempfile.TemporaryDirectory() as tmp:
            locked = Path(tmp) / "src"
            locked.mkdir()
            (locked / "a.txt").write_text("x")
            locked.chmod(0)
            try:
                with self.assertRaises(SystemExit) as stopped:
                    diff_cli.tree_records(Path(tmp))
            finally:
                locked.chmod(0o755)
            self.assertEqual(2, stopped.exception.code)

    def test_folders_and_links_are_part_of_the_result(self):
        with tempfile.TemporaryDirectory() as tmp:
            top = Path(tmp)
            (top / "empty").mkdir()
            (top / "a.txt").write_text("x")
            if os.name != "nt":
                (top / "link").symlink_to("a.txt")
            found = {(r.file, r.detail.split(":")[0]) for r in diff_cli.tree_records(top)}
            self.assertLessEqual({("empty", "dir"), ("a.txt", "file")}, found)
            if os.name != "nt":
                self.assertIn(("link", "link"), found)


if __name__ == "__main__":
    unittest.main()
