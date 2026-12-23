#!/usr/bin/env bash
# 배포 태그가 리뷰한 소스에서 나온 것인지 확인한다(설계 Design/bcode-rust.md 8.4절).
#   verify_release.sh --local v0.3.0   이 레포에 있는 태그를 본다. 배포 워크플로가 공개하기 전에 쓴다.
#   verify_release.sh v0.3.0           원격의 태그와 Release 를 받아 본다. 누구든 다시 돌릴 수 있다.
set -euo pipefail

local=false
if [ "${1:-}" = "--local" ]; then local=true; shift; fi
version="${1:-}"
[[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || { echo "쓰는 법: verify_release.sh [--local] v<버전>" >&2; exit 2; }

fail() { echo "배포 검증 실패: $*" >&2; exit 1; }

cd "$(dirname "${BASH_SOURCE[0]}")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
repo="${GITHUB_REPOSITORY:-ghingtae/tool-rust-blueprint-bcode}"

if ! $local; then
  # 내 레포에 있는 같은 이름의 태그를 믿지 않는다. 받은 것을 따로 둔다.
  git fetch --quiet --no-tags "https://github.com/$repo.git" "+refs/tags/$version:refs/verify/$version" "+refs/tags/src-$version:refs/verify/src-$version"
  released="$(git rev-parse "refs/verify/$version^{commit}")"
  source="$(git rev-parse "refs/verify/src-$version^{commit}")"
else
  released="$(git rev-parse "refs/tags/$version^{commit}")"
  source="$(git rev-parse "refs/tags/src-$version^{commit}")"
fi

# 1. bin/ 의 파일은 정확히 여덟이고 실행할 수 있는 보통 파일이다.
cat > "$work/expected" <<'LIST'
100644 bin/bcode-Windows-arm64.exe
100644 bin/bcode-Windows-x64.exe
100644 bin/bcode.exe
100755 bin/bcode
100755 bin/bcode-Darwin-arm64
100755 bin/bcode-Darwin-x86_64
100755 bin/bcode-Linux-aarch64
100755 bin/bcode-Linux-x86_64
LIST
git ls-tree -r "$released" -- bin/ | awk '{print $1, $4}' | LC_ALL=C sort > "$work/listed"
diff "$work/expected" "$work/listed" || fail "bin/ 의 파일이 정해진 여덟이 아니다"
git archive "$released" bin | tar -x -C "$work"

# 2. 선택 스크립트는 리뷰한 원본과 바이트까지 같다.
git show "$source:launcher/bcode.sh" | cmp - "$work/bin/bcode" || fail "bin/bcode 가 launcher/bcode.sh 와 다르다"

# 3. bin/ 밖은 소스와 같다. marketplace.json 의 source 한 값만 배포 트리 자신을 가리킨다.
git diff --no-renames --name-only "$source" "$released" -- . ':(exclude)bin' > "$work/changed"
if [ -s "$work/changed" ]; then
  [ "$(cat "$work/changed")" = ".claude-plugin/marketplace.json" ] || fail "소스와 다른 파일이 있다: $(tr '\n' ' ' < "$work/changed")"
fi
git show "$source:.claude-plugin/marketplace.json" | jq '.plugins[].source = "./"' > "$work/wanted.json"
git show "$released:.claude-plugin/marketplace.json" | cmp - "$work/wanted.json" || fail "marketplace.json 이 배포 트리 자신을 가리키지 않거나 다른 곳도 다르다"

# 4. 모든 파일의 출처 증명이 이 레포의 배포 워크플로와 소스 커밋을 가리킨다. 확인하기 전에는 받은 파일을 실행하지 않는다.
for file in "$work"/bin/*; do
  gh attestation verify "$file" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" \
    --source-ref "refs/tags/src-$version" --source-digest "$source" > /dev/null || fail "${file##*/} 의 출처 증명이 맞지 않는다"
done

# 5. 이 장비에서 도는 실행 파일이 그 소스 커밋과 규칙을 말한다.
said="$("$work/bin/bcode" version --json)"
[ "$(jq -r .commit <<< "$said")" = "$source" ] || fail "실행 파일이 다른 커밋을 말한다: $said"
rules="$(git show "$source:rules/rules.toml" | openssl dgst -sha256 -r | cut -d' ' -f1)"
[ "$(jq -r .rules_sha256 <<< "$said")" = "$rules" ] || fail "실행 파일의 규칙이 소스의 rules.toml 과 다르다"
[ "v$(jq -r .version <<< "$said")" = "$version" ] || fail "실행 파일이 다른 버전을 말한다: $said"

# 6. Release 에 올린 파일도 태그의 파일과 같다.
if ! $local; then
  gh release download "$version" --repo "$repo" --dir "$work/release"
  rm "$work/release/SHA256SUMS"
  diff -r "$work/bin" "$work/release" || fail "Release 의 파일이 태그의 bin/ 과 다르다"
fi
echo "$version: 소스 $source 에서 나온 배포가 맞다"
