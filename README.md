# blueprint

팀의 모든 서비스(AI, 프론트, 백엔드, 앱)가 같은 구조와 개발 규칙으로 지어지게 하는 레포입니다. 이 구조를 AI가 지키게 하는 Claude Code 플러그인의 이름은 bcode(bluecode)이고, 이 레포가 그 마켓플레이스(`blueprint`)입니다. 설치는 Claude Code 에서 다음 한 줄이고, 자세한 내용은 [bcode 설치와 사용](https://ghingtae.github.io/blueprint-book/harness/install/)에 있습니다.

```text
/plugin install bcode --marketplace ghingtae/tool-rust-blueprint-bcode#stable
```

설치한 뒤 `/plugin` 의 **Marketplaces** 탭에서 `blueprint` 의 자동 업데이트를 켜면 새 버전을 저절로 받습니다.

**전자책 사이트(공개): <https://ghingtae.github.io/blueprint-book/>**

문서 원본은 이 레포의 `Docs/` 에 있고, 문서 묶음(`Docs/`, `mkdocs.yml`, `docs_hooks.py`, `rules/rules.toml`)을 레포 `ghingtae/blueprint-book` 으로 복사해 사이트로 배포한다. 문서는 여기서 고친다. 라이선스는 MIT 다.

| 들어 있는 것 | 위치 |
|---|---|
| 개발 방법론 1~5편(클린 아키텍처, DDD, SDD·WBS, 디자인 시스템, AI 하네스) | `Docs/methodology/` |
| 규칙 목록. 검사기, 훅, 스킬, 문서 사이트가 모두 이 파일을 읽는다 | `rules/rules.toml` |
| 구조 검사기, Claude Code 훅·스킬·에이전트, 재사용 CI 워크플로 | `archcheck/`, `hooks/`, `skills/`, `agents/`, `.github/workflows/arch.yml` |
| 새 서비스 시작 스크립트와 템플릿 | `scripts/new_service.py`, `templates/` |

도구 사용법과 알려진 한계는 사이트의 [도구 안내](https://ghingtae.github.io/blueprint-book/harness/), 문서를 고치는 방법은 [고치는 방법](https://ghingtae.github.io/blueprint-book/contributing/)에 있습니다.

```bash
python3 -m unittest discover -s tests -v   # 검사기 테스트
mkdocs serve                               # 문서 사이트 미리 보기 (pip install -r requirements-docs.txt)
```
