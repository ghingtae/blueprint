#!/bin/sh
# 이 장비에 맞는 bcode 실행 파일을 골라 그대로 넘긴다. PATH 에서 아무것도 찾지 않는다.
for uname in /usr/bin/uname /bin/uname; do
  [ -x "$uname" ] && break
done
# `sh bcode` 로 부르면 $0 에 폴더가 없고, 그대로 실행하면 셸이 PATH 에서 찾는다.
case "$0" in
  */*) here="$0" ;;
  *) here="./$0" ;;
esac
system="$("$uname" -s)"
case "$system" in
  # Git Bash. 장비는 옆의 선택기가 고른다.
  MINGW* | MSYS* | CYGWIN*) bin="$here.exe" ;;
  *) bin="$here-$system-$("$uname" -m)" ;;
esac
if [ ! -x "$bin" ]; then
  echo "bcode: 이 장비용 실행 파일이 없다: ${bin##*/}" >&2
  # 훅에서 2 는 막는다는 뜻이다. 지키지 못하면 막아야 하는 것은 guard 뿐이고, 메시지 훅이 2 로 끝나면 사용자의 메시지가 지워진다.
  [ "${1:-} ${2:-}" = "hook guard" ] && exit 2
  exit 1
fi
exec "$bin" "$@"
