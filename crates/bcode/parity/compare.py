#!/usr/bin/env python3
"""Rust 시제품의 파서가 Python 판(archcheck.py)과 같은 import 를 읽는지 비교한다.

    compare.py                         tests/fixtures 의 Python, TypeScript 파일을 비교한다
    compare.py --py-corpus DIR         DIR 아래 모든 .py 로 Python 파서를 비교한다
    compare.py --ts-corpus DIR         DIR 아래 모든 TypeScript, JavaScript 파일로 비교한다
    compare.py --python 3.10           말뭉치를 그 버전 문법으로 읽는다(여러 번 줄 수 있다)
    compare.py --bin PATH              비교할 bcode 바이너리(기본: target/release/bcode)
    compare.py --parsers ruff,...      비교할 Python 파서(바이너리에 들어 있어야 한다)

기준은 Python 판이다. Python 은 archcheck.parse_python 이 쓰는 ast 순회를, TypeScript 는 archcheck.TS_READER 를 그대로 쓴다.
종료 코드: 0 모두 같음, 1 다른 파일이 있음.
"""
from __future__ import annotations

import argparse
import ast
import json
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

CRATE = Path(__file__).resolve().parent.parent
HARNESS = CRATE.parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

TS_EXT = ac.EXTENSIONS["typescript"]


def python_baseline(path: Path, version: str | None) -> dict:
    try:
        text = path.read_text(encoding="utf-8-sig")
    except (OSError, ValueError) as e:
        return {"unreadable": str(e)}
    feature = (3, int(version.split(".")[1])) if version else None
    try:
        tree = ast.parse(text, feature_version=feature) if feature else ast.parse(text)
    except SyntaxError as e:
        return {"error": e.lineno or 0, "message": e.msg, "imports": []}
    except (ValueError, RecursionError, MemoryError) as e:
        return {"crash": type(e).__name__, "message": str(e)}
    rows = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            rows += [[node.lineno, "import", 0, None, a.name] for a in node.names]
        elif isinstance(node, ast.ImportFrom):
            rows += [[node.lineno, "from", node.level, node.module, a.name] for a in node.names]
    return {"error": None, "imports": sorted(rows, key=json.dumps)}


def typescript_baseline(paths: list[Path]) -> dict[str, dict]:
    r = subprocess.run(["node", "-e", ac.TS_READER, str(HARNESS)], input=json.dumps([str(p) for p in paths]), capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"TS_READER 가 실패했다: {r.stderr.strip()[:300]}")
    data = json.loads(r.stdout)
    if "error" in data:
        sys.exit("typescript 패키지가 없다. blueprint 에서 npm ci 를 한다")
    out = {}
    for f, result in data["files"].items():
        if "error" in result:
            out[f] = {"unreadable": result["error"]}
        elif result["diagnostics"]:
            line, message = result["diagnostics"][0]
            out[f] = {"error": line, "message": message, "imports": [], "emptyCatches": []}
        else:
            out[f] = {"error": None, "imports": sorted(result["imports"], key=json.dumps), "emptyCatches": sorted(result["emptyCatches"])}
    return out


def rust(binary: Path, args: list[str], jobs: list) -> dict[str, dict]:
    r = subprocess.run([str(binary), *args], input=json.dumps(jobs), capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"{binary.name} {' '.join(args)} 가 실패했다: {r.stderr.strip()[:300]}")
    out = json.loads(r.stdout)
    for result in out.values():
        if "imports" in result:
            result["imports"] = sorted(result["imports"], key=json.dumps)
    return out


def verdict(want: dict, got: dict) -> str:
    if "crash" in want:
        return "Python 판이 예외로 죽는다"
    if "unreadable" in want or "unreadable" in got:
        return "같다" if ("unreadable" in want) == ("unreadable" in got) else "읽기 여부가 다르다"
    if want["error"] is None and got["error"] is None:
        same = want["imports"] == got["imports"] and want.get("emptyCatches") == got.get("emptyCatches")
        return "같다" if same else "import 목록이 다르다"
    if want["error"] is not None and got["error"] is not None:
        return "같다" if want["error"] == got["error"] else "둘 다 오류, 줄 번호가 다르다"
    return "Python 판만 오류" if got["error"] is None else "Rust 판만 오류"


def report(title: str, want: dict[str, dict], got: dict[str, dict], base: Path, show: int) -> bool:
    verdicts = {f: verdict(want[f], got[f]) for f in want}
    counts = Counter(verdicts.values())
    imports = sum(len(w.get("imports", [])) for w in want.values())
    print(f"\n### {title}")
    print(f"파일 {len(want)}개, 기준 import {imports}개")
    for name, n in counts.most_common():
        print(f"- {name}: {n}")
    shown = 0
    for f, v in sorted(verdicts.items()):
        if v == "같다" or shown >= show:
            continue
        shown += 1
        w, g = want[f], got[f]
        print(f"  {Path(f).relative_to(base)}: {v}")
        for side, r in (("Python", w), ("Rust", g)):
            if r.get("error") is not None or "crash" in r or "unreadable" in r:
                print(f"    {side}: {r.get('error', '')} {r.get('message') or r.get('crash') or r.get('unreadable')}"[:200])
        if v == "import 목록이 다르다":
            wi, gi = [json.dumps(i, ensure_ascii=False) for i in w["imports"]], [json.dumps(i, ensure_ascii=False) for i in g["imports"]]
            print(f"    Python 에만: {[i for i in wi if i not in gi][:4]}")
            print(f"    Rust 에만: {[i for i in gi if i not in wi][:4]}")
            if w.get("emptyCatches") != g.get("emptyCatches"):
                print(f"    빈 catch: Python {w.get('emptyCatches')} Rust {g.get('emptyCatches')}")
    return counts.keys() <= {"같다"}


def fixture_files() -> tuple[list[tuple[Path, str | None]], list[Path]]:
    py, ts = [], []
    for fx in sorted((HARNESS / "tests" / "fixtures").iterdir()):
        cfg = fx / "archcheck.toml"
        if not cfg.is_file():
            continue
        for root in tomllib.loads(cfg.read_text(encoding="utf-8-sig")).get("root", []):
            folder = fx / root["path"]
            version = root.get("python") if isinstance(root.get("python"), str) else None
            for p in sorted(folder.rglob("*")) if folder.is_dir() else []:
                if p.is_file() and root.get("lang") == "python" and p.suffix == ".py":
                    py.append((p, version))
                if p.is_file() and root.get("lang") == "typescript" and p.suffix in TS_EXT:
                    ts.append(p)
    return py, ts


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", type=Path, default=CRATE / "target" / "release" / "bcode")
    ap.add_argument("--parsers", default="ruff")
    ap.add_argument("--py-corpus", type=Path)
    ap.add_argument("--ts-corpus", type=Path)
    ap.add_argument("--python", action="append")
    ap.add_argument("--show", type=int, default=12)
    a = ap.parse_args()
    ok = True
    if a.py_corpus or a.ts_corpus:
        py = [(p, v) for v in (a.python or [None]) for p in sorted(a.py_corpus.rglob("*.py")) if p.is_file()] if a.py_corpus else []
        ts = [p for p in sorted(a.ts_corpus.rglob("*")) if p.is_file() and p.suffix in TS_EXT] if a.ts_corpus else []
        base = a.py_corpus or a.ts_corpus
    else:
        py, ts = fixture_files()
        base = HARNESS
    if py:
        for version in sorted({v for _, v in py}, key=str):
            group = [p for p, v in py if v == version]
            want = {str(p): python_baseline(p, version) for p in group}
            for parser in a.parsers.split(","):
                got = rust(a.bin, ["probe-py", parser], [{"path": str(p), "python": version} for p in group])
                ok &= report(f"Python · {parser} · python = {version or '지정 없음'} · 기준 CPython {sys.version.split()[0]}", want, got, base, a.show)
    if ts:
        want = typescript_baseline(ts)
        got = rust(a.bin, ["probe-ts"], [str(p) for p in ts])
        ok &= report("TypeScript · oxc_parser", want, got, base if not a.ts_corpus else a.ts_corpus, a.show)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
