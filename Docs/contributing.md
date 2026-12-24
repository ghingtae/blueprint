# 고치는 방법

이 전자책의 원본은 레포 [`ghingtae/tool-rust-blueprint-bcode`](https://github.com/ghingtae/tool-rust-blueprint-bcode)의 `Docs/` 폴더에 있습니다. 문서만 레포 [`ghingtae/blueprint-book`](https://github.com/ghingtae/blueprint-book)으로 복사해 사이트로 만듭니다. 원본의 `main`에 변경이 들어가면 몇 분 뒤 이 사이트에 반영됩니다.

## 바로 고치기

1. 고칠 페이지에서 제목 오른쪽의 연필 버튼을 누릅니다. 원본 레포의 편집 화면이 열립니다. 권한이 없으면 GitHub 가 내 계정으로 복사본(fork)을 만들고 수정 제안(Pull Request)을 보내게 해 줍니다.
2. 고치고 **Commit changes**를 누릅니다.
3. 원본 레포에 쓰기 권한이 있으면 몇 분 뒤 사이트에 반영됩니다. 권한이 없어 수정 제안(Pull Request)을 보냈다면, 관리자가 병합한 뒤에 반영됩니다.

규칙 목록 페이지는 `rules/rules.toml`에서 자동으로 만들어집니다. 규칙을 바꾸려면 그 파일을 고치고, 그 규칙이 막는 위반 사례를 `tests/fixtures/`에 함께 넣습니다.

공개 레포 `blueprint-book`은 직접 고치지 않습니다. 다음 동기화 때 원본으로 덮어씁니다.

## 이해가 안 되는 곳 남기기

[`blueprint-book` 이슈](https://github.com/ghingtae/blueprint-book/issues/new)로 남깁니다. 제목에 페이지와 절 번호를 적으면 됩니다. 예: `1편 8.3절: app 폴더와 shared/ui 차이가 헷갈림`.

모아 둔 이슈는 Claude Code에서 "blueprint 전자책 이슈 정리해 줘"라고 하면 원본에서 한꺼번에 고칩니다.

## 내 컴퓨터에서 미리 보기

원본 레포에서 실행합니다.

```bash
pip install -r requirements-docs.txt
mkdocs serve
```

브라우저에서 <http://127.0.0.1:8000/blueprint-book/>를 엽니다. 파일을 저장하면 바로 다시 그려집니다.

## bcode 새 버전 내보내기

`stable` 브랜치에 올라간 버전은 자동 업데이트를 켠 모든 사람에게 저절로 갑니다. 그래서 다음을 마친 뒤에만 올립니다.

1. PR 에서 버전을 올립니다. `.claude-plugin/plugin.json` 의 `version`, `Cargo.toml` 과 `libraries/rust/Cargo.toml` 과 `package.json` 과 `pyproject.toml` 과 `libraries/kotlin/bcode.gradle` 의 `version`, `templates/arch.yml`, `Docs/harness/install.md`, 1편의 CI 예제에 적힌 태그입니다.
2. 독립 리뷰와 푸시 전 검사(`.githooks/pre-push`)를 통과하면 `main` 에 병합합니다. 책은 이때 바로 새 글로 바뀝니다. 새 버전의 설명이 `stable` 보다 먼저 보이므로 나머지 단계를 이어서 합니다. 푸시 전 검사에는 Python 3.12 가 필요합니다. 없으면 `uv python install 3.12` 로 설치합니다. Swift 와 Gradle 이 없는 컴퓨터에서는 그 라이브러리의 테스트를 건너뜁니다. 라이브러리를 고쳤으면 둘 다 있는 컴퓨터에서 돌립니다.
3. 병합 커밋에 소스 태그를 붙여 올립니다. GitHub 가 여섯 장비용 실행 파일을 만들고, 소스와 맞는지 확인한 뒤 배포 태그 `v<버전>` 과 Release 를 냅니다. 이때까지는 아무에게도 가지 않습니다.

    ```bash
    git fetch origin --tags && \
    git tag -a src-v<버전> <병합 커밋> -m "bcode <버전>: <바뀐 것>" && \
    git push --no-follow-tags origin refs/tags/src-v<버전>:refs/tags/src-v<버전>
    ```

    GitHub 의 장비를 받지 못해 빌드가 취소되면 Actions 의 `release` 실행에서 실패한 작업만 다시 돌립니다.

4. 배포 태그로 새로 설치해 훅과 검사가 도는지 봅니다.

    ```bash
    claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#v<버전>
    ```

5. `stable` 을 배포 태그로 옮깁니다. 이때 모두에게 갑니다.

    ```bash
    git fetch origin --tags && \
    git push --no-follow-tags origin 'v<버전>^{}:refs/heads/stable'
    ```

문제가 있는 버전을 내보냈다면 `stable` 을 옛 커밋으로 되돌리지 않습니다. 고친 코드를 더 높은 버전으로 내보냅니다.
