from __future__ import annotations

import json
import re
import shlex
import sys
from pathlib import Path

from _load import archcheck as ac, read_event, target_paths

import tomllib


def protected(rel: str, rules: dict) -> bool:
    return any(ac.glob_match(rel, p) for p in rules["protected"]["paths"])


def command_tokens(command: str) -> list[str]:
    try:
        tokens = shlex.split(command, comments=True)
    except ValueError:
        tokens = command.split()
    return [t.strip("<>|;&()") for t in tokens if t.strip("<>|;&()")]


def generated_patterns(cfg_path) -> list[str] | None:
    try:
        generated = tomllib.loads(cfg_path.read_text(encoding="utf-8-sig")).get("generated", [])
    except (tomllib.TOMLDecodeError, OSError, ValueError):
        return None
    if not isinstance(generated, list) or not all(isinstance(p, str) for p in generated):
        return None
    return generated


def check_path(path, tool, rules) -> list:
    cfg_path = ac.find_config(path.parent)
    base = cfg_path.parent if cfg_path else path.parent
    rel = path.relative_to(base).as_posix() if path.is_relative_to(base) else path.name
    if protected(rel, rules) or protected(path.as_posix(), rules):
        return [ac.Violation("A10", rel, 0, "보호된 파일이다")]
    if cfg_path and tool in ("Write", "Edit", "MultiEdit", "NotebookEdit"):
        patterns = generated_patterns(cfg_path)
        if patterns is None and path not in ac.file_ends(cfg_path):
            return [ac.Violation("A09", rel, 0, "archcheck.toml 을 읽을 수 없어 생성 파일인지 판정할 수 없다. archcheck.toml 을 먼저 고친다")]
        if patterns and any(ac.glob_match(rel, p) for p in patterns):
            return [ac.Violation("A09", rel, 0, "스키마에서 생성한 파일이다")]
    return []


def locked(rel: str, rules: dict) -> bool:
    """macOS 와 Windows 의 볼륨은 대소문자를 구분하지 않으므로 접어서도 견준다."""
    name = rel.rstrip("/")
    return any(ac.glob_match(name, p) or ac.glob_match(name.lower(), p.lower()) for p in rules["locked"]["paths"])


def locked_file(path, tool, rules) -> list:
    """사람에게 물어야 하는 수정(A13). archcheck.toml 이 없는 레포는 묻지 않는다."""
    cfg_path = ac.find_config(path.parent)
    if cfg_path is None or tool not in ("Write", "Edit", "MultiEdit", "NotebookEdit"):
        return []
    rel = path.relative_to(cfg_path.parent).as_posix()
    return [ac.Violation("A13", rel, 0, "구조를 지키는 설정 파일을 고친다")] if locked(rel, rules) else []


# 셸 명령은 흔한 쓰기만 알아본다. Rust 판(crates/guard/domain/src/locked.rs)과 같은 규칙이다.
WRITERS = {"tee", "rm", "mv", "truncate", "set-content", "add-content", "out-file", "remove-item", "move-item"}
COPIERS = {"cp", "ln", "copy-item"}
EDITORS = {"sed", "perl", "ruby"}
SCRIPT_WRITES = ("write", '"w"', "'w'")
# 읽기만 한다고 아는 명령. 이 조각의 낱말은 리다이렉트만 본다. 모르는 명령은 쓴다고 의심한다.
READERS = {"cat", "head", "tail", "less", "grep", "egrep", "rg", "wc", "diff", "ls", "stat", "file", "jq", "echo", "printf", "gh"}
GIT_READERS = {"add", "commit", "log", "diff", "show", "status", "grep", "blame", "push", "tag"}
SPACES = " \t\n\r\f\v"


def words_of(part: str) -> list:
    return [w for w in (w.strip("\"'()`{}") for w in re.split(f"[{SPACES}]+", part)) if w]


def only_reads(words: list) -> bool:
    called = [w for w in words if "=" not in w and not w.startswith("-")][:2]
    name = called[0].rsplit("/", 1)[-1] if called else ""
    return name in READERS or (name == "git" and called[1:] != [] and called[1] in GIT_READERS)


def heredoc_end(words: list) -> str | None:
    """`<<'EOF'` 의 EOF. `<<<` 는 heredoc 이 아니다."""
    for i in range(2, len(words)):
        if words[i - 2 : i] == ["<", "<"] and words[i] != "<" and words[i - 3 : i - 2] != ["<"]:
            return re.sub(r"[\"'\\]", "", words[i].lstrip("-"))
    return None


def split_line(line: str, later: list, quote: str | None) -> tuple:
    """줄을 `;`, `&`, `|` 에서 자른다. 조각마다 따옴표 안에서 시작했는지 함께 낸다. 끝내 닫히지 않는 따옴표는 글자로 본다."""
    pieces, start, began = [], 0, quote is not None
    escaped, before = False, " "
    for i, c in enumerate(line):
        if escaped:
            escaped = False
        elif c == "\\" and quote != "'":
            escaped = True
        elif c == quote:
            quote = None
        elif quote is None and c == "#" and before in SPACES:
            break
        elif quote is None and c in "\"'" and (c in line[i + 1 :] or any(c in other for other in later)):
            quote = c
        if c in ";&|":
            pieces.append((line[start:i], began))
            start, began = i + 1, quote is not None
        before = c
    pieces.append((line[start:], began))
    return pieces, quote


def parts_of(command: str) -> list:
    """명령을 조각으로 나누고, 조각마다 읽기만 하는지 낸다. 따옴표와 heredoc 안의 글은 그것을 연 명령을 따른다."""
    text = command.replace("\\\n", " ").replace(">|", ">").replace(">&", ">").replace(">", " > ").replace("<", " < ")
    lines = text.split("\n")
    out, quote, reads, n = [], None, False, 0
    while n < len(lines):
        pieces, quote = split_line(lines[n], lines[n + 1 :], quote)
        n += 1
        end, body_reads = None, True
        for part, began in pieces:
            words = words_of(part)
            reads = reads if began else only_reads(words)
            out.append((part, reads))
            end = end or heredoc_end(words)
            body_reads = body_reads and (reads or end is None)
        closing = next((k for k in range(n, len(lines)) if lines[k].strip(SPACES) == end), None) if end else None
        if closing is not None:
            if not body_reads:
                out += [(part, False) for line in lines[n:closing] for part in re.split("[;&|]", line)]
            n = closing + 1
    return out


def locked_words(command: str, rules: dict) -> list:
    found = []
    parts = parts_of(command)
    for part, reads in parts:
        words = words_of(part)
        names = set() if reads else {w.rsplit("/", 1)[-1].lower() for w in words}
        in_place = any(w.startswith("--in-place") or (w.startswith("-") and not w.startswith("--") and "i" in w) for w in words)
        writes_all = bool(names & WRITERS) or (bool(names & EDITORS) and in_place)
        writes_last = bool(names & COPIERS)
        for i, w in enumerate(words):
            before = words[i - 1] if i else ""
            written = before == ">" or (before != "<" and (writes_all or (writes_last and i + 1 == len(words))))
            if written and locked(w, rules):
                found.append(w)
    suspects = [part for part, reads in parts if not reads]
    if any(mark in part for part in suspects for mark in SCRIPT_WRITES):
        found += [w for part in suspects for w in re.split(f"[{SPACES}\"'()`,>]", part) if locked(w, rules)]
    return [ac.Violation("A13", w, 0, "셸 명령이 구조를 지키는 설정 파일을 고친다") for w in dict.fromkeys(found)]


def governed(cwd: Path, name: str) -> bool:
    """명령을 부른 폴더나 명령이 가리키는 파일이 archcheck.toml 이 있는 레포에 드는가. 볼 수 없는 자리는 들지 않는다고 본다."""

    def inside(folder: Path) -> bool:
        try:
            return ac.find_config(ac.on_disk(folder)) is not None
        except (OSError, RuntimeError, ValueError):
            return False

    return inside(cwd) or inside((cwd / name).parent)


def ask(hits: list, rules: dict) -> None:
    """Claude Code 가 사람에게 확인 창을 띄운다. 종료 코드가 0 일 때만 읽는다."""
    reason = "\n".join(ac.format_violation(v, rules) for v in hits)
    answer = {"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": reason}}
    sys.stdout.buffer.write((json.dumps(answer, ensure_ascii=False, separators=(",", ":")) + "\n").encode())


def main() -> int:
    event = read_event()
    rules = ac.load_rules()
    hits = []
    asks = []
    if event.get("tool_name") == "Bash":
        command = (event.get("tool_input") or {}).get("command", "")
        for token in command_tokens(command):
            if protected(token, rules):
                hits.append(ac.Violation("A10", token, 0, "셸 명령이 보호된 파일을 다룬다"))
        asks = locked_words(command, rules)
        if asks:
            cwd = Path(event.get("cwd") or ".")
            asks = [v for v in asks if governed(cwd, v.file)]
    else:
        for path in target_paths(event):
            hits += check_path(path, event.get("tool_name"), rules)
            asks += locked_file(path, event.get("tool_name"), rules)
    for v in hits:
        print(ac.format_violation(v, rules), file=sys.stderr)
    if asks and not hits:
        ask(asks, rules)
    return 2 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
