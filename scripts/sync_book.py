"""비공개 blueprint 에서 공개 전자책 레포(blueprint-book)로 문서만 내보낸다.

사용법: python3 scripts/sync_book.py <blueprint 레포> <blueprint-book 작업 폴더>

허락된 것만 내보낸다. 아래 FILES 와, docs/ 아래의 문서·그림 확장자(DOC_SUFFIXES)뿐이다.
그 밖의 파일이나 심볼릭 링크가 하나라도 있으면 아무것도 바꾸지 않고 실패한다. 실수로 들어간 코드나 비밀이
조용히 공개되지 않고 드러나게 하기 위해서다. 검사와 준비를 임시 폴더에서 끝낸 뒤에 책 폴더를 바꾼다.
"""

from __future__ import annotations

import os
import shutil
import stat
import sys
import tempfile
from pathlib import Path

# 책 레포 안의 경로: 원본 레포 안의 경로
FILES = {
    "mkdocs.yml": "mkdocs.yml",
    "docs_hooks.py": "docs_hooks.py",
    "requirements-docs.txt": "requirements-docs.txt",
    "rules/rules.toml": "rules/rules.toml",
    "README.md": "book/README.md",
    ".gitignore": "book/gitignore",
    ".github/workflows/pages.yml": "book/pages.yml",
}
DOC_SUFFIXES = {".md", ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp"}
KEEP = {".git"}


class SyncError(Exception):
    pass


def plain(p: Path, src: Path) -> bool:
    """p 가 원본 안의 일반 경로인가. 실제 경로가 적힌 경로와 같으면 어느 단계에도 심볼릭 링크가 없다."""
    return p.resolve() == p and p.is_relative_to(src)


def plan(src: Path) -> dict[str, Path]:
    """책 경로 → 원본 파일. 허락되지 않은 것이 있으면 SyncError. src 는 resolve 된 경로다."""
    out = {}
    for dst_rel, src_rel in FILES.items():
        p = src / src_rel
        if not (plain(p, src) and p.is_file()):
            raise SyncError(f"{src_rel} 가 일반 파일이 아니다(없거나, 그 경로 어딘가가 심볼릭 링크)")
        out[dst_rel] = p
    docs = src / "docs"
    if not (plain(docs, src) and docs.is_dir()):
        raise SyncError("docs 가 일반 폴더가 아니다")
    bad = []
    for p in sorted(walk(docs)):
        rel = p.relative_to(src).as_posix()
        try:
            mode = os.lstat(p).st_mode
        except OSError as e:
            raise SyncError(f"{rel} 의 종류를 읽지 못해 아무것도 내보내지 않았다: {e.strerror}") from e
        if stat.S_ISLNK(mode):
            bad.append(f"{rel} (심볼릭 링크)")
        elif any(part.startswith(".") for part in p.relative_to(docs).parts):
            bad.append(f"{rel} (숨김 경로)")
        elif stat.S_ISREG(mode):
            if p.suffix.lower() in DOC_SUFFIXES:
                out[rel] = p
            else:
                bad.append(rel)
        elif not stat.S_ISDIR(mode):
            bad.append(f"{rel} (일반 파일이 아님)")
    if bad:
        raise SyncError("docs 에 내보낼 수 없는 것이 있어 아무것도 내보내지 않았다: " + ", ".join(bad))
    return out


def walk(top: Path):
    """top 아래 모든 경로. 폴더 목록과 종류를 직접 읽고, 어떤 읽기 오류든 실패로 끝낸다.
    rglob 과 os.walk 는 읽지 못한 폴더나 종류를 판별하지 못한 항목을 조용히 건너뛰어, 빠진 문서가 공개본에서 지워질 수 있다."""
    try:
        names = sorted(os.listdir(top))
    except OSError as e:
        raise SyncError(f"{top} 를 읽지 못해 아무것도 내보내지 않았다: {e.strerror}") from e
    for name in names:
        p = top / name
        yield p
        try:
            mode = os.lstat(p).st_mode
        except OSError as e:
            raise SyncError(f"{p} 의 종류를 읽지 못해 아무것도 내보내지 않았다: {e.strerror}") from e
        if stat.S_ISDIR(mode):
            yield from walk(p)


def same_or_inside(a: Path, b: Path) -> bool:
    """a 가 b 와 같은 폴더이거나 b 안에 있는가. 대소문자를 구분하지 않는 볼륨에서도 실제 폴더로 비교한다."""
    return any(x.exists() and os.path.samefile(x, b) for x in (a, *a.parents))


def check_destination(src: Path, dst: Path) -> None:
    if same_or_inside(dst, src) or same_or_inside(src, dst):
        raise SyncError(f"책 폴더 {dst} 가 원본 {src} 와 같거나 서로 안에 있다")
    git = dst / ".git"
    if git.is_symlink() or not git.is_dir():
        raise SyncError(f"책 폴더 {dst} 의 .git 이 일반 폴더가 아니다")
    tops = [dst / n for n in sorted(os.listdir(dst)) if n not in KEEP]
    links = [p.relative_to(dst).as_posix() for t in tops for p in (t, *(walk(t) if t.is_dir() and not t.is_symlink() else ())) if p.is_symlink()]
    if links:
        raise SyncError("책 폴더에 심볼릭 링크가 있어 따라 쓰지 않는다: " + ", ".join(links))


def sync(src: Path, dst: Path) -> int:
    src, dst = src.resolve(), dst.resolve()
    check_destination(src, dst)
    files = plan(src)
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp)
        for rel, p in files.items():
            (stage / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(p, stage / rel)
        # 기존 내용은 같은 볼륨의 .git 안으로 옮겨 두었다가, 옮기기나 쓰기가 실패하면 되돌린다.
        # 되돌리기마저 실패하면 백업을 지우지 않고 위치를 알린다.
        backup = Path(tempfile.mkdtemp(prefix="sync-book-", dir=dst / ".git"))
        moved: list[Path] = []

        def put_back() -> None:
            try:
                for c in moved:
                    (backup / c.name).rename(c)
            except OSError as e:
                raise SyncError(f"되돌리기가 실패했다. 이전 내용은 {backup} 에 있다: {e}") from e
            backup.rmdir()

        try:
            for c in [c for c in dst.iterdir() if c.name not in KEEP]:
                c.rename(backup / c.name)
                moved.append(c)
        except BaseException:
            put_back()
            raise
        # 여기부터 책 폴더에는 .git 만 있다. 쓰다가 실패하면 새로 쓴 것을 지우고 되돌린다.
        try:
            for rel in files:
                (dst / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(stage / rel, dst / rel)
        except BaseException:
            try:
                for c in dst.iterdir():
                    if c.name not in KEEP:
                        shutil.rmtree(c) if c.is_dir() and not c.is_symlink() else c.unlink()
            except OSError as e:
                raise SyncError(f"쓰기와 정리가 모두 실패했다. 이전 내용은 {backup} 에 있다: {e}") from e
            put_back()
            raise
        shutil.rmtree(backup)
    return len(files)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        n = sync(Path(argv[0]), Path(argv[1]))
    except SyncError as e:
        print(f"sync_book: {e}", file=sys.stderr)
        return 1
    print(f"sync_book: 파일 {n}개를 {argv[1]} 로 내보냈다")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
