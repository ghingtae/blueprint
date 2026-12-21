#!/usr/bin/env python3
"""무작위 Bash 명령에서 Python 판의 guard 가 막는 것을 Rust 판도 막는지 본다(Python ⊆ Rust).

    cargo build -p bcode                먼저 실행 파일을 만든다
    fuzz_guard.py                       씨앗 1, 2, 3 으로 명령 2000개씩 본다
    fuzz_guard.py --seed N --count M    씨앗과 개수를 정한다(--seed 는 여러 번 줄 수 있다)
    fuzz_guard.py --bin PATH            비교할 실행 파일(기본: target/debug/bcode)

명령은 보호 경로, 연산자, 따옴표, 주석 글자, 경로 조각을 무작위로 이어 붙여 만든다. diff_cli.py 의 시나리오는 손으로 고른 명령이고,
이 스크립트는 고르지 않은 명령에서 같은 방향(놓침 0)을 확인한다. Rust 만 막는 명령은 실패가 아니다. 그 방향의 차이는 expected_diffs.toml 이 다룬다.
종료 코드: 0 Python 판이 막고 Rust 판이 놓친 명령이 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
ATOMS = [
    ".env", ".env.local", "a/.env", "x.pem", ".claude/settings.json", "keystore.properties", ".ENV", "cat", "ls", "echo", "x", "a b",
    ";", "|", "&&", "#", "#n", "'", '"', "\\", " ", " ", " ", "\n", "\t", "(", ")", "<", ">", "./", "//", "/./", "..", "$", "`",
    '""', "''", "\x1c", "\x1f", "\u00a0", "<<EOF\n",
]


def python_guard():
    """hooks/guard.py 를 모듈로 불러온다. _load.py 가 sys.argv[0] 을 보므로 이름을 맞춘다."""
    sys.path.insert(0, str(HARNESS / "hooks"))
    argv, sys.argv = sys.argv, ["guard.py"]
    try:
        import guard
    finally:
        sys.argv = argv
    return guard


def main() -> int:
    ap = argparse.ArgumentParser(description="Python guard 가 막는 Bash 명령을 Rust guard 도 막는지 본다")
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "debug" / "bcode")
    ap.add_argument("--seed", type=int, action="append")
    ap.add_argument("--count", type=int, default=2000)
    a = ap.parse_args()
    if not a.bin.is_file():
        print(f"fuzz_guard: 비교할 실행 파일이 없다: {a.bin}. 먼저 cargo build -p bcode 를 돌린다", file=sys.stderr)
        return 2
    guard = python_guard()
    rules = guard.ac.load_rules()

    def python_blocks(command: str) -> bool:
        return any(guard.protected(token, rules) for token in guard.command_tokens(command))

    def rust_blocks(command: str) -> bool:
        event = json.dumps({"tool_name": "Bash", "cwd": str(HARNESS), "tool_input": {"command": command}})
        r = subprocess.run([str(a.bin), "hook", "guard"], input=event, capture_output=True, text=True, encoding="utf-8", timeout=60)
        if r.returncode not in (0, 2):
            print(f"fuzz_guard: guard 가 {r.returncode} 로 끝났다: {command!r}: {r.stderr}", file=sys.stderr)
            sys.exit(2)
        return r.returncode == 2

    missed_total = 0
    for seed in a.seed or [1, 2, 3]:
        rng = random.Random(seed)
        commands = ["".join(rng.choice(ATOMS) for _ in range(rng.randint(1, 9))) for _ in range(a.count)]
        with ThreadPoolExecutor(max_workers=8) as pool:
            rust = list(pool.map(rust_blocks, commands))
        python = [python_blocks(c) for c in commands]
        missed = [c for c, p, r in zip(commands, python, rust) if p and not r]
        both = sum(p and r for p, r in zip(python, rust))
        only_rust = sum(r and not p for p, r in zip(python, rust))
        print(f"씨앗 {seed}, 명령 {len(commands)}개: 둘 다 막음 {both}, Rust 만 막음 {only_rust}, Python 만 막음(놓침) {len(missed)}")
        for c in missed[:10]:
            print(f"    놓침 {c!r} Python 의 낱말 {guard.command_tokens(c)}")
        missed_total += len(missed)
    return 1 if missed_total else 0


if __name__ == "__main__":
    sys.exit(main())
