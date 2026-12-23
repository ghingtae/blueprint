# 레포 이름과 워크플로

레포 목록과 파일 이름만 보고도 무엇인지, 무엇이 언제 배포되는지 알 수 있게 정한 규칙입니다.

## 레포 이름

**`종류-기술-제품-이름`** 네 자리를 `-` 로 잇습니다. 모두 영문 소문자입니다.

| 자리 | 뜻 | 쓰는 말 |
|---|---|---|
| 종류 | 무엇인가 | `frontend`, `backend`, `ios`, `android`, `macos`, `tool` |
| 기술 | 무엇으로 만들었나 | `react`, `rust`, `python`, `node`, `swift`, `kotlin`, `html` |
| 제품 | 어느 제품의 것인가 | 제품 이름 한 낱말. 여러 제품이 함께 쓰거나 아직 제품이 없으면 `common` |
| 이름 | 무슨 일을 하나 | 하는 일이나 앱 이름. 두 낱말 이상이면 `-` 로 잇는다 |

| 레포 | 읽는 법 |
|---|---|
| `backend-rust-shop-order` | shop 제품의 주문을 맡는 Rust 서버 |
| `frontend-react-shop-admin` | shop 제품의 관리자 화면 |
| `ios-swift-common-memo` | 어느 제품에도 속하지 않는 메모 앱 |
| `tool-python-common-content-generator` | 여러 곳에서 쓰는 콘텐츠 생성 도구 |
| `tool-rust-blueprint-bcode` | blueprint 제품의 도구 bcode. 이 책의 원본이 있는 레포 |
| `frontend-react-blueprint-book` | blueprint 제품의 책을 보여 주는 화면 |

- **제품 자리에는 데이터베이스 이름이 아니라 제품 이름을 씁니다.** 제품의 정보가 쌓이는 곳이 그 데이터베이스라 둘은 대개 같습니다. 데이터베이스를 나누거나 이름을 바꿔도 제품은 그대로라서, 레포 이름을 바꿀 일이 없습니다.
- 마지막 자리에 `service`, `app`, `server` 처럼 종류를 되풀이하는 말을 붙이지 않습니다.
- 네 자리를 모두 채웁니다. `backend-node-common` 처럼 이름이 빠지면 무엇을 하는 레포인지 알 수 없습니다.
- AI 서비스도 다른 서비스가 부르는 서버면 `backend` 입니다.
- 이미 있는 레포의 이름은 주소와 설치 명령이 함께 바뀌므로 그대로 둡니다. 새 레포부터 이 규칙을 씁니다.

## 워크플로

| 파일 | 언제 | 하는 일 |
|---|---|---|
| `ci.yml` | PR 을 열거나 고칠 때 | 린트, 타입 검사, 테스트, 빌드 |
| `arch.yml` | PR, `main` 푸시 | 구조 검사 |
| `cd.yml` | `develop` 에 합치면 저절로 | 개발 환경 배포 |
| `deploy-dev.yml` | 손으로 | 합치기 전의 브랜치를 개발 환경에 올려 본다 |
| `deploy-stg.yml` | 손으로 | 운영 전 검수 환경 배포. `release` 나 `hotfix` 브랜치를 고른다 |
| `deploy-prod.yml` | 손으로 | 운영 배포. 버전 태그를 고른다 |
| `_deploy.yml` | 위의 넷이 부른다 | 실제 배포 순서 |

```text
feature ──PR(ci)──▶ develop ──저절로──▶ dev
                       │
                    release ──손으로──▶ stg
                       │
                    PR(ci) ──▶ main ──태그 v1.4.0 ──손으로──▶ prod
```

- **저절로 배포하는 것은 `cd` 하나입니다.** 개발 환경에만 배포합니다.
- **`deploy-` 로 시작하면 사람이 실행합니다.** `stg` 와 `prod` 는 검수를 마친 사람이 시작해야 하므로 저절로 돌지 않습니다. `stg` 에서 검수를 마쳐야 `main` 에 합치고 운영에 내보냅니다.
- **운영에는 버전 태그만 나갑니다.** `deploy-prod` 는 `main` 에 합친 `v1.4.0` 꼴의 태그가 아니면 실패합니다. 되돌릴 때는 예전 태그를 골라 다시 실행합니다. 이 파일이 들어온 뒤에 만든 태그만 고를 수 있습니다.
- **배포 순서는 `_deploy.yml` 한 곳에 적습니다.** 환경마다 파일을 복사하면 한쪽만 고치는 일이 생깁니다.
- **환경 이름은 어디서나 `dev`, `stg`, `prod` 입니다.** GitHub 환경의 이름도 같습니다.
- 서버 없이 `main` 에 합치면 공개되는 사이트는 `ci.yml`, `cd.yml`, `_deploy.yml` 만 두고, `cd` 를 `main` 푸시로 시작합니다.

GitHub 환경에 승인자를 두는 기능은 공개 레포이거나 GitHub Enterprise 일 때만 쓸 수 있습니다. 그 밖의 비공개 레포에서는 `deploy-prod` 를 사람이 직접 실행하는 것이 승인입니다.

Claude Code 에서 "배포 워크플로 만들어 줘"라고 하면 bcode 의 `workflow` 스킬이 이 규칙대로 만듭니다. 원본은 `templates/workflows/` 에 있습니다.
