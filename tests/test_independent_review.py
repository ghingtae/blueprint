"""리뷰 스크립트를 가짜 codex 로 돌린다. 진짜 모델은 부르지 않는다."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "skills/independent-review/scripts/review.sh"
FAKE = """#!/bin/sh
[ "$1" = login ] && exit 0
while [ $# -gt 0 ]; do
  case "$1" in --cd) cd "$2" ;; --sandbox) box="$2" ;; -o) out="$2" ;; esac
  shift
done
[ -n "$FAKE_ERROR" ] && { echo "$FAKE_ERROR"; exit 1; }
echo 깨뜨림 > a.txt
echo 새로 > node_modules/new
printf '{"at":"%s","head":"%s","box":"%s","dep":"%s","merge_ready":%s}' "$PWD" "$(git rev-parse HEAD)" "$box" "$(cat node_modules/dep)" "${FAKE_READY:-false}" > "$out"
"""


class IndependentReview(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        codex = self.dir / "bin/codex"
        codex.parent.mkdir()
        codex.write_text(FAKE)
        codex.chmod(0o755)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env |= {"PATH": f"{codex.parent}:{os.environ['PATH']}", "GIT_CONFIG_GLOBAL": os.devnull, "TMPDIR": str(self.dir)}
        self.repo = self.dir / "repo"
        self.git("init", "-q", "-b", "main", str(self.repo), cwd=self.dir)
        (self.repo / ".gitignore").write_text("node_modules\n")
        (self.repo / "node_modules").mkdir()
        (self.repo / "node_modules/dep").write_text("깔린 것")
        for text in ("하나", "둘"):
            (self.repo / "a.txt").write_text(text)
            self.git("add", "-A")
            self.git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", text)
        (self.dir / "goal").write_text("목표")

    def git(self, *args, cwd=None):
        return subprocess.run(["git", *args], cwd=cwd or self.repo, env=self.env, check=True, capture_output=True, text=True).stdout.strip()

    def review(self, **env):
        out = self.dir / "out.json"
        args = ["bash", str(SCRIPT), "--repo", str(self.repo), "--base", "HEAD~1", "--goal-file", str(self.dir / "goal"), "--out", str(out)]
        return subprocess.run(args, env=self.env | env, capture_output=True, text=True), out

    def test_the_reviewer_can_build_in_a_copy_and_the_repo_stays_as_it_was(self):
        r, out = self.review()
        self.assertEqual(0, r.returncode, r.stderr)
        seen = json.loads(out.read_text())
        self.assertEqual(self.git("rev-parse", "HEAD"), seen["head"])
        self.assertEqual(("workspace-write", "깔린 것"), (seen["box"], seen["dep"]))
        self.assertNotEqual(self.repo.resolve(), Path(seen["at"]).resolve())
        self.assertFalse(Path(seen["at"]).exists(), "사본을 지운다")
        self.assertEqual("둘", (self.repo / "a.txt").read_text())
        self.assertTrue((self.repo / "node_modules/dep").is_file(), "원본의 패키지는 그대로다")
        self.assertFalse((self.repo / "node_modules/new").exists())

    def test_a_usage_limit_is_told_apart_from_other_failures(self):
        self.assertEqual(5, self.review(FAKE_ERROR="You've hit your usage limit.")[0].returncode)
        self.assertEqual(4, self.review(FAKE_ERROR="boom")[0].returncode)
        about_quota = "quota 를 다루는 코드\n" + "리뷰\n" * 10 + "stream disconnected"
        self.assertEqual(4, self.review(FAKE_ERROR=about_quota)[0].returncode, "읽은 코드에 든 낱말은 한도가 아니다")

    def test_only_a_pass_is_recorded_for_the_merge(self):
        evidence = SCRIPT.parents[3] / "scripts/evidence.sh"
        show = lambda: subprocess.run(["sh", str(evidence), "show"], cwd=self.repo, env=self.env, capture_output=True, text=True).stdout
        self.assertEqual(0, self.review()[0].returncode)
        self.assertNotIn("Codex", show())
        self.assertEqual(0, self.review(FAKE_READY="true")[0].returncode)
        self.assertIn("Codex", show())

    def test_nothing_to_review_is_not_a_pass(self):
        (self.dir / "goal").unlink()
        self.assertEqual(2, self.review()[0].returncode)
        (self.dir / "goal").write_text("목표")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "빈 것")
        self.assertEqual(2, self.review()[0].returncode)


if __name__ == "__main__":
    unittest.main()
