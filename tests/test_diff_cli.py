"""parity/diff_cli.py 가 차이를 숨기지 않는지 본다. 두 판을 실제로 돌리지 않고 비교기의 판정만 확인한다."""
from __future__ import annotations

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
"""


def expected(approved: str) -> Path:
    path = Path(tempfile.mkdtemp()) / "expected_diffs.toml"
    path.write_text(DIFF.format(approved=approved), encoding="utf-8")
    return path


class Approval(unittest.TestCase):
    """4차 리뷰 13번. approved 키가 있기만 하면 승인된 차이로 쳤다."""

    def test_an_entry_waiting_for_approval_is_not_approved(self):
        diffs, _ = diff_cli.load_expected(expected('"미승인. B 단계가 기본값으로 정했다"'))
        self.assertEqual([False], [diff_cli.is_approved(d) for d in diffs])
        self.assertEqual(diffs, diff_cli.unapproved(diffs))

    def test_an_approval_names_the_day_and_the_person(self):
        diffs, _ = diff_cli.load_expected(expected('"2026-12-22 kyeongtae.kim"'))
        self.assertEqual([True], [diff_cli.is_approved(d) for d in diffs])
        self.assertEqual([], diff_cli.unapproved(diffs))

    def test_any_other_text_is_refused(self):
        for text in ('"yes"', '"승인"', '""', "true", '"2026-12-22"'):
            with self.assertRaises(SystemExit, msg=text) as stopped:
                diff_cli.load_expected(expected(text))
            self.assertEqual(2, stopped.exception.code)

    def test_a_date_without_a_person_is_not_an_approval(self):
        """5차 리뷰 12번. 날짜 뒤에 아무 글자나 하나 있으면 승인으로 쳤다. 달력에 없는 날짜도 받았다."""
        for text in ('"2026-12-21 미승인"', '"0000-00-00 ?"', '"2026-12-21 ?"', '"2026-13-01 kyeongtae.kim"', '"2026-02-30 kyeongtae.kim"', '"2026-12-21 승인"', '"2026-12-21 -"', '"2026-12-21  kyeongtae.kim"', '"2026-12-21 2026"'):
            with self.assertRaises(SystemExit, msg=text) as stopped:
                diff_cli.load_expected(expected(text))
            self.assertEqual(2, stopped.exception.code, text)
        # 6차 리뷰 9번. 괄호나 따옴표로 감싼 "미승인" 을 사람 이름으로 받았다.
        for text in ('"2026-12-21 (미승인)"', '"2026-12-21 [미승인]"', "'2026-12-21 \"미승인\"'", '"2026-12-21 <pending>"', '"2026-12-21 *승인*"', '"2026-12-21 (kyeongtae.kim)"', '"2026-12-21 김경태(미승인)"'):
            with self.assertRaises(SystemExit, msg=text) as stopped:
                diff_cli.load_expected(expected(text))
            self.assertEqual(2, stopped.exception.code, text)
        for text in ('"2026-12-22 kyeongtae.kim"', '"2026-12-22 김경태. 회의에서 정했다"'):
            diffs, _ = diff_cli.load_expected(expected(text))
            self.assertEqual([True], [diff_cli.is_approved(d) for d in diffs], text)

    def test_a_scenario_that_used_an_unapproved_exception_is_counted_apart(self):
        diffs, _ = diff_cli.load_expected(expected('"미승인. 기다린다"'))
        record = diff_cli.Record("A10", ".env", 0, "셸 명령이 보호된 파일을 다룬다")
        scenario = diff_cli.Scenario("hook:guard:x", False, None)
        scenario.results = {"python": diff_cli.Result(0, "", [], {}), "rust": diff_cli.Result(0, "", [record], {record: {"w"}})}
        used: set[int] = set()
        problems, _ = diff_cli.compare(scenario, diffs, [], used)
        self.assertEqual([], problems)
        self.assertEqual("미승인", diff_cli.standing(diffs, [], used, set()))
        diffs[0]["approved"] = "2026-12-22 kyeongtae.kim"
        self.assertEqual("승인", diff_cli.standing(diffs, [], used, set()))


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
