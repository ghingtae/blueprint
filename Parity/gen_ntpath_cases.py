#!/usr/bin/env python3
"""CPython 의 ntpath 를 돌린 기록을 만든다. Rust 판이 옮긴 ntpath(crates/core/platform/src/python/nt.rs)를 이 기록과 맞춘다.

    python3 Parity/gen_ntpath_cases.py           기록을 다시 쓴다
    python3 Parity/gen_ntpath_cases.py --check   지금의 CPython 이 내는 기록이 적힌 기록과 같은지 본다

글자 위의 함수(splitroot, isabs, join, split, normcase, normpath)는 어느 운영체제에서든 그대로 부른다.
realpath 는 Windows 밖에서 abspath 로 대체돼 있어, ntpath.py 에서 그 정의를 꺼내 가짜 운영체제 위에서 돌린다.
가짜 운영체제는 nt._getfinalpathname 과 nt.readlink 두 가지만 답하고, 물은 것과 답한 것을 모두 적는다.
Rust 판의 테스트는 같은 물음에 같은 답을 주고 결과가 같은지 본다. 그래서 가짜가 Windows 와 얼마나 닮았는지는 결과를 바꾸지 않는다.
맞추는 것은 "같은 답을 받았을 때 같은 경로를 내는가"다.

기록은 이 스크립트를 돌린 CPython 의 것이다. ntpath 가 바뀐 판에서는 --check 가 어긋난다. 그때는 nt.rs 를 다시 맞대어 읽는다.
"""

from __future__ import annotations

import json
import ntpath
import sys
import textwrap
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates/core/platform/src/python/ntpath_cases.json"
PREFIX = "\\\\?\\"


def failed(code: int) -> OSError:
    error = OSError(code, f"winerror {code}")
    error.winerror = code
    return error


class Volume:
    """폴더 나무. 값이 dict 면 폴더, None 이면 파일, 글이면 그 글을 대상으로 하는 링크다. `short` 는 폴더 안의 8.3 이름이다."""

    def __init__(self, tree: dict, cwd: str, short: dict[str, str] | None = None):
        self.tree, self.cwd, self.short = tree, cwd, short or {}
        self.final: dict[str, dict] = {}
        self.readlink: dict[str, str | None] = {}

    def entry(self, parts: list[str], literal: bool):
        """`parts` 를 따라간 자리의 (적힌 이름들, 값). 링크는 따라가지 않는다. 없으면 KeyError 에 남은 조각 수를 싣는다."""
        here, names = self.tree, []
        for at, part in enumerate(parts):
            if not isinstance(here, dict):
                raise KeyError(len(parts) - at)
            wanted = part if literal else part.rstrip(". ") or part
            wanted = self.short.get(wanted.upper(), wanted)
            found = [name for name in here if name.lower() == wanted.lower()]
            if not found:
                raise KeyError(len(parts) - at)
            names.append(found[0])
            here = here[found[0]]
        return names, here

    def resolve(self, path: str, hops: int = 0) -> str:
        literal = path.startswith(PREFIX)
        drive, _, rest = ntpath.splitroot(path[len(PREFIX):] if literal else path)
        parts = [part for part in rest.replace("/", "\\").split("\\") if part]
        for upto in range(1, len(parts) + 1):
            try:
                names, value = self.entry([drive, *parts[:upto]], literal)
            except KeyError as missing:
                raise failed(2 if upto == len(parts) and missing.args[0] == 1 else 3) from None
            if isinstance(value, str):
                if hops > 30:
                    raise failed(1921)
                target = value if ntpath.isabs(value) else ntpath.join("\\".join(names[:-1]), value)
                return self.resolve(ntpath.normpath(ntpath.join(target, *parts[upto:])) if not target.startswith(PREFIX) else ntpath.join(target, *parts[upto:]), hops + 1)
        names, _ = self.entry([drive, *parts], literal)
        volume = "UNC" + names[0][1:] if names[0].startswith("\\\\") else names[0]
        return PREFIX + volume + "\\" + "\\".join(names[1:])

    def getfinalpathname(self, path: str) -> str:
        try:
            found = self.resolve(path)
        except OSError as error:
            self.final[path] = {"err": error.winerror}
            raise
        self.final[path] = {"ok": found}
        return found

    def link(self, path: str) -> str | None:
        literal = path.startswith(PREFIX)
        drive, _, rest = ntpath.splitroot(path[len(PREFIX):] if literal else path)
        try:
            _, value = self.entry([drive, *[part for part in rest.split("\\") if part]], literal)
        except KeyError:
            return None
        return value if isinstance(value, str) else None

    def nt_readlink(self, path: str) -> str:
        target = self.link(path)
        self.readlink[path] = target
        if target is None:
            raise failed(4390)
        return target

    def findfirstfile(self, path: str) -> str:
        return ntpath.split(path)[1]


def realpath_on(volume: Volume, path: str) -> str:
    """ntpath.py 의 Windows 쪽 realpath 를 `volume` 위에서 돌린다."""
    source = Path(ntpath.__file__).read_text(encoding="utf-8")
    start, end = source.index("    def _readlink_deep("), source.index("# All supported version have Unicode filename support.")

    class Os:
        fspath = staticmethod(lambda path: path)
        getcwd = staticmethod(lambda: volume.cwd)

    scope = {
        **vars(ntpath), "os": Os, "_getfinalpathname": volume.getfinalpathname, "_nt_readlink": volume.nt_readlink,
        "_findfirstfile": volume.findfirstfile, "islink": lambda path: volume.link(path) is not None,
    }
    exec(textwrap.dedent(source[start:end]), scope)  # noqa: S102 - 표준 라이브러리의 소스다
    return scope["realpath"](path)


REPO = {
    "C:": {
        "repo": {
            "entry.txt": ".claude\\settings.json", ".claude": "config", "config": {}, "src": {"Lib.rs": None},
            "generated": {"configuration.toml": None}, "one.txt": "two.txt", "two.txt": "one.txt",
            "chain.txt": "next.txt", "next.txt": "gone\\far.txt", "abs.txt": "C:\\repo\\gone.txt", "verbatim.txt": "\\\\?\\C:\\repo\\gone.txt",
            "dotted.txt": "\\\\?\\C:\\repo.\\x.txt", "to-src": "src",
        },
        "repo.": {"x.txt": None, "generated": {"configuration.toml": None}},
        "Users": {"runneradmin": {"file.txt": None}},
    },
    "\\\\server\\share": {"dir": {"a.txt": None}},
}
SHORT = {"GENERA~1": "generated", "CONFIG~1.TOM": "configuration.toml", "RUNNER~1": "runneradmin"}
REALPATHS = {
    "an-existing-file": "C:\\repo\\src\\Lib.rs",
    "another-case": "c:\\REPO\\SRC\\lib.rs",
    "a-missing-tail": "C:\\repo\\src\\new\\deeper.rs",
    "forward-slashes-and-dots": "C:/repo/./src/../src/new.rs",
    "relative-to-the-cwd": "src\\Lib.rs",
    "relative-and-missing": "new\\a.rs",
    "short-names": "C:\\Users\\RUNNER~1\\file.txt",
    "short-names-with-a-missing-tail": "C:\\repo\\GENERA~1\\new.toml",
    "through-a-linked-folder": "C:\\repo\\to-src\\Lib.rs",
    "review-28-2-dangling-link-through-a-linked-folder": "C:\\repo\\entry.txt",
    "dangling-link-with-a-tail": "C:\\repo\\entry.txt\\below",
    "dangling-chain": "C:\\repo\\chain.txt",
    "dangling-absolute-target": "C:\\repo\\abs.txt",
    "dangling-verbatim-target": "C:\\repo\\verbatim.txt",
    "link-loop": "C:\\repo\\one.txt",
    "review-28-4-verbatim-short-names-under-a-dotted-folder": "\\\\?\\C:\\repo.\\GENERA~1\\CONFIG~1.TOM",
    "verbatim-and-missing": "\\\\?\\C:\\repo.\\GENERA~1\\new.toml",
    "the-dotted-folder-without-the-prefix": "C:\\repo.\\GENERA~1\\CONFIG~1.TOM",
    "a-link-into-the-dotted-folder-keeps-the-prefix": "C:\\repo\\dotted.txt",
    "unc": "\\\\server\\share\\dir\\a.txt",
    "unc-missing": "\\\\server\\share\\dir\\new.txt",
    "missing-drive-folder": "C:\\nowhere\\a\\b.txt",
    "nul": "NUL",
    "drive-root": "C:\\",
}
TEXTS = [
    "", ".", "..", "a", "a\\b", "a/b", "a\\\\b\\", "a\\.\\b\\..\\c", "..\\a", "..\\..\\a\\..", "\\a", "\\a\\..\\..\\b", "/a/b/", "\\\\", "\\\\a", "\\\\a\\b",
    "\\\\a\\b\\", "\\\\a\\b\\c\\d", "//a/b/c", "\\\\?\\C:\\a", "\\\\?\\C:\\a\\.\\b\\..\\c", "\\\\?\\C:", "\\\\?\\UNC\\s\\h\\a", "\\\\?\\unc\\s\\h", "\\\\.\\NUL",
    "\\\\.\\pipe\\x", "C:", "C:a", "C:\\", "C:/", "C:\\a\\b", "c:\\A\\B\\", "C:\\a\\..\\..\\b", "C:..\\a", "C:\\a.\\b ", "C:\\\u00c4\\stra\u00dfe", "\u00e9:\\a", "\u00e9\\a",
    "NUL", "nul", "a:b:c", "C:\\a\\b.txt\\", "D:\\x", "d:y", "\\\\s\\h", "\\\\S\\H\\x",
]


def record() -> dict:
    strings = {
        "splitroot": [[text, list(ntpath.splitroot(text))] for text in TEXTS],
        "isabs": [[text, ntpath.isabs(text)] for text in TEXTS],
        "split": [[text, list(ntpath.split(text))] for text in TEXTS],
        "normcase": [[text, ntpath.normcase(text)] for text in TEXTS],
        "normpath": [[text, ntpath.normpath(text)] for text in TEXTS],
        "join": [[[one, two], ntpath.join(one, two)] for one in TEXTS for two in TEXTS[::3]],
    }
    realpaths = []
    for name, path in REALPATHS.items():
        volume = Volume(REPO, "C:\\repo", SHORT)
        want = realpath_on(volume, path)
        realpaths.append({"name": name, "cwd": volume.cwd, "path": path, "final": volume.final, "readlink": volume.readlink, "want": want})
    return {"python": sys.version.split()[0], "strings": strings, "realpath": realpaths}


def lines(recorded: dict) -> str:
    """물음 하나를 한 줄로 적는다. 바뀐 줄이 바뀐 물음이다."""
    one = lambda value: json.dumps(value, ensure_ascii=False)  # noqa: E731
    strings = [f'  {one(name)}: [\n' + ",\n".join(f"   {one(case)}" for case in cases) + "\n  ]" for name, cases in recorded["strings"].items()]
    realpaths = ",\n".join(f"  {one(case)}" for case in recorded["realpath"])
    return f'{{\n "python": {one(recorded["python"])},\n "strings": {{\n' + ",\n".join(strings) + f'\n }},\n "realpath": [\n{realpaths}\n ]\n}}\n'


def main() -> int:
    text = lines(record())
    if "--check" in sys.argv:
        if OUT.read_text(encoding="utf-8") != text:
            print(f"gen_ntpath_cases: {OUT.name} 가 지금의 CPython({sys.version.split()[0]})이 내는 기록과 다르다", file=sys.stderr)
            return 1
        return 0
    OUT.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
