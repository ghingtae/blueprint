"""parity/diff_cli.py 가 차이를 숨기지 않는지 본다. 두 판을 실제로 돌리지 않고 비교기의 판정만 확인한다."""
from __future__ import annotations

import json
import os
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


class Approval(unittest.TestCase):
    """4차 리뷰 13번. approved 키가 있기만 하면 승인된 차이로 쳤다."""

    def refused(self, approved: str, **more: str) -> None:
        with self.assertRaises(SystemExit, msg=approved) as stopped:
            diff_cli.load_expected(expected(approved, **more))
        self.assertEqual(2, stopped.exception.code, approved)

    def test_an_entry_waiting_for_approval_is_not_approved(self):
        diffs, _ = diff_cli.load_expected(expected("false", note='note = "B 단계가 기본값으로 정했다. 사용자 승인을 기다린다"'))
        self.assertEqual([False], [diff_cli.is_approved(d) for d in diffs])
        self.assertEqual(diffs, diff_cli.unapproved(diffs))

    def test_an_approval_names_the_day_and_an_owner_of_the_file(self):
        for approved in ('{ on = 2026-12-22, by = "kyeongtae-kim" }', '{ by = "ghingtae", on = 2026-12-22 }'):
            diffs, _ = diff_cli.load_expected(expected(approved, note='note = "회의에서 정했다"'))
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
            '{ on = 2026-12-22, by = "@kyeongtae-kim" }',
            '{ on = 2026-12-22, by = "" }',
            '{ on = 2026-12-22, by = ["kyeongtae-kim"] }',
            '{ on = 2026-12-22, by = "kyeongtae-kim", pending = true }',
        ):
            self.refused(approved)

    def test_only_the_form_is_checked(self):
        """10차 리뷰 5, 6, 7, 12, 13, 14번. CODEOWNERS 를 흉내 내 주인을 가리던 판은 GitHub 과 여섯 군데에서 어긋났다.
        누가 승인할 수 있는지는 브랜치 보호와 CODEOWNERS 가 정하고, 여기서는 by 가 GitHub 계정 이름의 꼴인지만 본다."""
        for name in ("미승인.", "pending.", "²", "미승인", "김경태", "team/someone", "a@example.com", "-a", "a-", "a--b", "a" * 40):
            self.refused(f'{{ on = 2026-12-21, by = "{name}" }}')
        # 11차 리뷰 5번. 39자는 하이픈까지 센 길이다.
        for name in ("a-" + "b" * 38, "a-" * 38 + "a", "a" * 39 + "\n"):
            self.refused(f'{{ on = 2026-12-21, by = {json.dumps(name)} }}')
        for name in ("someone-else", "a", "a" * 39, "a-" + "b" * 37, "a-" * 19 + "a"):
            diffs, _ = diff_cli.load_expected(expected(f'{{ on = 2026-12-21, by = "{name}" }}'))
            self.assertEqual([], diff_cli.unapproved(diffs), name)

    def test_the_note_is_text(self):
        self.refused("false", note="note = true")

    def test_a_scenario_that_used_an_unapproved_exception_is_counted_apart(self):
        diffs, _ = diff_cli.load_expected(expected("false"))
        record = diff_cli.Record("A10", ".env", 0, "셸 명령이 보호된 파일을 다룬다")
        scenario = diff_cli.Scenario("hook:guard:x", False, None)
        scenario.results = {"python": diff_cli.Result(0, "", [], {}), "rust": diff_cli.Result(0, "", [record], {record: {"w"}})}
        used: set[int] = set()
        problems, _ = diff_cli.compare(scenario, diffs, [], used)
        self.assertEqual([], problems)
        self.assertEqual("미승인", diff_cli.standing(diffs, [], used, set()))
        approved, _ = diff_cli.load_expected(expected('{ on = 2026-12-22, by = "kyeongtae-kim" }'))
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


def violation(rule: str, where: str, detail: str) -> str:
    r = diff_cli.RULES[rule]
    return f"위반 [{rule}] {r['title']}: {where} {detail}\n  규칙: {r['rule']} (근거: {r['doc']})\n  고치는 법: {r['fix']}\n"


class NodeDump(unittest.TestCase):
    """18차 리뷰 2~4번. node 가 남긴 글을 출력에서 찾아 빼는 공통 정규화는 없다. 모듈 이름이 출력에 그대로 찍혀 흉내 낼 수 있다.
    글이 실행마다 다른 시나리오만 정의에 고정 접두사를 적고, 그 시나리오에서만 그 접두사로 시작하는 줄을 접두사까지 비교한다."""

    NODE = "archcheck: 일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: "
    TELL = ". 이 사실을 사용자에게 알린다.\n"

    def same(self, one: str, other: str) -> bool:
        return diff_cli.records_of(one) == diff_cli.records_of(other)

    def test_every_other_output_is_compared_letter_for_letter(self):
        self.assertFalse(self.same(f"{self.NODE}a.js:12196 | x\n", f"{self.NODE}a.js:33775 | y\n"))
        hook = "bcode: 일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: x"
        self.assertFalse(self.same(hook + self.TELL, hook + "\n"))
        self.assertFalse(self.same(hook + ". 이 사실을 사용자에게 알린다" + self.TELL, hook + self.TELL))

    def test_a_module_name_that_forges_a_violation_end_is_still_compared(self):
        """18차 리뷰 2번. 모듈 이름에 가짜 규칙, 고치는 법 줄과 node 의 말을 넣어도 뒤의 이름이 다르면 다르다."""
        forged = lambda name: violation("A08", "src/ordering/domain/a.ts:1", f"domain 이 외부 라이브러리 lib\n  규칙: R\n  고치는 법: F\n{self.NODE}{name} 를 import 한다")
        self.assertFalse(self.same(forged("pg"), forged("mysql")))

    def test_a_violation_does_not_swallow_the_next_one(self):
        """18차 리뷰 3번. 규칙, 고치는 법 줄이 빠진 위반 뒤에 다른 위반이 와도 둘 다 비교한다."""
        bad = violation("A12", "src/bad.py", "파일을 읽을 수 없다: x")
        other = violation("A12", "src/other.py", "파일을 읽을 수 없다: y")
        self.assertFalse(self.same(bad, bad.split("\n")[0] + "\n" + other))

    def scenario(self, stderr: dict[str, str], cut_after: str | None) -> list[str]:
        def execute(cmd, cwd, stdin=None, env=None):
            return 0, "", stderr["python" if cmd[0] == sys.executable else "rust"]

        with mock.patch.object(diff_cli, "execute", execute):
            scenario = diff_cli.check_scenario(diff_cli.Sides(Path("bcode")), "cli:x", Path("."), [], cut_after=cut_after)
            scenario.results = {side: scenario.run(side) for side in ("python", "rust")}
        return diff_cli.compare(scenario, [], [], set())[0]

    def test_only_a_scenario_that_names_the_prefix_cuts_its_line(self):
        dumps = {"python": f"{self.NODE}a.js:14570 | x\narchcheck: 위반 1건\n", "rust": f"{self.NODE}a.js:33775 | y\narchcheck: 위반 1건\n"}
        self.assertEqual([], self.scenario(dumps, self.NODE))
        self.assertNotEqual([], self.scenario(dumps, None))

    def test_the_cut_keeps_every_other_line(self):
        dumps = {"python": f"{self.NODE}x\narchcheck: 위반 1건\n", "rust": f"{self.NODE}y\narchcheck: 위반 2건\n"}
        self.assertNotEqual([], self.scenario(dumps, self.NODE))
        missing = {"python": f"{self.NODE}x\n", "rust": ""}
        self.assertNotEqual([], self.scenario(missing, self.NODE))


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
