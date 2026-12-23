#!/bin/sh
# 커밋과 푸시 전에 이 컴퓨터에서 검사하게 한다.
#
#   git_hooks.sh install <레포> [--lint 명령] [--test 명령] [--build 명령] [--replace]
#       .githooks/ 를 만들고 켠다. 명령을 주지 않으면 archcheck.toml 의 언어를 보고 정한다. 옵션은 되풀이할 수 있다.
#       이미 있는 commands.sh 는 고치지 않는다.
#   git_hooks.sh on <레포> [--replace]
#       이미 .githooks/ 가 있는 레포를 새로 받았을 때 켠다. 켜는 것은 컴퓨터마다 한 번이다.
#   git_hooks.sh notice      SessionStart 훅. 없거나 꺼져 있으면 알린다.
#   git_hooks.sh structure   지금 폴더의 구조 검사. .githooks/run.sh 가 부른다.
set -u
home="$(cd "$(dirname "$0")/.." && pwd)"
nl='
'

die() {
  echo "git_hooks: $1" >&2
  exit 1
}

# 이 레포가 이미 쓰는 다른 훅. 없으면 빈 글.
other_hooks() {
  path="$(git -C "$1" config core.hooksPath)"
  case "$path" in
    .githooks) return ;;
    ?*) echo "core.hooksPath=$path"; return ;;
  esac
  for name in .husky lefthook.yml .lefthook.yml .pre-commit-config.yaml; do
    [ -e "$1/$name" ] && { echo "$name"; return; }
  done
  dir="$(cd "$1" && cd "$(git rev-parse --git-path hooks)" 2>/dev/null && pwd)" || return
  for file in "$dir"/*; do
    case "$file" in *.sample) continue ;; esac
    [ -f "$file" ] && [ -x "$file" ] && { echo "$file"; return; }
  done
}

languages() {
  sed -n 's/^[[:space:]]*lang[[:space:]]*=[[:space:]]*["'\'']\([a-z]*\)["'\''].*/\1/p' "$1/archcheck.toml" | sort -u
}

# 언어 하나의 단계 하나. 첫 줄은 그 언어의 코드가 생겼는지 보는 파일, 나머지는 명령이다.
defaults() {
  case "$1:$2" in
    rust:lint) printf '%s\n' Cargo.toml "cargo fmt --all --check" "cargo clippy --workspace --all-targets -- -D warnings" ;;
    rust:test) printf '%s\n' Cargo.toml "cargo test --workspace" ;;
    rust:build) printf '%s\n' Cargo.toml "cargo build --workspace" ;;
    python:lint) printf '%s\n' pyproject.toml "python3 -m ruff check ." ;;
    python:test) printf '%s\n' pyproject.toml "python3 -m pytest" ;;
    python:build) printf '%s\n' pyproject.toml "python3 -m build" ;;
    typescript:lint) printf '%s\n' package.json "npm run lint" ;;
    typescript:test) printf '%s\n' package.json "npm test" ;;
    typescript:build) printf '%s\n' package.json "npm run build" ;;
    kotlin:lint) printf '%s\n' gradlew "./gradlew lint" ;;
    kotlin:test) printf '%s\n' gradlew "./gradlew test" ;;
    kotlin:build) printf '%s\n' gradlew "./gradlew assemble" ;;
    swift:lint) printf '%s\n' Package.swift "swift format lint --strict --recursive Sources" ;;
    swift:test) printf '%s\n' Package.swift "swift test" ;;
    swift:build) printf '%s\n' Package.swift "swift build" ;;
  esac
}

# 함수 하나를 적는다. $1 함수 이름, $2 단계, $3 직접 준 명령, $4 언어들
render() {
  echo ""
  echo "$1() {"
  if [ -n "$3" ]; then
    printf '%s\n' "$3" | sed 's/^/  /'
  else
    for lang in $4; do
      defaults "$lang" "$2" | {
        read -r marker
        echo "  if [ -f $marker ]; then"
        sed 's/^/    /'
        echo "  else"
        echo "    echo \"bcode: $marker 이 아직 없어 건너뛴다.\""
        echo "  fi"
      }
    done
  fi
  echo "}"
}

switch_on() {
  git -C "$1" config core.hooksPath .githooks || die "git 설정을 바꾸지 못했다"
  echo "켰다. 이제 이 컴퓨터에서 커밋하면 린트와 테스트를, 푸시하면 빌드까지 검사한다."
}

setup() {
  mode="$1"
  shift
  [ $# -gt 0 ] || die "레포 경로를 적는다"
  repo="$1"
  shift
  lint="" test="" build="" replace=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --replace) replace=1; shift; continue ;;
      --lint | --test | --build) [ "$mode" = install ] && [ $# -gt 1 ] || die "$1 을 쓸 수 없다" ;;
      *) die "모르는 옵션이다: $1" ;;
    esac
    case "$1" in
      --lint) lint="$lint${lint:+$nl}$2" ;;
      --test) test="$test${test:+$nl}$2" ;;
      --build) build="$build${build:+$nl}$2" ;;
    esac
    shift 2
  done
  top="$(git -C "$repo" rev-parse --show-toplevel 2>/dev/null)" || die "$repo 는 git 레포가 아니다. git init 을 먼저 한다"
  other="$(other_hooks "$top")"
  if [ -n "$other" ] && [ "$replace" = 0 ]; then
    die "이 레포는 이미 다른 훅을 쓴다($other). 그 훅이 하던 일을 --lint, --test, --build 로 옮기고 --replace 를 붙인다. 옛 훅은 지우지 않고 끄기만 한다"
  fi
  if [ "$mode" = on ]; then
    [ -f "$top/.githooks/run.sh" ] || die "$top 에 .githooks/run.sh 가 없다. install 을 쓴다"
    switch_on "$top"
    return
  fi
  [ -f "$top/archcheck.toml" ] || die "$top 에 archcheck.toml 이 없다. new-service 스킬로 먼저 만든다"
  langs="$(languages "$top")"
  [ -n "$langs" ] || die "archcheck.toml 에서 lang 을 찾지 못했다"
  mkdir -p "$top/.githooks" || die ".githooks 를 만들지 못했다"
  for name in pre-commit pre-push run.sh .gitattributes; do
    cp "$home/templates/githooks/$name" "$top/.githooks/$name" || die "$name 을 만들지 못했다"
  done
  chmod +x "$top/.githooks/pre-commit" "$top/.githooks/pre-push" || die "실행 권한을 주지 못했다"
  if [ -f "$top/.githooks/commands.sh" ]; then
    echo "commands.sh 는 이미 있어 그대로 두었다."
  else
    {
      echo "# 커밋과 푸시 전에 돌릴 명령. 레포에 맞게 고친다. 한 줄이라도 실패하면 멈춘다."
      render lint lint "$lint" "$langs"
      render run_tests test "$test" "$langs"
      render build build "$build" "$langs"
    } >"$top/.githooks/commands.sh" || die "commands.sh 를 만들지 못했다"
  fi
  # Windows 에서 만들어도 다른 컴퓨터에서 실행할 수 있게 실행 권한을 함께 올린다.
  git -C "$top" add --chmod=+x .githooks/pre-commit .githooks/pre-push && git -C "$top" add .githooks || die "git add 를 하지 못했다"
  echo "만듦 $top/.githooks/"
  switch_on "$top"
  echo "남은 일: sh .githooks/run.sh pre-push 를 돌려 모두 통과하는지 본다."
}

notice() {
  top="$(git -C "${CLAUDE_PROJECT_DIR:-.}" rev-parse --show-toplevel 2>/dev/null)" || return 0
  [ -f "$top/archcheck.toml" ] || return 0
  [ "$(git -C "$top" config core.hooksPath)" = .githooks ] && [ -f "$top/.githooks/run.sh" ] && return 0
  [ -z "$(other_hooks "$top")" ] || return 0
  if [ -f "$top/.githooks/run.sh" ]; then
    echo "이 레포의 커밋·푸시 전 검사가 이 컴퓨터에서는 꺼져 있다. 사용자에게 알리고, 켜도 된다고 하면 다음을 실행한다: sh \"$home/scripts/git_hooks.sh\" on \"$top\""
  else
    echo "이 레포에는 커밋·푸시 전 검사가 없다. 사용자에게 한 번 알리고, 원하면 git-hooks 스킬로 만든다."
  fi
}

command="${1:-}"
[ $# -gt 0 ] && shift
case "$command" in
  install | on) setup "$command" "$@" ;;
  notice) notice ;;
  structure) exec python3 "$home/archcheck/archcheck.py" ;;
  *) die "install, on, notice, structure 가운데 하나를 적는다" ;;
esac
