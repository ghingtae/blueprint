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
  # workspace 밖의 crate 라 따로 본다. 여기서 보지 않으면 배포 태그를 민 뒤에야 깨진 것을 안다.
  cargo clippy --locked --manifest-path launcher/windows-selector/Cargo.toml -- -D warnings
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

# 배포할 때처럼 선택 스크립트 옆에 실행 파일을 두고, 훅이 부르는 방식으로 이 컴퓨터에서 실행한다.
smoke() {
  bin="$(mktemp -d)"
  cp launcher/bcode.sh "$bin/bcode"
  cp target/debug/bcode "$bin/bcode-$(uname -s)-$(uname -m)"
  chmod +x "$bin/bcode"
  result=0
  node launcher/smoke.mjs "$bin/bcode" || result=1
  rm -rf "$bin"
  return "$result"
}

# GitHub 는 테스트하지 않는다. 테스트는 모두 여기서 한다. Windows 와 Linux 에서는 아무도 돌려 보지 않는다.
build() {
  oldest="$(command -v python3.11 || uv python find 3.11)" || { echo "Python 3.11 이 없다. bcode 가 지원하는 가장 낮은 버전이라 테스트에 필요하다. uv python install 3.11 로 설치한다." >&2; return 1; }
  cargo build --locked --release -p structure-outbound --example probe
  smoke
  std="$(python3 -c 'import sysconfig; print(sysconfig.get_paths()["stdlib"])')"
  corpus="python3 Parity/compare.py --py-corpus '$std' --skip-dir site-packages --min-files 1900 --expect Parity/stdlib_expected.toml"
  # 구문 해석기의 시험 자료. Rust 판이 Python 판보다 덜 막는 파일이 없어야 한다.
  ruff="$(cargo metadata --format-version 1 --locked | python3 -c 'import json, os, sys; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "ruff_python_parser"))')/resources"
  strict="python3 Parity/compare.py --py-corpus '$ruff' --min-files 400 --not-looser"
  together \
    "cargo run --quiet --locked -p bcode -- check" \
    "'$oldest' -m compileall -q -x '/(fixtures|node_modules|target)/' ." \
    "'$oldest' -m unittest discover -s tests" \
    "$corpus" \
    "$corpus --python 3.9 --python 3.11 --python 3.13" \
    "$strict" \
    "$strict --python 3.7 --python 3.8 --python 3.9 --python 3.10 --python 3.11 --python 3.12 --python 3.13 --python 3.14 --python 3.15" \
    "python3 scripts/gen_python_stdlib.py --check" \
    "python3 Parity/gen_ntpath_cases.py --check" \
    "python3 Parity/compare.py" \
    "python3 Parity/diff_cli.py --min-scenarios 240" \
    "python3 Parity/diff_cli.py --unapproved" \
    "python3 Parity/fuzz_guard.py --seed 1" \
    "python3 Parity/fuzz_guard.py --seed 2" \
    "python3 Parity/fuzz_guard.py --seed 3"
}
