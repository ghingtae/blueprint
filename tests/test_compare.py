"""parity/compare.py 의 승인된 표 판정. 표는 다르게 판정된 파일의 경로와 판정이고, 말뭉치의 파일 수와 무관해야 한다."""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "parity"))
import compare  # noqa: E402

SAME, SKIPPED = compare.SAME, compare.BOTH_UNREADABLE
TABLE = {"min_same": 2, "different": {"test/bad.py": "Python 판만 오류", "test/old.py": "Rust 판만 오류"}}


class Expected(unittest.TestCase):
    def problems(self, verdicts: dict[str, str], table: dict = TABLE) -> list[str]:
        return compare.against_expected(verdicts, table)

    def test_the_listed_differences_and_any_number_of_same_files_pass(self):
        base = {"a.py": SAME, "b.py": SAME, "test/bad.py": "Python 판만 오류", "test/old.py": "Rust 판만 오류"}
        self.assertEqual([], self.problems(base))
        more = base | {f"site/x{n}.py": SAME for n in range(440)} | {"enc.py": SKIPPED}
        self.assertEqual([], self.problems(more), "CI 의 말뭉치는 파일이 더 많다. 같다고 읽힌 파일 수는 표에 없다")

    def test_a_listed_file_that_this_corpus_does_not_have_is_not_a_failure(self):
        self.assertEqual([], self.problems({"a.py": SAME, "b.py": SAME, "test/bad.py": "Python 판만 오류"}))

    def test_a_difference_that_is_not_listed_fails(self):
        found = self.problems({"a.py": SAME, "b.py": SAME, "new.py": "Rust 판만 오류"})
        self.assertEqual(1, len(found))
        self.assertIn("new.py", found[0])

    def test_a_listed_file_judged_otherwise_fails(self):
        for verdict in (SAME, "import 목록이 다르다", SKIPPED):
            found = self.problems({"a.py": SAME, "b.py": SAME, "test/bad.py": verdict})
            self.assertEqual(1, len(found), verdict)
            self.assertIn("test/bad.py", found[0])

    def test_too_few_same_files_fail(self):
        found = self.problems({"a.py": SAME, "test/bad.py": "Python 판만 오류"})
        self.assertEqual(1, len(found))
        self.assertIn("2", found[0])


if __name__ == "__main__":
    unittest.main()
