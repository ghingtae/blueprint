"""배포 워크플로의 순서를 글로 확인한다. 워크플로는 태그를 밀어야 돌므로 여기서는 돌려 보지 못한다."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parent.parent / ".github" / "workflows" / "release.yml"


def publish_steps() -> list[tuple[str, str]]:
    """publish 작업의 단계를 (이름, 본문)으로 돌려준다."""
    text = WORKFLOW.read_text(encoding="utf-8")
    job = text[text.index("\n  publish:\n"):]
    parts = re.split(r"\n      - (?=name:|uses:)", job)[1:]
    return [(part.split("\n", 1)[0], part) for part in parts]


class ReleaseOrder(unittest.TestCase):
    def test_github_builds_a_release_but_tests_nothing(self):
        """테스트는 .githooks 가 로컬에서 한다. GitHub 는 소스 태그를 밀었을 때 실행 파일을 만들기만 한다."""
        started_by_a_pr = [f.name for f in WORKFLOW.parent.glob("*.yml") if re.search(r"^  pull_request", f.read_text(encoding="utf-8"), re.M)]
        self.assertEqual([], started_by_a_pr)
        jobs = re.findall(r"^  ([a-z]+):$", WORKFLOW.read_text(encoding="utf-8").split("\njobs:\n")[1], re.M)
        self.assertEqual(["preflight", "build", "selector", "publish"], jobs)

    def position(self, needle: str) -> int:
        found = [i for i, (_, body) in enumerate(publish_steps()) if needle in body]
        self.assertTrue(found, f"{needle!r} 를 쓰는 단계가 없다")
        return found[0]

    def test_nothing_is_published_before_the_local_tree_is_verified(self):
        """4차 리뷰 18번. 태그와 Release 를 올린 뒤에 검증하면 검증이 실패해도 사용자는 이미 받을 수 있다."""
        verified = self.position("scripts/verify_release.sh --local")
        self.assertLess(verified, self.position("git push origin"))
        self.assertLess(verified, self.position("gh api --method POST"))

    def test_the_checksum_file_is_not_written_into_the_tree_that_gets_committed(self):
        """4차 리뷰 17번. 배포 트리에서 bin/ 밖의 차이는 marketplace.json 하나여야 한다(설계 8.4절)."""
        text = WORKFLOW.read_text(encoding="utf-8")
        written = re.findall(r"sha256sum \* > (\S+)", text)
        self.assertEqual(1, len(written))
        self.assertTrue(written[0].strip('"').startswith("$RUNNER_TEMP/"), written[0])
        self.assertNotIn("../SHA256SUMS", text)

    def test_a_version_that_was_already_released_stops_before_anything_is_built(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        preflight = text[text.index("\n  preflight:\n"):text.index("\n  build:\n")]
        self.assertIn("git ls-remote --exit-code --tags origin", preflight)

    def test_a_failed_lookup_of_the_remote_tag_is_not_read_as_no_tag(self):
        """5차 리뷰 13번. git ls-remote 가 통신이나 인증 오류로 실패해도 태그가 없다고 보고 빌드를 시작했다."""
        text = WORKFLOW.read_text(encoding="utf-8")
        step = text[text.index("      - name: 이 버전의 배포 태그가 아직 없는가"):text.index("\n  build:\n")]
        script = textwrap.dedent(step[step.index("run: |\n") + len("run: |\n"):])
        for git_exit, expected in ((0, 1), (2, 0), (128, 1), (1, 1)):
            with tempfile.TemporaryDirectory() as tmp:
                fake = Path(tmp) / "git"
                fake.write_text(f"#!/bin/sh\nexit {git_exit}\n", encoding="utf-8")
                fake.chmod(0o755)
                env = {**os.environ, "PATH": f"{tmp}{os.pathsep}{os.environ['PATH']}", "GITHUB_REF_NAME": "src-v9.9.9"}
                r = run_step(script, env)
            self.assertEqual(expected, r.returncode, f"git ls-remote 종료 코드 {git_exit}: {r.stderr}")


def run_step(script: str, env: dict, cwd: str | None = None) -> subprocess.CompletedProcess:
    """GitHub Actions 가 `shell: bash` 인 run 단계를 돌리는 방식으로 돌린다. 워크플로가 그렇게 도는지는 Shell 이 본다."""
    return subprocess.run(["bash", "--noprofile", "--norc", *shell_options(), "-c", script], env=env, cwd=cwd, capture_output=True, text=True)


def shell_options() -> list[str]:
    """shell 을 적지 않은 단계는 `bash -e` 로, bash 라고 적은 단계는 `bash --noprofile --norc -eo pipefail` 로 돈다."""
    named = "\ndefaults:\n  run:\n    shell: bash\n" in WORKFLOW.read_text(encoding="utf-8")
    return ["-eo", "pipefail"] if named else ["-e"]


def script_of(step: str) -> str:
    return textwrap.dedent(step[step.index("run: |\n") + len("run: |\n"):])


def job(name: str) -> str:
    text = WORKFLOW.read_text(encoding="utf-8")
    start = text.index(f"\n  {name}:\n")
    following = re.search(r"\n  [a-z]+:\n", text[start + 1:])
    return text[start:start + 1 + following.start()] if following else text[start:]


class Shell(unittest.TestCase):
    """25차 리뷰 5, 6번. shell 을 적지 않은 단계는 `bash -e` 로 돌아 파이프 앞쪽의 실패가 가려진다."""

    def test_every_run_step_gets_bash_with_pipefail(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("\ndefaults:\n  run:\n    shell: bash\n", text)
        self.assertEqual(1, len(re.findall(r"^\s*shell:", text, re.MULTILINE)), "단계가 다른 셸을 고르지 않는다")

    def test_no_command_substitution_sits_inside_a_test(self):
        """`[ ... "$(명령)" ]` 은 명령이 실패해도 대괄호의 결과로 끝난다. 대입문으로 받아야 실패가 실패다."""
        for line in WORKFLOW.read_text(encoding="utf-8").splitlines():
            code = line.split(" # ")[0].strip()
            if not code.startswith("#"):
                self.assertIsNone(re.search(r"\[\s[^\]]*\$\(", code), line)


class Integrity(unittest.TestCase):
    """23차 리뷰 4번. download-artifact 는 받은 것이 올린 것과 달라도 경고만 낸다. 그 파일에 출처 증명을 붙일 수 있었다."""

    NAMES = ["bcode-Darwin-arm64", "bcode-Darwin-x86_64", "bcode-Linux-x86_64", "bcode-Linux-aarch64", "bcode-Windows-x64.exe", "bcode-Windows-arm64.exe", "bcode.exe"]

    def check_step(self) -> str:
        found = [body for _, body in publish_steps() if "sha256sum --check" in body]
        self.assertEqual(1, len(found))
        return found[0]

    def test_the_downloaded_files_are_checked_against_the_build_hashes_before_anything_is_attested(self):
        position = ReleaseOrder.position
        checked = position(self, "sha256sum --check")
        self.assertLess(position(self, "actions/download-artifact"), checked)
        self.assertLess(checked, position(self, "actions/attest-build-provenance"))
        self.assertLess(checked, position(self, "git push origin"))
        for _, body in publish_steps()[checked:]:
            self.assertNotIn("continue-on-error", body)
            self.assertNotIn("always()", body)

    def test_every_built_file_has_a_hash_that_travels_as_a_job_output(self):
        build, selector, step = job("build"), job("selector"), self.check_step()
        pairs = [tuple(binary.split("=")) for row in re.findall(r'binaries: "([^"]+)"', build) for binary in row.split()]
        self.assertEqual(6, len(pairs))
        for target, name in pairs:
            self.assertIn(f"      {target}: ${{{{ steps.sha256.outputs.{target} }}}}\n", build)
            self.assertIn(f"${{{{ needs.build.outputs.{target} }}}}  {name}\n", step)
        self.assertIn("      sha256: ${{ steps.sha256.outputs.sha256 }}\n", selector)
        self.assertIn("${{ needs.selector.outputs.sha256 }}  bcode.exe\n", step)

    def run_check(self, files: dict[str, bytes], expected: dict[str, str], broken_find: str = "") -> subprocess.CompletedProcess:
        """broken_find 는 그 인자가 든 find 호출을 아무것도 내지 않고 실패하게 한다."""
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "bin").mkdir()
            (Path(tmp) / "tools").mkdir()
            real = shutil.which("find")
            fake = Path(tmp) / "tools" / "find"
            fake.write_text(f'#!/bin/sh\ncase " $* " in *" {broken_find} "*) exit 1 ;; esac\nexec {real} "$@"\n', encoding="utf-8")
            fake.chmod(0o755)
            for name, data in files.items():
                (Path(tmp) / "bin" / name).parent.mkdir(exist_ok=True)
                (Path(tmp) / "bin" / name).write_bytes(data)
            lines = "".join(f"{expected.get(name, hashlib.sha256(name.encode()).hexdigest())}  {name}\n" for name in self.NAMES)
            env = {**os.environ, "EXPECTED": lines, "RUNNER_TEMP": tmp}
            if broken_find:
                env["PATH"] = f"{tmp}/tools{os.pathsep}{os.environ['PATH']}"
            return run_step(script_of(self.check_step()), env, tmp)

    def test_the_check_passes_only_when_every_file_is_the_one_that_was_built(self):
        built = {name: name.encode() for name in self.NAMES}
        self.assertEqual(0, self.run_check(built, {}).returncode)
        swapped = built | {"bcode-Linux-x86_64": b"something else"}
        self.assertNotEqual(0, self.run_check(swapped, {}).returncode, "받은 파일이 다르다")
        self.assertNotEqual(0, self.run_check(built, {"bcode.exe": ""}).returncode, "빌드 작업이 해시를 남기지 않았다")
        missing = {name: data for name, data in built.items() if name != "bcode-Darwin-arm64"}
        self.assertNotEqual(0, self.run_check(missing, {}).returncode, "받지 못한 파일이 있다")
        extra = built | {"stray": b"x"}
        self.assertNotEqual(0, self.run_check(extra, {}).returncode, "빌드하지 않은 파일이 섞였다")
        same_wrong = {name: b"x" for name in self.NAMES}
        self.assertNotEqual(0, self.run_check(same_wrong, {name: "" for name in self.NAMES}).returncode, "해시가 하나도 없다")

    def test_a_hidden_file_or_a_folder_among_the_downloads_stops_the_check(self):
        """24차 리뷰 2번. ls 는 숨김 파일을 세지 않는데 증명(bin/*)과 git add 는 넣는다. 일곱 해시가 다 맞아도 멈춘다."""
        built = {name: name.encode() for name in self.NAMES}
        for stray in (".extra", ".hidden/x", "sub/bcode.exe"):
            r = self.run_check(built | {stray: b"x"}, {})
            self.assertNotEqual(0, r.returncode, stray)
            self.assertIn(stray.split("/")[0], r.stdout, "무엇이 섞였는지 알린다")

    def test_a_find_that_fails_stops_the_check(self):
        """25차 리뷰 5번. 일반 파일이 아닌 것을 찾는 find 가 실패하면 아무것도 내지 않아 "없다"로 읽혔다."""
        built = {name: name.encode() for name in self.NAMES}
        self.assertEqual(0, self.run_check(built, {}, broken_find="가짜가 끼어도 통과한다").returncode)
        self.assertNotEqual(0, self.run_check(built, {}, broken_find="-type").returncode, "파일 종류를 묻는 find 가 실패했다")
        self.assertNotEqual(0, self.run_check(built, {}, broken_find="-mindepth").returncode, "이름을 모으는 find 가 실패했다")

    def test_no_later_step_counts_files_in_a_way_that_skips_hidden_ones(self):
        for _, body in publish_steps():
            self.assertIsNone(re.search(r"\$\(ls [^)]*\| wc -l\)", body), body)


class Retry(unittest.TestCase):
    """23차 리뷰 10번. 태그를 민 뒤 Release 가 실패하면 publish 를 다시 돌려도 새 커밋이 기존 태그와 부딪혔다."""

    def test_the_release_commit_is_the_same_commit_on_every_run(self):
        commit = [body for _, body in publish_steps() if "git commit-tree" in body]
        self.assertEqual(1, len(commit))
        script = script_of(commit[0])
        with tempfile.TemporaryDirectory() as tmp:
            hashes = []
            for attempt in ("first", "second"):
                repo = Path(tmp) / attempt
                (repo / ".claude-plugin").mkdir(parents=True)
                (repo / ".claude-plugin" / "marketplace.json").write_text('{"plugins": [{"source": "x"}]}', encoding="utf-8")
                git = lambda *args, repo=repo, **kw: subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, text=True, **kw)  # noqa: E731
                git("init", "-q")
                when = {"GIT_AUTHOR_DATE": "2026-01-02T03:04:05+00:00", "GIT_COMMITTER_DATE": "2026-01-02T03:04:05+00:00"}
                git("add", "-A")
                git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "src", env={**os.environ, **when})
                git("branch", "stable")
                git("remote", "add", "origin", str(repo))
                (repo / "bin").mkdir()
                (repo / "bin" / "bcode").write_bytes(b"built")
                runner_temp = Path(tmp) / f"temp-{attempt}"
                runner_temp.mkdir()
                env = {**os.environ, "GITHUB_REF_NAME": "src-v9.9.9", "GITHUB_SHA": git("rev-parse", "HEAD").stdout.strip(), "RUNNER_TEMP": str(runner_temp)}
                # 두 번째 실행은 시각이 다르다. 커밋의 날짜가 실행 시각이면 해시가 달라진다.
                env |= {"GIT_AUTHOR_DATE": "2030-01-01T00:00:00+00:00", "GIT_COMMITTER_DATE": "2030-01-01T00:00:00+00:00"} if attempt == "second" else {}
                r = run_step(script, env, str(repo))
                self.assertEqual(0, r.returncode, r.stderr)
                hashes.append(git("rev-parse", "refs/tags/v9.9.9").stdout.strip())
                self.assertEqual(git("rev-parse", "stable").stdout, git("rev-parse", "v9.9.9^").stdout, "stable 을 이 커밋으로 앞으로만 옮길 수 있어야 한다")
            self.assertEqual(hashes[0], hashes[1])

    def test_the_commit_stays_the_same_when_stable_moved_after_the_tag_was_pushed(self):
        script = script_of(next(body for _, body in publish_steps() if "git commit-tree" in body))
        with tempfile.TemporaryDirectory() as tmp:
            origin, repo, env = Path(tmp) / "origin.git", Path(tmp) / "repo", {**os.environ, "RUNNER_TEMP": tmp, "GITHUB_REF_NAME": "src-v9.9.9"}

            def git(*args):
                return subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.com", *args], check=True, capture_output=True, text=True).stdout.strip()

            subprocess.run(["git", "init", "-q", "--bare", str(origin)], check=True)
            (repo / ".claude-plugin").mkdir(parents=True)
            (repo / ".claude-plugin/marketplace.json").write_text('{"plugins": [{"source": "x"}]}', encoding="utf-8")
            git("init", "-q")
            git("add", "-A")
            git("commit", "-qm", "src")
            git("remote", "add", "origin", origin.as_uri())
            git("push", "-q", "origin", "HEAD:refs/heads/stable")
            env["GITHUB_SHA"] = git("rev-parse", "HEAD")
            made = []
            for _ in range(2):
                (repo / "bin").mkdir(exist_ok=True)
                (repo / "bin/bcode").write_bytes(b"built")
                r = run_step(script, env, str(repo))
                self.assertEqual(0, r.returncode, r.stderr)
                made.append(git("rev-parse", "refs/tags/v9.9.9"))
                git("push", "-q", "origin", "refs/tags/v9.9.9")
                git("tag", "-d", "v9.9.9")
                git("reset", "-q", "--hard", env["GITHUB_SHA"])
                moved = git("commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "stable 이 움직였다")
                git("push", "-q", "-f", "origin", f"{moved}:refs/heads/stable")
            self.assertEqual(made[0], made[1])

    def test_the_release_is_made_as_a_draft_filled_and_only_then_published(self):
        steps = [body for _, body in publish_steps() if "gh api --method PATCH" in body]
        self.assertEqual(1, len(steps))
        body = steps[0]
        needles = ("git push origin", 'gh api --method POST "$api"', "draft=true", "gh api --method DELETE", 'gh api --method POST "$upload', "jq --raw-output '.[].name'", "gh api --method PATCH")
        order = [body.index(needle) for needle in needles]
        self.assertEqual(sorted(order), order)
        self.assertIn("draft=false", body)

    def test_no_step_reaches_a_release_by_its_tag(self):
        """26차 리뷰 4번. gh release upload 는 태그로 Release 를 찾는다. 붙든 초안이 바뀌면 다른 Release 의 첨부를 지우고 덮어쓴다."""
        for name, body in publish_steps():
            for line in body.splitlines():
                code = line.strip()
                if not code.startswith("#"):
                    self.assertNotIn("gh release ", code, name)

    FAKE_GH = textwrap.dedent("""\
        #!/usr/bin/env python3
        # 가짜 gh. 부른 명령을 적고 state.json 의 Release 들로 답한다. 조회의 답은 JSON 그대로 낸다(걸러 내는 것은 워크플로의 jq 다).
        import json, os, pathlib, re, sys
        here = pathlib.Path(__file__).parent
        state = json.loads((here / "state.json").read_text())
        args = sys.argv[1:]
        def save():
            (here / "state.json").write_text(json.dumps(state))
        def said(what):
            with open(here / "log", "a") as log:
                log.write(what + "\\n")
        def fail(what):
            if state["fail"].get(what):
                sys.exit(state["fail"][what])
        def release(number):
            found = [r for r in state["releases"] if r["id"] == int(number)]
            if not found:
                sys.exit("HTTP 404")
            return found[0]
        assert args[0] == "api" and "--jq" not in args, args
        method = args[args.index("--method") + 1] if "--method" in args else "GET"
        upload = [re.fullmatch(r"https://uploads[.]example[.]test/repos/owner/repo/releases/([0-9]+)/assets[?]name=(.+)", arg) for arg in args[1:]]
        upload = [found for found in upload if found]
        if upload:
            number, name = upload[0].groups()
            said("gh api upload " + number)
            assert method == "POST" and "Content-Type: application/octet-stream" in args, args
            assert os.path.basename(args[args.index("--input") + 1]) == name, args
            # swap 은 올리기 직전에 다른 작업자가 같은 태그의 Release 를 바꿔 놓은 것이다.
            if state.get("swap"):
                swap = state.pop("swap")
                state["releases"] = [r for r in state["releases"] if r["tag_name"] != swap["tag_name"]] + [swap]
                save()
            target = release(number)
            if name in [asset["name"] for asset in target["assets"]]:
                sys.exit("HTTP 422: already_exists")
            state["next_asset"] += 1
            target["assets"].append({"id": state["next_asset"], "name": name})
            save()
            # silent 은 첨부는 생겼지만 올리기 응답의 본문이 빈 경우다.
            if name != state.get("silent"):
                print(json.dumps(target["assets"][-1]))
            # doubled 는 응답에 그 첨부와 함께 다른 값이 하나 더 붙어 온 경우다.
            if name == state.get("doubled"):
                print(json.dumps({"message": "extra"}))
            sys.exit(0)
        path = [arg for arg in args[1:] if arg.startswith("repos/")][0]
        assert path.startswith("repos/owner/repo/releases"), path
        rest = path[len("repos/owner/repo/releases"):]
        if method == "GET" and rest.startswith("?"):
            said("gh api list")
            assert "--paginate" in args, args
            fail("list")
            # 다른 버전의 Release 로 첫 쪽을 채운다. 찾는 것은 둘째 쪽에 있다.
            print(json.dumps([{"id": 1, "tag_name": "v1.0.0", "draft": False}, {"id": 2, "tag_name": "v9.9.9-rc1", "draft": True}]))
            print(json.dumps(state["releases"]))
        elif method == "POST" and rest == "":
            said("gh api create")
            fields = dict(arg.split("=", 1) for arg in args if "=" in arg and not arg.startswith("repos/"))
            assert fields["draft"] == "true", fields
            state["releases"].append({"id": 7, "tag_name": fields["tag_name"], "draft": True, "assets": []})
            save()
            print(json.dumps({"id": 7}))
        elif method == "GET" and re.fullmatch(r"/[0-9]+", rest):
            said("gh api view " + rest[1:])
            held = release(rest[1:])
            # publish_at_view 는 이 Release 를 몇 번째로 볼 때, 그 바로 앞에서 다른 작업자가 공개한 것이다.
            state["views"] = state.get("views", 0) + 1
            if state["views"] == state.get("publish_at_view"):
                held["draft"] = False
            # retag_at_view 는 같은 차례에 다른 작업자가 이 초안의 태그를 바꾼 것이다.
            if state["views"] == state.get("retag_at_view"):
                held["tag_name"] = "v0.0.1"
            # tamper_at_view 는 같은 차례에 다른 작업자가 첨부를 더하거나, 지우거나, 같은 이름의 다른 첨부로 바꾼 것이다.
            if state["views"] == state.get("tamper_at_view"):
                kind = state["tamper"]
                if kind in ("delete", "replace"):
                    gone = held["assets"].pop(0)
                if kind in ("add", "replace"):
                    state["next_asset"] += 1
                    held["assets"].append({"id": state["next_asset"], "name": gone["name"] if kind == "replace" else "payload.bin"})
            save()
            print(json.dumps({**held, "upload_url": f"https://uploads.example.test/repos/owner/repo/releases/{held['id']}/assets{{?name,label}}"}))
        elif method == "DELETE" and re.fullmatch(r"/assets/[0-9]+", rest):
            asset = int(rest.rsplit("/", 1)[1])
            owner = [r for r in state["releases"] if asset in [a["id"] for a in r["assets"]]]
            if not owner:
                sys.exit("HTTP 404")
            said(f"gh api delete {owner[0]['id']}")
            owner[0]["assets"] = [a for a in owner[0]["assets"] if a["id"] != asset]
            save()
        elif method == "GET" and re.fullmatch(r"/[0-9]+/assets\\?per_page=100", rest):
            number = rest[1:].split("/")[0]
            said("gh api assets " + number)
            assert "--paginate" in args, args
            print(json.dumps(release(number)["assets"]))
            fail("assets")
        elif method == "PATCH" and re.fullmatch(r"/[0-9]+", rest):
            said("gh api publish " + rest[1:])
            assert "draft=false" in args, args
            release(rest[1:])["draft"] = False
            save()
        else:
            sys.exit(f"가짜 gh 가 모르는 호출: {args}")
        """)

    def release_step(self, releases: list[dict], leftover: tuple[str, ...] = (), fail: dict | None = None, swap: dict | None = None, tag: str = "v9.9.9", publish_at_view: int = 0, retag_at_view: int = 0, tamper: tuple[str, int] = ("", 0), silent: str = "", doubled: str = "") -> tuple[int, list[str], list[dict]]:
        """releases 가 원격에 있을 때 공개 단계의 종료 코드, 부른 명령, 끝난 뒤의 Release 들.
        leftover 는 초안에 남아 있던 첨부, fail 은 실패시킬 조회와 그 종료 코드, swap 은 올리기 직전에 같은 태그로 바뀌어 들어온 Release,
        publish_at_view 는 붙든 Release 를 몇 번째로 볼 때 그 바로 앞에서 다른 작업자가 공개했는가다. retag_at_view 는 같은 차례에 태그를 바꿨는가다.
        tamper 는 첨부를 어떻게("add", "delete", "replace") 몇 번째로 볼 때 바꿨는가다.
        첨부는 넣을 때 이름으로 적고, 돌려줄 때는 이름과 id 로 적는다. 이어진 지우기와 올리기는 "delete N xM", "upload N xM" 한 줄씩으로 줄인다.
        지우기, 올리기, 공개는 하나하나가 바로 앞에서 그 Release 를 다시 본다. 그 조회는 여기서 확인하고 부른 명령에서는 뺀다."""
        body = [body for _, body in publish_steps() if "gh api --method PATCH" in body][0]
        self.assertIsNotNone(shutil.which("jq"), "워크플로가 gh 의 답을 jq 로 거른다")
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "log"
            numbered = iter(range(100, 200))
            attach = lambda names: [{"id": next(numbered), "name": name} for name in names]  # noqa: E731
            held = [{**release, "tag_name": tag, "assets": attach(leftover)} for release in releases]
            state = {"releases": held, "fail": fail or {}, "next_asset": 200, "publish_at_view": publish_at_view, "retag_at_view": retag_at_view, "tamper": tamper[0], "tamper_at_view": tamper[1], "silent": silent, "doubled": doubled}
            if swap:
                state["swap"] = {**swap, "tag_name": tag, "assets": attach(swap["assets"])}
            (Path(tmp) / "state.json").write_text(json.dumps(state), encoding="utf-8")
            (Path(tmp) / "gh").write_text(self.FAKE_GH, encoding="utf-8")
            (Path(tmp) / "git").write_text(f'#!/bin/sh\necho "git $1" >> "{log}"\n', encoding="utf-8")
            for name in ("gh", "git"):
                (Path(tmp) / name).chmod(0o755)
            (Path(tmp) / "bin").mkdir()
            for name in (*Integrity.NAMES, "bcode"):
                (Path(tmp) / "bin" / name).write_bytes(b"")
            (Path(tmp) / "SHA256SUMS").write_bytes(b"")
            # 워크플로가 레포의 scripts/upload_answer.py 로 올리기 응답을 판정하므로, 단계를 돌리는 폴더에 같은 자리로 둔다.
            (Path(tmp) / "scripts").mkdir()
            shutil.copy(UploadAnswer.SCRIPT, Path(tmp) / "scripts" / "upload_answer.py")
            env = {**os.environ, "PATH": f"{tmp}{os.pathsep}{os.environ['PATH']}", "GITHUB_REF_NAME": f"src-{tag}", "GITHUB_SHA": "abc", "RUNNER_TEMP": tmp}
            env["GITHUB_REPOSITORY"] = "owner/repo"
            r = run_step(script_of(body), env, tmp)
            after = json.loads((Path(tmp) / "state.json").read_text(encoding="utf-8"))["releases"]
            calls: list[str] = []
            moved: dict[str, int] = {}
            logged = log.read_text(encoding="utf-8").split("\n")[:-1]
            changes = ("gh api delete ", "gh api upload ", "gh api publish ")
            for before, call in zip(["", *logged], logged):
                if call.startswith(changes):
                    self.assertEqual(f"gh api view {call.split()[-1]}", before, f"{call} 바로 앞에서 초안인지 보지 않았다")
            guards = {at for at, call in enumerate(logged[:-1]) if call.startswith("gh api view ") and logged[at + 1].startswith(changes)}
            for call in [*(call for at, call in enumerate(logged) if at not in guards), ""]:
                if call.startswith(("gh api delete ", "gh api upload ")):
                    moved[call] = moved.get(call, 0) + 1
                    continue
                calls += [f"{what.removeprefix('gh api ')} x{count}" for what, count in sorted(moved.items())]
                moved = {}
                calls.append(call)
            return r.returncode, calls[:-1], after

    DRAFT, PUBLISHED = {"id": 5, "draft": True}, {"id": 5, "draft": False}
    NINE = sorted([*Integrity.NAMES, "bcode", "SHA256SUMS"])

    @staticmethod
    def names(release: dict) -> list[str]:
        return sorted(asset["name"] for asset in release["assets"])

    @staticmethod
    def fill(number: int, replaced: int = 0) -> list[str]:
        """붙든 초안을 보고, 같은 이름의 첨부를 지우고, 아홉 파일을 올리고, 첨부를 다시 세고, 공개한다. 모두 id 로 한다.
        공개 바로 앞의 조회는 release_step 이 확인하고 뺀다."""
        listed = f"gh api assets {number}"
        deleted = [f"delete {number} x{replaced}"] if replaced else []
        return [f"gh api view {number}", listed, *deleted, f"upload {number} x9", listed, f"gh api publish {number}"]

    def test_a_rerun_picks_up_where_the_release_stopped(self):
        status, calls, after = self.release_step([])
        self.assertEqual((0, ["git push", "gh api list", "git ls-remote", "gh api create", *self.fill(7)]), (status, calls))
        self.assertEqual([(7, "v9.9.9", False, self.NINE)], [(r["id"], r["tag_name"], r["draft"], self.names(r)) for r in after])
        self.assertEqual((0, ["git push", "gh api list", *self.fill(5)]), self.release_step([self.DRAFT])[:2])
        status, calls, after = self.release_step([self.DRAFT], leftover=("bcode", "SHA256SUMS"))
        self.assertEqual((0, ["git push", "gh api list", *self.fill(5, replaced=2)]), (status, calls), "올리다 만 초안")
        self.assertEqual(self.NINE, self.names(after[0]))
        self.assertTrue(all(asset["id"] > 200 for asset in after[0]["assets"]), "남아 있던 같은 이름의 첨부는 이번에 올린 것으로 바뀐다")
        self.assertEqual((0, ["git push", "gh api list"]), self.release_step([self.PUBLISHED])[:2], "공개된 Release 의 파일은 바꾸지 않는다")

    def test_a_failed_lookup_of_the_release_is_not_read_as_no_release(self):
        """24차 리뷰 7번. 조회가 통신이나 인증 오류로 실패해도 Release 가 없다고 보고 새 초안을 만들어 공개했다."""
        for code in (1, 2, 4):
            status, calls, _ = self.release_step([self.PUBLISHED], fail={"list": code})
            self.assertNotEqual(0, status, code)
            self.assertEqual(["git push", "gh api list"], calls, code)

    def test_two_releases_for_one_tag_are_not_published(self):
        status, calls, _ = self.release_step([self.DRAFT, {"id": 6, "draft": True}])
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list"], calls)

    def test_a_draft_that_holds_a_file_this_run_did_not_upload_is_not_published(self):
        """24차 리뷰 8번. 올릴 파일과 이름이 같은 첨부만 바뀐다. 이전 작업이 초안에 남긴 다른 파일까지 공개했다."""
        status, calls, after = self.release_step([self.DRAFT], leftover=("payload.bin",))
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", *self.fill(5)[:-1]], calls)
        self.assertTrue(after[0]["draft"])
        self.assertIn("payload.bin", self.names(after[0]), "무엇인지 모르는 첨부는 지우지 않는다")

    def test_an_asset_listing_that_fails_after_printing_every_name_is_not_published(self):
        """25차 리뷰 6번. 첨부 이름을 다 낸 뒤 실패한 조회를 뒤따르는 sort 의 성공이 가렸다."""
        status, calls, after = self.release_step([self.DRAFT], leftover=tuple(self.NINE), fail={"assets": 1})
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5"], calls)
        self.assertEqual(self.NINE, self.names(after[0]), "이름은 다 맞았다. 멈춘 까닭은 조회의 실패다")
        self.assertTrue(after[0]["draft"])

    def test_a_draft_swapped_for_another_under_the_same_tag_is_not_published(self):
        """25차 리뷰 7번. 검증한 초안과 공개하는 초안을 각각 태그로 찾았다. 그 사이에 바뀐 초안이 공개됐다."""
        status, calls, after = self.release_step([self.DRAFT], swap={"id": 8, "draft": True, "assets": ["payload.bin"]})
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x1"], calls, "붙든 초안이 사라졌다")
        self.assertEqual([(8, True, ["payload.bin"])], [(r["id"], r["draft"], self.names(r)) for r in after], "바뀌어 들어온 초안은 건드리지도 공개하지도 않는다")

    def test_a_release_swapped_in_under_the_same_tag_keeps_its_own_files(self):
        """26차 리뷰 4번. 올리기를 태그로 해서, 그 사이에 같은 태그로 들어온 공개된 Release 의 첨부를 지우고 덮어썼다."""
        theirs = {"id": 8, "draft": False, "assets": self.NINE}
        status, calls, after = self.release_step([self.DRAFT], swap=theirs)
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x1"], calls)
        self.assertEqual([8], [release["id"] for release in after])
        self.assertEqual(list(range(100, 109)), [asset["id"] for asset in after[0]["assets"]], "그 Release 의 첨부는 하나도 바뀌지 않았다")

    def test_a_draft_published_by_someone_else_midway_keeps_its_files(self):
        """27차 리뷰 5번. 초안인지는 처음에 한 번만 봤다. 그 뒤에 같은 id 의 초안이 공개되면 공개본의 첨부를 지우고 다시 올렸다."""
        old = list(range(100, 109))
        # 본 차례: 1 은 처음, 2 는 첫 지우기 앞, 3 은 첫 올리기 앞, 4 는 둘째 지우기 앞이다.
        for at, changed in ((2, []), (3, ["delete 5 x1"]), (4, ["delete 5 x1", "upload 5 x1"])):
            status, calls, after = self.release_step([self.DRAFT], leftover=tuple(self.NINE), publish_at_view=at)
            self.assertNotEqual(0, status, at)
            self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", *changed, "gh api view 5"], calls, at)
            self.assertFalse(after[0]["draft"], at)
            kept = [asset["id"] for asset in after[0]["assets"] if asset["id"] in old]
            self.assertEqual(9 - (1 if changed else 0), len(kept), f"{at}: 공개된 뒤에는 첨부를 하나도 지우지 않는다")
        status, calls, after = self.release_step([self.DRAFT], publish_at_view=11)
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x9", "gh api assets 5", "gh api view 5"], calls, "공개 직전에 한 번 더 본다")

    def test_a_draft_retagged_while_its_files_were_counted_is_not_published(self):
        """28차 리뷰 5번. 초안인지를 첨부를 세기 전에 봤다. 세는 동안 태그가 바뀌면 바뀐 태그의 Release 를 공개했다."""
        status, calls, after = self.release_step([self.DRAFT], retag_at_view=11)
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x9", "gh api assets 5", "gh api view 5"], calls)
        self.assertEqual([("v0.0.1", True)], [(r["tag_name"], r["draft"]) for r in after], "태그가 바뀐 초안은 공개하지 않는다")

    def test_a_draft_whose_files_changed_after_they_were_counted_is_not_published(self):
        """29차 리뷰 1번. 공개 직전 조회는 초안인지와 태그만 봤다. 첨부를 센 뒤 더하거나 지우거나 같은 이름으로 바꾼 초안이 공개됐다."""
        for kind in ("add", "delete", "replace"):
            status, calls, after = self.release_step([self.DRAFT], tamper=(kind, 11))
            self.assertNotEqual(0, status, kind)
            self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x9", "gh api assets 5", "gh api view 5"], calls, kind)
            self.assertTrue(after[0]["draft"], f"{kind}: 공개 직전 조회의 첨부가 이번에 올린 것과 다르면 공개하지 않는다")

    def test_an_empty_upload_answer_stops_before_publishing(self):
        """30차 리뷰. 올리기 응답이 비어도 성공으로 넘어갔다. 그 첨부를 공개 직전 조회 전에 누가 지우면 올린 목록과 남은 목록이 같아져,
        첨부가 빠진 Release 가 공개됐다. 지우는 것은 처음 올린 첨부이므로 그 첨부의 응답을 비운다."""
        first = sorted((*Integrity.NAMES, "bcode"))[0]
        status, calls, after = self.release_step([self.DRAFT], silent=first, tamper=("delete", 11))
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x1"], calls, "응답이 빈 첫 올리기에서 바로 멈춘다")
        self.assertTrue(after[0]["draft"], "올리기 응답이 그 첨부가 아니면 공개하지 않는다")

    def test_an_upload_answer_with_more_than_one_value_stops(self):
        """31차 리뷰. 응답에 맞는 첨부와 다른 값이 함께 있으면 맞는 것만 남겨 넘어갔다. JSON 값은 정확히 하나여야 한다."""
        first = sorted((*Integrity.NAMES, "bcode"))[0]
        status, calls, after = self.release_step([self.DRAFT], doubled=first)
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api list", "gh api view 5", "gh api assets 5", "upload 5 x1"], calls)
        self.assertTrue(after[0]["draft"])

    def test_a_tag_with_a_double_quote_is_looked_up_as_text(self):
        """25차 리뷰 8번. 태그를 jq 식에 끼워 넣어, 큰따옴표가 든 태그에서 조회가 구문 오류로 끝났다."""
        tag = 'v1"rc'
        status, calls, after = self.release_step([self.DRAFT], tag=tag)
        self.assertEqual((0, ["git push", "gh api list", *self.fill(5)]), (status, calls))
        self.assertEqual([(tag, False)], [(release["tag_name"], release["draft"]) for release in after])

    def test_the_preflight_says_how_to_resume_when_the_tag_is_already_there(self):
        self.assertIn("Re-run failed jobs", job("preflight"))

class UploadAnswer(unittest.TestCase):
    """32·33차 리뷰. 올리기 응답의 id 는 JSON 정수 표기의 양의 정수여야 한다. jq 는 NaN, Infinity 를 숫자로 받고
    큰 정수를 소수로 다뤄, 워크플로는 이 판정을 scripts/upload_answer.py 에 맡긴다. 그 스크립트를 응답 꼴마다 돌린다."""

    SCRIPT = WORKFLOW.parent.parent.parent / "scripts" / "upload_answer.py"

    def test_the_workflow_asks_the_script(self):
        self.assertIn('| python3 scripts/upload_answer.py "$name"', WORKFLOW.read_text(encoding="utf-8"))

    def test_only_one_attachment_with_a_whole_positive_id_passes(self):
        cases = {
            '{"id":7,"name":"a"}': "7 a",
            '{"id":NaN,"name":"a"}': "",
            '{"id":Infinity,"name":"a"}': "",
            '{"id":-Infinity,"name":"a"}': "",
            '{"id":1.5,"name":"a"}': "",
            '{"id":7.0,"name":"a"}': "",
            '{"id":7e0,"name":"a"}': "",
            '{"id":9007199254740993.0000001,"name":"a"}': "",
            '{"id":0,"name":"a"}': "",
            '{"id":-3,"name":"a"}': "",
            '{"id":true,"name":"a"}': "",
            '{"id":"7","name":"a"}': "",
            '{"id":7,"name":"b"}': "",
            '[{"id":7,"name":"a"}]': "",
            '{"id":7,"name":"a"}{"message":"extra"}': "",
            "": "",
            '{"id":9007199254740993,"name":"a"}': "9007199254740993 a",
            '{"id":7,"name":"a","size":1.5}': "7 a",
            '{"id":7,"name":"a","size":NaN}': "",
        }
        for answer, expected in cases.items():
            out = subprocess.run([sys.executable, str(self.SCRIPT), "a"], input=answer.encode(), capture_output=True, check=True)
            self.assertEqual(expected, out.stdout.decode().strip(), answer)

    def test_a_reply_that_is_not_utf8_does_not_pass(self):
        """34차 리뷰. 표준 입력을 로케일로 풀면 잘못된 UTF-8 이 대리 문자로 바뀌어 JSON 검사를 통과할 수 있었다."""
        out = subprocess.run([sys.executable, str(self.SCRIPT), "a"], input=b'{"id":7,"name":"a","x":"' + bytes([0xFF]) + b'"}', capture_output=True, check=True)
        self.assertEqual(b"", out.stdout.strip())


class VerifyRelease(unittest.TestCase):
    """scripts/verify_release.sh --local 을 가짜 배포에 돌린다. 출처 증명(gh)만 가짜로 통과시킨다."""

    FILES = ("bcode-Darwin-arm64", "bcode-Darwin-x86_64", "bcode-Linux-aarch64", "bcode-Linux-x86_64", "bcode-Windows-arm64.exe", "bcode-Windows-x64.exe", "bcode.exe")

    def verify(self, tamper=lambda repo: None, gh_exit=0, source=lambda repo: None):
        root = WORKFLOW.parents[2]
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "PATH": f"{tmp}{os.pathsep}{os.environ['PATH']}"}

            def git(*args):
                out = subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.com", *args], check=True, capture_output=True, text=True, env=env)
                return out.stdout.strip()

            for name in ("launcher/bcode.sh", "scripts/verify_release.sh", "rules/rules.toml", ".claude-plugin/marketplace.json"):
                (repo / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(root / name, repo / name)
            source(repo)
            git("init", "-q")
            git("add", "-A")
            git("commit", "-qm", "src")
            git("tag", "src-v9.9.9")
            said = {"version": "9.9.9", "commit": git("rev-parse", "HEAD"), "rules_sha256": hashlib.sha256((repo / "rules/rules.toml").read_bytes()).hexdigest()}
            (repo / "bin").mkdir()
            shutil.copy(root / "launcher/bcode.sh", repo / "bin/bcode")
            for name in self.FILES:
                (repo / "bin" / name).write_text(f"#!/bin/sh\necho '{json.dumps(said)}'\n", encoding="utf-8")
                (repo / "bin" / name).chmod(0o644 if name.endswith(".exe") else 0o755)
            path = repo / ".claude-plugin/marketplace.json"
            data = json.loads(path.read_text(encoding="utf-8"))
            for plugin in data["plugins"]:
                plugin["source"] = "./"
            path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            tamper(repo)
            git("add", "-A", "--force")
            git("commit", "-qm", "release")
            git("tag", "v9.9.9")
            gh = Path(tmp) / "gh"
            gh.write_text(f"#!/bin/sh\nexit {gh_exit}\n", encoding="utf-8")
            gh.chmod(0o755)
            return subprocess.run([str(repo / "scripts/verify_release.sh"), "--local", "v9.9.9"], capture_output=True, text=True, env=env)

    def test_an_honest_release_passes(self):
        r = self.verify()
        self.assertEqual(0, r.returncode, r.stdout + r.stderr)

    def test_every_kind_of_tampering_fails(self):
        def append(name, text):
            def tamper(repo):
                path = repo / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text((path.read_text(encoding="utf-8") if path.exists() else "") + text, encoding="utf-8")
            return tamper

        def says(key, value):
            def tamper(repo):
                for name in self.FILES:
                    path = repo / "bin" / name
                    path.write_text(re.sub(rf'"{key}": "[^"]*"', f'"{key}": "{value}"', path.read_text(encoding="utf-8")), encoding="utf-8")
            return tamper

        for why, tamper in {
            "선택 스크립트": append("bin/bcode", "# x\n"),
            "bin 에 더한 파일": append("bin/extra", "x"),
            "bin 에서 뺀 파일": lambda repo: (repo / "bin/bcode.exe").unlink(),
            "규칙": append("rules/rules.toml", "# x\n"),
            "bin 밖에 더한 파일": append("hooks/x.py", "x"),
            "marketplace 의 다른 값": lambda repo: append(".claude-plugin/marketplace.json", " ")(repo),
            "다른 커밋": says("commit", "0" * 40),
            "다른 규칙 해시": says("rules_sha256", "0" * 64),
            "다른 버전": says("version", "9.9.8"),
        }.items():
            with self.subTest(why):
                self.assertEqual(1, self.verify(tamper).returncode)

    def test_a_file_without_an_attestation_fails_before_it_is_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            ran = Path(tmp) / "ran"

            def leaves_a_mark(repo):
                for name in self.FILES:
                    path = repo / "bin" / name
                    path.write_text(path.read_text(encoding="utf-8") + f"touch '{ran}'\n", encoding="utf-8")

            self.assertEqual(0, self.verify(leaves_a_mark).returncode)
            self.assertTrue(ran.exists(), "통과할 때는 실행해 버전을 묻는다")
            ran.unlink()
            self.assertEqual(1, self.verify(leaves_a_mark, gh_exit=1).returncode)
            self.assertFalse(ran.exists())

    def test_a_tree_that_still_points_at_another_version_fails(self):
        def old_ref(repo):
            path = repo / ".claude-plugin/marketplace.json"
            data = json.loads(path.read_text(encoding="utf-8"))
            for plugin in data["plugins"]:
                plugin["source"] = {"source": "github", "repo": "x/y", "ref": "v0.0.1"}
            path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

        self.assertEqual(1, self.verify(old_ref, source=old_ref).returncode)


class Launcher(unittest.TestCase):
    def test_nothing_is_looked_up_on_the_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            uname = os.uname()
            for folder, says in (("bin", "mine"), ("planted", "planted")):
                (Path(tmp) / folder).mkdir()
                file = Path(tmp) / folder / f"bcode-{uname.sysname}-{uname.machine}"
                file.write_text(f"#!/bin/sh\necho {says}\n", encoding="utf-8")
                file.chmod(0o755)
            shutil.copy(WORKFLOW.parents[2] / "launcher/bcode.sh", Path(tmp) / "bin/bcode")
            env = {**os.environ, "PATH": f"{tmp}/planted{os.pathsep}{os.environ['PATH']}"}
            r = subprocess.run(["sh", "bcode"], cwd=Path(tmp) / "bin", env=env, capture_output=True, text=True)
            self.assertEqual("mine\n", r.stdout, r.stderr)



if __name__ == "__main__":
    unittest.main()
