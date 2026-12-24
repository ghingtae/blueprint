import subprocess
import sys
from pathlib import Path

BCODE = Path(__file__).parent / "bin" / ("bcode.exe" if sys.platform == "win32" else "bcode")


def main() -> int:
    return subprocess.run([str(BCODE), *sys.argv[1:]]).returncode
