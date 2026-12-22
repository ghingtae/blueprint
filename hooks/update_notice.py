"""stable 에 더 새 bcode 가 있으면 사용자에게 한 줄로 알린다.

세션을 기다리게 하지 않으려고 둘로 나눈다. 인자 없이 부르면 저장해 둔 답만 읽어 알린다(네트워크를 쓰지 않는다).
--refresh 로 부르면 하루에 한 번 답을 새로 받는다. hooks.json 이 이쪽을 async 로 돌리므로 알림은 다음 세션부터 뜬다.
받는 것은 공개 파일 하나이고 보내는 정보는 없다. 버전을 알아내지 못하면 아무 말도 하지 않는다.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent.parent
GUIDE = "https://ghingtae.github.io/blueprint-book/harness/install/"
DAY = 24 * 60 * 60


def parse(version: object) -> tuple[int, ...] | None:
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]{1,6}(\.[0-9]{1,6}){2}", version):
        return None
    return tuple(int(n) for n in version.split("."))


def read_object(text: str) -> dict:
    try:
        data = json.loads(text)
    except (ValueError, RecursionError):
        return {}
    return data if isinstance(data, dict) else {}


def curl() -> str:
    """Windows 는 이름만 주면 작업 폴더의 curl.exe 를 먼저 찾는다. 받은 레포에 든 파일을 실행하지 않게 시스템의 것을 적는다."""
    if os.name != "nt":
        return "curl"
    return str(Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "curl.exe")


def fetch(repository: str) -> str | None:
    url = f"https://raw.githubusercontent.com/{repository}/stable/.claude-plugin/plugin.json"
    try:
        # -q 는 맨 앞에 있어야 사용자의 curl 설정을 읽지 않는다.
        r = subprocess.run(
            [curl(), "-q", "-fsS", "--proto", "=https", "--max-time", "10", "--max-filesize", "65536", url],
            capture_output=True, timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    version = read_object(r.stdout.decode("utf-8", "replace")).get("version") if r.returncode == 0 else None
    return version if parse(version) else None


def newest(folder: Path) -> str | None:
    try:
        return max((name for name in os.listdir(folder) if parse(name)), key=lambda name: parse(name) or (), default=None)
    except OSError:
        return None


def refresh(folder: Path, repository: str) -> None:
    """받은 버전마다 그 이름의 빈 파일을 둔다. 덮어쓰거나 지우는 일이 없어 여러 세션이 함께 돌아도 답을 잃지 않는다.

    마지막으로 물은 때는 asked 의 수정 시각이다. 묻기 전에 적어, 실패해도 하루에 한 번만 묻는다.
    """
    asked = folder / "asked"
    try:
        if 0 <= time.time() - asked.stat().st_mtime < DAY:
            return
    except OSError:
        pass  # 물은 적이 없다
    folder.mkdir(parents=True, exist_ok=True)
    asked.write_text("")
    version = fetch(repository)
    if version:
        (folder / version).touch()


def main(argv: list[str]) -> int:
    data = os.environ.get("CLAUDE_PLUGIN_DATA")
    if not data or os.environ.get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"):
        return 0
    try:
        manifest = read_object((PLUGIN / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8", errors="replace"))
    except OSError:
        return 0  # 자기 버전을 모르면 견줄 것이 없다
    # 포크는 plugin.json 의 repository 를 자기 것으로 바꾸므로 자기 stable 을 본다.
    found = re.fullmatch(r"https://github\.com/([A-Za-z0-9._-]+)/([A-Za-z0-9._-]+)", str(manifest.get("repository")))
    if not found:
        return 0
    folder = Path(data) / "versions" / f"{found[1]}@{found[2]}"
    if argv == ["--refresh"]:
        try:
            refresh(folder, f"{found[1]}/{found[2]}")
        except OSError as e:
            print(f"bcode: 새 버전을 확인한 결과를 적지 못했다: {e}", file=sys.stderr)
        return 0
    mine, new = manifest.get("version"), newest(folder)
    current = parse(mine)
    if current and new and (parse(new) or ()) > current:
        print(json.dumps({
            "systemMessage": f"bcode 새 버전 {new} 이 있습니다(지금 {mine}). 터미널에서 claude plugin marketplace update blueprint 를 실행한 뒤 claude plugin update bcode@blueprint 를 실행하세요. "
            f"그래도 그대로면 {GUIDE} 의 업데이트 절을 봅니다."
        }))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
