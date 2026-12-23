"""PreToolUse 훅. AI 가 evidence.sh merge 를 거치지 않고 PR 을 합치려 하면 사람에게 묻게 한다.

기록은 evidence.sh merge 가 본다. 여기서는 병합 명령인지와, bcode 를 쓰는 레포의 일인지만 본다.
따옴표 안의 글과 heredoc 본문을 먼저 걷어 내므로, 커밋 글이나 문서에 적은 병합 명령은 묻지 않는다.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

REASON = (
    "PR 을 확인한 기록을 보지 않고 바로 합치려 한다. 실행해서 확인한 기록과 통과한 독립 리뷰가 있으면 "
    "bcode 의 scripts/evidence.sh merge 로 합치고, 그때는 묻지 않는다. 그대로 합칠지는 사람이 정한다."
)
HEREDOC = re.compile(r"(?P<line>[^\n]*)<<-?[ \t]*(?P<q>['\"]?)(?P<end>\w+)(?P=q)(?P<rest>[^\n]*)\n(?P<body>.*?)\n[ \t]*(?P=end)(?=\W|$)", re.S)
SHELL = re.compile(r"(?:^|[\s;&|(/])(?:ba|z|da)?sh(?:[ \t]+-\S+)*[ \t]*$")
PIECE = re.compile(r"\\(?P<escaped>.)|'(?P<single>[^']*)'|\"(?P<double>(?:\\.|[^\"\\])*)\"", re.S)
RUNS_TEXT = re.compile(r"(?:[ \t]-\w*c|(?:^|[\s;&|(])eval)[ \t]+$")
FLAGS = r"(?:[ \t]+-[^\s;&|]+(?:[ \t]+[^-\s;&|][^\s;&|]*)?)*[ \t]+"
END = r"(?=[\s;&|)`]|$)"
MERGE = re.compile(
    rf"(?:^|[\s;&|({{`!/])gh(?:\.exe)?\)?{FLAGS}pr{FLAGS}merge{END}"
    r"|(?:^|[\s;&|({`!/])gh(?:\.exe)?\)?[ \t]+api\b[^;&|\n]*(?:pulls/[^\s/]+/merge|mergePullRequest)"
)
MOVE = re.compile(r"(?:^|[\s;&|({])(?:cd|pushd)[ \t]+(?:--[ \t]+)?([^\s;&|)]+)")
ELSEWHERE = re.compile(r"(?:^|\s)(?:-R|--repo\b)|\bGH_REPO=|https?://|\brepos/")


def bare(command: str) -> tuple[str, list[str]]:
    """실행되는 말만 남긴다. 걷어 낸 글은 자리표로 바꾸고 따로 돌려준다."""
    kept: list[str] = []

    def hide(text: str) -> str:
        kept.append(text)
        return f"\ue000{len(kept) - 1}\ue001"

    def body(m: re.Match) -> str:
        return f"{m['line']} {m['rest']}\n" + (m["body"] + "\n" if SHELL.search(m["line"]) else "")

    command = HEREDOC.sub(body, command)
    out = ""
    at = 0
    for m in PIECE.finditer(command):
        out += command[at : m.start()]
        at = m.end()
        if m["escaped"] is not None:
            out += " " if m["escaped"] == "\n" else hide(m["escaped"]) if m["escaped"].isspace() else m["escaped"]
            continue
        text = m["single"] if m["single"] is not None else re.sub(r'\\(["\\$`])', r"\1", m["double"])
        runs = m["double"] is not None and re.search(r"\$\(|`", m["double"])
        if RUNS_TEXT.search(out):
            inner, more = bare(text)
            # 안쪽의 자리표는 번호가 겹치므로 밖의 것으로 옮긴다.
            out += "\n" + re.sub("\ue000(\\d+)\ue001", lambda n: hide(more[int(n[1])]), inner) + "\n"
        elif runs or ("mergePullRequest" in text and re.search(r"\bgh(?:\.exe)?[ \t]+api\b[^;&|\n]*$", out)):
            out += text
        else:
            out += hide(text) if re.search(r"[\s;&|]", text) or not text else text
    return out + command[at:], kept


def uses_bcode(folder: Path) -> bool:
    for parent in (folder, *folder.parents):
        if (parent / ".git").exists():
            return (parent / "archcheck.toml").exists()
    return False


def concerns_bcode(command: str, kept: list[str], cwd: Path) -> bool:
    """어느 레포인지 모르면 묻는다."""
    if uses_bcode(cwd) or ELSEWHERE.search(command):
        return True
    here = cwd
    for m in MOVE.finditer(command):
        target = re.sub("\ue000(\\d+)\ue001", lambda n: kept[int(n[1])], m[1])
        if re.search(r"[$`*?]", target):
            return True
        here = here / Path(target).expanduser()
        if not here.is_dir() or uses_bcode(here.resolve()):
            return True
    return False


def main() -> int:
    event = json.load(sys.stdin)
    command, kept = bare((event.get("tool_input") or {}).get("command") or "")
    if MERGE.search(command) and concerns_bcode(command, kept, Path(event.get("cwd") or ".").resolve()):
        decision = {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": REASON}
        print(json.dumps({"hookSpecificOutput": decision}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
