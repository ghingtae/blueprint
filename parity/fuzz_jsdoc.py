#!/usr/bin/env python3
"""무작위 JSDoc 주석에서 Python 판(tsc)이 읽는 의존을 Rust 판도 모두 읽는지 본다(Python ⊆ Rust). 빈 catch 는 놓친 수만 센다.

    cargo build --release -p structure-outbound --example probe     먼저 비교용 실행 파일을 만든다
    fuzz_jsdoc.py                       씨앗 1, 2, 3 으로 주석과 코드를 3000개씩 본다
    fuzz_jsdoc.py --seed N --count M    씨앗과 개수를 정한다(--seed 는 여러 번 줄 수 있다)
    fuzz_jsdoc.py --bin PATH            비교용 실행 파일(기본: target/release/examples/probe)

주석은 조각을 무작위로 이어 붙여 만든다. 조각의 종류는 아래 표의 이름마다 하나다. 리뷰가 낸 반례가 속한 종류를 모두 둔다.
tsc 는 JSDoc 안의 타입 식에서 식을, 식 안의 함수 본문에서 문장을 읽으므로(설계 7.4절) 주석의 절반은 본문을 그런 자리에 넣는다.
이름을 이스케이프로 적은 코드도 같은 수만큼 만들어 .ts, .js 파일로 읽는다. Rust 판은 그런 파일을 읽지 않고 막는다(설계 7.3절). 이스케이프가 든 파일을
Rust 판이 막지 않았으면 tsc 가 그 파일을 어떻게 읽든 실패다. 이스케이프가 하나도 안 든 파일은 tsc 와 같은 의존을 읽어야 하고, tsc 가 진단을 냈는데 Rust 판이 읽었으면 놓친 것으로 센다.
두 파서가 다르게 읽는 코드(`/` 가 정규식인가 나눗셈인가, JSX 의 글, 타입 인자, HTML 주석 표시)도 같은 수만큼 만들어 일곱 확장자로 읽는다(설계 7.3절).
Rust 판은 그런 파일을 막지 않고 원문에서 의존을 다시 찾는다. tsc 가 진단 없이 읽은 의존은 Rust 판에 모두 있어야 하고, 빈 catch 는 `catch [(...)] {}` 꼴이면 있어야 한다.
tsc 만 진단을 낸 파일은 Rust 판이 덜 막는 쪽이다(예외 분류 `oxc-looser`). 실패로 치지 않고 진단 문장별로 세어 찍는다. 수가 늘었는지는 사람이 본다.
import, export, require 문장을 낱말로 갈라 사이에 공백과 주석을 끼운 코드도 같은 수만큼 만든다. 원문 읽기는 모듈 이름 앞의 글이 어떤 꼴인지에 기댄다(`raw_scan.rs`).
tsc 가 진단 없이 읽은 의존이 Rust 판에 없으면 실패다.
같은 주석을 .ts, .js, .tsx 파일로 한 번씩 읽는다. tsc 가 읽은 (줄, 모듈)은 Rust 판에 같은 수만큼 있어야 한다.
같은 줄에 같은 모듈이 두 번 나오면 둘 다 있어야 한다. Rust 만 더 읽은 것은 실패가 아니다.
주석 뒤에는 늘 `let x;` 를 둔다. tsc 가 주석을 한 번만 붙이는 자리다. 여러 노드에 붙는 자리(`x => 0;`)에서는 tsc 가 같은 의존을 붙은 수만큼
읽고 Rust 판은 한 번 읽는다. 그 차이는 여기서 보지 않고 diff_cli.py 의 cli:jsdoc-on-several-nodes 가 예외(jsdoc-once)로 둔다.
빈 catch 는 Rust 판이 `catch [(...)] {}` 꼴만 읽는다(설계 7.4절). tsc 가 빈 것으로 읽는 나머지 꼴은 놓침으로 세어 따로 찍고 실패로 치지 않는다.
tsc 가 진단을 낸 파일은 Python 판이 A12 로 막으므로 견주지 않는다. Rust 판이 파일을 오류로 막은 경우도 놓친 것이 아니다.
.ts 와 .tsx 파일에서는 JSDoc 문법 오류를 내지 않는다. 그 파일을 막는 까닭은 둘이고 따로 센다. 리터럴이 겹쳐 한도를 넘은 주석과,
문자열에 짝 없는 서로게이트가 든 주석이다(tsc 는 그 값을 그대로 쓰지만 Rust 의 문자열에는 담지 못한다).
종료 코드: 0 놓친 의존 없음, 1 있음, 2 돌리지 못함.
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

HARNESS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HARNESS / "archcheck"))
import archcheck as ac  # noqa: E402

# tsc 의 isWhiteSpaceSingleLine 이 공백으로 보는 글자 전부.
SPACES = [" ", "\t", "\v", "\f", "\u0085", "\xa0", "\u1680", *(chr(c) for c in range(0x2000, 0x200C)), "\u202f", "\u205f", "\u3000", "\ufeff"]
KINDS = {
    "낱말": ["import", "export", "require", "from", "as", "type", "defer", "typeof", "default", "X", "a", "x.", "T", "imports", "ximport", "9import", "0ximport", "1nimport"],
    "호출": ["import(", "import('m1')", 'import("m2")', "import(`m3`)", "require(", "require('m5')", "import.meta", "import.defer('m10')", "new require('m11')"],
    "체이닝과 타입 인자": ["?.", "?.(", "require?.('m12')", "require<T>('m13')", "require?.<T>('m14')", "import<T>('m15')", "<T>", "<{a: `x${string}'`}>", "<", ">"],
    "태그": ["@import", "@import {X} from", "@import X from 'm4'", "@type", "@type {", "@param", "@returns", "@this", "@typedef", "@foo", "@example", "@see", "{@link"],
    "문장": ["import a from 'm16'", "import {a} from", "import a, {b} from", "import * as a from", "import a = require('m17')", "import 'm18'", "export * from 'm19'", "export {a} from",
           "export * as 's1' from", "export type {a} from", "export default 'm20'", "import a,"],
    "함수 본문": ["() => {", "function(){", "class { static {", "{ m() {", "(a =", "[", "]: string", "() =>", "=> return;", "=> @dec", "=> const", ";", "}", "})", "}]"],
    "절": ["{X}", "{'a-b' as A}", "{x, 's2' as B}", "{from 'm21' as X}", "{x as 's3'}", "* as X", "* as 's4'", "with {type: 'm9'}", ",", "a-b", "{"],
    "catch": ["try {", "try {}", "catch", "catch {}", "catch (e) {}", "catch (e) { x }", "catch (e", "finally {}", "{}", "c\\u0061tch {}"],
    "따옴표": ["'", '"', "`", "${", "'m6'", '"m7"', "`m8`", "it's"],
    "괄호": ["(", ")", "{", "}", "[", "]"],
    "공백": [" ", " ", " ", " ", *SPACES],
    "줄 끝": ["\n * ", "\n * ", "\n", "\r * ", "\r\n * ", "\u2028 * ", "\u2029", "  * ", "*"],
    "주석과 정규식": ["//", "// it's", "/", "/'/", "\n=======\n", "\n>>>>>>> x\n", "\n<<<<<<< x\n", "\n||||||| x\n"],
    "이스케이프": ["\\", "\\\n", "\\u0069mport", "\\u{69}mport", "\\u0072equire", "ex\\u0070ort", "fr\\u006fm", "\\u{6d}", "\\x6d", "\\0", "\\u00", "\\u{D83D}", "\\uDE00", "\\uD83D", "\\u{DE00}", "\\u{1F600}", "\\u{000061}"],
    "연산자": [".", "|", "=", "=>", ":", "?", "-", "+", "<div>", "</div>"],
    # 7차 리뷰의 반례가 속한 종류.
    "제네릭 제약": ["<T extends", "<T extends +", "<T extends +require('m22')>", "<T extends +import<T>('m23')>() => void", ">() => void", "<T =", "<const T extends typeof"],
    "JSX": ["<div>}", "<div>'", "<a b='", "</a>", "<>", "</>", "if (x) <div>}text</div>;", "<div>{", "{'m24'}", "/>"],
    "화살표의 선언": ["() => import * (x);", "() => import *", "=> import a from 'm25'", "=> export * from 'm26'", "=> import(", "=> import.", "=> try {} catch {}", "* (x);", "* as"],
    "8진 이스케이프": ["\\56", "\\7", "\\08", "\\9", "`../\\56/../\\x69m27`", "`\\1m28`", "'\\101m29'", "`\\8m30`", "\\u{110000}", "\\xZ"],
    "type 한정자": ["{ type 'a-b' as A }", "{ type X }", "type", "{ type 's5' as B, 's6' as C } from 'm31'", "type * as X from", "{ type as as 's7' }", "defer * as"],
    # 따옴표를 삼키는 토큰. Rust 판은 이런 토큰이 시작할 수 있는 글자 뒤로는 모든 따옴표가 문자열을 연다고 본다(설계 7.4절).
    "따옴표를 삼키는 토큰": ["}'${", "}\"${", "`${", "}`", "`${x}'${", "@import '", "@import `", "@import \"", "/\"/", "/[/']/", "<a b=\"", "\\'", "\\\"", "\\`", "'\\\n", "0/'", "x/'"],
    "줄 구분자와 주석": ["// }\u2028", "// '\u2029", "// \"\u2028 import a from 'm32'", "//\u2028", "// `\r", "/* '", "<!--", "-->"],
    # 8차 리뷰의 반례가 속한 종류. tsc 는 module 이름 경로를 JSDoc 스캐너로 읽어 그 안의 따옴표가 문자열을 열지 않는다.
    "module 이름 경로": ["module", "module:", "module:x'", "function(module:x',X)", "<function(module:", "module 'a b'c'", "module\n * x'", "mod\\u0075le:x'", "require<function(module:x',X)>('m33')", "module:x\","],
    # tsc 는 `\u{...}` 앞의 글자를 이름에서 빠뜨린다. `\u0069junk\u{6d}port` 는 import 다.
    "이름의 이스케이프": ["\\u0069junk\\u{6d}port", "re\\u0071bad\\u{75}ire", "xx\\u{69}mport('m34')", "\\u{69}\\u{6d}port", "junk\\u{65}xport", "\\u{72}equire('m35')", "im\\u{70}ort", "\\u0065\\u0078port * from 'm36'", "\\u{63}atch {}"],
    "문자열 안의 catch": ["const note = 'catch //';", "'catch {';", "`catch (`;", "\"catch\";", "try { work() } catch (e) {}", "'catch //' +", "/* catch */", "x.catch;", "'catch (", "// catch\n"],
}
ATOMS = [atom for atoms in KINDS.values() for atom in atoms]
# 본문을 넣는 틀. tsc 가 식이나 문장으로 읽는 자리다.
FRAMES = [
    "{}", "{}", "@import {}", "@import {{{}", "@type {{import({}", "@type {{{{ [() => {{ {} }}]: string }}}}", "@import X from () => {{ {} }}", "@type (a = {}) => void", "@type {{{{ [{}]: string }}}}",
    "@import X from {}", "@type {{import('m0', {{ with: {{type: {} }} }}).X}}", "@param {{string}} [mode='fast'] it's\n * @type {{{{ [() => {{ {} }}]: 1 }}}}",
]


# 코드 본문의 이름을 이스케이프로 적는다. tsc 가 `\u{...}` 앞의 글자를 빠뜨려 두 파서가 이름을 다르게 읽는 꼴이 섞인다(9차 리뷰 1번, 10차 리뷰 1~4번).
WORDS = ["import", "export", "require", "from", "catch", "type", "as", "await", "async", "module", "of", "rquire", "x", "constructor", "new"]
CODE_FRAMES = [
    "{}('m1');", "{}\n('m1');", "x = {}('m1');", "x = {}\n('m1');", "({})('m1');", "x.{}('m1');", "{} x from 'm1';", "{} * from 'm1';", "import x {} 'm1';", "export * {} 'm1';",
    "import {} X from 'm1';", "let x: {}('m1');", "import x = {}('m1');", "try {{}} {} {{}}", "try {{}} {} (e) {{}}", "{} {}('m1');", "async function f() {{ {} {}('m1'); }}",
    "{}: for (;;) {{ require('m1'); }}", "let {} = require('m1');", "x = {{ {}: require('m1') }};", "{}\n{}\n('m1');", "x = {} => require('m1');", "new {}('m1');",
    # 10차 리뷰 1~4번의 자리. import 대입문, import 한 이름, 클래스와 타입의 멤버 이름, tsc 가 이름 글자로 보지 않는 코드 포인트.
    "import x = {}\n('m1');", "import {{ x as {} }} from 'm1';", "class C {{ {}() {{}} }}", "type T = {{ {}(): U }};", "let {}\\u1c89 = require('m1');",
]


def escaped(rng: random.Random, word: str) -> str:
    out = ""
    for ch in word:
        how = rng.random()
        if how < 0.5:
            out += ch
        elif how < 0.7:
            out += f"\\u{ord(ch):04x}"
        elif how < 0.9:
            out += f"\\u{{{ord(ch):x}}}"
        else:
            out += rng.choice(["junk", "q", "Z9"]) + f"\\u{{{ord(ch):x}}}"
    return out


def code(rng: random.Random) -> str:
    frame = rng.choice(CODE_FRAMES)
    return frame.format(*(escaped(rng, rng.choice(WORDS)) for _ in range(frame.count("{}")))) + "\n"


# `/` 의 읽기가 문맥에 달린 코드. oxc 와 tsc 가 문맥을 달리 읽으면 한쪽의 정규식이 다른 쪽의 나눗셈이 되고 그 뒤의 글이 통째로 달라진다(11차 리뷰 1, 2번).
SLASH_ATOMS = [
    "/", "/", "/", "/g", "/require('m1')/g", "/ require(", "/*", "*/", "//", "/=", "/[/]/", "/`/", "/'/", "\\/",
    "await", "yield", "x", "a<b>", "f<T>", "this", "of", "async", "let", "0", "'s'", "require('m2')", "require(", "'m3')", "import('m4')",
    "!", "(", ")", "{", "}", "[", "]", "++", "--", "<", ">", "+", "-", ",", ":", "?", "=", "=>", ";", ".", "?.", "<!--", "-->", "`", "${", "'", "\"",
    "x =", "if (x)", "while (x)", "for (;;)", "for (x of", "do x; while (x)", "return", "typeof", "void", "case", "else", "in", "new", "as any", "satisfies T",
    "function f() {", "async function f() {", "function* g() {", "class C {", "static", "import 'm5';", "export {};", "try {} catch {}", "<a>", "</a>", "\n", "\n", " ", " ",
]
SLASH_EXTS = ("ts", "js", "mjs", "mts", "cts", "tsx", "jsx")
# 조각을 무작위로 이으면 거의 모두 문법 오류다. 대부분은 `앞 문맥` `/ 가 든 글` `뒤` 를 틀에 넣어 만든다.
SLASH_BEFORE = [
    "await", "await !", "await -", "yield", "yield !", "x", "a<b>", "f<T>", "x =", "x = !", "x = !!", "if (x)", "if (x) !", "while (x)", "for (;;)", "do x; while (x)", "x.if (a)",
    "x = y!", "x = y!!", "x = (y)!", "x = y++", "x = y--", "x\n++", "x = {}", "x = {}\n", "function f() {}\n", "{}\n", "x = a <", "x = a >", "x = a >>", "return", "x = typeof",
    "x = void", "x = (a)", "x = [a]", "for (x of", "x = () =>", "x = a ?", "x = a ? b :", "(", "x = a as any", "x = a in", "label:", "x = this", "x = 's'", "x = `a`", "x = `${",
    "let", "of", "async", "static", "x = a,", "x = a &&", "x = 0", "case", "else", "new", "x = a satisfies T", "x = <T>", "x = <a>", "x = <a b={", "type", "x = <a b={x} />;\n", "x = <a b={x} />",
    # 12차 리뷰 1, 2, 3번. 문장 하나가 올 자리의 let 과 줄 끝, JSX 의 글, 타입 인자 안의 await.
    "if (x) let\ny\n", "if (x) let\ny!\n", "if (x) let\ny: (T)\n", "while (a) let\nx\n", "await 0; await <X>", "await 0; await <X> x++", "await 0; await <X> x--", "x = require<await[T]>('m7')",
]
SLASH_TEXT = [
    "/a/g", "/require('m1')/g", "/ require('m1') / g", "/`/ + `+ require('m1') +`+ /`/g", "/require(/ / (1,\n'm1')/g", "/[/]/.test(require('m1')) / 2", "/ 2", "/= 2",
    "/'/ + require('m1') + /'/g", "/function(){try{}catch{}}/g", "/import('m1')/g", "/require/*c*/('m1') / g", "/x/ + require('m1')", "/a/.test(b) / require('m1')",
    "/[/** @type {import('m1')} */(x)]/g", "/\\u0072equire('m1')/g", "/a/g / /b/g", "/ /a/g", "/ x / /a/g", "/* c */ / 2", "/a/ // c\n",
    "/require('m1')/g // </X>", "/import a from 'm1'/g", "/'/ + (() => { try {} catch {} })() + /'/g", "/x/ + (() => { try { f() } catch (e) { /* c */ } })() + /x/g", "/ require<await[T]>('m1') / 2",
    "/`/ + `\n// ` + require('m1') + `\n` + /`/g", "/'/; import 'm1' /'/g",
]
SLASH_AFTER = ["", "", ";", ")", "}", "}`", "}>;", " / 2", ".x", "\n/b/g", "\n/ 2", ": 1", ") {}", "; require('m2')", "\nrequire('m2')"]
SLASH_AROUND = [
    "{}", "{}", "{}", "async function f() {{ {} }}", "function* g() {{ {} }}", "function f() {{ {} }}", "{}\nexport {{}};", "import 'm5';\n{}", "class C {{ m() {{ {} }} }}",
    "x = async () => {{ {} }};", "switch (x) {{ {} }}", "<!-- {}", "x = 1 <!-- {}", "x\n--> {}", "/* */ --> {}", "{} <!-- require('m6')", "{}\n--> require('m6')", "'use strict';\n{}",
]


def slash_code(rng: random.Random) -> str:
    if rng.random() < 0.2:
        return " ".join(rng.choice(SLASH_ATOMS) for _ in range(rng.randint(2, 8))) + "\n"
    text = f"{rng.choice(SLASH_BEFORE)} {rng.choice(SLASH_TEXT)}{rng.choice(SLASH_AFTER)}"
    return rng.choice(SLASH_AROUND).format(text) + "\n"


# 모듈을 읽는 문장을 낱말로 가른 것. 낱말 사이에 공백과 주석을 끼운다. {m} 은 모듈 이름의 문자열, {n} 은 이름이다.
STATEMENTS = [
    "import {m}", "import {n} from {m}", "import type {n} from {m}", "import {n} , {{ {n} }} from {m}", "import {n} , * as {n} from {m}", "import * as {n} from {m}",
    "import defer * as {n} from {m}", "import {{ {n} as {n} , 's1' as {n} }} from {m}", "import {{ type {n} }} from {m}", "import type {{ {n} }} from {m}", "import {{ }} from {m}",
    "export * from {m}", "export * as {n} from {m}", "export * as 's2' from {m}", "export {{ {n} }} from {m}", "export {{ {n} as 's3' }} from {m}", "export type {{ {n} }} from {m}",
    "export type * from {m}", "export type * as {n} from {m}", "import {n} = require ( {m} )", "export import {n} = require ( {m} )", "import type {n} = require ( {m} )",
    "x = require ( {m} )", "x = require ?. ( {m} )", "x = require < T > ( {m} )", "x = require ?. < T > ( {m} )", "x = require < {{ a : 's4' }} > ( {m} )", "x = import ( {m} )",
    "x = await import ( {m} )", "type X = import ( {m} )", "type X = typeof import ( {m} ) . y", "x = import ( {m} , {{ with : {{ type : 's5' }} }} )", "import {n} from {m} with {{ type : 's6' }}",
    "x = [ ... require ( {m} ) ]", "x = f ( require ( {m} ) , 's7' )", "x = new require ( {m} )", "x = import . meta", "x = import . defer ( {m} )", "x = y . require ( {m} )",
    "x = ( require ) ( {m} )", "x = require ( ( {m} ) )", "x = require ( {m} + y )", "x = require ! ( {m} )", "x = {n} ( {m} )", "x = {{ from : {m} , import : 's8' }}", "x = {n} < T > ( {m} )",
]
STATEMENT_NAMES = ["a", "from", "type", "as", "defer", "of", "require", "async", "x1", "$", "default"]
STATEMENT_MODULES = ["'m1'", '"m1"', "`m1`", "'m\\u0031'", "'@a/m1'"]
STATEMENT_GAPS = [" ", " ", " ", "", "\n", "\t", "\u00a0", " /* c */ ", " // c\n", " /* ' */ ", " // \"\n", " /** @type {X} */ ", " /* from 'no' */ ", "\n// import 'no'\n", " /* ( */ ", "/**/", "\r\n", "\u2028"]
STATEMENT_BEFORE = [
    "", "", "", "x;", "x\n", "'use strict'\n", "'use strict';", "{ ", "if (x) ", "/* c */", "label: ", "function f() {}\n", "`t`\n", "x = 1 /*\n*/", "// c\n", "x = `\n// `; ", "x = `\n/* `; ",
    "x = 'from'; ", "x = \"import\"\n", "x = y\n", "x = y; // '\n", "x = '/**';\n", "x = 1; /** @type {'a'} */ ", "#!/usr/bin/env node\n",
]
STATEMENT_EXTS = ("ts", "js", "mts", "tsx")


def statement_code(rng: random.Random) -> str:
    out = []
    for _ in range(rng.randint(1, 3)):
        words = rng.choice(STATEMENTS).split(" ")
        if rng.random() < 0.08:
            words.pop(rng.randrange(len(words)))
        text = "".join(word + rng.choice(STATEMENT_GAPS) for word in words)
        text = text.replace("{{", "{").replace("}}", "}")
        while "{n}" in text:
            text = text.replace("{n}", rng.choice(STATEMENT_NAMES), 1)
        while "{m}" in text:
            text = text.replace("{m}", rng.choice(STATEMENT_MODULES), 1)
        out.append(rng.choice(STATEMENT_BEFORE) + text + rng.choice([";", "\n", ";\n", " }\n"]))
    return "".join(out) + "\n"


def body(rng: random.Random) -> str:
    # 닫히지 않은 같은 절을 되풀이하는 주석도 만든다. 읽는 시간이 길이의 제곱으로 느는 입력이 이 꼴이다.
    if rng.random() < 0.03:
        return rng.choice(["@import {'m' ", "import {'m' ", "require<'m' ", "@import {X} from `${", "import('\\'"]) * rng.randint(2, 40)
    text = "".join(rng.choice(ATOMS) for _ in range(rng.randint(1, 14)))
    return rng.choice(FRAMES).format(text)


def comment(rng: random.Random) -> str:
    while True:
        text = body(rng)
        if "*/" not in "/** " + text + " ":
            return text


def typescript(paths: list[Path]) -> dict:
    r = subprocess.run(["node", "-e", ac.TS_READER, str(HARNESS)], input=json.dumps([str(p) for p in paths]), capture_output=True, text=True, encoding="utf-8")
    data = json.loads(r.stdout) if r.returncode == 0 else {"error": r.stderr}
    if "files" not in data:
        print(f"fuzz_jsdoc: TS_READER 를 돌리지 못했다. blueprint 에서 npm ci 를 한다: {str(data.get('error'))[:300]}", file=sys.stderr)
        sys.exit(2)
    return data["files"]


def rust(binary: Path, paths: list[Path]) -> dict:
    jobs = [{"path": str(p), "lang": "typescript"} for p in paths]
    r = subprocess.run([str(binary)], input=json.dumps(jobs), capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        print(f"fuzz_jsdoc: {binary.name} 가 실패했다(종료 코드 {r.returncode}): {r.stderr.strip()[:300]}", file=sys.stderr)
        sys.exit(2)
    return json.loads(r.stdout)


def folder_of(tmp: str, kind: str, n: int) -> Path:
    """폴더 하나에 파일을 많이 두면 경로를 디스크 표기로 푸는 일이 파일 수의 제곱으로 느려진다. 종류마다 백 개씩 나눠 둔다."""
    folder = Path(tmp) / f"{kind}{n // 100}"
    folder.mkdir(exist_ok=True)
    return folder


def lost(want: list, got: list) -> list:
    """`want` 에 있는데 `got` 에 그만큼 없는 것. 같은 것이 두 번 있으면 두 번 있어야 한다."""
    have = Counter(json.dumps(item) for item in got)
    out = []
    for item in want:
        key = json.dumps(item)
        if have[key] > 0:
            have[key] -= 1
        else:
            out.append(item)
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description="tsc 가 JSDoc 에서 읽는 의존을 Rust 판도 모두 읽는지 본다")
    ap.add_argument("--bin", type=Path, default=HARNESS / "target" / "release" / "examples" / "probe")
    ap.add_argument("--seed", type=int, action="append")
    ap.add_argument("--count", type=int, default=3000)
    a = ap.parse_args()
    if not a.bin.is_file():
        print(f"fuzz_jsdoc: 비교용 실행 파일이 없다: {a.bin}. cargo build --release -p structure-outbound --example probe 를 먼저 돌린다", file=sys.stderr)
        return 2
    missed_total = 0
    for seed in a.seed or [1, 2, 3]:
        rng = random.Random(seed)
        bodies = [comment(rng) for _ in range(a.count)]
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for n, text in enumerate(bodies):
                folder = folder_of(tmp, "c", n)
                for ext in ("ts", "js", "tsx"):
                    path = folder / f"c{n}.{ext}"
                    path.write_text(f"/** {text} */\nlet x;\n", encoding="utf-8", newline="")
                    paths.append(path)
            codes = [code(rng) for _ in range(a.count)]
            for n, text in enumerate(codes):
                for ext in ("ts", "js"):
                    path = folder_of(tmp, "k", n) / f"k{n}.{ext}"
                    path.write_text(text, encoding="utf-8", newline="")
                    paths.append(path)
            slashes = [slash_code(rng) for _ in range(a.count)]
            for n, text in enumerate(slashes):
                for ext in SLASH_EXTS:
                    path = folder_of(tmp, "s", n) / f"s{n}.{ext}"
                    path.write_text(text, encoding="utf-8", newline="")
                    paths.append(path)
            statements = [statement_code(rng) for _ in range(a.count)]
            for n, text in enumerate(statements):
                for ext in STATEMENT_EXTS:
                    path = folder_of(tmp, "t", n) / f"t{n}.{ext}"
                    path.write_text(text, encoding="utf-8", newline="")
                    paths.append(path)
            want, got = typescript(paths), rust(a.bin, paths)
        compared = with_imports = with_catches = refused = over_budget = unpaired = only_rust = extra = catches_missed = 0
        missed = []
        catch_samples = []
        code_files = code_refused = code_only_rust = 0
        slash_files = slash_refused = slash_only_rust = slash_read = slash_only_tsc_refused = slash_with_imports = 0
        only_tsc_refused = Counter()
        statement_files = statement_refused = statement_read = statement_with_imports = statement_more = 0
        for path in paths:
            w, g = want[str(path)], got[str(path)]
            if path.name.startswith("k"):
                # 이름에 이스케이프가 있으면 Rust 판이 반드시 막아야 한다(11차 리뷰 6번). tsc 가 그 파일을 진단 없이 읽어도 같다.
                # 이스케이프가 하나도 안 든 파일은 Rust 판이 막거나, tsc 도 진단이 없고 tsc 가 읽은 의존과 빈 catch 가 모두 있어야 한다.
                code_files += 1
                text = codes[int(path.stem[1:])]
                if g.get("error") is not None:
                    code_refused += 1
                    code_only_rust += not w.get("diagnostics")
                elif "\\" in text:
                    missed.append((path.name, text, "이름에 이스케이프가 있는데 Rust 판이 막지 않았다"))
                elif w.get("diagnostics"):
                    missed.append((path.name, text, w["diagnostics"][:1]))
                elif gone := lost(w["imports"], g["imports"]) + lost(w["emptyCatches"], g["emptyCatches"]):
                    missed.append((path.name, text, gone))
                continue
            if path.name.startswith("s"):
                # Rust 판은 이 파일들을 막지 않고 원문에서 의존을 다시 찾는다. tsc 가 진단 없이 읽은 의존은 모두 있어야 한다.
                # 빈 catch 는 `catch [(...)] {}` 꼴만 읽으므로 놓친 수를 따로 센다. 조각 표의 빈 catch 는 모두 그 꼴이라 0 이어야 하고, 아니면 실패다.
                # tsc 만 진단을 낸 파일은 Rust 판이 덜 막는 쪽이다(oxc-looser). 실패로 치지 않고 진단 문장별로 센다(12차 리뷰 5번).
                slash_files += 1
                text = slashes[int(path.stem[1:])]
                if g.get("error") is not None:
                    slash_refused += 1
                    slash_only_rust += not w.get("diagnostics")
                elif w.get("diagnostics"):
                    slash_only_tsc_refused += 1
                    only_tsc_refused[w["diagnostics"][0][1]] += 1
                elif gone := lost(w["imports"], g["imports"]) + lost(w["emptyCatches"], g["emptyCatches"]):
                    missed.append((path.name, text, gone))
                else:
                    slash_read += 1
                    slash_with_imports += bool(w["imports"] or w["emptyCatches"])
                continue
            if path.name.startswith("t"):
                statement_files += 1
                text = statements[int(path.stem[1:])]
                if g.get("error") is not None:
                    statement_refused += 1
                elif w.get("diagnostics"):
                    only_tsc_refused[w["diagnostics"][0][1]] += 1
                elif gone := lost(w["imports"], g["imports"]):
                    missed.append((path.name, text, gone))
                else:
                    statement_read += 1
                    statement_with_imports += bool(w["imports"])
                    statement_more += bool(lost(g["imports"], w["imports"]))
                continue
            if w.get("diagnostics") or "error" in w:
                continue
            compared += 1
            with_imports += bool(w["imports"])
            with_catches += bool(w["emptyCatches"])
            if g.get("error") is not None:
                refused += 1
                over_budget += "겹쳐" in g.get("message", "")
                unpaired += "서로게이트" in g.get("message", "")
                continue
            gone = lost(w["imports"], g["imports"])
            no_catch = lost(w["emptyCatches"], g["emptyCatches"])
            catches_missed += len(no_catch)
            if no_catch and len(catch_samples) < 3:
                catch_samples.append((path.name, bodies[int(path.stem[1:])]))
            more = len(lost(g["imports"], w["imports"])) + len(lost(g["emptyCatches"], w["emptyCatches"]))
            only_rust += bool(more)
            extra += more
            if gone:
                missed.append((path.name, bodies[int(path.stem[1:])], gone))
        print(
            f"씨앗 {seed}, 파일 {len(paths)}개: tsc 가 진단 없이 읽은 파일 {compared}개(의존이 있는 파일 {with_imports}개, 빈 catch 가 있는 파일 {with_catches}개), "
            f"Rust 가 오류로 막음 {refused}(한도를 넘음 {over_budget}, 짝 없는 서로게이트 {unpaired}), Rust 만 더 읽은 파일 {only_rust}개({extra}건), 놓친 의존 {len(missed)}, 놓친 빈 catch {catches_missed}건. "
            f"이스케이프로 이름을 적은 코드 파일 {code_files}개(Rust 가 오류로 막음 {code_refused}, 그 가운데 tsc 는 진단이 없는 파일 {code_only_rust}). "
            f"두 파서가 다르게 읽는 코드 파일 {slash_files}개(Rust 가 오류로 막음 {slash_refused}, 그 가운데 tsc 는 진단이 없는 파일 {slash_only_rust}, "
            f"tsc 가 진단 없이 읽은 것이 Rust 에 모두 있음 {slash_read}, 그 가운데 의존이나 빈 catch 가 있는 파일 {slash_with_imports}, tsc 만 진단을 냄 {slash_only_tsc_refused}). "
            f"낱말 사이에 주석을 끼운 문장 파일 {statement_files}개(Rust 가 오류로 막음 {statement_refused}, tsc 가 진단 없이 읽은 것이 Rust 에 모두 있음 {statement_read}, "
            f"그 가운데 의존이 있는 파일 {statement_with_imports}, Rust 가 더 읽은 파일 {statement_more})"
        )
        for message, count in only_tsc_refused.most_common(6):
            print(f"    tsc 만 진단(Rust 가 덜 막는다. 실패가 아니다) {count}개: {message}")
        for name, text in catch_samples:
            print(f"    빈 catch 놓침(실패가 아니다) {name} {text!r}")
        for name, text, gone in missed[:10]:
            print(f"    놓침 {name} {text!r} tsc 가 읽은 것 {gone}")
        missed_total += len(missed)
    return 1 if missed_total else 0


if __name__ == "__main__":
    sys.exit(main())
