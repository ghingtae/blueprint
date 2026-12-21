"""배포 워크플로의 순서를 글로 확인한다. 워크플로는 태그를 밀어야 돌므로 여기서는 돌려 보지 못한다."""
from __future__ import annotations

import os
import re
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


if __name__ == "__main__":
    unittest.main()
