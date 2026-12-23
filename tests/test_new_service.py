import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
SCRIPT = [sys.executable, str(HARNESS / "scripts" / "new_service.py")]
ARGS = ["--name", "demo", "--summary", "시험 서비스", "--lang", "typescript", "--root", "src", "--context", "ordering=주문", "--alias", "@/=", "--org", "acme"]


class NewServiceTest(unittest.TestCase):
    def test_new_repo_passes_the_structure_check_before_any_code_exists(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(0, r.returncode, r.stderr)
            self.assertIn("위반 없음", r.stdout)
            for rel in ("archcheck.toml", "CLAUDE.md", ".github/workflows/arch.yml", "src/.gitkeep"):
                self.assertTrue((Path(d) / rel).is_file(), rel)
            self.assertFalse((Path(d) / ".claude/settings.json").exists(), "권한 파일은 사람이 옵션을 줄 때만 만든다")
            self.assertIn("uses: acme/tool-rust-blueprint-bcode/", (Path(d) / ".github/workflows/arch.yml").read_text())
            guide = (Path(d) / "CLAUDE.md").read_text(encoding="utf-8")
            self.assertIn("`ordering`: 주문", guide)
            template = (HARNESS / "templates" / "CLAUDE.md").read_text(encoding="utf-8")
            rule = template.split("## 폴더 이름\n", 1)[1].split("\n\n## ", 1)[0]
            self.assertIn(f"\n\n## 폴더 이름\n{rule}\n\n## 명령\n", guide)

    def test_writes_claude_settings_only_when_asked(self):
        import json

        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(SCRIPT + [d] + ARGS + ["--with-claude-settings"], capture_output=True, text=True)
            self.assertEqual(0, r.returncode, r.stderr)
            data = json.loads((Path(d) / ".claude/settings.json").read_text())
            self.assertEqual("acme/tool-rust-blueprint-bcode", data["extraKnownMarketplaces"]["blueprint"]["source"]["repo"])
            self.assertTrue(data["enabledPlugins"]["bcode@blueprint"])
            self.assertEqual("stable", data["extraKnownMarketplaces"]["blueprint"]["source"]["ref"])
            self.assertTrue(data["extraKnownMarketplaces"]["blueprint"]["autoUpdate"])

    def test_rerun_with_claude_settings_adds_only_the_settings_file(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(0, subprocess.run(SCRIPT + [d] + ARGS, capture_output=True).returncode)
            r = subprocess.run(SCRIPT + [d] + ARGS + ["--with-claude-settings"], capture_output=True, text=True)
            self.assertEqual(0, r.returncode, r.stderr)
            self.assertTrue((Path(d) / ".claude/settings.json").is_file())

    def test_rerun_with_different_inputs_changes_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(0, subprocess.run(SCRIPT + [d] + ARGS, capture_output=True).returncode)
            before = (Path(d) / "CLAUDE.md").read_text()
            args = list(ARGS)
            args[args.index("--summary") + 1] = "다른 설명"
            r = subprocess.run(SCRIPT + [d] + args + ["--with-claude-settings"], capture_output=True, text=True)
            self.assertEqual(1, r.returncode)
            self.assertEqual(before, (Path(d) / "CLAUDE.md").read_text())
            self.assertFalse((Path(d) / ".claude/settings.json").exists())

    def test_rejects_unsafe_inputs_without_writing_anything(self):
        cases = [["--root", "../shared"], ["--root", "/abs/src"], ["--root", "src\\test"], ["--harness-ref", 'v1"x']]
        for extra in cases:
            with self.subTest(extra=extra), tempfile.TemporaryDirectory() as d:
                args = list(ARGS)
                i = args.index(extra[0]) if extra[0] in args else None
                if i is not None:
                    args[i + 1] = extra[1]
                else:
                    args += extra
                r = subprocess.run(SCRIPT + [d] + args, capture_output=True, text=True)
                self.assertEqual(1, r.returncode, r.stdout)
                self.assertEqual([], list(Path(d).iterdir()))

    def test_text_that_cannot_be_utf8_leaves_nothing_behind(self):
        with tempfile.TemporaryDirectory() as d:
            args = list(ARGS)
            args[args.index("--summary") + 1] = b"\xff"
            r = subprocess.run(SCRIPT + [d] + args, capture_output=True)
            self.assertEqual(1, r.returncode, r.stderr)
            self.assertNotIn(b"Traceback", r.stderr)
            self.assertEqual([], list(Path(d).iterdir()))

    def test_a_file_that_fails_mid_write_leaves_nothing_behind(self):
        import builtins
        from unittest import mock

        sys.path.insert(0, str(HARNESS / "scripts"))
        import new_service

        real_open = builtins.open

        def failing_open(path, mode="r", *a, **k):
            f = real_open(path, mode, *a, **k)
            if str(path).endswith("CLAUDE.md") and "x" in mode:
                f.write = mock.Mock(side_effect=OSError("디스크 가득 참"))
            return f

        with tempfile.TemporaryDirectory() as d, mock.patch("builtins.open", failing_open):
            self.assertEqual(1, new_service.main([d] + ARGS))
            self.assertEqual([], [p for p in Path(d).rglob("*") if p.is_file()])

    def test_a_template_without_the_folder_name_section_is_one_sentence_and_nothing_is_made(self):
        """Rust 판과 같은 한 문장으로 끝난다. 전에는 str.index 의 ValueError 가 traceback 으로 나왔다."""
        import contextlib
        import io
        import shutil
        from unittest import mock

        sys.path.insert(0, str(HARNESS / "scripts"))
        import new_service

        with tempfile.TemporaryDirectory() as harness, tempfile.TemporaryDirectory() as d:
            shutil.copytree(HARNESS / "templates", Path(harness) / "templates")
            guide = Path(harness) / "templates" / "CLAUDE.md"
            guide.write_text(guide.read_text(encoding="utf-8").replace("\n## 폴더 이름\n", "\n## 폴더\n"), encoding="utf-8")
            said = io.StringIO()
            with mock.patch.object(new_service, "HARNESS", Path(harness)), contextlib.redirect_stderr(said):
                self.assertEqual(1, new_service.main([d] + ARGS))
            self.assertEqual("new_service: 템플릿을 읽지 못했다. bcode 의 결함이다: templates/CLAUDE.md 에 ## 폴더 이름 절이 없다\n", said.getvalue())
            self.assertEqual([], list(Path(d).iterdir()))

    def test_a_failing_structure_check_after_creation_keeps_the_files(self):
        # 되돌리기는 파일을 만드는 동안의 실패에만 쓴다. 기존 소스의 위반을 보여 주는 것이 방금 만든 설정이다.
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "src/ordering/domain").mkdir(parents=True)
            (Path(d) / "src/ordering/domain/order.ts").write_text('import express from "express";\n')
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(1, r.returncode, r.stdout)
            self.assertIn("[A08]", r.stderr)
            for rel in ("archcheck.toml", "CLAUDE.md", ".github/workflows/arch.yml", "src/.gitkeep"):
                self.assertTrue((Path(d) / rel).is_file(), rel)

    def test_a_folder_that_cannot_be_made_leaves_nothing_behind(self):
        # .github 자리에 파일이 있으면 설정과 안내 문서를 만든 뒤에 실패한다. Rust 판과 같은 시나리오다.
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / ".github").write_text("폴더가 아니다")
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(1, r.returncode, r.stdout)
            self.assertIn("이번에 만든 파일을 지웠다", r.stderr)
            self.assertEqual([".github"], sorted(str(p.relative_to(d)) for p in Path(d).rglob("*") if p.is_file()))

    def test_without_org_points_at_the_public_blueprint(self):
        with tempfile.TemporaryDirectory() as d:
            args = ARGS[: ARGS.index("--org")]
            r = subprocess.run(SCRIPT + [d] + args, capture_output=True, text=True)
            self.assertEqual(0, r.returncode, r.stderr)
            self.assertIn("uses: ghingtae/tool-rust-blueprint-bcode/", (Path(d) / ".github/workflows/arch.yml").read_text())

    def test_never_overwrites_an_existing_repo(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "CLAUDE.md").write_text("기존 내용")
            r = subprocess.run(SCRIPT + [d] + ARGS, capture_output=True, text=True)
            self.assertEqual(1, r.returncode)
            self.assertEqual("기존 내용", (Path(d) / "CLAUDE.md").read_text())
            self.assertFalse((Path(d) / "archcheck.toml").exists())

    def test_rejects_a_context_name_that_breaks_the_naming_rule(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(SCRIPT + [d, "--name", "x", "--summary", "x", "--lang", "python", "--root", "src", "--context", "Ordering", "--org", "acme"], capture_output=True, text=True)
            self.assertEqual(1, r.returncode)
            self.assertFalse((Path(d) / "archcheck.toml").exists())


if __name__ == "__main__":
    unittest.main()
