#!/usr/bin/env python3
"""GitHub Release 첨부 올리기 응답을 확인한다. release.yml 의 공개 단계가 부른다.

    gh api --method POST ... | python3 scripts/upload_answer.py <올린 이름>

응답이 엄격한 UTF-8 의 JSON 값 정확히 하나(NaN, Infinity 없음)이고, 그 값이 객체이며, id 가 양의 정수(JSON 정수 표기.
7.0 같은 소수 표기는 float 라 거절된다)이고 name 이 올린 이름과 같을 때만
"<id> <이름>" 한 줄을 찍는다. 그 밖에는 아무것도 찍지 않는다. 부르는 쪽은 빈 출력을 실패로 본다.
jq 는 NaN, Infinity 를 숫자로 받고 큰 정수를 소수로 다뤄 다른 값을 같다고 보므로 쓰지 않는다(32·33차 리뷰).
"""
from __future__ import annotations

import json
import sys


def _refuse(constant: str) -> None:
    raise ValueError(f"JSON 이 아닌 숫자 표기: {constant}")


def answer(raw: bytes, name: str) -> str | None:
    try:
        text = raw.decode("utf-8")
        value = json.loads(text, parse_constant=_refuse)
    except ValueError:
        return None
    if not isinstance(value, dict):
        return None
    asset_id = value.get("id")
    if type(asset_id) is not int or asset_id <= 0 or value.get("name") != name:
        return None
    return f"{asset_id} {name}"


def main() -> int:
    if len(sys.argv) != 2:
        print("쓰는 법: upload_answer.py <올린 이름>", file=sys.stderr)
        return 2
    line = answer(sys.stdin.buffer.read(), sys.argv[1])
    if line is not None:
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
