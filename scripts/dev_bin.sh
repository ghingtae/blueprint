#!/bin/sh
# 고치고 있는 코드로 bin/ 을 만든다. 배포할 때는 release.yml 이 만들고, 소스 브랜치에는 커밋하지 않는다.
# 훅과 스크립트가 bin/bcode 를 부르므로 이 폴더를 플러그인으로 쓰거나 테스트하기 전에 돌린다.
set -eu
cd "$(dirname "$0")/.."
cargo build --quiet --locked -p bcode
mkdir -p bin
name="bcode-$(uname -s)-$(uname -m)"
# 실행 중인 파일에 덮어쓰면 macOS 가 그 뒤의 실행을 죽인다. 새 파일을 만들어 바꿔 넣는다.
cp target/debug/bcode "bin/$name.new" && mv -f "bin/$name.new" "bin/$name"
cp launcher/bcode.sh bin/bcode.new && chmod +x bin/bcode.new && mv -f bin/bcode.new bin/bcode
