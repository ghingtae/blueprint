#!/bin/sh
# 이 장비에 맞는 bcode 실행 파일을 골라 그대로 넘긴다. PATH 에서 아무것도 찾지 않는다.
for uname in /usr/bin/uname /bin/uname; do
  [ -x "$uname" ] && break
done
bin="$0-$("$uname" -s)-$("$uname" -m)"
[ -x "$bin" ] || { echo "bcode: 이 장비용 실행 파일이 없다: ${bin##*/}" >&2; exit 2; }
exec "$bin" "$@"
