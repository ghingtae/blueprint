"""Parity/diff_cli.py 가 차이를 숨기지 않는지 본다. 두 판 대신 정한 바이트를 쓰는 작은 프로세스를 돌려 비교기의 판정을 확인한다."""
from __future__ import annotations

import base64
import json
import os
import subprocess
import sys
import shutil
import tempfile
import threading
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "Parity"))
import diff_cli  # noqa: E402
from diff_cli import Step  # noqa: E402

TMP = Path(tempfile.gettempdir()).resolve()
A10 = "위반 [A10] 비밀 파일과 하네스 설정은 AI가 고치지 않는다: .env 셸 명령이 보호된 파일을 다룬다\n".encode()


def written(text: str) -> Path:
    folder = tempfile.mkdtemp()
    unittest.addModuleCleanup(shutil.rmtree, folder)
    path = Path(folder) / "expected_diffs.toml"
    path.write_text(text, encoding="utf-8")
    return path


def says(step: Step) -> list[str]:
    """step 의 바이트를 그대로 쓰고 그 종료 코드로 끝나는 명령."""
    program = f"import sys; sys.stdout.buffer.write({step.stdout!r}); sys.stderr.buffer.write({step.stderr!r}); sys.exit({step.code})"
    return [sys.executable, "-c", program]


class Says(diff_cli.Sides):
    """판마다 정한 단계를 내는 가짜 두 판. new-service 는 단계마다 다음 것을 낸다."""

    def __init__(self, python: list[Step], rust: list[Step]):
        super().__init__(Path("bcode"))
        self.said = {"python": list(python), "rust": list(rust)}

    def check(self, side, args):
        return says(self.said[side].pop(0))

    hook = check

    def new_service(self, side, args):
        return says(self.said[side].pop(0))


def run(scenario: diff_cli.Scenario) -> diff_cli.Scenario:
    scenario.results = {side: scenario.run(side) for side in ("python", "rust")}
    return scenario


def check(python: Step, rust: Step, temp: Path = TMP) -> diff_cli.Scenario:
    return run(diff_cli.check_scenario(Says([python], [rust]), "cli:x", Path("."), [], temp))


def entry(scenario: diff_cli.Scenario, approved: str = "false") -> str:
    """--suggest 가 낸 꼴에 분류와 note 만 채운다."""
    return diff_cli.suggestion(scenario).replace('class = "?"', 'class = "shell-comment"').replace('note = "?"', 'note = "시험"').replace("approved = false", f"approved = {approved}")


def problems(scenario: diff_cli.Scenario, expected: str = "") -> list[str]:
    diffs = diff_cli.load_expected(written(expected))
    used: set[int] = set()
    found = diff_cli.compare(scenario, diffs, used)
    return found + [f"쓰이지 않은 예외 {d['scenario']}" for d in diffs if id(d) not in used]


class Approval(unittest.TestCase):
    """4차 리뷰 13번. approved 키가 있기만 하면 승인된 차이로 쳤다."""

    def setUp(self):
        self.scenario = check(Step(0, b"", b""), Step(2, b"", A10))

    def load(self, approved: str, note: str = '"시험"') -> list[dict]:
        return diff_cli.load_expected(written(entry(self.scenario, approved).replace('note = "시험"', f"note = {note}")))

    def refused(self, approved: str, note: str = '"시험"') -> None:
        with self.assertRaises(SystemExit, msg=approved) as stopped:
            self.load(approved, note)
        self.assertEqual(2, stopped.exception.code, approved)

    def test_an_entry_waiting_for_approval_is_not_approved(self):
        diffs = self.load("false")
        self.assertEqual([False], [diff_cli.is_approved(d) for d in diffs])
        self.assertEqual(diffs, diff_cli.unapproved(diffs))

    def test_an_approval_names_the_day_and_an_owner_of_the_file(self):
        for approved in ('{ on = 2026-12-22, by = "kyeongtae-kim" }', '{ by = "ghingtae", on = 2026-12-22 }'):
            diffs = self.load(approved)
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
        """10차 리뷰 5, 6, 7, 12, 13, 14번. 누가 승인할 수 있는지는 브랜치 보호와 CODEOWNERS 가 정하고, 여기서는 by 가 GitHub 계정 이름의 꼴인지만 본다."""
        for name in ("미승인.", "pending.", "²", "미승인", "김경태", "team/someone", "a@example.com", "-a", "a-", "a--b", "a" * 40):
            self.refused(f'{{ on = 2026-12-21, by = "{name}" }}')
        # 11차 리뷰 5번. 39자는 하이픈까지 센 길이다.
        for name in ("a-" + "b" * 38, "a-" * 38 + "a", "a" * 39 + "\n"):
            self.refused(f'{{ on = 2026-12-21, by = {json.dumps(name)} }}')
        for name in ("someone-else", "a", "a" * 39, "a-" + "b" * 37, "a-" * 19 + "a"):
            self.assertEqual([], diff_cli.unapproved(self.load(f'{{ on = 2026-12-21, by = "{name}" }}')), name)

    def test_the_note_is_text(self):
        self.refused("false", note="true")


class ExpectedFile(unittest.TestCase):
    def refused(self, text: str) -> None:
        with self.assertRaises(SystemExit) as stopped:
            diff_cli.load_expected(written(text))
        self.assertEqual(2, stopped.exception.code, text)

    def test_an_entry_names_both_sides_whole(self):
        good = entry(check(Step(0, b"", b""), Step(2, b"", A10)))
        diff_cli.load_expected(written(good))
        self.refused(good.replace('class = "shell-comment"', 'class = "새 분류"'))
        self.refused(good + "\n[[exit]]\nscenario = \"cli:x\"\n")
        self.refused(good.replace("stderr = \"\" }", "stderr = \"\", stdout_lines = [] }"))
        self.refused(good.replace('stderr = "" }', 'stderr = { base64 = "@@" } }'))
        self.refused(good.replace("code = 0", "code = true"))
        self.refused(good + "\n" + good)

    def test_a_file_of_the_wrong_shape_stops_with_code_two(self):
        """21차 6번. 컨테이너와 이름의 타입을 보지 않아 traceback 으로 죽거나 빈 목록으로 통과했다."""
        good = entry(check(Step(0, b"", b""), Step(2, b"", A10)))
        for text in ("diff = [42]", "[diff]\n", "diff = 1", 'diff = "x"', "diff = [[]]"):
            self.refused(text)
        for wrong in ("[]", "42", "{ base64 = 42 }", '{ base64 = "@@" }'):
            self.refused(good.replace('scenario = "cli:x"', f"scenario = {wrong}"))
            self.refused(good.replace('class = "shell-comment"', f"class = {wrong}"))
        self.assertEqual([], diff_cli.load_expected(written("diff = []\n")))

    def test_a_file_that_cannot_be_parsed_stops_with_code_two(self):
        """22차 4번. 잘못된 UTF-8, 4301자리 정수, 깊게 중첩된 배열이 traceback 과 종료 코드 1 을 냈다."""
        good = entry(check(Step(0, b"", b""), Step(2, b"", A10)))
        for text in (good.replace("code = 0", "code = " + "9" * 4301), "diff = " + "[" * 100_000 + "]" * 100_000 + "\n"):
            self.refused(text)
        path = written("")
        path.write_bytes(good.encode() + b"# \xff\n")
        with self.assertRaises(SystemExit) as stopped:
            diff_cli.load_expected(path)
        self.assertEqual(2, stopped.exception.code)

    def test_an_entry_whose_two_sides_are_the_same_is_refused(self):
        same = check(Step(0, b"", b""), Step(0, b"", b"x"))
        same.results["rust"] = same.results["python"]
        self.refused(entry(same))


class Bytes(unittest.TestCase):
    """비교는 바이트 그대로다. 출력 글을 해석하는 정규화는 모듈 이름 같은 입력에 끌려 차이를 숨겼다(17~20차 리뷰)."""

    def test_any_byte_difference_without_an_entry_is_a_problem(self):
        a08 = "위반 [A08] domain 은 프레임워크, DB, HTTP 를 모른다: src/a.ts:1 domain 이 외부 라이브러리 {} 를 import 한다\n"
        pairs = [
            (b"lib\rpg\n", b"lib\npg\n"),  # 19차 6번. CR
            (b"lib\r\npg\n", b"lib\npg\n"),  # 19차 6번. CRLF
            (a08.format("lib\n\npg").encode(), a08.format("lib\npg").encode()),  # 19차 4번. 빈 줄
            (a08.format("alpha\npg").encode() + a08.format("beta\nmysql").encode(), a08.format("alpha\nmysql").encode() + a08.format("beta\npg").encode()),  # 19차 3번
            (a08.format("lib\nnew_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: pg").encode(), a08.format("lib\nnew_service: 파일을 만들지 못해 이번에 만든 파일을 지웠다: mysql").encode()),  # 19차 1번
            (b"a.ts:01 x\n", b"a.ts:1 x\n"),  # 19차 5번
            (b"", b"\xff"),
        ]
        for python, rust in pairs:
            self.assertNotEqual([], problems(check(Step(1, b"", python), Step(1, b"", rust))), (python, rust))
        self.assertNotEqual([], problems(check(Step(0, b"same", b""), Step(0, b"same\n", b""))))
        self.assertNotEqual([], problems(check(Step(0, b"", b""), Step(1, b"", b""))))
        huge = f"a.ts:{'9' * 4500} x\n".encode()
        self.assertEqual([], problems(check(Step(1, b"", huge), Step(1, b"", huge))))

    def test_an_entry_explains_only_the_exact_bytes_it_names(self):
        """20차 1, 2, 4번. 적힌 출력에서 한 바이트라도 다르면 설명되지 않는다."""
        a12 = "위반 [A12] 검사기가 해석할 수 없는 파일을 두지 않는다: src/a.py:{} 구문을 해석하지 못했다: x{}  규칙: R\n".format
        cases = [
            (A10, b"\n" + A10.removesuffix(b"\n")),  # 1번. 마지막 LF 가 맨 앞으로
            (a12(10, "\n").encode(), a12(10, "\r\n").encode()),  # 2번. 머리 줄만 CRLF
            (a12(11, "\n").encode(), a12("1１", "\n").encode()),  # 4번. 전각 숫자
            (a12(11, "\n").encode(), a12("1١", "\n").encode()),  # 4번. 아랍 숫자
        ]
        for wanted, actual in cases:
            expected = entry(check(Step(0, b"", b""), Step(2, b"", wanted)))
            self.assertEqual([], problems(check(Step(0, b"", b""), Step(2, b"", wanted)), expected), wanted)
            found = problems(check(Step(0, b"", b""), Step(2, b"", actual)), expected)
            self.assertIn("쓰이지 않은 예외 cli:x", found, actual)
            self.assertTrue(any("바이트까지 같지 않다" in p for p in found), found)

    def test_an_entry_names_the_python_side_too(self):
        expected = entry(check(Step(0, b"", b""), Step(2, b"", A10)))
        self.assertNotEqual([], problems(check(Step(0, b"", b"\n"), Step(2, b"", A10)), expected))

    def test_output_that_is_not_utf8_round_trips_through_the_suggestion(self):
        """20차 7번. --suggest 가 낸 꼴을 붙이면 그 출력이 그대로 설명된다."""
        odd = [b"\xff\n", b"\xed\xa0\x80", b"a\x00b\x1f\x7f\r\n\t\"\\", "한글 \U0001f600  ".encode()]
        for rust in odd:
            scenario = check(Step(1, b"", b"x"), Step(1, rust, rust))
            text = entry(scenario)
            self.assertEqual([], problems(scenario, text), text)
            diffs = diff_cli.load_expected(written(text))
            self.assertEqual((Step(1, rust, rust),), diffs[0]["rust"])

    def test_a_scenario_that_used_an_unapproved_exception_is_counted_apart(self):
        scenario = check(Step(0, b"", b""), Step(2, b"", A10))
        for approved, want in (("false", 1), ('{ on = 2026-12-22, by = "kyeongtae-kim" }', 0)):
            diffs = diff_cli.load_expected(written(entry(scenario, approved)))
            used: set[int] = set()
            self.assertEqual([], diff_cli.compare(scenario, diffs, used))
            self.assertEqual(want, len([d for d in diff_cli.unapproved(diffs) if id(d) in used]))


class TempPath(unittest.TestCase):
    def test_only_the_scenario_s_temp_folder_becomes_the_token(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as other:
            python = Step(1, b"", os.fsencode(one) + b"/a\n")
            rust = Step(1, b"", os.fsencode(other) + b"/a\n")
            scenario = diff_cli.Scenario("cli:x", None)
            scenario.results = {"python": diff_cli.outcome([python], Path(one)), "rust": diff_cli.outcome([rust], Path(other))}
            self.assertEqual([], problems(scenario))
            self.assertEqual(b"<TMP>/a\n", scenario.results["rust"].steps[0].stderr)
            self.assertNotEqual([], problems(check(python, rust, Path(one))))

    def test_the_token_already_in_the_output_is_a_problem(self):
        """20차 6번. 원래 <TMP> 를 찍은 출력이 경로를 바꾼 출력과 같아 보였다."""
        found = problems(check(Step(0, os.fsencode(TMP) + b"/archcheck.toml\n", b""), Step(0, b"<TMP>/archcheck.toml\n", b"")))
        self.assertTrue(any("원래 <TMP>" in p for p in found), found)


class NameNotUtf8(unittest.TestCase):
    """21차 3번. UTF-8 로 쓸 수 없는 레포·파일 이름이 시나리오 이름에 들어가면 차이를 알리다 예외로 죽었다."""

    name = "repo:" + os.fsdecode(b"t\xff") + "@abc/check-all"

    def scenario(self) -> diff_cli.Scenario:
        return run(diff_cli.check_scenario(Says([Step(0, b"", b"")], [Step(2, b"", A10)]), self.name, Path("."), [], TMP))

    def test_the_suggestion_names_the_scenario_by_its_bytes(self):
        scenario = self.scenario()
        text = entry(scenario)
        name = base64.b64encode(b"repo:t\xff@abc/check-all").decode()
        self.assertIn(f'scenario = {{ base64 = "{name}" }}', text)
        self.assertEqual([], problems(scenario, text))
        self.assertNotEqual([], problems(scenario))

    def report(self, expected: Path, **env: str) -> subprocess.CompletedProcess:
        base = {k: v for k, v in os.environ.items() if not k.startswith(("PYTHONIO", "LC_"))} | {"LANG": "en_US.UTF-8", "PYTHONUTF8": "0"}
        return subprocess.run([sys.executable, str(diff_cli.HARNESS / "Parity" / "diff_cli.py"), "--unapproved", "--expected", str(expected)], capture_output=True, env=base | env)

    def test_the_report_writes_the_name_as_bytes(self):
        path = written(entry(self.scenario()))
        r = self.report(path)
        self.assertEqual(1, r.returncode, r.stderr)
        self.assertIn(b"repo:t\xff@abc/check-all (shell-comment)\n", r.stdout)

    def test_the_bytes_do_not_depend_on_the_output_encoding(self):
        """22차 3번. cp949 출력에서는 한글 바이트가 바뀌었고, ASCII 출력에서는 한글 안내를 쓰다 traceback 으로 죽었다."""
        name = b"repo:\xea\xb0\x80\xff@abc/check-all"
        path = written(entry(self.scenario()).replace(base64.b64encode(b"repo:t\xff@abc/check-all").decode(), base64.b64encode(name).decode()))
        broken = written("diff = 1\n")
        for env in ({}, {"PYTHONIOENCODING": "cp949"}, {"PYTHONIOENCODING": "ascii:backslashreplace"}, {"LANG": "C", "LC_ALL": "C"}):
            r = self.report(path, **env)
            self.assertEqual(1, r.returncode, (env, r.stderr))
            self.assertIn(b"\n\xeb\xaf\xb8\xec\x8a\xb9\xec\x9d\xb8 \xec\x98\x88\xec\x99\xb8 " + name + b" (shell-comment)\n", b"\n" + r.stdout, env)
            r = self.report(broken, **env)
            self.assertEqual(2, r.returncode, (env, r.stderr))
            self.assertTrue(r.stderr.startswith("diff_cli: expected_diffs.toml 의 diff 는".encode()), (env, r.stderr))


class Hook(unittest.TestCase):
    def test_a_path_that_is_not_utf8_reaches_both_sides_as_bytes(self):
        """20차 5번. UTF-8 로 쓸 수 없는 경로가 든 이벤트에서 비교기가 예외로 죽었다."""
        # 이벤트의 경로는 시나리오의 임시 폴더와 겹치지 않아야 한다. Linux 의 임시 폴더는 /tmp 라 "/tmp/\xff" 가 <TMP> 로 바뀌었다.
        cwd = os.fsdecode(b"/no-such-dir/\xff")

        class Echo(diff_cli.Sides):
            def hook(self, side, name):
                return [sys.executable, "-c", "import sys; sys.stderr.buffer.write(sys.stdin.buffer.read())"]

        scenario = run(diff_cli.hook_scenario(Echo(Path("bcode")), "x", "guard", {"cwd": cwd}, TMP / "sandbox"))
        self.assertEqual([], problems(scenario))
        self.assertEqual(b'{"cwd": "/no-such-dir/\xff"}', scenario.results["rust"].steps[0].stderr)


class NewService(unittest.TestCase):
    def scenario(self, python: list[Step], rust: list[Step], made: dict[str, list[str]] | None = None, sandbox: Path | None = None) -> diff_cli.Scenario:
        """made 는 판마다 단계마다 그 단계가 repo(sys.argv[1]) 에서 할 일이다. 빈 글은 아무것도 하지 않는다."""
        made = made or {}

        class Makes(Says):
            def new_service(self, side, args):
                todo = made.get(side, [""] * len(python))[len(python) - len(self.said[side])]
                program = "import os, shutil, sys; from pathlib import Path; repo = Path(sys.argv[1])\n" + todo + "\n" + says(self.said[side].pop(0))[2]
                return [sys.executable, "-c", program, args[0]]

        if sandbox:
            return run(diff_cli.new_service_scenario(Makes(python, rust), sandbox, "rerun", [["a"]] * len(python)))
        with tempfile.TemporaryDirectory() as tmp:
            return run(diff_cli.new_service_scenario(Makes(python, rust), Path(tmp), "rerun", [["a"]] * len(python)))

    def test_every_step_is_compared_on_its_own(self):
        """20차 3번과 4차 리뷰 15번. 단계별 출력과 종료 코드를 이어 붙이거나 마지막 것만 남기지 않는다."""
        v = "archcheck: 위반 없음\n".encode()
        self.assertEqual([], problems(self.scenario([Step(0, v, b""), Step(0, v, b"")], [Step(0, v, b""), Step(0, v, b"")])))
        self.assertNotEqual([], problems(self.scenario([Step(0, v, b""), Step(0, v, b"")], [Step(0, b"", b""), Step(0, v + v, b"")])))
        self.assertNotEqual([], problems(self.scenario([Step(0, b"", b"a\n"), Step(0, b"", b"b\n")], [Step(0, b"", b"a\nb\n"), Step(0, b"", b"")])))
        self.assertNotEqual([], problems(self.scenario([Step(0, b"", b""), Step(0, b"", b"")], [Step(1, b"", b""), Step(0, b"", b"")])))

    def test_what_was_made_is_compared_to_the_byte(self):
        one = Step(0, b"", b"")
        self.assertEqual([], problems(self.scenario([one], [one])))
        for what in ('(repo / "a.txt").write_bytes(b"x\\r\\n")', '(repo / "empty").mkdir()', '(repo / "link").symlink_to("a.txt")'):
            self.assertNotEqual([], problems(self.scenario([one], [one], {"rust": [what]})), what)

    def test_what_was_made_is_compared_after_every_step(self):
        """21차 2번. 첫 단계에서만 다르게 만들고 둘째 단계에서 지운 차이를 마지막 결과만 보고 놓쳤다."""
        one = Step(0, b"", b"")
        made = {"python": ["", ""], "rust": ['(repo / "empty").mkdir()', 'shutil.rmtree(repo / "empty")']}
        found = problems(self.scenario([one, one], [one, one], made))
        self.assertTrue(any("단계 1" in p for p in found), found)

    def test_both_sides_work_in_the_same_folder(self):
        """21차 1번. 판마다 다른 임시 폴더를 앞부분만 맞춰 바꾸면 repo 와 repo-old 처럼 다른 곳을 가리킨 출력이 같아 보였다.
        두 판이 같은 폴더에서 돌면 판끼리의 비교는 바꾸기 전 바이트의 비교와 같다."""
        with tempfile.TemporaryDirectory() as log:
            sibling = f'Path({log!r}, "seen").open("ab").write(os.fsencode(repo) + b"\\n"); sys.stdout.buffer.write(os.fsencode(repo) + b"-old/file\\n")'
            one = Step(0, b"", b"")
            scenario = self.scenario([one], [one], {"python": [sibling], "rust": [sibling]})
            seen = (Path(log) / "seen").read_bytes().splitlines()
        self.assertEqual(2, len(seen))
        self.assertEqual(seen[0], seen[1])
        self.assertEqual([], problems(scenario))
        self.assertEqual(b"<TMP>-old/file\n", scenario.results["rust"].steps[0].stdout)
        other = 'sys.stdout.buffer.write(os.fsencode(repo) + b"-old2/file\\n")'
        self.assertNotEqual([], problems(self.scenario([one], [one], {"python": [sibling.split("; ", 1)[1]], "rust": [other]})))

    def test_what_was_made_outside_the_repo_is_compared(self):
        """22차 1번. repo 밖(../shared)에 만든 것과 repo 를 링크로 바꾼 것을 repo 안만 보고 놓쳤다."""
        one = Step(0, b"", b"")
        for what in ('(repo.parent / "shared").mkdir()', 'repo.rename(repo.parent / "moved"); repo.symlink_to("moved")'):
            self.assertNotEqual([], problems(self.scenario([one], [one], {"rust": [what]})), what)

    def test_what_the_first_side_left_above_the_folder_does_not_reach_the_second(self):
        """22차 2번. 앞 판이 실행 폴더의 상위(../cache)에 남긴 것이 뒤 판의 동작을 바꿔 차이를 가렸다."""
        one = Step(0, b"", b"")
        rust = 'fresh = not Path("../cache").exists(); Path("../cache").mkdir(exist_ok=True)\nif fresh: sys.exit(1)'
        found = problems(self.scenario([one], [one], {"python": ['Path("../cache").mkdir()'], "rust": [rust]}))
        self.assertTrue(any("종료 코드" in p for p in found), found)

    def test_a_pipe_left_between_steps_is_compared_by_its_kind(self):
        """22차 6번. 단계 사이에 남은 FIFO 를 열다 결과 수집이 멈췄다. 일반 파일만 읽고 나머지는 종류만 적는다."""
        one = Step(0, b"", b"")
        made = ['os.mkfifo(repo / "pipe")', 'os.unlink(repo / "pipe")']
        done: list = []
        worker = threading.Thread(target=lambda: done.append(self.scenario([one, one], [one, one], {"python": made, "rust": made})), daemon=True)
        worker.start()
        worker.join(30)
        self.assertEqual(1, len(done), "FIFO 를 읽다 멈췄다")
        self.assertEqual([], problems(done[0]))
        self.assertIn("pipe", " ".join(name for name, _, _ in done[0].results["rust"].trees[0]))
        self.assertNotEqual([], problems(self.scenario([one, one], [one, one], {"python": made, "rust": ['(repo / "pipe").write_bytes(b"")', made[1]]})))

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "권한으로 폴더를 잠글 수 없다")
    def test_a_folder_that_cannot_be_cleaned_between_sides_stops_the_comparison(self):
        """22차 7번. 앞 판이 남긴 읽기 전용 폴더를 지우지 못하면 traceback 과 종료 코드 1 로 끝났다."""
        one = Step(0, b"", b"")
        lock = 'locked = repo.parent / "locked"; locked.mkdir(); (locked / "f").write_text("x"); locked.chmod(0o500)'
        with tempfile.TemporaryDirectory() as tmp:
            try:
                with self.assertRaises(SystemExit) as stopped:
                    self.scenario([one], [one], {"python": [lock], "rust": [""]}, Path(tmp))
            finally:
                for folder, _, _ in os.walk(tmp):
                    os.chmod(folder, 0o755)
        self.assertEqual(2, stopped.exception.code)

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
                    diff_cli.tree_of(Path(tmp))
            finally:
                locked.chmod(0o755)
            self.assertEqual(2, stopped.exception.code)


if __name__ == "__main__":
    unittest.main()
