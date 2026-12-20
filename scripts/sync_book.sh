#!/usr/bin/env bash
# 비공개 blueprint 에서 공개 전자책 레포(blueprint-book)로 문서 묶음만 복사한다. 코드는 복사하지 않는다.
# 사용법: sync_book.sh <blueprint 레포> <blueprint-book 작업 폴더>
# 복사 대상은 아래 PUBLISHED 목록뿐이다. 책 레포의 .git 과 .github 는 건드리지 않는다.
set -euo pipefail
src="$(cd "$1" && pwd)"; dst="$(cd "$2" && pwd)"
PUBLISHED=(docs mkdocs.yml docs_hooks.py requirements-docs.txt rules/rules.toml)

for p in "${PUBLISHED[@]}"; do
  [ -e "$src/$p" ] || { echo "sync_book: $p 가 없다" >&2; exit 2; }
done
# 지난 동기화에서 복사한 것을 지우고 다시 복사한다(원본에서 지운 파일도 책에서 사라지게).
find "$dst" -mindepth 1 -maxdepth 1 ! -name .git ! -name .github -exec rm -rf {} +
for p in "${PUBLISHED[@]}"; do
  mkdir -p "$dst/$(dirname "$p")"
  cp -R "$src/$p" "$dst/$p"
done
cp "$src/book/README.md" "$dst/README.md"
cp "$src/book/gitignore" "$dst/.gitignore"
mkdir -p "$dst/.github/workflows"
cp "$src/book/pages.yml" "$dst/.github/workflows/pages.yml"
echo "sync_book: $(cd "$src" && git rev-parse --short HEAD 2>/dev/null || echo '?') 의 문서를 $dst 로 복사했다"
