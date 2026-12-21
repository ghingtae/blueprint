#!/usr/bin/env python3
"""무작위 JSDoc 주석에서 Python 판(tsc)이 읽는 의존을 Rust 판도 모두 읽는지 본다(Python ⊆ Rust).

    cargo build --release -p structure-outbound --example probe     먼저 비교용 실행 파일을 만든다
    fuzz_jsdoc.py                       씨앗 1, 2, 3 으로 주석 3000개씩 본다
    fuzz_jsdoc.py --seed N --count M    씨앗과 개수를 정한다(--seed 는 여러 번 줄 수 있다)
    fuzz_jsdoc.py --bin PATH            비교용 실행 파일(기본: target/release/examples/probe)

주석은 import, @import, require, 따옴표, 템플릿, 줄 끝 글자, 줄 머리 별표, 이스케이프 조각을 무작위로 이어 붙여 만든다.
같은 주석을 .ts 와 .js 파일로 한 번씩 읽는다. Rust 판은 주석의 구조를 읽지 않고 원문에서 의존을 찾으므로(설계 7.4절)
tsc 가 읽은 (줄, 모듈)은 하나도 빠지면 안 된다. Rust 만 더 읽은 것은 실패가 아니다. tsc 가 진단을 낸 파일은 Python 판이 A12 로 막으므로 견주지 않는다.
Rust 판이 파일을 오류로 막은 경우도 놓친 것이 아니다.
종료 코드: 0 놓친 의존 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
import tempfile
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

ATOMS = [
    "import", "import(", "import('m1')", 'import("m2")', "import(`m3`)", "@import", "@import {X} from", "@import X from 'm4'", "from", "require", "require('m5')",
    "@type", "@type {", "@param", "@returns", "@typedef", "@foo", "@example", "(", ")", "{", "}", "[", "]", "<", ">", "'", '"', "`", "${", "'m6'", '"m7"', "`m8`",
    " ", " ", " ", "\n * ", "\n * ", "\n", "\r * ", "\r\n * ", "  * ", " ", "*", "//", "// it's", "\\", "\\\n", "\\u0069mport", "\\u{6d}", "\\x6d", "\\0", "\\u00",
    "X", "x.", ",", ".", "|", "=", "=>", "as", "typeof", "it's", "* as X", "{X}", "with {type: 'm9'}", "T", ":", "?",
]


def comment(rng: random.Random) -> str:
    while True:
        # 절반은 @import 로 시작한다. 모듈 자리를 찾는 규칙이 가장 복잡한 곳이다.
        head = rng.choice(["@import ", "@import", "@import {", "@type {import(", ""]) if rng.random() < 0.5 else ""
        body = head + "".join(rng.choice(ATOMS) for _ in range(rng.randint(1, 14)))
        if "*/" not in "/** " + body + " */"[:-2]:
            return body


def typescript(paths: list[Path]) -> dict:
    r = subprocess.run(["node", "-e", ac.TS_READER, str(HARNESS)], input=json.dumps([str(p) for p in paths]), capture_output=True, text=True, encoding="utf-8")
    data = json.loads(r.stdout) if r.returncode == 0 else {"error": r.stderr}
    if "files" not in data:
        print(f"fuzz_jsdoc: TS_READER 를 돌리지 못했다. blueprint 에서 npm ci 를 한다: {str(data.get('error'))[:300]}", file=sys.stderr)
        sys.exit(2)
    return data["files"]


def rust(binary: Path, paths: list[Path]) -> dict:
    jobs = [{"path": str(p), "lang": "typescript"} for p in paths]
    r = subprocess.run([str(binary)], input=json.dumps(jobs), capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        print(f"fuzz_jsdoc: {binary.name} 가 실패했다(종료 코드 {r.returncode}): {r.stderr.strip()[:300]}", file=sys.stderr)
        sys.exit(2)
    return json.loads(r.stdout)


def main() -> int:
    ap = argparse.ArgumentParser(description="tsc 가 JSDoc 에서 읽는 의존을 Rust 판도 모두 읽는지 본다")
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "release" / "examples" / "probe")
    ap.add_argument("--seed", type=int, action="append")
    ap.add_argument("--count", type=int, default=3000)
    a = ap.parse_args()
    if not a.bin.is_file():
        print(f"fuzz_jsdoc: 비교용 실행 파일이 없다: {a.bin}. cargo build --release -p structure-outbound --example probe 를 먼저 돌린다", file=sys.stderr)
        return 2
    missed_total = 0
    for seed in a.seed or [1, 2, 3]:
        rng = random.Random(seed)
        bodies = [comment(rng) for _ in range(a.count)]
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for n, body in enumerate(bodies):
                # 폴더 하나에 파일을 많이 두면 경로를 디스크 표기로 푸는 일이 파일 수의 제곱으로 느려진다.
                folder = Path(tmp) / f"d{n // 200}"
                folder.mkdir(exist_ok=True)
                for ext in ("ts", "js"):
                    path = folder / f"c{n}.{ext}"
                    path.write_text(f"/** {body} */\nlet x;\n", encoding="utf-8", newline="")
                    paths.append(path)
            want, got = typescript(paths), rust(a.bin, paths)
        compared = with_imports = refused = only_rust = 0
        missed = []
        for path in paths:
            w, g = want[str(path)], got[str(path)]
            if w.get("diagnostics") or "error" in w:
                continue
            compared += 1
            with_imports += bool(w["imports"])
            if g.get("error") is not None:
                refused += 1
                continue
            lost = [i for i in w["imports"] if i not in g["imports"]]
            only_rust += any(i not in w["imports"] for i in g["imports"])
            if lost:
                missed.append((path.name, bodies[int(path.stem[1:])], lost))
        print(f"씨앗 {seed}, 파일 {len(paths)}개: tsc 가 진단 없이 읽은 파일 {compared}개(의존이 있는 파일 {with_imports}개), Rust 가 오류로 막음 {refused}, Rust 만 더 읽음 {only_rust}, 놓침 {len(missed)}")
        for name, body, lost in missed[:10]:
            print(f"    놓침 {name} {body!r} tsc 가 읽은 것 {lost}")
        missed_total += len(missed)
    return 1 if missed_total else 0


if __name__ == "__main__":
    sys.exit(main())
