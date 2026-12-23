# <서비스 이름>

<서비스가 하는 일 한 문장>

이 레포는 팀 공통 아키텍처를 쓴다. 코드를 만들거나 고치는 일은 bcode 의 mode 스킬로 시작한다.

## 컨텍스트

- `<컨텍스트>`: <한 문장>

## 폴더 이름

- 코드 폴더는 소문자로 짓는다(컨텍스트, 계층, `core`, `app`).
- 코드와 직접 관계가 없어 지워도 빌드와 실행에 영향이 없는 폴더(문서, 설계, 임시 스크립트, 이전 작업용 도구)는 대문자로 시작한다(`Docs/`, `Design/`).
- 도구가 이름을 정한 폴더는 도구를 따른다(SwiftPM 의 `Sources/` 와 `Tests/`, GitHub 의 `.github/`, npm 의 `node_modules/`).
- 대소문자만 다른 두 폴더를 만들지 않는다. macOS 와 Windows 는 기본으로 대소문자를 구분하지 않는다. macOS 에서는 `git mv docs Docs` 가 실패한다. 대소문자만 바꿀 때는 `git mv docs Docs.tmp` 와 `git mv Docs.tmp Docs` 로 두 번에 나눈다.

## 명령

- 빌드: `<명령>`
- 테스트: `<명령>`
- 구조 검사: `python3 <blueprint>/archcheck/archcheck.py`

## 더 볼 문서

- <설계 문서 경로>
