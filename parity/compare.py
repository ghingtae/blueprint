#!/usr/bin/env python3
"""Rust 판의 구문 읽기(structure-outbound)가 Python 판(archcheck.py)과 같은 import 를 읽는지 비교한다.

    cargo build --release -p structure-outbound --example probe     먼저 비교용 실행 파일을 만든다
    compare.py                         tests/fixtures 의 Python, TypeScript 파일을 비교한다
    compare.py --py-corpus DIR         DIR 아래 모든 .py 로 Python 읽기를 비교한다
    compare.py --ts-corpus DIR         DIR 아래 모든 TypeScript, JavaScript 파일로 비교한다
    compare.py --python 3.10           말뭉치를 그 버전 문법으로 읽는다(여러 번 줄 수 있다)
    compare.py --bin PATH              비교용 실행 파일(기본: target/release/examples/probe)
    compare.py --min-files N           구문을 해석해 비교한 파일이 묶음마다 N개보다 적으면 실패한다(기본 1)
    compare.py --expect FILE           묶음마다 다르게 판정된 파일과 그 판정이 FILE 에 적힌 표와 같아야 한다
    compare.py --print-expected        이번 실행의 판정을 FILE 에 붙일 수 있는 꼴로 찍는다
    compare.py --skip-dir NAME         말뭉치에서 그 이름의 폴더를 건너뛴다(여러 번 줄 수 있다. 표준 라이브러리 폴더 안의 site-packages)

기준은 Python 판이다. Python 은 archcheck.parse_python 이 쓰는 ast 순회를, TypeScript 는 archcheck.TS_READER 를 그대로 쓴다.
비교하는 것은 구조 검사가 쓰는 값이다. Python 의 import 한 줄은 (줄, 상대 단계, 점으로 이은 이름)이다.
종료 코드: 0 모두 같음(또는 --expect 의 표와 같음), 1 다른 파일이 있음, 2 비교하지 못함(말뭉치가 없거나 비었거나 폴더를 읽지 못함).
TypeScript 의 JSDoc 은 Rust 판이 일부러 더 읽는다(설계 7.4절). Python 판이 읽은 것을 Rust 판이 모두 읽고 더 읽기만 한 파일은 따로 세어 찍고 실패로 치지 않는다.
Python 판이 읽은 것을 하나라도 놓치면 실패다.
양쪽이 모두 읽지 못한 파일(UTF-8 이 아닌 파일 등)은 '같다'에 넣지 않고 따로 센다. 구문 해석을 비교한 것이 아니기 때문이다.

--expect 의 표는 파일 수가 아니라 다르게 판정된 파일의 상대 경로와 판정이다. 같은 CPython 버전이라도 설치마다 말뭉치의 파일 수가 다르다
(배포판이 test 폴더를 줄이거나 site-packages 를 표준 라이브러리 폴더 안에 둔다). 표에 없는 파일이 다르게 판정되면 실패, 표에 있는 파일이
다른 판정을 받아도 실패다. 표에 있는데 이 말뭉치에 없는 파일은 실패가 아니다. 같다고 읽힌 파일 수는 표의 min_same 이상이어야 한다.
"""
from __future__ import annotations

import argparse
import ast
import json
import os
import stat
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

TS_EXT = ac.EXTENSIONS["typescript"]
def stop(message: str) -> None:
    print(message, file=sys.stderr)
    sys.exit(2)


SAME = "같다"
# TypeScript 의 JSDoc 에서만 나온다. Rust 판은 주석의 문자열이 어느 문법 자리에 있는지 따지지 않아 tsc 보다 더 읽는다(설계 7.4절).
# Python 판이 읽은 import 와 빈 catch 를 Rust 판이 모두 읽었으면 실패가 아니다. 수는 찍는다.
SUPERSET = "Rust 가 더 읽는다(Python 이 읽은 것은 모두 있다)"
BOTH_UNREADABLE = "둘 다 읽지 못함(비교에서 뺌)"


def corpus_files(top: Path, suffixes: tuple[str, ...], skip_dirs: tuple[str, ...] = ()) -> list[Path]:
    """top 아래의 파일. 없는 폴더, 읽지 못한 하위 폴더, 조회하지 못한 파일은 조용히 건너뛰지 않고 실행을 끝낸다. skip_dirs 는 이름으로 건너뛸 폴더다."""
    if not top.is_dir():
        stop(f"compare: 말뭉치 폴더가 없다: {top}")
    failed: list[str] = []
    found = []
    for folder, dirs, names in os.walk(top, onerror=lambda e: failed.append(f"{e.filename}: {e.strerror}")):
        dirs[:] = [d for d in dirs if d not in skip_dirs]
        found += [Path(folder) / n for n in names if n.endswith(suffixes)]
    files = sorted(p for p in found if is_regular_file(p, failed))
    if failed:
        stop("compare: 읽지 못한 폴더나 파일이 있어 비교하지 않았다: " + "; ".join(failed[:5]))
    return files


def is_regular_file(path: Path, failed: list[str]) -> bool:
    """일반 파일인가. 대상 없는 링크는 파일이 아니다. 그 밖에 조회하지 못한 것은 없는 파일로 치지 않고 failed 에 적는다.
    폴더를 훑은 뒤에 파일이 사라졌거나 상위 폴더가 바뀐 것도 조회하지 못한 것이다. 링크인지는 링크 자신에게 묻는다."""
    try:
        return stat.S_ISREG(os.stat(path).st_mode)
    except OSError as e:
        try:
            dangling = isinstance(e, (FileNotFoundError, NotADirectoryError)) and stat.S_ISLNK(os.lstat(path).st_mode)
        except OSError:
            dangling = False
        if not dangling:
            failed.append(f"{path}: {e.strerror}")
        return False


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
            rows += [[node.lineno, 0, a.name] for a in node.names]
        elif isinstance(node, ast.ImportFrom):
            rows += [[node.lineno, node.level, ".".join(filter(None, [node.module, a.name]))] for a in node.names]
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


def rust(binary: Path, jobs: list) -> dict[str, dict]:
    r = subprocess.run([str(binary)], input=json.dumps(jobs), capture_output=True, text=True)
    if r.returncode != 0:
        stop(f"{binary.name} 가 실패했다(종료 코드 {r.returncode}): {r.stderr.strip()[:300]}")
    out = json.loads(r.stdout)
    for result in out.values():
        if "imports" in result:
            result["imports"] = sorted(result["imports"], key=json.dumps)
    return out


def lost(want: list, got: list) -> list:
    """want 에 있는데 got 에 그만큼 없는 것."""
    have = Counter(json.dumps(item) for item in got)
    out = []
    for item in want:
        key = json.dumps(item)
        if have[key] > 0:
            have[key] -= 1
        else:
            out.append(item)
    return out


def verdict(want: dict, got: dict) -> str:
    if "crash" in want:
        return "Python 판이 예외로 죽는다"
    if "unreadable" in want or "unreadable" in got:
        return BOTH_UNREADABLE if ("unreadable" in want) == ("unreadable" in got) else "읽기 여부가 다르다"
    if want["error"] is None and got["error"] is None:
        catches = (want.get("emptyCatches") or [], got.get("emptyCatches") or [])
        if want["imports"] == got["imports"] and catches[0] == catches[1]:
            return SAME
        typescript = "emptyCatches" in want
        return SUPERSET if typescript and not lost(want["imports"], got["imports"]) and not lost(*catches) else "import 목록이 다르다"
    if want["error"] is not None and got["error"] is not None:
        return "같다" if want["error"] == got["error"] else "둘 다 오류, 줄 번호가 다르다"
    return "Python 판만 오류" if got["error"] is None else "Rust 판만 오류"


def against_expected(verdicts: dict[str, str], table: dict) -> list[str]:
    """상대 경로별 판정을 승인된 표와 견줘 어긋난 점을 돌려준다. 비어 있으면 통과다."""
    listed: dict[str, str] = table["different"]
    problems = []
    for rel, v in sorted(verdicts.items()):
        if rel in listed and v != listed[rel]:
            problems.append(f"{rel}: 표는 '{listed[rel]}' 인데 '{v}' 다")
        elif rel not in listed and v not in (SAME, BOTH_UNREADABLE):
            problems.append(f"{rel}: 표에 없는 파일이 '{v}' 로 판정됐다")
    same = sum(v == SAME for v in verdicts.values())
    if same < table["min_same"]:
        problems.append(f"같다고 확인한 파일이 {same}개다. 표는 적어도 {table['min_same']}개를 요구한다")
    return problems


def expected_toml(key: str, verdicts: dict[str, str]) -> str:
    """이번 판정을 stdlib_expected.toml 에 붙일 수 있는 꼴로. min_same 은 사람이 정한다."""
    rows = "".join(f"{json.dumps(rel, ensure_ascii=False)} = {json.dumps(v, ensure_ascii=False)}\n" for rel, v in sorted(verdicts.items()) if v not in (SAME, BOTH_UNREADABLE))
    return f'[[group]]\nkey = "{key}"\nmin_same = 1900\n\n[group.different]\n{rows}'


def report(title: str, key: str, want: dict[str, dict], got: dict[str, dict], base: Path, show: int, min_files: int, expected: dict | None, print_expected: bool = False) -> bool:
    verdicts = {f: verdict(want[f], got[f]) for f in want}
    by_rel = {Path(f).relative_to(base).as_posix(): v for f, v in verdicts.items()}
    if print_expected:
        print(expected_toml(key, by_rel))
    counts = Counter(verdicts.values())
    imports = sum(len(w.get("imports", [])) for w in want.values())
    print(f"\n### {title}")
    print(f"파일 {len(want)}개, 구문을 해석해 비교한 파일 {len(want) - counts[BOTH_UNREADABLE]}개, 기준 import {imports}개")
    for name, n in counts.most_common():
        print(f"- {name}: {n}")
    shown = 0
    for f, v in sorted(verdicts.items()):
        if v in (SAME, BOTH_UNREADABLE, SUPERSET) or shown >= show:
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
    if counts[SAME] < min_files:
        print(f"  실패: 같다고 확인한 파일이 {counts[SAME]}개다. 적어도 {min_files}개여야 한다")
        return False
    if expected is not None:
        table = expected.get(key)
        if table is None:
            print(f"  실패: --expect 의 표에 이 묶음({key})이 없다")
            return False
        problems = against_expected(by_rel, table)
        absent = sorted(set(table["different"]) - by_rel.keys())
        if absent:
            print(f"  표에 있지만 이 말뭉치에 없는 파일 {len(absent)}개(실패가 아니다): {absent[:5]}")
        rel_to_file = {Path(f).relative_to(base).as_posix(): f for f in want}
        for problem in problems[:20]:
            print(f"  실패: {problem}")
            f = rel_to_file.get(problem.split(": ", 1)[0])
            if f is not None:
                for side, r in (("Python", want[f]), ("Rust", got[f])):
                    print(f"    {side}: {r.get('error')} {r.get('message') or r.get('crash') or r.get('unreadable') or ''}"[:300])
        return not problems
    return counts.keys() <= {SAME, BOTH_UNREADABLE, SUPERSET}


# fixture 에서 비교하는 파일 수의 하한. fixture 를 더하면 올린다. 한 언어의 자료가 통째로 사라지면 여기서 걸린다.
FIXTURE_FLOOR = {"python": 39, "typescript": 42}


def fixture_files() -> tuple[list[tuple[Path, str | None]], list[Path]]:
    """fixture 의 Python, TypeScript 파일. 선언한 루트 폴더가 없거나 읽지 못한 폴더가 있으면 실행을 끝낸다."""
    py, ts = [], []
    for fx in sorted((HARNESS / "tests" / "fixtures").iterdir()):
        cfg = fx / "archcheck.toml"
        if not cfg.is_file():
            continue
        expects_config_error = "config_error" in tomllib.loads((fx / "expect.toml").read_text(encoding="utf-8"))
        for root in tomllib.loads(cfg.read_text(encoding="utf-8-sig")).get("root", []):
            folder = fx / root["path"]
            if root.get("lang") not in ("python", "typescript"):
                continue
            if not folder.is_dir():
                if expects_config_error:
                    continue
                stop(f"compare: fixture 의 루트 폴더가 없다: {folder}")
            version = root.get("python") if isinstance(root.get("python"), str) else None
            if root["lang"] == "python":
                py += [(p, version) for p in corpus_files(folder, (".py",))]
            else:
                ts += corpus_files(folder, TS_EXT)
    for lang, found in (("python", py), ("typescript", ts)):
        if len(found) < FIXTURE_FLOOR[lang]:
            stop(f"compare: fixture 의 {lang} 파일이 {len(found)}개다. 적어도 {FIXTURE_FLOOR[lang]}개여야 한다")
    return py, ts


def load_expected(path: Path | None) -> dict | None:
    """승인된 판정 표. 말뭉치가 CPython 버전에 딸려 있으므로 그 버전에서만 쓴다. 묶음마다 {"min_same": 수, "different": {상대 경로: 판정}} 이다."""
    if path is None:
        return None
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    running = sys.version.split()[0]
    if data["cpython"] != running:
        stop(f"compare: {path.name} 는 CPython {data['cpython']} 의 표다. 지금은 {running} 이다")
    tables = {}
    for group in data["group"]:
        different = group.get("different", {})
        if not isinstance(group.get("min_same"), int) or not all(isinstance(v, str) and v not in (SAME, BOTH_UNREADABLE) for v in different.values()):
            stop(f"compare: {path.name} 의 묶음 {group.get('key')} 이 형식에 맞지 않는다. min_same 은 수, different 는 경로 = 판정 이고 '{SAME}' 은 적지 않는다")
        tables[group["key"]] = {"min_same": group["min_same"], "different": different}
    return tables


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "release" / "examples" / "probe")
    ap.add_argument("--py-corpus", type=Path)
    ap.add_argument("--ts-corpus", type=Path)
    ap.add_argument("--python", action="append")
    ap.add_argument("--show", type=int, default=12)
    ap.add_argument("--min-files", type=int, default=1)
    ap.add_argument("--expect", type=Path)
    ap.add_argument("--print-expected", action="store_true")
    ap.add_argument("--skip-dir", action="append", default=[])
    a = ap.parse_args()
    skip = tuple(a.skip_dir)
    expected = load_expected(a.expect)
    ok = True
    if a.py_corpus or a.ts_corpus:
        py = [(p, v) for v in (a.python or [None]) for p in corpus_files(a.py_corpus, (".py",), skip)] if a.py_corpus else []
        ts = corpus_files(a.ts_corpus, TS_EXT, skip) if a.ts_corpus else []
        base = a.py_corpus or a.ts_corpus
    else:
        py, ts = fixture_files()
        base = HARNESS
    if not py and not ts:
        stop("compare: 비교할 파일이 하나도 없다")
    if a.py_corpus and not py or a.ts_corpus and not ts:
        stop("compare: 말뭉치에 비교할 파일이 없다")
    if not a.bin.is_file():
        stop(f"compare: 비교용 실행 파일이 없다: {a.bin}. cargo build --release -p structure-outbound --example probe 를 먼저 돌린다")
    if py:
        for version in sorted({v for _, v in py}, key=str):
            group = [p for p, v in py if v == version]
            want = {str(p): python_baseline(p, version) for p in group}
            got = rust(a.bin, [{"path": str(p), "lang": "python", "python": version} for p in group])
            title = f"Python · python = {version or '지정 없음'} · 기준 CPython {sys.version.split()[0]}"
            ok &= report(title, f"python-{version or 'any'}", want, got, base, a.show, a.min_files, expected, a.print_expected)
    if ts:
        want = typescript_baseline(ts)
        got = rust(a.bin, [{"path": str(p), "lang": "typescript"} for p in ts])
        ok &= report("TypeScript · oxc_parser", "typescript", want, got, base if not a.ts_corpus else a.ts_corpus, a.show, a.min_files, expected, a.print_expected)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
