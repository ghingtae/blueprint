#!/usr/bin/env python3
"""무작위 Bash 명령에서 Python 판의 guard 가 막는 것을 Rust 판도 막는지 본다(Python ⊆ Rust).

    cargo build -p bcode                먼저 실행 파일을 만든다
    fuzz_guard.py                       씨앗 1, 2, 3 으로 명령 2000개씩 본다
    fuzz_guard.py --seed N --count M    씨앗과 개수를 정한다(--seed 는 여러 번 줄 수 있다)
    fuzz_guard.py --bin PATH            비교할 실행 파일(기본: target/debug/bcode)

명령은 보호 경로, 연산자, 따옴표, 주석 글자, 경로 조각을 무작위로 이어 붙여 만든다. diff_cli.py 의 시나리오는 손으로 고른 명령이고,
이 스크립트는 고르지 않은 명령에서 같은 방향(놓침 0)을 확인한다. Rust 만 막는 명령은 실패가 아니다. 그 방향의 차이는 expected_diffs.toml 이 다룬다.
패턴도 같은 방향으로 본다. 문자 범위(`[z-a!]`)가 든 무작위 패턴을 archcheck.toml 의 generated 에 적고 파일을 고치는 Edit 훅을 두 판에 넣는다.
패턴 일치는 CPython 의 fnmatch 가 기준이고 Rust 판은 그 변환을 따라 적었다(8차 리뷰 10번이 뒤집힌 범위 뒤의 `!` 에서,
9차 리뷰 10번이 그 `!` 뒤의 `-` 에서 어긋난 것을 찾았다. 뒤의 것은 Rust 판만 막는 쪽이라 "Rust 만 막음"의 수로 보인다).
패턴은 반대 방향도 본다. Rust 판이 일부러 더 막는 것은 둘이다(설계 9.3절). 대소문자를 접은 표기와, 구분자를 `/` 나 `\\` 한쪽으로 모은 표기로도 견준다.
CPython 의 fnmatch 가 그 표기들 가운데 어느 것에서도 맞다고 하지 않는데 Rust 판이 막으면 실패다(10차 리뷰 15번. 앞 판은 대문자만 보고 가려서
`[\\-c].ts` 와 `[.ts` 처럼 구분자를 모은 표기에서만 맞는 것을 결함으로 셌다).
Bash 가 기준인 검사도 한다(25차 리뷰 4번). 따옴표, `$'...'`, 줄 이어쓰기, 주석처럼 보이는 글자, 명령 치환, 중괄호를 무작위로 이은 명령을
진짜 Bash 로 돌려, cat, ls, echo 가 받은 인자에 보호 경로가 있으면 Rust 판이 그 명령을 막아야 한다(`--file=경로` 는 인자가 경로와 다르므로 Bash 가 넘겼다고 세지 않는다). 22~25차 리뷰가 차례마다 찾은 놓침이 이 꼴이다.
명령은 빈 임시 폴더에서 PATH 를 비우고 돌린다. 재료에 출력 리다이렉션과 다른 명령 이름이 없어 아무것도 바꾸지 않는다.
값을 계산해야 아는 인자(변수의 값, 와일드카드, `$'\\x2e'` 같은 이스케이프 표기)는 재료에 넣지 않았다. guard 가 보지 않는 것이다(설계 12절).
종료 코드: 0 Python 판이나 Bash 가 보호 경로를 다룬다고 한 명령을 Rust 판이 놓친 것도, 어느 표기로도 맞지 않는데 Rust 판만 막은 것도 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
ATOMS = [
    ".env", ".env.local", "a/.env", "x.pem", ".claude/settings.json", "keystore.properties", ".ENV", "cat", "ls", "echo", "x", "a b",
    ";", "|", "&&", "#", "#n", "'", '"', "\\", " ", " ", " ", "\n", "\t", "(", ")", "<", ">", "./", "//", "/./", "..", "$", "`",
    '""', "''", "\x1c", "\x1f", "\u00a0", "<<EOF\n",
    # 24차 리뷰 5번. 주석이 아닌 # 뒤의, 따옴표가 섞인 보호 경로. Python 판은 놓치므로 이 방향의 검사에는 걸리지 않고 "Rust 만 막음"으로 보인다.
    "${x:-;#}", '.e"nv"', '.claude/"settings.json"', "'.e'nv",
]
# Bash 가 기준인 검사의 재료. 조각을 아무렇게나 이으면 거의 다 구문 오류라 Bash 가 아무것도 넘기지 않는다(2000개 가운데 9개였다).
# 그래서 명령의 뼈대는 맞게 짓고, 보호 경로의 표기와 그 둘레의 글만 무작위로 고른다.
BASH_PATHS = [".env", "a/.env", ".env.local", "x.pem", ".claude/settings.json", "keystore.properties"]
# 따옴표나 주석이 열린 것처럼 보이지만 Bash 에게는 닫힌 낱말인 것.
BASH_DECOYS = ["${x:-;#}", "$'it\\'s'", '"a\\""', "'#'", '"#"', "\\#", "\\'", '\\"', '""', "''", "x", "a#b", "${x:-'}", '"$(echo \')\')"', "$'\\''"]
# 명령 사이. 진짜 주석과 here 문서에는 닫히지 않은 따옴표가 든다.
BASH_JOINTS = ["; ", "\n", " && ", " | ", " # it's a comment\n", " <<'E'\nit's \"\nE\n", " <<E\n'\nE\n"]


def spelled(rng: random.Random, path: str) -> str:
    """보호 경로를 Bash 가 같은 인자로 넘기는 다른 표기로 적는다. 조각마다 따옴표, 이스케이프, 줄 이어쓰기를 고른다."""
    out, at = "", 0
    while at < len(path):
        size = rng.randint(1, len(path) - at)
        chunk, at = path[at:at + size], at + size
        out += rng.choice([chunk, chunk, f'"{chunk}"', f"'{chunk}'", f"$'{chunk}'", "".join("\\" + c for c in chunk), chunk + "\\\n", f'{chunk}""', f"''{chunk}"])
    return out


def bash_command(rng: random.Random) -> str:
    """cat, ls, echo 에 보호 경로와 그 둘레의 글을 넘기는 명령. 보호 경로는 명령 치환과 중괄호 안에도 둔다."""
    def argument() -> str:
        if rng.random() < 0.5:
            return rng.choice(BASH_DECOYS)
        path = spelled(rng, rng.choice(BASH_PATHS))
        return rng.choice([path, path, path, f"`cat {path}`", f"$(cat {path})", f"{{{path},x}}", f"--file={path}"])

    def segment() -> str:
        return rng.choice(["cat", "ls", "echo"]) + " " + " ".join(argument() for _ in range(rng.randint(1, 4)))

    out = segment()
    for _ in range(rng.randint(0, 2)):
        out += rng.choice(BASH_JOINTS) + segment()
    return out


# cat, ls, echo 가 받은 인자를 NUL 로 끊어 3번 파일 기술자에 적는다. 명령 치환 안에서 받은 것도 적힌다.
BASH_PRELUDE = 'exec 3>>"$BCODE_FUZZ_ARGS"\nseen() { printf \'%s\\0\' "$@" >&3; }\ncat() { seen "$@"; }\nls() { seen "$@"; }\necho() { seen "$@"; }\n'

# 문자 범위 안의 조각. 부정, 범위, 뒤집힌 범위를 만드는 글자와 정규식에서 뜻이 있는 글자를 둔다.
CLASS_ATOMS = ["!", "!", "-", "-", "-", "a", "b", "c", "z", "A", "^", "\\", "]", "x", "&&", "~~", "||", "[", "z-a", "a-c", "z-a!", "!-", "z-a!-"]
PATTERN_ATOMS = ["[", "[!", "]", "*", "?", ".ts", "**/", "/", "q", *CLASS_ATOMS]
EDITED = ["a.ts", "b.ts", "c.ts", "z.ts", "x.ts", "!.ts", "-.ts", "^.ts", "].ts", "[.ts", "&.ts", "A.ts", "q/a.ts", "q/x.ts", "q/!.ts"]


def random_pattern(rng: random.Random) -> str:
    """대부분은 `[조각들].ts` 꼴이다. 문자 범위 하나의 뜻이 판정을 가른다. 나머지는 조각을 아무렇게나 잇는다."""
    if rng.random() < 0.2:
        return "".join(rng.choice(PATTERN_ATOMS) for _ in range(rng.randint(1, 7)))
    body = "".join(rng.choice(CLASS_ATOMS) for _ in range(rng.randint(1, 5)))
    return rng.choice(["", "", "**/", "*", "q/", "?/"]) + "[" + body + "].ts"


def any_spelling_matches(pattern: str, rel: str) -> bool:
    """Rust 판이 견주는 표기(guard-domain 의 `matches`) 가운데 하나라도 CPython 의 fnmatch 로 맞는가.
    적힌 그대로, 구분자를 `/` 로 모은 것, `\\` 로 모은 것을 각각 그대로와 소문자로 견준다. `**/` 로 시작하는 패턴은 그것을 뗀 것도 같다."""
    spellings = [lambda s: s, lambda s: s.replace("\\", "/"), lambda s: s.replace("/", "\\")]
    cases = [lambda s: s, str.lower]
    patterns = [pattern, pattern[3:]] if pattern.startswith("**/") else [pattern]
    return any(fnmatch.fnmatchcase(case(spell(rel)), case(spell(p))) for p in patterns for spell in spellings for case in cases)


CONFIG = 'contexts = ["ordering"]\ngenerated = [{pattern}]\n\n[[root]]\npath = "src"\nlang = "typescript"\n'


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

    def generated_blocks(job: tuple[Path, str, str]) -> tuple[bool, bool]:
        """(Python 판이 막는가, Rust 판이 막는가). 패턴 하나를 generated 에 적은 레포에서 파일 하나를 고친다."""
        repo, pattern, edited = job
        (repo / "archcheck.toml").write_text(CONFIG.format(pattern=json.dumps(pattern)), encoding="utf-8")
        event = json.dumps({"tool_name": "Edit", "cwd": str(repo), "tool_input": {"file_path": edited}})
        r = subprocess.run([str(a.bin), "hook", "guard"], input=event, capture_output=True, text=True, encoding="utf-8", timeout=60)
        if r.returncode not in (0, 2):
            print(f"fuzz_guard: guard 가 {r.returncode} 로 끝났다: {pattern!r} {edited!r}: {r.stderr}", file=sys.stderr)
            sys.exit(2)
        return bool(guard.check_path(repo / edited, "Edit", rules)), r.returncode == 2

    bash = shutil.which("bash")
    if bash is None:
        print("fuzz_guard: bash 가 없어 Bash 가 기준인 검사를 돌리지 못한다", file=sys.stderr)
        return 2

    def bash_passes(job: tuple[Path, str]) -> list[str]:
        """Bash 가 이 명령에서 cat, ls, echo 에 넘긴 인자 가운데 보호 경로."""
        home, command = job
        (home / "cwd").mkdir(parents=True)
        (home / "bin").mkdir()
        env = {"PATH": str(home / "bin"), "BCODE_FUZZ_ARGS": str(home / "args"), "HOME": str(home)}
        try:
            subprocess.run([bash, "--noprofile", "--norc", "-c", BASH_PRELUDE + command], cwd=home / "cwd", env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        except subprocess.TimeoutExpired:
            print(f"fuzz_guard: Bash 가 끝나지 않았다: {command!r}", file=sys.stderr)
            sys.exit(2)
        left = sorted(p.name for p in (home / "cwd").iterdir())
        if left:
            print(f"fuzz_guard: 명령이 파일을 만들었다. 조각이 안전하지 않다: {command!r}: {left}", file=sys.stderr)
            sys.exit(2)
        passed = (home / "args").read_bytes().split(b"\0") if (home / "args").exists() else []
        return [arg for arg in (os.fsdecode(raw) for raw in passed) if guard.protected(arg, rules)]

    missed_total = 0
    for seed in a.seed or [1, 2, 3]:
        rng = random.Random(seed)
        jobs = [(random_pattern(rng), rng.choice(EDITED)) for _ in range(a.count)]
        with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(max_workers=8) as pool:
            # 두 판은 경로의 폴더마다 목록을 읽는다. 한 폴더에 모두 담으면 개수의 제곱으로 느려진다.
            repos = [Path(tmp) / str(n // 50) / f"r{n}" for n in range(len(jobs))]
            for repo in repos:
                repo.mkdir(parents=True)
            blocks = list(pool.map(generated_blocks, [(repo, pattern, edited) for repo, (pattern, edited) in zip(repos, jobs)]))
        missed = [job for job, (p, r) in zip(jobs, blocks) if p and not r]
        wider = [job for job, (p, r) in zip(jobs, blocks) if r and not p and not any_spelling_matches(*job)]
        print(
            f"씨앗 {seed}, 패턴 {len(jobs)}개: 둘 다 막음 {sum(p and r for p, r in blocks)}, Rust 만 막음 {sum(r and not p for p, r in blocks)}"
            f"(어느 표기로도 맞지 않는데 {len(wider)}), Python 만 막음(놓침) {len(missed)}"
        )
        for pattern, edited in missed[:10]:
            print(f"    놓침 generated = [{pattern!r}] 에서 {edited!r}")
        for pattern, edited in wider[:10]:
            print(f"    어느 표기로도 맞지 않는데 Rust 만 막음 generated = [{pattern!r}] 에서 {edited!r}")
        missed_total += len(missed) + len(wider)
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
        commands = [bash_command(rng) for _ in range(a.count)]
        with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(max_workers=8) as pool:
            passed = list(pool.map(bash_passes, [(Path(tmp) / f"b{n}", c) for n, c in enumerate(commands)]))
            rust = list(pool.map(rust_blocks, commands))
        handed = [(c, args) for c, args in zip(commands, passed) if args]
        missed = [(c, args) for (c, args), r in zip(zip(commands, passed), rust) if args and not r]
        print(f"씨앗 {seed}, Bash 명령 {len(commands)}개: Bash 가 보호 경로를 넘김 {len(handed)}, 그 가운데 Rust 가 놓침 {len(missed)}, Rust 가 막음 {sum(rust)}")
        for c, args in missed[:10]:
            print(f"    놓침 {c!r} Bash 가 넘긴 보호 경로 {args}")
        # 넘긴 명령이 적으면 이 검사는 재려던 것을 재지 않은 것이다.
        if len(handed) * 2 < len(commands):
            print(f"fuzz_guard: Bash 가 보호 경로를 넘긴 명령이 {len(handed)}개뿐이다. 조각을 고친다", file=sys.stderr)
            return 2
        missed_total += len(missed)
    return 1 if missed_total else 0


if __name__ == "__main__":
    sys.exit(main())
