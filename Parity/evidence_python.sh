#!/bin/sh
# Python 판을 쓰던 때의 scripts/evidence.sh. 비교에서 gate 와 passed() 만 쓴다. Python 판을 지울 때 함께 지운다.
#
#   evidence.sh run <명령> [인자...]        명령을 돌리고, 성공하면 끝의 출력과 함께 남긴다
#   evidence.sh saw "<한 일>" "<본 것>"     화면처럼 명령으로 남길 수 없는 확인을 남긴다
#   evidence.sh reviewed [--commit <커밋>] "<리뷰어>" <보고서>   통과한 리뷰만 남긴다
#   evidence.sh show                        지금 커밋의 기록을 보인다
#   evidence.sh merge [PR] [인자...]         gh pr merge 와 같다. 기록이 다 있을 때만 합친다
#   evidence.sh gate                        PreToolUse 훅. merge 를 거치지 않고 합치려 하면 사람에게 묻게 한다
#
# 기록은 커밋이 아니라 그 내용(tree)에 묶는다. 코드가 한 글자라도 바뀌면 옛 기록은 쓰이지 않고,
# 커밋 글만 고치거나 병합 커밋이 생긴 것은 그대로 쓰인다. .git 안에 두므로 이 컴퓨터에만 남는다.
set -u

die() {
  echo "evidence: $1" >&2
  exit 1
}

# 커밋 $1 의 기록을 두는 폴더.
place() {
  tree="$(git rev-parse -q --verify "$1^{tree}" 2>/dev/null)" || return 1
  echo "$(cd "$(git rev-parse --git-common-dir)" && pwd)/bcode/evidence/$tree"
}

# 지금 폴더의 코드가 커밋과 같아야 무엇을 확인했는지 말할 수 있다.
committed() {
  git diff --quiet HEAD -- 2>/dev/null || die "커밋하지 않은 변경이 있다. 커밋한 뒤 확인한다"
  new="$(git ls-files --others --exclude-standard | head -n 3 | tr '\n' ' ')"
  [ -z "$new" ] || echo "evidence: 커밋에 들어 있지 않은 파일이 있다: $new" >&2
}

has_command() {
  for word in "$@"; do
    case "$word" in -*) return 1 ;; *=*) ;; *) return 0 ;; esac
  done
  return 1
}

run() {
  # 명령 없이 A=1 만 주면 env 가 비밀 값이 든 환경 변수를 모두 내보낸다.
  has_command "$@" || die "돌릴 명령이 없다"
  dir="$(place HEAD)" || die "git 레포가 아니거나 커밋이 없다"
  committed
  log="$(mktemp)" || exit 1
  trap 'rm -f "$log" "$log.code"' EXIT
  # env 로 돌려 PYTHONPATH=src 처럼 앞에 붙은 환경 변수도 받는다.
  { env "$@" 2>&1; echo $? >"$log.code"; } | tee "$log"
  code="$(cat "$log.code")"
  if [ "$code" = 0 ]; then
    (committed) 2>/dev/null || die "명령이 커밋된 파일을 바꿔 남기지 않았다"
    mkdir -p "$dir" && {
      echo "- \`$*\` 가 성공했다."
      tail -n 5 "$log" | awk '{ print "      " $0 }'
    } >>"$dir/run.md"
  else
    echo "evidence: 명령이 $code 로 끝나 남기지 않았다" >&2
  fi
  exit "$code"
}

saw() {
  [ $# -eq 2 ] && [ -n "$1" ] && [ -n "$2" ] || die "한 일과 본 것을 하나씩 적는다"
  dir="$(place HEAD)" || die "git 레포가 아니거나 커밋이 없다"
  committed
  mkdir -p "$dir" && echo "- $1: $2" >>"$dir/run.md"
}

# 보고서 $1 의 판정이 통과인가. Codex 는 JSON 으로, 에이전트는 마지막 줄로 판정을 쓴다.
passed() {
  if [ "$(tr -d '[:space:]' <"$1" | cut -c1)" = "{" ]; then
    python3 -c 'import json, sys; sys.exit(json.load(open(sys.argv[1], encoding="utf-8")).get("merge_ready") is not True)' "$1" 2>/dev/null
  else
    [ "$(grep -v '^[[:space:]]*$' "$1" | tail -n 1 | tr -d '*.[:space:]')" = "머지해도된다" ]
  fi
}

reviewed() {
  commit=HEAD
  [ "${1:-}" = --commit ] && { commit="$2"; shift 2; }
  [ $# -eq 2 ] && [ -n "$1" ] && [ -f "$2" ] || die "리뷰어와 보고서 파일을 적는다"
  passed "$2" || die "통과한 리뷰가 아니라 남기지 않았다. 지적을 고치고 다시 리뷰받는다"
  dir="$(place "$commit")" || die "커밋 $commit 이 없다"
  mkdir -p "$dir" && echo "- $1 이(가) $(git rev-parse --short "$commit") 을 리뷰했고 통과했다." >>"$dir/review.md"
}

show() {
  dir="$(place HEAD)" || die "커밋이 없다"
  echo "## 실행해서 확인한 것"
  cat "$dir/run.md" 2>/dev/null || echo "- 없음"
  echo "## 리뷰"
  cat "$dir/review.md" 2>/dev/null || echo "- 없음"
}

# 인자는 gh pr merge 와 같다. PR 의 마지막 커밋에 기록이 다 있을 때만 그 커밋으로 못 박아 합친다.
merge() {
  top="$(git rev-parse --show-toplevel 2>/dev/null)" || die "git 레포 안에서 돌린다"
  pr="" repo="" option="" fixed=""
  for word in "$@"; do
    case "$option" in
      repo) repo="$word" option=""; continue ;;
      ?*) option=""; continue ;;
    esac
    case "$word" in
      -R | --repo) option=repo ;;
      --repo=*) repo="${word#*=}" ;;
      -R?*) repo="${word#-R}" ;;
      --match-head-commit) option=value fixed=1 ;;
      --match-head-commit=*) fixed=1 ;;
      -b | --body | -F | --body-file | -t | --subject | -A | --author-email) option=value ;;
      -*) ;;
      *) [ -n "$pr" ] || pr="$word" ;;
    esac
  done
  if [ ! -f "$top/archcheck.toml" ]; then
    case "$repo${GH_REPO:-}$pr" in
      *://*) die "다른 레포의 PR 이다. 그 레포의 폴더에서 다시 한다" ;;
    esac
    [ -z "$repo${GH_REPO:-}" ] || die "다른 레포의 PR 이다. 그 레포의 폴더에서 다시 한다"
    gh pr merge "$@"
    exit
  fi
  sha="$(gh pr view ${pr:+"$pr"} ${repo:+-R "$repo"} --json headRefOid -q .headRefOid)" || die "PR 을 찾지 못했다"
  dir="$(place "$sha")" || die "PR 의 마지막 커밋이 이 레포에 없다. git fetch 로 받는다"
  missing=""
  [ -s "$dir/run.md" ] || missing="실행해서 확인한 기록"
  [ -s "$dir/review.md" ] || missing="${missing:+$missing, }통과한 독립 리뷰 기록"
  [ -z "$missing" ] || die "합치지 않았다. 이 PR 에는 다음이 없다: $missing. evidence.sh 의 run 이나 saw 로 확인을, review 스킬로 리뷰를 남기고 다시 한다. 그대로 합칠지는 사람이 정한다"
  # 확인한 뒤에 커밋이 더해졌으면 GitHub 가 합치지 않는다.
  [ -n "$fixed" ] || set -- "$@" --match-head-commit "$sha"
  gh pr merge "$@"
}

gate() {
  event="$(cat)"
  case "$event" in *gh*) ;; *) exit 0 ;; esac
  # Python 이 없어 보지 못했으면 병합이라는 말이 있을 때만 묻는다.
  printf '%s' "$event" | python3 "$(dirname "$0")/../scripts/merge_gate.py" || case "$event" in
    *merge*) echo '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"PR 을 합치는 명령인지 확인하지 못했다. 그대로 돌릴지는 사람이 정한다."}}' ;;
  esac
}

action="${1:-}"
[ $# -gt 0 ] && shift
case "$action" in
  run | saw | reviewed | show | merge | gate) "$action" "$@" ;;
  *) die "run, saw, reviewed, show, merge, gate 가운데 하나를 쓴다" ;;
esac
