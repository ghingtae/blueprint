"""배포 워크플로의 원본이 약속대로 시작하고, 운영에는 main 에 합친 버전 태그만 나가는지 확인한다."""

import os
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1]
TEMPLATES = HARNESS / "templates" / "workflows"
WHEN = {
    "ci": {"pull_request"},
    "cd": {"push"},
    "deploy-dev": {"workflow_dispatch"},
    "deploy-stg": {"workflow_dispatch"},
    "deploy-prod": {"workflow_dispatch"},
    "_deploy": {"workflow_call"},
}


def text(name: str) -> str:
    return (TEMPLATES / f"{name}.yml").read_text(encoding="utf-8")


class WorkflowTemplates(unittest.TestCase):
    def test_each_file_starts_only_when_the_convention_says(self):
        self.assertEqual(set(WHEN), {p.stem for p in TEMPLATES.glob("*.yml")})
        for name, events in WHEN.items():
            block = re.search(r"^on:\n(.*?)^\S", text(name), re.M | re.S).group(1)
            self.assertEqual(events, set(re.findall(r"^  (\w+):", block, re.M)), name)
            self.assertTrue(text(name).startswith(f"name: {name}\n"), name)

    def test_each_file_deploys_to_the_environment_it_promises(self):
        for name, target in {"cd": "dev", "deploy-dev": "dev", "deploy-stg": "stg", "deploy-prod": "prod"}.items():
            self.assertEqual([target], re.findall(r"^      environment: (\w+)$", text(name), re.M))

    def test_only_develop_deploys_by_itself(self):
        self.assertIn("on:\n  push:\n    branches: [develop]\n\n", text("cd"))

    def test_production_waits_for_the_version_check(self):
        self.assertIn("\n  deploy:\n    needs: version\n    uses:", text("deploy-prod"))

    def test_a_running_deploy_is_not_cut_off(self):
        self.assertIn("group: deploy-${{ inputs.environment }}\n      cancel-in-progress: false\n", text("_deploy"))

    def test_book_page_names_every_workflow(self):
        page = (HARNESS / "Docs/harness/conventions.md").read_text(encoding="utf-8")
        for name in WHEN:
            self.assertIn(f"| `{name}.yml` |", page)

    @unittest.skipIf(os.name == "nt", "러너(ubuntu)의 bash 로 도는 단계다")
    def test_only_version_tags_merged_to_main_reach_production(self):
        guard = textwrap.dedent(re.search(r"run: \|\n(.*?)\n\n", text("deploy-prod"), re.S).group(1))
        with tempfile.TemporaryDirectory() as d:
            env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
            env |= {f"GIT_{who}_{what}": "t@example.com" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}

            def git(*args):
                subprocess.run(["git", *args], cwd=d, env=env, check=True, capture_output=True)

            git("init", "-q", "-b", "main")
            git("commit", "-q", "--allow-empty", "-m", "합친 코드")
            git("update-ref", "refs/remotes/origin/main", "HEAD")
            git("tag", "merged")
            git("commit", "-q", "--allow-empty", "-m", "합치지 않은 코드")
            git("tag", "unmerged")

            def allowed(commit, kind, name):
                git("checkout", "-q", commit)
                run = subprocess.run(["bash", "-e", "-c", guard], cwd=d, env={**env, "GITHUB_REF_TYPE": kind, "GITHUB_REF_NAME": name}, capture_output=True)
                return run.returncode == 0

            self.assertTrue(allowed("merged", "tag", "v1.4.0"))
            self.assertFalse(allowed("unmerged", "tag", "v1.4.0"))
            self.assertFalse(allowed("merged", "branch", "main"))
            self.assertFalse(allowed("merged", "branch", "v1.4.0"))
            self.assertFalse(allowed("merged", "tag", "v1.4"))
            self.assertFalse(allowed("merged", "tag", "v1.4.0-rc.1"))


if __name__ == "__main__":
    unittest.main()
