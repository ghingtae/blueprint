#!/usr/bin/env python3
"""무작위 입력에서 병합 확인 훅과 리뷰 판정의 두 판이 같은지 본다.

    cargo build -p bcode                먼저 실행 파일을 만든다
    fuzz_merge_gate.py                  씨앗 1, 2, 3 으로 2000개씩 본다
    fuzz_merge_gate.py --seed N --count M
    fuzz_merge_gate.py --bin PATH       비교할 실행 파일(기본: target/debug/bcode)

명령은 두 가지로 만든다. 조각을 아무렇게나 이은 것과, 병합 명령의 뼈대에 플래그, 따옴표, heredoc, 해석기를 섞은 것이다.
Python 판은 scripts/merge_gate.py 를 모듈로 불러 판정하고, Rust 판은 훅을 띄운다. 어느 방향의 차이도 실패다.
리뷰 보고서는 evidence.sh 의 passed() 를 C 로케일에서 돌린 것과 견준다.
종료 코드: 0 차이 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import json
import os
import random
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "scripts"))
import merge_gate  # noqa: E402

ATOMS = [
    "gh", "gh", "gh", "pr", "pr", "merge", "merge", "api", " ", " ", " ", " ", "\t", "\n", "\n", "'", '"', "\\", "<<", "<<-", "<", ">", "EOF", "E", "A", ";", "&", "|", "(", ")", "{",
    "`", "$", "$(", "!", "/", "=", "-", "--", "-R", "--repo", "-c", "-e", "-s", "-C", "cd", "pushd", "sh", "bash", "zsh", "ba", "eval", "xargs", "ssh", "python3", "node", "perl", ".exe",
    "GH_REPO=", "https://", "repos/", "pulls/", "/merge", "mergePullRequest", "x", "7", "o/r", "sub", "plain", "..", "~", "*", "#", "한", "\u093e", "\u00a0", "\x1c", "\ue000", "\ue001", "0",
]
HEADS = ["gh", "gh.exe", "/usr/bin/gh", "$(which gh)", "\\gh", "g'h'", '"gh"', "agh", "a=gh", "GH_REPO=o/r gh"]
FLAGS = ["", "", "-R o/r", "--squash", "-R", "-x y z", "-a)", "--repo=o/r", "-", "--", "-t 'a b'", "- x"]
WRAPS = [
    "{}", "{}", "echo '{}'", 'echo "{}"', "bash -c '{}'", 'sh -c "{}"', "echo '{}' | sh", "echo '{}' |bash -e", "sh <<< '{}'", "eval '{}'", "bash <<EOF\n{}\nEOF", "cat <<'EOF'\n{}\nEOF",
    "cat <<EOF | sh\n{}\nEOF", "cat <<-E | zsh -s -- a\n{}\n\tE", "python3 -c '{}'", "python3.12 -Ic \"{}\"", "node -e '{}'", "git commit -m '{}'", "xargs -I x {}", "ssh host '{}'", "dash -x '{}'",
    "sh -x) '{}'", "bashful '{}'", "cat <<A <<B\n{}\nA\nx\nB", "cat <<abc<\n{}\nabc\nab", "echo \"$({})\"", "echo \\\n'{}'",
]
MOVES = ["", "", "", "cd sub && ", "cd plain && ", "cd . && ", "cd .. && ", "cd 'sub' && ", "cd -- sub; ", "cd -- ; ", "pushd nowhere; ", "cd $D && ", "git -C sub log; ", "env -C plain ", "cd ~ && ", "cd s* && ", "(cd sub) && "]
REPORT_ATOMS = ["머지해도 된다", "머지해도", "된다", " ", "\n", "\n", "\t", "\r", "\v", "\f", "*", ".", "{", "}", '"merge_ready"', ":", "true", "false", "1", ",", "\u00a0", "\u3000", "\0", "x", "\ufeff", "!"]


def report_text(rng: random.Random) -> str:
    """절반은 아무렇게나, 절반은 통과 문장의 앞뒤와 글자 사이에 조각을 끼운다."""
    noise = lambda most: "".join(rng.choice(REPORT_ATOMS) for _ in range(rng.randint(0, most)))
    if rng.random() < 0.5:
        return noise(9)
    line = "머지해도 된다"
    at = rng.randrange(len(line) + 1)
    return noise(3) + "\n" + line[:at] + noise(1) + line[at:] + noise(3)


def chaos(rng: random.Random) -> str:
    return "".join(rng.choice(ATOMS) for _ in range(rng.randint(1, 16)))


def shaped(rng: random.Random) -> str:
    gap = lambda: rng.choice([" ", " ", " ", "  ", "\t", " \\\n "])
    flags = lambda: "".join(f + gap() for f in [rng.choice(FLAGS)] if f)
    end = rng.choice(["", " 7", ">o", ";", ")", "`", "d", "-x", "\n"])
    if rng.random() < 0.2:
        verb = rng.choice(["-X PUT repos/o/r/pulls/7/merge", "graphql -f q='mergePullRequest'", "repos/o/r/pulls/$N/merge", "x; y pulls/1/merge", "a|mergePullRequest", "pulls//merge"])
        body = rng.choice(HEADS) + gap() + "api" + rng.choice([" ", " ", "x ", ";", "-"]) + verb
    else:
        body = rng.choice(HEADS) + gap() + flags() + "pr" + gap() + flags() + "merge" + end
    command = rng.choice(MOVES) + rng.choice(WRAPS).replace("{}", body)
    for _ in range(rng.choice([0, 0, 0, 1, 2])):
        at = rng.randrange(len(command) + 1)
        command = command[:at] + rng.choice(ATOMS) + command[at:]
    return command


def python_asks(command: str, cwd: Path) -> bool:
    if "gh" not in json.dumps({"command": command, "cwd": str(cwd)}, ensure_ascii=False):
        return False
    try:
        return merge_gate.merges(command) is not None and merge_gate.concerns_bcode(command, cwd.resolve())
    except Exception:
        return True


def main() -> int:
    ap = argparse.ArgumentParser(description="병합 확인 훅과 리뷰 판정의 두 판을 무작위 입력으로 견준다")
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "debug" / "bcode")
    ap.add_argument("--seed", type=int, action="append")
    ap.add_argument("--count", type=int, default=2000)
    a = ap.parse_args()
    if not a.bin.is_file():
        print(f"fuzz_merge_gate: 비교할 실행 파일이 없다: {a.bin}. 먼저 cargo build -p bcode 를 돌린다", file=sys.stderr)
        return 2
    binary = str(a.bin.resolve())
    passed = r'''eval "$(sed -n '/^passed()/,/^}/p' "$0")"; passed "$1"'''

    def rust_asks(job: tuple[str, Path]) -> bool:
        command, cwd = job
        event = json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": str(cwd)}, ensure_ascii=False)
        r = subprocess.run([binary, "hook", "merge-gate"], input=event.encode(), capture_output=True, timeout=60)
        if r.returncode != 0 or r.stderr:
            print(f"fuzz_merge_gate: 훅이 {r.returncode} 로 끝났다: {command!r}: {r.stderr!r}", file=sys.stderr)
            os._exit(2)
        return bool(r.stdout)

    def verdicts(report: Path) -> tuple[int, int]:
        sh = subprocess.run(["sh", "-c", passed, str(HARNESS / "Parity" / "evidence_python.sh"), str(report)], env={**os.environ, "LC_ALL": "C"}, capture_output=True, timeout=60)
        rs = subprocess.run([binary, "review-verdict", str(report)], capture_output=True, timeout=60)
        return sh.returncode, rs.returncode

    total = 0
    with tempfile.TemporaryDirectory() as tmp:
        top = Path(tmp).resolve()
        # 병합이 bcode 의 일인지가 폴더에 따라 갈리게 한다. 바깥은 쓰지 않는 레포, sub 는 쓰는 레포, plain 은 레포가 아닌 폴더다.
        repo = top / "repo"
        for folder in (repo / ".git", repo / "sub" / ".git", repo / "plain"):
            folder.mkdir(parents=True)
        (repo / "sub" / "archcheck.toml").write_text("")
        for seed in a.seed or [1, 2, 3]:
            rng = random.Random(seed)
            jobs = [((chaos if n % 4 == 0 else shaped)(rng), rng.choice([repo, repo, repo, repo / "sub", repo / "plain"])) for n in range(a.count)]
            # 상대 폴더는 cwd 기준이다. Python 판도 같은 cwd 를 받는다.
            python = [python_asks(*job) for job in jobs]
            with ThreadPoolExecutor(max_workers=8) as pool:
                rust = list(pool.map(rust_asks, jobs))
            merges = sum(merge_gate.merges(c) is not None for c, _ in jobs)
            differ = [(job, p, r) for job, p, r in zip(jobs, python, rust) if p != r]
            print(f"씨앗 {seed}, 명령 {len(jobs)}개: 병합으로 읽음 {merges}, 둘 다 물음 {sum(p and r for p, r in zip(python, rust))}, 둘 다 묻지 않음 {sum(not p and not r for p, r in zip(python, rust))}, 다름 {len(differ)}")
            for (command, cwd), p, r in differ[:10]:
                print(f"    다름 {command!r} ({cwd.name}) python={p} rust={r}")
            total += len(differ)

            reports = []
            for n in range(a.count // 4):
                report = top / f"report-{seed}-{n}"
                report.write_bytes(report_text(rng).encode())
                reports.append(report)
            with ThreadPoolExecutor(max_workers=8) as pool:
                pairs = list(pool.map(verdicts, reports))
            differ = [(report, pair) for report, pair in zip(reports, pairs) if pair[0] != pair[1]]
            print(f"씨앗 {seed}, 보고서 {len(reports)}개: 통과 {sum(s == 0 for s, _ in pairs)}, 다름 {len(differ)}")
            for report, pair in differ[:10]:
                print(f"    다름 {report.read_bytes()!r} sh={pair[0]} rust={pair[1]}")
            total += len(differ)
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
