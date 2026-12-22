#!/usr/bin/env python3
"""structure-domain 의 Python 표준 라이브러리 이름 표를 만든다.

    python3 scripts/gen_python_stdlib.py            crates/structure/domain/src/python_stdlib.rs 를 다시 쓴다
    python3 scripts/gen_python_stdlib.py --check    커밋된 표가 이 Python 의 표와 같은지 본다(다르면 1)

Python 판은 검사기를 돌리는 Python 의 sys.stdlib_module_names 를 쓴다. 그러면 장비마다 판정이 달라진다.
Rust 판은 이 스크립트를 돌린 Python 의 표를 바이너리에 고정한다. 새 Python 이 나오면 다시 돌려 커밋한다.
"""
from __future__ import annotations

import sys
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / "crates" / "structure" / "domain" / "src" / "python_stdlib.rs"


def render() -> str:
    names = sorted(sys.stdlib_module_names)
    rows = "".join(f'    "{n}",\n' for n in names)
    return (
        f"//! scripts/gen_python_stdlib.py 가 만든 파일이다. 손으로 고치지 않는다.\n"
        f"//! CPython {sys.version_info.major}.{sys.version_info.minor} 의 `sys.stdlib_module_names` {len(names)}개. 이진 탐색하므로 정렬돼 있어야 한다.\n\n"
        f"pub(crate) const MODULES: [&str; {len(names)}] = [\n{rows}];\n"
    )


def main() -> int:
    text = render()
    if "--check" in sys.argv:
        if TARGET.read_text(encoding="utf-8") != text:
            print(f"{TARGET.name} 가 이 Python({sys.version.split()[0]})의 표와 다르다", file=sys.stderr)
            return 1
        return 0
    TARGET.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
