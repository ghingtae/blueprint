# 고치는 방법

이 사이트는 GitHub 레포 [`ghingtae/blueprint`](https://github.com/ghingtae/blueprint)의 `docs/` 폴더에서 만들어집니다. `main`에 변경이 들어가면 1~2분 뒤 사이트에 반영됩니다.

## 바로 고치기

1. 고칠 페이지에서 제목 오른쪽의 연필 버튼을 누릅니다.
2. GitHub 편집 화면에서 고치고 **Commit changes**를 누릅니다.
3. 잠시 뒤 사이트를 새로 고치면 반영돼 있습니다.

규칙 목록 페이지는 `rules/rules.toml`에서 자동으로 만들어집니다. 규칙을 바꾸려면 그 파일을 고치고, 그 규칙이 막는 위반 사례를 `tests/fixtures/`에 함께 넣습니다.

## 이해가 안 되는 곳 남기기

바로 고치기 어려우면 [이슈](https://github.com/ghingtae/blueprint/issues/new)로 남겨 둡니다. 제목에 페이지와 절 번호를 적으면 됩니다. 예: `1편 8.3절: app 폴더와 shared/ui 차이가 헷갈림`.

모아 둔 이슈는 Claude Code에서 "blueprint 이슈 정리해 줘"라고 하면 한꺼번에 고칩니다.

## 내 컴퓨터에서 미리 보기

```bash
pip install -r requirements-docs.txt
mkdocs serve
```

브라우저에서 <http://127.0.0.1:8000/blueprint/>를 엽니다. 파일을 저장하면 바로 다시 그려집니다.
