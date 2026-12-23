#!/bin/sh
# 무엇을 실행해서 무엇을 봤는지, 누가 리뷰했는지를 남기고, 병합하기 전에 있는지 본다.
#
#   evidence.sh run <명령> [인자...]        명령을 돌리고, 성공하면 끝의 출력과 함께 남긴다
#   evidence.sh saw "<한 일>" "<본 것>"     화면처럼 명령으로 남길 수 없는 확인을 남긴다
#   evidence.sh reviewed [--commit <커밋>] "<리뷰어>" <보고서>   통과한 리뷰만 남긴다
#   evidence.sh show                        지금 커밋의 기록을 보인다
#   evidence.sh gate                        PreToolUse 훅. 기록 없이 PR 을 합치려 하면 사람에게 묻게 한다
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

run() {
  [ $# -gt 0 ] || die "돌릴 명령이 없다"
  committed
  dir="$(place HEAD)" || die "커밋이 없다"
  log="$(mktemp)" || exit 1
  { "$@" 2>&1; echo $? >"$log.code"; } | tee "$log"
  code="$(cat "$log.code")"
  if [ "$code" = 0 ]; then
    committed
    mkdir -p "$dir" && {
      echo "- \`$*\` 가 성공했다."
      tail -n 5 "$log" | sed 's/^/      /'
    } >>"$dir/run.md"
  else
    echo "evidence: 명령이 $code 로 끝나 남기지 않았다" >&2
  fi
  rm -f "$log" "$log.code"
  exit "$code"
}

saw() {
  [ $# -eq 2 ] && [ -n "$1" ] && [ -n "$2" ] || die "한 일과 본 것을 하나씩 적는다"
  committed
  dir="$(place HEAD)" || die "커밋이 없다"
  mkdir -p "$dir" && echo "- $1: $2" >>"$dir/run.md"
}

reviewed() {
  commit=HEAD
  [ "${1:-}" = --commit ] && { commit="$2"; shift 2; }
  [ $# -eq 2 ] && [ -n "$1" ] && [ -f "$2" ] || die "리뷰어와 보고서 파일을 적는다"
  # Codex 는 JSON 으로, 에이전트는 마지막 줄로 판정을 쓴다.
  grep -qE '"merge_ready"[[:space:]]*:[[:space:]]*true' "$2" ||
    grep -v '^[[:space:]]*$' "$2" | tail -n 1 | grep -q '머지해도 된다' ||
    die "통과한 리뷰가 아니라 남기지 않았다. 지적을 고치고 다시 리뷰받는다"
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

ask() {
  printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"%s"}}\n' "$1"
  exit 0
}

# 병합 명령 $1 이 합칠 커밋.
target() (
  set -f
  pr="$(echo "$1" | sed -nE 's#.*pulls/([0-9]+)/merge.*#\1#p')" repo="" sha="" option="" seen=""
  for word in $1; do
    case "$option" in
      -R | --repo) repo="$word" option=""; continue ;;
      --match-head-commit) sha="$word" option=""; continue ;;
      ?*) option=""; continue ;;
    esac
    case "$word" in
      --repo=* | -R?*) repo="${word#--repo=}" repo="${repo#-R}" ;;
      --match-head-commit=*) sha="${word#*=}" ;;
      -R | --repo | --match-head-commit | -b | --body | -F | --body-file | -t | --subject | -A | --author-email) option="$word" ;;
      -*) ;;
      merge) seen=1 ;;
      *) [ -n "$seen" ] && [ -z "$pr" ] && pr="$word" ;;
    esac
  done
  [ -n "$sha" ] && { echo "$sha"; return; }
  gh pr view ${pr:+"$pr"} ${repo:+-R "$repo"} --json headRefOid -q .headRefOid 2>/dev/null
)

gate() {
  event="$(cat)"
  case "$event" in *merge*) ;; *) exit 0 ;; esac
  # JSON 글자열 안의 줄바꿈과 따옴표를 명령의 경계로 바꾼다.
  flat="$(printf '%s' "$event" | tr '\n' ' ' | sed -e 's/\\n/;/g' -e 's/\\"/ /g')"
  merges="$(printf '%s' "$flat" | grep -oE '(gh [^;|&"]*pr +merge|gh +api [^;|&"]*pulls/[0-9]+/merge)[^;|&"]*')"
  [ -n "$merges" ] || exit 0
  at="$(printf '%s' "$flat" | sed -nE 's/.*"cwd" *: *"([^"]*)".*/\1/p')"
  cd "${at:-.}" 2>/dev/null || exit 0
  into="$(printf '%s' "$flat" | sed -nE 's/.*(["; &])cd +([^ ;|&"]+).*gh .*/\2/p')"
  [ -z "$into" ] || cd "$into" 2>/dev/null || :
  top="$(git rev-parse --show-toplevel 2>/dev/null)" && [ -f "$top/archcheck.toml" ] || exit 0
  while read -r merge; do
    sha="$(target "$merge")"
    dir="$( [ -n "$sha" ] && place "$sha")" ||
      ask "합치려는 커밋을 이 레포에서 찾지 못해 확인한 기록이 있는지 모른다. git fetch 로 받고 --match-head-commit 으로 커밋을 적는다. 그대로 합칠지는 사람이 정한다."
    missing=""
    [ -s "$dir/run.md" ] || missing="실행해서 확인한 기록"
    [ -s "$dir/review.md" ] || missing="${missing:+$missing, }통과한 독립 리뷰 기록"
    [ -z "$missing" ] || ask "이 PR 에는 다음이 없다: $missing. 확인을 마치고 합치는 것이 원칙이다. 그대로 합칠지는 사람이 정한다."
  done <<EOF
$merges
EOF
  exit 0
}

action="${1:-}"
[ $# -gt 0 ] && shift
case "$action" in
  run | saw | reviewed | show | gate) "$action" "$@" ;;
  *) die "run, saw, reviewed, show, gate 가운데 하나를 쓴다" ;;
esac
