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


def fetch(repository: str) -> str | None:
    """포크는 plugin.json 의 repository 를 자기 것으로 바꾸므로 자기 stable 을 본다."""
    found = re.fullmatch(r"https://github\.com/([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)", repository)
    if not found:
        return None
    url = f"https://raw.githubusercontent.com/{found[1]}/stable/.claude-plugin/plugin.json"
    try:
        # -q 는 맨 앞에 있어야 사용자의 curl 설정을 읽지 않는다.
        r = subprocess.run(
            ["curl", "-q", "-fsS", "--proto", "=https", "--max-time", "10", "--max-filesize", "65536", url],
            capture_output=True, timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    version = read_object(r.stdout.decode("utf-8", "replace")).get("version") if r.returncode == 0 else None
    return version if parse(version) else None


def saved(record: Path, repository: str) -> str | None:
    try:
        data = read_object(record.read_text(encoding="utf-8", errors="replace"))
    except OSError:
        return None
    return data.get("version") if data.get("repository") == repository and parse(data.get("version")) else None


def refresh(record: Path, repository: str) -> None:
    """마지막으로 물은 때는 asked 파일의 수정 시각이다. 묻기 전에 적어, 실패해도 하루에 한 번만 묻고 앞서 받은 답은 남긴다.

    동시에 시작한 세션은 저마다 물을 수 있다. stable 은 뒤로 가지 않으므로 더 높은 답만 적으면 순서가 섞여도 옳다.
    """
    asked = record.with_name("asked")
    try:
        recent = 0 <= time.time() - asked.stat().st_mtime < DAY
        if recent and (saved(record, repository) or not record.exists()):
            return
    except OSError:
        pass  # 물은 적이 없다
    record.parent.mkdir(parents=True, exist_ok=True)
    asked.write_text("")
    if not saved(record, repository):
        record.unlink(missing_ok=True)  # 깨졌거나 다른 저장소의 답이다. 남겨 두면 세션마다 다시 묻는다
    version = fetch(repository)
    if (parse(version) or ()) > (parse(saved(record, repository)) or ()):
        fresh = record.with_name(f"{record.name}.{os.getpid()}")
        fresh.write_text(json.dumps({"repository": repository, "version": version}), encoding="utf-8")
        fresh.replace(record)


def main(argv: list[str]) -> int:
    data = os.environ.get("CLAUDE_PLUGIN_DATA")
    if not data or os.environ.get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"):
        return 0
    try:
        manifest = read_object((PLUGIN / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8", errors="replace"))
    except OSError:
        return 0  # 자기 버전을 모르면 견줄 것이 없다
    repository, mine = str(manifest.get("repository")), manifest.get("version")
    record = Path(data) / "latest-version.json"
    if argv == ["--refresh"]:
        try:
            refresh(record, repository)
        except OSError as e:
            print(f"bcode: 새 버전을 확인한 결과를 적지 못했다: {e}", file=sys.stderr)
        return 0
    current, new = parse(mine), saved(record, repository)
    if current and new and (parse(new) or ()) > current:
        print(json.dumps({
            "systemMessage": f"bcode 새 버전 {new} 이 있습니다(지금 {mine}). 터미널에서 claude plugin update bcode@blueprint 를 실행하세요. "
            f"그래도 그대로면 {GUIDE} 의 업데이트 절을 봅니다."
        }))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
