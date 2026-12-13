from __future__ import annotations

import sys

from _load import archcheck as ac, read_event, target_path


def main() -> int:
    path = target_path(read_event())
    if path is None or not path.is_file():
        return 0
    cfg_path = ac.find_config(path.parent)
    if cfg_path is None:
        return 0
    rules = ac.load_rules()
    try:
        cfg = ac.load_config(cfg_path)
    except ac.ConfigError as e:
        print(ac.format_violation(ac.Violation("A11", ac.CONFIG_NAME, 0, str(e)), rules), file=sys.stderr)
        return 2
    found = ac.run(cfg, rules, [path])
    for v in found:
        print(ac.format_violation(v, rules), file=sys.stderr)
    if cfg.tool_error:
        print(f"dev-harness: 일부 파일을 검사하지 못했다. {cfg.tool_error}. 이 사실을 사용자에게 알린다.", file=sys.stderr)
    if found:
        print("이 위반을 예외로 두지 말고 지금 고친다. 방법은 fix-violation 스킬에 있다.", file=sys.stderr)
        return 2
    return 2 if cfg.tool_error else 0


if __name__ == "__main__":
    sys.exit(main())
