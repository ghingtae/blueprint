from __future__ import annotations

import shlex
import sys

from _load import archcheck as ac, read_event, target_path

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


def main() -> int:
    event = read_event()
    rules = ac.load_rules()
    hits = []
    if event.get("tool_name") == "Bash":
        command = (event.get("tool_input") or {}).get("command", "")
        for token in command_tokens(command):
            if protected(token, rules):
                hits.append(ac.Violation("A10", token, 0, "셸 명령이 보호된 파일을 다룬다"))
    else:
        path = target_path(event)
        if path is None:
            return 0
        cfg_path = ac.find_config(path.parent)
        base = cfg_path.parent if cfg_path else path.parent
        rel = path.relative_to(base).as_posix() if path.is_relative_to(base) else path.name
        if protected(rel, rules) or protected(path.as_posix(), rules):
            hits.append(ac.Violation("A10", rel, 0, "보호된 파일이다"))
        elif cfg_path and event.get("tool_name") in ("Write", "Edit", "MultiEdit", "NotebookEdit"):
            patterns = generated_patterns(cfg_path)
            if patterns is None and path != ac.on_disk_file(cfg_path):
                hits.append(ac.Violation("A09", rel, 0, "archcheck.toml 을 읽을 수 없어 생성 파일인지 판정할 수 없다. archcheck.toml 을 먼저 고친다"))
            elif patterns and any(ac.glob_match(rel, p) for p in patterns):
                hits.append(ac.Violation("A09", rel, 0, "스키마에서 생성한 파일이다"))
    for v in hits:
        print(ac.format_violation(v, rules), file=sys.stderr)
    return 2 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
