from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from _load import archcheck as ac, read_event


def changed_files(repo: Path) -> list[Path] | None:
    def git(*args: str) -> list[str] | None:
        try:
            r = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)
        except OSError:
            return None
        return r.stdout.splitlines() if r.returncode == 0 else None

    top = git("rev-parse", "--show-toplevel")
    tracked = git("diff", "--name-only", "HEAD")
    untracked = git("ls-files", "--others", "--exclude-standard")
    if not top or tracked is None or untracked is None:
        return None
    return [e for n in sorted(set(tracked) | set(untracked)) for e in ac.file_ends(Path(top[0]) / n)]


def main() -> int:
    cwd = ac.on_disk(Path(read_event().get("cwd") or "."))
    cfg_path = ac.find_config(cwd)
    if cfg_path is None:
        return 0
    rules = ac.load_rules()
    try:
        cfg = ac.load_config(cfg_path)
    except ac.ConfigError as e:
        print(ac.format_violation(ac.Violation("A11", ac.CONFIG_NAME, 0, str(e)), rules), file=sys.stderr)
        return 2
    found = ac.run(cfg, rules, changed_files(cfg.dir))
    for v in found:
        print(ac.format_violation(v, rules), file=sys.stderr)
    if cfg.tool_error:
        print(f"blueprint: 일부 파일을 검사하지 못했다. {cfg.tool_error}. 이 사실을 사용자에게 알린다.", file=sys.stderr)
    if found:
        print("셸 명령으로 바뀐 파일에서 구조 위반이 나왔다. 예외로 두지 말고 지금 고친다. 방법은 fix-violation 스킬에 있다.", file=sys.stderr)
        return 2
    return 2 if cfg.tool_error else 0


if __name__ == "__main__":
    sys.exit(main())
