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
bin="$here-$("$uname" -s)-$("$uname" -m)"
[ -x "$bin" ] || { echo "bcode: 이 장비용 실행 파일이 없다: ${bin##*/}" >&2; exit 2; }
exec "$bin" "$@"
