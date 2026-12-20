"""MkDocs 빌드 훅. 방법론 문서의 표지 정보를 페이지 머리로 보여 주고, 규칙 페이지를 rules/rules.toml 에서 만든다."""

import tomllib
from pathlib import Path

RULES = Path(__file__).parent / "rules" / "rules.toml"
RULES_MARK = "<!-- rules.toml -->"


def cover(meta: dict) -> str:
    parts = [f"# {meta['title']}"]
    if meta.get("subtitle"):
        parts.append(f"*{meta['subtitle']}*")
    byline = " · ".join(str(meta[k]) for k in ("author", "date") if meta.get(k))
    if byline:
        parts.append(byline)
    if meta.get("abstract"):
        body = "\n".join(f"    {line}" if line else "" for line in meta["abstract"].strip().splitlines())
        parts.append(f'!!! abstract "요약"\n\n{body}')
    return "\n\n".join(parts) + "\n\n"


def rules_table() -> str:
    rules = tomllib.loads(RULES.read_text(encoding="utf-8"))["rule"]
    out = ["| ID | 규칙 | 막는 곳 |", "|---|---|---|"]
    out += [f"| [{r['id']}](#{r['id'].lower()}) | {r['title']} | {r['enforced_by']} |" for r in rules]
    for r in rules:
        out += [
            "",
            f"## {r['id']} {r['title']} {{#{r['id'].lower()}}}",
            "",
            r["rule"],
            "",
            f"**고치는 법**: {r['fix']}",
            "",
            f"**근거**: 개발 방법론 {r['doc']} · **막는 곳**: {r['enforced_by']}",
        ]
    return "\n".join(out)


def on_page_markdown(markdown: str, page, config, files) -> str:
    if "title" in page.meta and "abstract" in page.meta:
        markdown = cover(page.meta) + markdown
    if RULES_MARK in markdown:
        markdown = markdown.replace(RULES_MARK, rules_table())
    return markdown
