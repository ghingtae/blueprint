#!/bin/sh
# 파서 후보별 release 빌드 시간과 바이너리 크기를 잰다. 후보마다 빈 target 폴더에서 처음부터 빌드한다.
# 의존 crate 소스는 미리 받아 둔다(cargo fetch). 내려받는 시간은 재지 않는다.
set -eu
cd "$(dirname "$0")/.."
cargo fetch --quiet
printf '%s\t%s\t%s\t%s\n' "기능" "빌드(초)" "바이너리(바이트)" "의존 crate 수"
for features in "" py-ruff py-rustpython py-treesitter ts-oxc "py-ruff ts-oxc"; do
  dir="target/measure/$(echo "${features:-none}" | tr ' ' '+')"
  rm -rf "$dir"
  start=$(date +%s)
  cargo build --release --quiet --offline --no-default-features --features "$features" --target-dir "$dir"
  end=$(date +%s)
  crates=$(cargo tree --offline --no-default-features --features "$features" --prefix none -e normal,build | sort -u | wc -l | tr -d ' ')
  printf '%s\t%s\t%s\t%s\n' "${features:-없음}" "$((end - start))" "$(wc -c < "$dir/release/bcode" | tr -d ' ')" "$crates"
done
