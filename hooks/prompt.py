from __future__ import annotations

import json
import sys
from pathlib import Path

from _load import archcheck as ac, read_event

MODE_FIRST = "이 메시지가 코드, 설정, 문서를 만들거나 고치는 일이면(하던 일을 이어 하는 것도 포함한다) 다른 도구보다 먼저 Skill 도구로 bcode:mode 를 부른다. 본문이 이미 문맥에 있으면 다시 부르지 않고 그 순서를 따른다. 묻는 말에 답만 하면 되는 일이면 부르지 않는다."


def main() -> int:
    if ac.find_config(ac.on_disk(Path(read_event().get("cwd") or "."))) is not None:
        context = {"hookEventName": "UserPromptSubmit", "additionalContext": MODE_FIRST}
        print(json.dumps({"hookSpecificOutput": context}, ensure_ascii=False, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
