"""parity/compare.py 의 승인된 표 판정. 표는 다르게 판정된 파일의 경로와 판정이고, 말뭉치의 파일 수와 무관해야 한다."""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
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



class Corpus(unittest.TestCase):
    """6차 리뷰 8번. 말뭉치의 파일을 조회하지 못한 것을 없는 파일로 읽으면, 표에 있는 파일의 차이를 견주지 않고 통과한다."""

    def test_a_file_that_cannot_be_examined_stops_the_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            for name in ("a.py", "b.py"):
                (Path(tmp) / name).write_text("import os\n", encoding="utf-8")
            real = os.stat

            def stat(path, *args, **kwargs):
                if str(path).endswith("b.py"):
                    raise OSError(5, "Input/output error", str(path))
                return real(path, *args, **kwargs)

            with mock.patch("os.stat", stat), self.assertRaises(SystemExit) as stopped:
                compare.corpus_files(Path(tmp), (".py",))
            self.assertEqual(2, stopped.exception.code)

    """7차 리뷰 16번. 폴더를 훑은 뒤 사라진 파일과 상위 폴더가 바뀐 파일을 대상 없는 링크로 읽으면 그 파일을 견주지 않고 통과한다."""

    def test_a_listed_file_that_vanished_or_whose_folder_changed_stops_the_run(self):
        for error in (FileNotFoundError(2, "No such file or directory"), NotADirectoryError(20, "Not a directory")):
            with tempfile.TemporaryDirectory() as tmp:
                for name in ("a.py", "b.py"):
                    (Path(tmp) / name).write_text("import os\n", encoding="utf-8")
                real = os.stat

                def stat(path, *args, error=error, **kwargs):
                    if str(path).endswith("b.py"):
                        raise error
                    return real(path, *args, **kwargs)

                with mock.patch("os.stat", stat), self.assertRaises(SystemExit) as stopped:
                    compare.corpus_files(Path(tmp), (".py",))
                self.assertEqual(2, stopped.exception.code, error)

    def test_a_link_to_nothing_and_a_folder_are_not_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.py").write_text("import os\n", encoding="utf-8")
            (Path(tmp) / "folder.py").mkdir()
            os.symlink(Path(tmp) / "nowhere", Path(tmp) / "dangling.py")
            self.assertEqual([Path(tmp) / "a.py"], compare.corpus_files(Path(tmp), (".py",)))


if __name__ == "__main__":
    unittest.main()


class TscKeywords(unittest.TestCase):
    """Rust 판은 이스케이프로 적은 이름을 tsc 가 키워드로 읽는지 표로 가린다(script.rs 의 TSC_KEYWORDS). 그 표가 설치된 typescript 의 것과 같아야 한다."""

    def test_the_keyword_table_in_rust_is_the_one_the_installed_typescript_has(self):
        source = (compare.HARNESS / "crates/structure/adapter/outbound/src/script.rs").read_text(encoding="utf-8")
        table = source.split("const TSC_KEYWORDS: &[&str] = &[", 1)[1].split("];", 1)[0]
        script = 'const ts=require("typescript"),K=ts.SyntaxKind,o=[];for(let k=K.FirstKeyword;k<=K.LastKeyword;k++)o.push(ts.tokenToString(k));console.log(JSON.stringify(o.sort()))'
        r = subprocess.run(["node", "-e", script], cwd=compare.HARNESS, capture_output=True, text=True)
        self.assertEqual(0, r.returncode, r.stderr)
        self.assertEqual(json.loads(r.stdout), re.findall(r'"([a-z]+)"', table))
