"""배포 워크플로의 순서를 글로 확인한다. 워크플로는 태그를 밀어야 돌므로 여기서는 돌려 보지 못한다."""
from __future__ import annotations

import re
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


if __name__ == "__main__":
    unittest.main()
