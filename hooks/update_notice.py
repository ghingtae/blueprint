"""세션을 시작할 때 stable 에 더 새 bcode 가 있으면 사용자에게 한 줄로 알린다.

알림일 뿐이라 어떤 실패도 세션을 막지 않는다. 버전을 알아내지 못하면(오프라인, curl 없음) 아무 말도 하지 않는다.
네트워크는 하루에 한 번만 쓴다. 보내는 정보는 없고 공개 파일 하나를 받는다.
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


def read_manifest(text: str) -> dict:
    try:
        data = json.loads(text)
    except ValueError:
        return {}
    return data if isinstance(data, dict) else {}


def fetch(repository: str) -> str | None:
    """포크는 plugin.json 의 repository 를 자기 것으로 바꾸므로 자기 stable 을 본다."""
    found = re.fullmatch(r"https://github\.com/([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)", repository)
    if not found:
        return None
    url = f"https://raw.githubusercontent.com/{found[1]}/stable/.claude-plugin/plugin.json"
    try:
        r = subprocess.run(
            ["curl", "-fsS", "--proto", "=https", "--max-time", "3", "--max-filesize", "65536", url],
            capture_output=True, timeout=5,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    version = read_manifest(r.stdout.decode("utf-8", "replace")).get("version") if r.returncode == 0 else None
    return version if parse(version) else None


def latest(repository: str, cache: Path, now: float) -> str | None:
    """오늘 이미 물었으면 그 답을 쓴다. 답을 얻지 못한 것도 기억해, 오프라인에서 세션마다 기다리지 않는다."""
    try:
        saved = json.loads(cache.read_text(encoding="utf-8"))
        if 0 <= now - saved["checked"] < DAY:
            return saved["version"] if parse(saved["version"]) else None
    except (OSError, ValueError, KeyError, TypeError):
        pass  # 기록이 없거나 깨졌으면 새로 묻는다
    version = fetch(repository)
    try:
        cache.parent.mkdir(parents=True, exist_ok=True)
        cache.write_text(json.dumps({"checked": now, "version": version}), encoding="utf-8")
    except OSError:
        pass  # 적지 못하면 다음 세션에 다시 물을 뿐이다
    return version


def main() -> int:
    data = os.environ.get("CLAUDE_PLUGIN_DATA")
    if not data or os.environ.get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"):
        return 0
    manifest = read_manifest((PLUGIN / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8"))
    mine = manifest.get("version")
    new = latest(str(manifest.get("repository")), Path(data) / "latest-version.json", time.time())
    if (parse(new) or ()) > (parse(mine) or ()):
        print(json.dumps({
            "systemMessage": f"bcode 새 버전 {new} 이 있습니다(지금 {mine}). 터미널에서 claude plugin update bcode@blueprint 를 실행하세요. "
            f"이미 최신이라고 나오면 {GUIDE} 의 업데이트 절을 따라 한 번만 다시 등록합니다."
        }, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
