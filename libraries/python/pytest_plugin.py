import subprocess

import pytest

from bcode import BCODE


def pytest_sessionstart(session):
    # pytest-xdist 의 일꾼마다 다시 검사하지 않는다.
    if hasattr(session.config, "workerinput"):
        return
    try:
        run = subprocess.run([str(BCODE), "check", "--lang", "python"], cwd=session.config.rootpath, capture_output=True, encoding="utf-8")
    except OSError as error:
        pytest.exit(f"구조를 검사하지 못했습니다. {error}", returncode=1)
    if run.returncode != 0:
        pytest.exit(f"구조 검사를 통과하지 못했습니다.\n{run.stdout}{run.stderr}", returncode=1)
