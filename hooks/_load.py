from __future__ import annotations

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "archcheck"))
try:
    import archcheck
except ImportError:
    guard = Path(sys.argv[0]).name == "guard.py"
    print(
        "blueprint: Python 3.11 이상이 필요하다. "
        + ("보호 파일을 판정할 수 없어 이 도구 호출을 막는다." if guard else "구조 검사를 건너뛴다(CI 는 계속 검사한다)."),
        file=sys.stderr,
    )
    sys.exit(2 if guard else 1)


def read_event() -> dict:
    return json.load(sys.stdin)


def target_path(event: dict) -> Path | None:
    ti = event.get("tool_input") or {}
    fp = ti.get("file_path") or ti.get("notebook_path") or ti.get("path")
    if not fp:
        return None
    p = Path(fp)
    if not p.is_absolute():
        p = Path(event.get("cwd") or ".") / p
    return archcheck.on_disk_file(p)
