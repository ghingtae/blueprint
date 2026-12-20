import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
SYNC = [sys.executable, str(HARNESS / "scripts" / "sync_book.py")]
PUBLISHED = {"README.md", ".gitignore", ".github/workflows/pages.yml", "mkdocs.yml", "docs_hooks.py", "requirements-docs.txt", "rules/rules.toml"}


def make_source(d: Path) -> Path:
    src = d / "src"
    for rel in ("docs", "book", "rules"):
        shutil.copytree(HARNESS / rel, src / rel)
    for rel in ("mkdocs.yml", "docs_hooks.py", "requirements-docs.txt"):
        shutil.copy(HARNESS / rel, src / rel)
    (src / "archcheck").mkdir()
    (src / "archcheck" / "archcheck.py").write_text("SECRET_CODE = 1\n")
    return src


def make_book(d: Path) -> Path:
    book = d / "book"
    book.mkdir()
    subprocess.run(["git", "init", "-q", str(book)], check=True)
    (book / "old.md").write_text("지난 동기화에서 남은 파일\n")
    return book


def files(root: Path) -> set[str]:
    return {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file() and ".git" not in p.relative_to(root).parts[:1]}


class SyncBookTest(unittest.TestCase):
    def run_sync(self, src, book):
        return subprocess.run(SYNC + [str(src), str(book)], capture_output=True, text=True)

    def test_publishes_only_the_allowed_files_and_rerun_is_identical(self):
        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            r = self.run_sync(src, book)
            self.assertEqual(0, r.returncode, r.stderr)
            got = files(book)
            self.assertTrue(PUBLISHED <= got, PUBLISHED - got)
            self.assertEqual(set(), {f for f in got - PUBLISHED if not f.startswith("docs/")})
            self.assertNotIn("old.md", got)
            self.assertFalse(any("archcheck" in f for f in got))
            snapshot = {f: (book / f).read_bytes() for f in got}
            self.assertEqual(0, self.run_sync(src, book).returncode)
            self.assertEqual(snapshot, {f: (book / f).read_bytes() for f in files(book)})

    def test_a_stray_file_in_docs_stops_everything(self):
        for name in (".env", "copy_of_checker.py", "notes.sh"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as d:
                src, book = make_source(Path(d)), make_book(Path(d))
                (src / "docs" / name).write_text("X=1\n")
                r = self.run_sync(src, book)
                self.assertNotEqual(0, r.returncode)
                self.assertIn(name, r.stderr)
                self.assertEqual({"old.md"}, files(book))

    def test_a_symlink_in_the_source_stops_everything(self):
        for rel in ("book/README.md", "docs/index.md", "docs/methodology"):
            with self.subTest(rel=rel), tempfile.TemporaryDirectory() as d:
                src, book = make_source(Path(d)), make_book(Path(d))
                target = src / rel
                shutil.rmtree(target) if target.is_dir() else target.unlink()
                target.symlink_to(src / "archcheck" / "archcheck.py")
                r = self.run_sync(src, book)
                self.assertNotEqual(0, r.returncode)
                self.assertEqual({"old.md"}, files(book))

    def test_refuses_a_destination_that_is_or_holds_the_source(self):
        with tempfile.TemporaryDirectory() as d:
            src = make_source(Path(d))
            subprocess.run(["git", "init", "-q", str(src)], check=True)
            for dst in (src, Path(d)):
                with self.subTest(dst=dst):
                    r = self.run_sync(src, dst)
                    self.assertNotEqual(0, r.returncode)
                    self.assertTrue((src / "archcheck" / "archcheck.py").is_file())

    def test_refuses_a_destination_without_git(self):
        with tempfile.TemporaryDirectory() as d:
            src = make_source(Path(d))
            (Path(d) / "plain").mkdir()
            self.assertNotEqual(0, self.run_sync(src, Path(d) / "plain").returncode)

    def test_a_symlink_inside_the_book_github_folder_is_not_followed(self):
        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            (book / ".github" / "workflows").mkdir(parents=True)
            config = book / ".git" / "config"
            before = config.read_bytes()
            (book / ".github" / "workflows" / "pages.yml").symlink_to(config)
            r = self.run_sync(src, book)
            self.assertNotEqual(0, r.returncode)
            self.assertEqual(before, config.read_bytes())


if __name__ == "__main__":
    unittest.main()
