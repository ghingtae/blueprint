"""PreToolUse 훅. AI 가 evidence.sh merge 를 거치지 않고 PR 을 합치려 하면 사람에게 묻게 한다.

기록은 evidence.sh merge 가 본다. 여기서는 병합 명령인지와, bcode 를 쓰는 레포의 일인지만 본다.
따옴표 안의 글과 heredoc 본문은 따로 떼어 낸다. 커밋 글이나 문서에 적은 병합 명령은 묻지 않고,
그 글을 셸이나 다른 해석기에 넘길 때만 본다. 판단하지 못하면 묻는다.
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
HEREDOC = re.compile(r"(?<!<)<<-?[ \t]*(['\"\\]?)(\w+)['\"]?(?!<)")
PIECE = re.compile(r"\\(?P<escaped>.)|'(?P<single>[^']*)'|\"(?P<double>(?:\\.|[^\"\\])*)\"", re.S)
WORD = r"[^\s;&|<>]"
FLAGS = rf"(?:[ \t]+-{WORD}+(?:[ \t]+(?!-){WORD}+)?)*[ \t]+"
START = r"(?:^|[\s;&|({`!/=])"
MERGE = re.compile(
    rf"{START}gh(?:\.exe)?\)?{FLAGS}pr{FLAGS}merge(?=[\s;&|)`<>]|$)"
    rf"|{START}gh(?:\.exe)?\)?[ \t]+api\b[^;&|\n]*(?:pulls/[^\s/]+/merge|mergePullRequest)"
)
# 떼어 낸 글을 실행하는 명령. 셸은 스크립트 파일을 주지 않았을 때만 글을 읽는다.
RUNS_TEXT = re.compile(
    rf"{START}(?:ba|z|da|k)?sh(?:[ \t]+-{WORD}+)*[ \t]*(?:$|[\n;&|<>)\ue000])"
    rf"|{START}(?:ba|z|da|k)?sh[ \t]+-\w*[cs]\b"
    rf"|{START}(?:eval|watch|alias|xargs|ssh|trap)[ \t]"
    rf"|{START}(?:python[\d.]*|node|perl|ruby|osascript)[ \t][^;&|\n]*-\w*[ce][ \t]*\ue000"
)
MOVE = re.compile(r"(?:(?:^|[\s;&|({])(?:cd|pushd)|[ \t]-C)[ \t]+(?:--[ \t]+)?([^\s;&|)]+)")
ELSEWHERE = re.compile(r"(?:^|\s)(?:-R|--repo\b)|\bGH_REPO=|https?://|\brepos/|mergePullRequest")


def without_heredocs(command: str) -> tuple[str, list[str]]:
    lines = command.split("\n")
    last = {m[1]: n for n, line in enumerate(lines) if (m := re.match(r"[ \t]*(\w+)\W*$", line))}
    kept, bodies, at = [], [], 0
    while at < len(lines):
        line = lines[at]
        kept.append(line)
        at += 1
        for m in HEREDOC.finditer(line):
            if last.get(m[2], -1) < at:
                continue
            start = at
            while not re.match(rf"[ \t]*{m[2]}\W*$", lines[at]):
                at += 1
            bodies.append("\n".join(lines[start:at]))
            kept.append(lines[at].replace(m[2], "", 1))
            at += 1
    return "\n".join(kept), bodies


def bare(command: str) -> tuple[str, list[str]]:
    """실행되는 말과 떼어 낸 글. 글이 있던 자리에는 번호를 남긴다."""
    command, bodies = without_heredocs(re.sub("[\ue000\ue001]", "", command))
    texts: list[str] = []

    def hide(text: str) -> str:
        texts.append(text)
        return f"\ue000{len(texts) - 1}\ue001"

    def piece(m: re.Match) -> str:
        if m["escaped"] is not None:
            return " " if m["escaped"] == "\n" else hide(m["escaped"]) if m["escaped"].isspace() else m["escaped"]
        text = m["single"] if m["single"] is not None else re.sub(r'\\(["\\$`])', r"\1", m["double"])
        # 큰따옴표 안의 $( ) 와 백틱은 셸이 실행한다. GraphQL 은 병합의 이름이 따옴표 안에 있다.
        if (m["double"] is not None and re.search(r"\$\(|`", text)) or not re.search(r"[\s;&|<>]", text) and text:
            return text
        return hide(text)

    return PIECE.sub(piece, command), texts + bodies


def merges(command: str) -> str | None:
    """합치는 명령이면 레포를 알아볼 글을 돌려준다."""
    line, texts = bare(command)
    shown = re.sub("\ue000(\\d+)\ue001", lambda n: texts[int(n[1])] if "mergePullRequest" in texts[int(n[1])] else n[0], line)
    if MERGE.search(shown):
        return line
    if RUNS_TEXT.search(line) and any(MERGE.search(t) or MERGE.search(re.sub(r"[\\'\"]", "", t)) for t in texts):
        return "\n".join([line, *texts])
    return None


def uses_bcode(folder: Path) -> bool:
    for parent in (folder, *folder.parents):
        if (parent / ".git").exists():
            return (parent / "archcheck.toml").exists()
    return False


def concerns_bcode(command: str, cwd: Path) -> bool:
    """어느 레포인지 모르면 묻는다."""
    line, texts = bare(command)
    seen = merges(command) or ""
    graphql = "mergePullRequest" in command
    if uses_bcode(cwd) or graphql or ELSEWHERE.search(seen):
        return True
    here = cwd
    for m in MOVE.finditer(seen):
        target = re.sub("\ue000(\\d+)\ue001", lambda n: texts[int(n[1])], m[1]).strip("'\"")
        if re.search(r"[$`*?]", target):
            return True
        here = here / Path(target).expanduser()
        if not here.is_dir() or uses_bcode(here.resolve()):
            return True
    return False


def main() -> int:
    try:
        event = json.load(sys.stdin)
        command = event["tool_input"]["command"]
        ask = merges(command) is not None and concerns_bcode(command, Path(event.get("cwd") or ".").resolve())
    except Exception:
        ask = True
    if ask:
        decision = {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": REASON}
        print(json.dumps({"hookSpecificOutput": decision}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
