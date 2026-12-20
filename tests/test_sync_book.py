import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
SYNC = [sys.executable, str(HARNESS / "scripts" / "sync_book.py")]
PUBLISHED = {"README.md", ".gitignore", ".github/workflows/pages.yml", "mkdocs.yml", "docs_hooks.py", "requirements-docs.txt", "rules/rules.toml", "LICENSE"}


def make_source(d: Path) -> Path:
    src = d / "src"
    for rel in ("docs", "book", "rules"):
        shutil.copytree(HARNESS / rel, src / rel)
    for rel in ("mkdocs.yml", "docs_hooks.py", "requirements-docs.txt", "LICENSE"):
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
            docs = {p.relative_to(src).as_posix() for p in (src / "docs").rglob("*") if p.is_file()}
            self.assertTrue(docs and docs <= got, docs - got)
            for f in docs:
                self.assertEqual((src / f).read_bytes(), (book / f).read_bytes(), f)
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


class SyncBookEdgeTest(unittest.TestCase):
    def run_sync(self, src, book):
        return subprocess.run(SYNC + [str(src), str(book)], capture_output=True, text=True)

    def test_a_hidden_folder_inside_docs_stops_everything(self):
        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            (src / "docs" / ".private").mkdir()
            (src / "docs" / ".private" / "memo.md").write_text("비공개 메모\n")
            r = self.run_sync(src, book)
            self.assertNotEqual(0, r.returncode)
            self.assertIn(".private", r.stderr)
            self.assertEqual({"old.md"}, files(book))

    def test_a_linked_parent_folder_stops_everything(self):
        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            elsewhere = Path(d) / "elsewhere"
            shutil.move(str(src / "book"), elsewhere)
            (src / "book").symlink_to(elsewhere)
            r = self.run_sync(src, book)
            self.assertNotEqual(0, r.returncode)
            self.assertEqual({"old.md"}, files(book))

    def test_the_same_folder_in_other_case_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            src = make_source(Path(d))
            subprocess.run(["git", "init", "-q", str(src)], check=True)
            other = Path(d) / "SRC"
            if not other.exists():
                self.skipTest("대소문자를 구분하는 파일시스템")
            self.assertNotEqual(0, self.run_sync(src, other).returncode)
            self.assertTrue((src / "archcheck" / "archcheck.py").is_file())

    def test_a_linked_git_folder_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            (book / ".git").rename(book / "metadata")
            (book / ".git").symlink_to("metadata")
            self.assertNotEqual(0, self.run_sync(src, book).returncode)
            self.assertTrue((book / "metadata").is_dir())

    def test_a_failed_write_puts_the_old_book_back(self):
        sys.path.insert(0, str(HARNESS / "scripts"))
        import sync_book
        from unittest import mock

        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            real = shutil.copyfile
            writes = []

            def flaky(a, b, *k, **kw):
                if Path(b).is_relative_to(book.resolve()):
                    writes.append(b)
                    if len(writes) == 2:
                        raise OSError("디스크 가득 참")
                return real(a, b, *k, **kw)

            with mock.patch.object(sync_book.shutil, "copyfile", flaky):
                with self.assertRaises(OSError):
                    sync_book.sync(src, book)
            self.assertEqual({"old.md"}, files(book))
            self.assertEqual([".git", "old.md"], sorted(p.name for p in book.iterdir()))

    def test_a_failed_backup_move_puts_the_old_book_back(self):
        sys.path.insert(0, str(HARNESS / "scripts"))
        import sync_book
        from unittest import mock

        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            (book / "second.md").write_text("둘째\n")
            real = Path.rename
            moves = []

            def flaky(self_, target):
                moves.append(self_)
                if len(moves) == 2:
                    raise OSError("권한 없음")
                return real(self_, target)

            with mock.patch.object(sync_book.Path, "rename", flaky):
                with self.assertRaises(OSError):
                    sync_book.sync(src, book)
            self.assertEqual({"old.md", "second.md"}, files(book))
            self.assertEqual([], [p for p in (book / ".git").iterdir() if p.name.startswith("sync-book-")])

    def test_an_unreadable_docs_folder_stops_everything(self):
        sys.path.insert(0, str(HARNESS / "scripts"))
        import sync_book

        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            locked = src / "docs" / "methodology"
            locked.chmod(0)
            try:
                with self.assertRaises((sync_book.SyncError, OSError)):
                    sync_book.sync(src, book)
            finally:
                locked.chmod(0o755)
            self.assertEqual({"old.md"}, files(book))

    def test_a_file_whose_type_cannot_be_read_stops_everything(self):
        sys.path.insert(0, str(HARNESS / "scripts"))
        import sync_book
        from unittest import mock

        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            real = sync_book.os.lstat

            def flaky(p, *a, **k):
                if "Figures" in str(p) and str(p).endswith(".svg"):
                    raise PermissionError(13, "권한 없음", str(p))
                return real(p, *a, **k)

            with mock.patch.object(sync_book.os, "lstat", flaky):
                with self.assertRaises(sync_book.SyncError):
                    sync_book.sync(src, book)
            self.assertEqual({"old.md"}, files(book))

    def test_when_cleanup_also_fails_the_error_names_the_backup(self):
        sys.path.insert(0, str(HARNESS / "scripts"))
        import sync_book
        from unittest import mock

        with tempfile.TemporaryDirectory() as d:
            src, book = make_source(Path(d)), make_book(Path(d))
            real = shutil.copyfile
            writes = []

            def flaky_copy(a, b, *k, **kw):
                if Path(b).is_relative_to(book.resolve()):
                    writes.append(b)
                    if len(writes) == 2:
                        raise OSError("디스크 가득 참")
                return real(a, b, *k, **kw)

            def no_unlink(self_, *a, **k):
                raise PermissionError("지울 수 없음")

            with mock.patch.object(sync_book.shutil, "copyfile", flaky_copy), mock.patch.object(sync_book.Path, "unlink", no_unlink):
                with self.assertRaises(sync_book.SyncError) as caught:
                    sync_book.sync(src, book)
            self.assertIn("sync-book-", str(caught.exception))
            backup = next(p for p in (book / ".git").iterdir() if p.name.startswith("sync-book-"))
            self.assertTrue((backup / "old.md").is_file())


if __name__ == "__main__":
    unittest.main()
