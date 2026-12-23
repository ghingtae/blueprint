#!/bin/sh
# bcode 가 만든 파일이다. 레포마다 다른 명령은 commands.sh 에 적는다.
#   pre-commit: 구조 검사, 린트, 테스트
#   pre-push:   위의 것과 빌드
# 손으로 돌려 볼 때: sh .githooks/run.sh pre-push
stage="$1"
zero=0000000000000000000000000000000000000000
cd "$(git rev-parse --show-toplevel)" || exit 1

# git 은 pre-push 에 원격 이름과 주소를 넘기고, 올릴 것을 표준 입력으로 준다.
if [ "$stage" = pre-push ] && [ $# -gt 1 ]; then
  # 브랜치를 지우기만 하는 푸시는 검사할 코드가 없다.
  kept=0 other=0
  head="$(git rev-parse -q --verify HEAD)"
  while read -r _ sha _ _; do
    [ "$sha" = "$zero" ] && continue
    kept=1
    [ "$(git rev-parse -q --verify "$sha^{commit}")" = "$head" ] || other=1
  done
  [ "$kept" = 0 ] && exit 0
  if [ "$other" = 1 ] || ! git diff --quiet HEAD -- 2>/dev/null; then
    echo "bcode: 올리는 커밋과 지금 폴더의 파일이 다르다. 검사하는 것은 지금 폴더다." >&2
  fi
fi

# git 이 훅에 넘긴 GIT_DIR, GIT_INDEX_FILE 이 남으면 테스트가 부르는 git 이 이 레포를 건드린다.
unset $(git rev-parse --local-env-vars)

failed() {
  echo "" >&2
  echo "bcode: '$1' 에서 멈췄다. 아직 $([ "$stage" = pre-push ] && echo 올라가지 || echo 커밋되지) 않았다." >&2
  echo "바로 위에 나온 내용을 고치고 다시 한다. 혼자 풀기 어려우면 Claude 에게 '커밋이 막혔어. 고쳐 줘'라고 말한다." >&2
  exit 1
}

# 명령 하나라도 실패하면 멈추도록 -e 를 켠 새 셸에서 돌린다.
step() {
  echo "bcode: $1" >&2
  sh -ec '. ./.githooks/commands.sh; "$1"' sh "$2" </dev/null >&2 || failed "$1"
}

structure() {
  echo "bcode: 구조 검사" >&2
  plugin="${BCODE_HOME:-}"
  if [ -z "$plugin" ]; then
    plugin="$(ls -d "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/plugins/cache/*/bcode/*/scripts/git_hooks.sh 2>/dev/null | sort -V | tail -n 1)"
    plugin="${plugin%/scripts/git_hooks.sh}"
  fi
  if [ -z "$plugin" ]; then
    echo "bcode: 이 컴퓨터에 bcode 0.2.9 이상이 없어 구조 검사를 하지 못했다. PR 의 검사가 본다." >&2
    return
  fi
  sh "$plugin/scripts/git_hooks.sh" structure </dev/null >&2 || failed "구조 검사"
}

structure
step "린트" lint
step "테스트" run_tests
[ "$stage" = pre-push ] && step "빌드" build
echo "bcode: 모두 통과했다." >&2
