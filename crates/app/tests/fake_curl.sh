#!/bin/sh
# 네트워크 대신 쓰는 가짜 curl. 테스트가 bin/curl 로 링크한다. 받은 인자를 calls 에 남기고 answer 를 낸다. answer 가 없으면 실패한다.
top=$(dirname "$0")/..
echo "$@" >> "$top/calls"
[ -f "$top/answer" ] || exit 6
cat "$top/answer"
