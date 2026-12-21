"""배포 워크플로의 순서를 글로 확인한다. 워크플로는 태그를 밀어야 돌므로 여기서는 돌려 보지 못한다."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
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
    def position(self, needle: str) -> int:
        found = [i for i, (_, body) in enumerate(publish_steps()) if needle in body]
        self.assertTrue(found, f"{needle!r} 를 쓰는 단계가 없다")
        return found[0]

    def test_nothing_is_published_before_the_local_tree_is_verified(self):
        """4차 리뷰 18번. 태그와 Release 를 올린 뒤에 검증하면 검증이 실패해도 사용자는 이미 받을 수 있다."""
        verified = self.position("scripts/verify_release.sh --local")
        self.assertLess(verified, self.position("git push origin"))
        self.assertLess(verified, self.position("gh release create"))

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
                # GitHub Actions 가 run 단계를 돌리는 방식이다.
                r = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script], env=env, capture_output=True, text=True)
            self.assertEqual(expected, r.returncode, f"git ls-remote 종료 코드 {git_exit}: {r.stderr}")


def run_step(script: str, env: dict, cwd: str | None = None) -> subprocess.CompletedProcess:
    """GitHub Actions 가 run 단계를 돌리는 방식으로 돌린다."""
    return subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script], env=env, cwd=cwd, capture_output=True, text=True)


def script_of(step: str) -> str:
    return textwrap.dedent(step[step.index("run: |\n") + len("run: |\n"):])


def job(name: str) -> str:
    text = WORKFLOW.read_text(encoding="utf-8")
    start = text.index(f"\n  {name}:\n")
    following = re.search(r"\n  [a-z]+:\n", text[start + 1:])
    return text[start:start + 1 + following.start()] if following else text[start:]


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
        pairs = re.findall(r"- \{ target: (\S+), os: \S+, name: (\S+) \}", build)
        self.assertEqual(6, len(pairs))
        for target, name in pairs:
            self.assertIn(f"      {target}: ${{{{ steps.sha256.outputs.{target} }}}}\n", build)
            self.assertIn(f"${{{{ needs.build.outputs.{target} }}}}  {name}\n", step)
        self.assertIn("      sha256: ${{ steps.sha256.outputs.sha256 }}\n", selector)
        self.assertIn("${{ needs.selector.outputs.sha256 }}  bcode.exe\n", step)

    def test_the_rebuild_is_compared_with_the_same_hash_not_with_a_download(self):
        reproduce = job("reproduce")
        self.assertNotIn("download-artifact", reproduce)
        self.assertIn("needs.build.outputs[matrix.target]", reproduce)
        self.assertIn("sha256sum --check", reproduce)

    def run_check(self, files: dict[str, bytes], expected: dict[str, str]) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "bin").mkdir()
            for name, data in files.items():
                (Path(tmp) / "bin" / name).parent.mkdir(exist_ok=True)
                (Path(tmp) / "bin" / name).write_bytes(data)
            lines = "".join(f"{expected.get(name, hashlib.sha256(name.encode()).hexdigest())}  {name}\n" for name in self.NAMES)
            env = {**os.environ, "EXPECTED": lines, "RUNNER_TEMP": tmp}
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

    def test_no_later_step_counts_files_in_a_way_that_skips_hidden_ones(self):
        for _, body in publish_steps():
            self.assertIsNone(re.search(r"\$\(ls [^)]*\| wc -l\)", body), body)


class Retry(unittest.TestCase):
    """23차 리뷰 10번. 태그를 민 뒤 Release 가 실패하면 publish 를 다시 돌려도 새 커밋이 기존 태그와 부딪혔다."""

    def test_the_release_commit_is_the_same_commit_on_every_run(self):
        commit = [body for _, body in publish_steps() if "git commit" in body]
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
            self.assertEqual(hashes[0], hashes[1])

    def test_the_release_is_made_as_a_draft_filled_and_only_then_published(self):
        steps = [body for _, body in publish_steps() if "gh release" in body and "verify_release" not in body]
        self.assertEqual(1, len(steps))
        body = steps[0]
        order = [body.index(needle) for needle in ("git push origin", "gh release create", "--draft", "gh release upload", "--clobber", "gh release view", "gh release edit")]
        self.assertEqual(sorted(order), order)
        self.assertIn("--draft=false", body)

    FAKE_GH = textwrap.dedent("""\
        #!/usr/bin/env python3
        # 가짜 gh. 부른 명령을 적고, 조회에는 state.json 의 답을 --jq 필터(진짜 jq)에 통과시켜 돌려준다.
        import json, os, pathlib, subprocess, sys
        here = pathlib.Path(__file__).parent
        state = json.loads((here / "state.json").read_text())
        args = sys.argv[1:]
        with open(here / "log", "a") as log:
            log.write("gh " + " ".join(args[:2] if args[0] == "release" else args[:1]) + "\\n")
        def answer(pages):
            if state.get("fail"):
                sys.exit(state["fail"])
            for page in pages:
                r = subprocess.run(["jq", "-r", args[args.index("--jq") + 1]], input=json.dumps(page), text=True, capture_output=True)
                sys.stdout.write(r.stdout)
                if r.returncode:
                    sys.exit(r.stderr)
        if args[0] == "api":
            assert "--paginate" in args and args[2].startswith("repos/owner/repo/releases"), args
            answer(state["pages"])
        elif args[:2] == ["release", "view"]:
            answer([{"assets": [{"name": name} for name in state["assets"]]}])
        elif args[:2] == ["release", "upload"]:
            names = [os.path.basename(arg) for arg in args[3:] if not arg.startswith("--")]
            state["assets"] = sorted(set(state["assets"]) | set(names))
            (here / "state.json").write_text(json.dumps(state))
        """)

    def release_step(self, releases: list[dict], leftover: tuple[str, ...] = (), fail: int = 0) -> tuple[int, list[str]]:
        """releases 가 원격에 있을 때 공개 단계의 종료 코드와 부른 명령. leftover 는 초안에 남아 있던 첨부, fail 은 조회의 종료 코드."""
        body = [body for _, body in publish_steps() if "gh release create" in body][0]
        self.assertIsNotNone(shutil.which("jq"), "가짜 gh 가 --jq 필터를 jq 로 돌린다")
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "log"
            # 다른 버전의 Release 로 첫 쪽을 채운다. 찾는 것은 둘째 쪽에 있다.
            pages = [[{"tag_name": "v1.0.0", "draft": False}, {"tag_name": "v9.9.9-rc1", "draft": True}], releases]
            (Path(tmp) / "state.json").write_text(json.dumps({"pages": pages, "assets": list(leftover), "fail": fail}), encoding="utf-8")
            (Path(tmp) / "gh").write_text(self.FAKE_GH, encoding="utf-8")
            (Path(tmp) / "git").write_text(f'#!/bin/sh\necho "git $1" >> "{log}"\n', encoding="utf-8")
            for name in ("gh", "git"):
                (Path(tmp) / name).chmod(0o755)
            (Path(tmp) / "bin").mkdir()
            for name in (*Integrity.NAMES, "bcode"):
                (Path(tmp) / "bin" / name).write_bytes(b"")
            (Path(tmp) / "SHA256SUMS").write_bytes(b"")
            env = {**os.environ, "PATH": f"{tmp}{os.pathsep}{os.environ['PATH']}", "GITHUB_REF_NAME": "src-v9.9.9", "GITHUB_SHA": "abc", "RUNNER_TEMP": tmp}
            env["GITHUB_REPOSITORY"] = "owner/repo"
            r = run_step(script_of(body), env, tmp)
            return r.returncode, log.read_text(encoding="utf-8").split("\n")[:-1]

    DRAFT, PUBLISHED = {"tag_name": "v9.9.9", "draft": True}, {"tag_name": "v9.9.9", "draft": False}
    FILL = ["gh release upload", "gh release view", "gh release edit"]

    def test_a_rerun_picks_up_where_the_release_stopped(self):
        self.assertEqual((0, ["git push", "gh api", "gh release create", *self.FILL]), self.release_step([]))
        self.assertEqual((0, ["git push", "gh api", *self.FILL]), self.release_step([self.DRAFT]))
        self.assertEqual((0, ["git push", "gh api", *self.FILL]), self.release_step([self.DRAFT], leftover=("bcode", "SHA256SUMS")), "올리다 만 초안")
        self.assertEqual((0, ["git push", "gh api"]), self.release_step([self.PUBLISHED]), "공개된 Release 의 파일은 바꾸지 않는다")

    def test_a_failed_lookup_of_the_release_is_not_read_as_no_release(self):
        """24차 리뷰 7번. 조회가 통신이나 인증 오류로 실패해도 Release 가 없다고 보고 새 초안을 만들어 공개했다."""
        for code in (1, 2, 4):
            status, calls = self.release_step([self.PUBLISHED], fail=code)
            self.assertNotEqual(0, status, code)
            self.assertEqual(["git push", "gh api"], calls, code)

    def test_two_releases_for_one_tag_are_not_published(self):
        status, calls = self.release_step([self.DRAFT, self.DRAFT])
        self.assertNotEqual(0, status)
        self.assertEqual(["git push", "gh api"], calls)

    def test_a_draft_that_holds_a_file_this_run_did_not_upload_is_not_published(self):
        """24차 리뷰 8번. 올릴 파일과 이름이 같은 첨부만 바뀐다. 이전 작업이 초안에 남긴 다른 파일까지 공개했다."""
        status, calls = self.release_step([self.DRAFT], leftover=("payload.bin",))
        self.assertNotEqual(0, status)
        self.assertNotIn("gh release edit", calls)

    def test_the_preflight_says_how_to_resume_when_the_tag_is_already_there(self):
        self.assertIn("Re-run failed jobs", job("preflight"))


if __name__ == "__main__":
    unittest.main()
