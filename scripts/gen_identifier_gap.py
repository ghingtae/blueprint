#!/usr/bin/env python3
"""oxc 는 이름의 글자로 받고 tsc 는 받지 않는 코드 포인트의 표를 만든다.

    python3 scripts/gen_identifier_gap.py            crates/structure/adapter/outbound/src/identifier_gap.rs 를 다시 쓴다
    python3 scripts/gen_identifier_gap.py --check    커밋된 표가 지금의 oxc 와 typescript 로 만든 표와 같은지 본다(다르면 1)

두 파서의 유니코드 표는 판이 다르다. 그 차이에 드는 글자가 이름에 있으면 tsc 는 Invalid character 로 막고 oxc 는 읽는다.
Rust 판은 그런 파일을 읽지 않는다(설계 7.3절). 어느 쪽의 표도 옮겨 적지 않고 두 쪽에 물어 차이만 둔다.
oxc 쪽은 비교용 실행 파일에 묻는다. 먼저 cargo build --release -p structure-outbound --example probe 를 돌린다.
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
TARGET = HARNESS / "crates" / "structure" / "adapter" / "outbound" / "src" / "identifier_gap.rs"
PROBE = HARNESS / "target" / "release" / "examples" / "probe"
TSC = """
const ts = require("typescript");
const ranges = accepts => {
  const out = [];
  for (let c = 0x80; c <= 0x10ffff; c++) {
    if (!accepts(c, ts.ScriptTarget.Latest)) continue;
    if (out.length && out[out.length - 1][1] + 1 === c) out[out.length - 1][1] = c; else out.push([c, c]);
  }
  return out;
};
process.stdout.write(JSON.stringify({ version: ts.version, start: ranges(ts.isIdentifierStart), part: ranges(ts.isIdentifierPart) }));
"""


def points(ranges: list[list[int]]) -> set[int]:
    return {c for first, last in ranges for c in range(first, last + 1)}


def render() -> str:
    oxc = json.loads(subprocess.run([str(PROBE), "--identifier-letters"], capture_output=True, text=True, check=True).stdout)
    tsc = json.loads(subprocess.run(["node", "-e", TSC], capture_output=True, text=True, check=True, cwd=HARNESS).stdout)
    gap = sorted((points(oxc["start"]) - points(tsc["start"])) | (points(oxc["part"]) - points(tsc["part"])))
    ranges: list[list[int]] = []
    for c in gap:
        if ranges and ranges[-1][1] + 1 == c:
            ranges[-1][1] = c
        else:
            ranges.append([c, c])
    rows = "".join(f"    (0x{first:04X}, 0x{last:04X}),\n" for first, last in ranges)
    return (
        "//! scripts/gen_identifier_gap.py 가 만든 파일이다. 손으로 고치지 않는다.\n"
        f"//! oxc 는 이름의 글자로 받고 TypeScript {tsc['version']} 은 받지 않는 코드 포인트 {len(gap)}개의 구간 {len(ranges)}개. 이진 탐색하므로 정렬돼 있어야 한다.\n\n"
        f"pub(crate) const RANGES: [(u32, u32); {len(ranges)}] = [\n{rows}];\n"
    )


def main() -> int:
    if not PROBE.is_file():
        print(f"gen_identifier_gap: 비교용 실행 파일이 없다: {PROBE}", file=sys.stderr)
        return 2
    text = render()
    if "--check" in sys.argv:
        if TARGET.read_text(encoding="utf-8") != text:
            print(f"{TARGET.name} 가 지금의 oxc 와 typescript 로 만든 표와 다르다. scripts/gen_identifier_gap.py 를 돌려 커밋한다", file=sys.stderr)
            return 1
        return 0
    TARGET.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
