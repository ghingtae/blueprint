#!/bin/sh
# bcode 가 만든 파일이다. 레포마다 다른 명령은 commands.sh 에 적는다.
#   pre-commit: 구조 검사, 린트, 테스트
#   pre-push:   위의 것과 빌드
# 손으로 돌려 볼 때: sh .githooks/run.sh pre-push
stage="$1"

# 소스 루트에서 위로 올라가며 $2 가 있는 폴더를 찾아 나머지 명령을 거기서 돌린다. commands.sh 가 부른다.
in_project() {
  dir="${1%/}" root="$1" marker="$2"
  shift 2
  while [ ! -f "$dir/$marker" ]; do
    if [ "$dir" = . ]; then
      # 설정 파일만 있는 새 레포는 막지 않는다. git 은 한글 경로를 따옴표로 감싸 낸다.
      if git ls-files -- "$root" | grep -qE '\.(rs|pyi?|[cm]?[jt]sx?|kts?|java|swift)"?$'; then
        echo "bcode: $root 에 코드가 있는데 $marker 을 찾지 못해 무엇을 돌릴지 모른다. .githooks/commands.sh 에 이 레포의 명령을 적는다."
        return 1
      fi
      echo "bcode: $root 에 코드가 아직 없어 건너뛴다."
      return 0
    fi
    dir="$(dirname "$dir")"
  done
  # 소스 루트가 여럿이어도 같은 폴더에서는 한 번만 돌린다.
  case "$visited" in *"|$dir/$marker|"*) return 0 ;; esac
  visited="$visited|$dir/$marker|"
  for command in "$@"; do
    (cd "$dir" && sh -ec "$command")
  done
}

# 명령 하나라도 실패하면 멈추도록 -e 를 켠 새 셸에서 돌린다. 아래의 step 이 부른다.
if [ "$stage" = step ]; then
  visited=""
  . ./.githooks/commands.sh
  "$2"
  exit
fi

zero=0000000000000000000000000000000000000000
cd "$(git rev-parse --show-toplevel)" || exit 1

# git 은 pre-push 에 원격 이름과 주소를 넘기고, 올릴 것을 표준 입력으로 준다.
if [ "$stage" = pre-push ] && [ $# -gt 1 ]; then
  # 브랜치를 지우거나, 이미 올린 커밋에 태그를 붙이는 푸시는 새로 검사할 코드가 없다.
  fresh=0
  while read -r _ sha _ _; do
    [ "$sha" = "$zero" ] && continue
    [ -n "$(git rev-list -n 1 "$sha" --not --remotes="$2")" ] || continue
    # 원격에 태그로만 있는 커밋(배포 도구가 만든 것)과 주소로 하는 푸시는 원격에 물어야 안다.
    git ls-remote --heads --tags "$3" </dev/null 2>/dev/null | grep -q "^$(git rev-parse "$sha^{commit}")" && continue
    fresh=1
    if [ "$(git rev-parse -q --verify "$sha^{tree}")" != "$(git rev-parse -q --verify "HEAD^{tree}")" ]; then
      echo "bcode: 지금 꺼내 둔 커밋이 아닌 것을 올리려 해서 멈췄다. 검사는 지금 폴더에서 한다. 올릴 브랜치를 git switch 로 꺼내고, 하나씩 올린다." >&2
      exit 1
    fi
  done
  [ "$fresh" = 0 ] && exit 0
  # 폴더에만 있는 파일로 검사를 통과하면 깨진 커밋이 올라간다.
  left="$(git -c core.quotePath=false status --porcelain --untracked-files=normal -- . ':(exclude,glob)**/.DS_Store')" || exit 1
  if [ -n "$left" ]; then
    echo "bcode: 커밋하지 않은 파일이 있어 멈췄다. 검사하는 것과 올라가는 것이 달라진다." >&2
    printf '%s\n' "$left" | head -n 10 >&2
    echo "함께 올릴 것이면 커밋하고, 아니면 git stash -u 로 잠시 치우거나 .gitignore 에 적는다." >&2
    exit 1
  fi
fi

# 문서 검사는 폴더가 아니라 만들고 있는 커밋을 본다. git commit -a 는 따로 만든 인덱스를 쓴다.
index=""
if [ "$stage" = pre-commit ] && [ -n "${GIT_INDEX_FILE:-}" ]; then
  case "$GIT_INDEX_FILE" in
    /* | ?:*) index="$GIT_INDEX_FILE" ;;
    *) index="$PWD/$GIT_INDEX_FILE" ;;
  esac
fi

# git 이 훅에 넘긴 GIT_DIR, GIT_INDEX_FILE 이 남으면 테스트가 부르는 git 이 이 레포를 건드린다.
unset $(git rev-parse --local-env-vars)

failed() {
  echo "" >&2
  echo "bcode: '$1' 에서 멈췄다. 아직 $([ "$stage" = pre-push ] && echo 올라가지 || echo 커밋되지) 않았다." >&2
  echo "바로 위에 나온 내용을 고치고 다시 한다. 혼자 풀기 어려우면 Claude 에게 '커밋이 막혔어. 고쳐 줘'라고 말한다." >&2
  exit 1
}

step() {
  echo "bcode: $1" >&2
  sh -e .githooks/run.sh step "$2" </dev/null >&2 || failed "$1"
}

structure() {
  echo "bcode: 구조 검사" >&2
  plugin="${BCODE_HOME:-}"
  if [ -z "$plugin" ]; then
    # 마켓플레이스가 여럿일 수 있어 경로가 아니라 버전으로 가장 높은 것을 고른다.
    plugin="$(ls -d "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/plugins/cache/*/bcode/*/scripts/git_hooks.sh 2>/dev/null |
      sed 's|.*/bcode/\([^/]*\)/scripts/git_hooks\.sh$|\1 &|' | sort -V | tail -n 1 | cut -d ' ' -f 2-)"
    plugin="${plugin%/scripts/git_hooks.sh}"
  fi
  if [ -z "$plugin" ]; then
    echo "bcode: 이 컴퓨터에 bcode 0.2.9 이상이 없어 구조 검사를 하지 못했다." >&2
    # PR 에서 같은 검사를 하는 레포가 아니면 여기가 마지막이다.
    if [ "$stage" = pre-push ] && ! grep -qsE '^[^#]*/tool-rust-blueprint-bcode/\.github/workflows/arch\.yml@' .github/workflows/*; then
      echo "claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable 과 claude plugin install bcode@blueprint 로 설치한다." >&2
      failed "구조 검사"
    fi
    return
  fi
  # 테스트가 부르는 git 에 새지 않게 이 단계에만 넘긴다.
  BCODE_INDEX="$index" sh "$plugin/scripts/git_hooks.sh" structure </dev/null >&2 || failed "구조 검사"
}

structure
step "린트" lint
step "테스트" run_tests
[ "$stage" = pre-push ] && step "빌드" build
echo "bcode: 모두 통과했다." >&2
