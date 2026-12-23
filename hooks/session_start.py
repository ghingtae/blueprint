from __future__ import annotations

import sys
from pathlib import Path

from _load import archcheck as ac, read_event


def main() -> int:
    cwd = ac.on_disk(Path(read_event().get("cwd") or "."))
    if ac.find_config(cwd) is None:
        return 0
    print(
        "이 레포는 팀 공통 아키텍처를 쓴다(bcode). 코드를 만들거나 고치는 일은 mode 스킬로 시작한다. "
        "파일을 고치면 구조 검사가 자동으로 돌고, 위반은 예외로 두지 않고 고친다. "
        f"규칙 원천: {ac.RULES_FILE}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
