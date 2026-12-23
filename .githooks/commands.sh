# 커밋과 푸시 전에 돌릴 명령. 레포에 맞게 고친다. 한 줄이라도 실패하면 멈춘다.

# 서로 기대지 않는 명령을 함께 돌리고, 실패한 것의 글만 보인다.
together() {
  # 검사기는 경로의 폴더마다 목록을 읽는다. 기본 임시 폴더에 다른 프로그램의 것이 수만 개 쌓여 있으면 몇 배 느려진다.
  logs="$(mktemp -d /tmp/bcode.XXXXXX)"
  mkdir "$logs/tmp"
  export TMPDIR="$logs/tmp"
  n=0
  for command in "$@"; do
    n=$((n + 1))
    (sh -ec "$command" >"$logs/$n" 2>&1 || { echo "실패: $command"; cat "$logs/$n"; touch "$logs/failed"; }) &
  done
  wait
  failed=0
  [ -e "$logs/failed" ] && failed=1
  rm -rf "$logs"
  unset TMPDIR
  return "$failed"
}

lint() {
  # 설치된 bcode 가 아니라 고치고 있는 검사기로 자기 자신을 본다.
  python3 archcheck/archcheck.py
  cargo fmt --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
}

run_tests() {
  cargo build --locked -p bcode
  set -- "cargo test --workspace --locked"
  for file in tests/test_*.py; do
    name="${file##*/}"
    set -- "$@" "python3 -m unittest tests.${name%.py}"
  done
  together "$@"
}

# GitHub 는 Linux 와 Windows 만 본다. macOS 의 동등성 비교는 여기서만 한다.
build() {
  cargo build --locked --release -p structure-outbound --example probe
  together \
    "cargo run --quiet --locked -p bcode -- check" \
    "python3 Parity/compare.py" \
    "python3 Parity/diff_cli.py --min-scenarios 240" \
    "python3 Parity/diff_cli.py --unapproved" \
    "python3 Parity/fuzz_guard.py --seed 1" \
    "python3 Parity/fuzz_guard.py --seed 2" \
    "python3 Parity/fuzz_guard.py --seed 3"
}
