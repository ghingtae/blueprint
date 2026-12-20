# bcode 설치와 사용

bcode 는 blueprint 의 구조를 AI가 지키게 하는 Claude Code 플러그인입니다. 이름은 bluecode 를 줄인 것입니다. 구조 검사기, 훅, 스킬, 에이전트가 한 묶음으로 들어 있습니다. 레포 이름과 마켓플레이스 이름은 `blueprint` 이고, 플러그인 이름은 `bcode` 입니다.

## 전제

- 비공개 레포 `ghingtae/blueprint` 에 읽기 권한이 있어야 합니다.
- 터미널에서 `gh auth login` 으로 GitHub 에 로그인해 둡니다. Claude Code 가 이 git 자격 증명으로 비공개 레포를 내려받습니다.
- 검사기를 돌리려면 Python 3.11 이상이 필요합니다. TypeScript 서비스는 Node.js 도 필요합니다.

## 설치

Claude Code 안에서 마켓플레이스를 추가하고 플러그인을 설치합니다.

```text
/plugin marketplace add ghingtae/blueprint
/plugin install bcode@blueprint
```

터미널에서도 같은 일을 할 수 있습니다.

```bash
claude plugin marketplace add ghingtae/blueprint
claude plugin install bcode@blueprint
```

설치 범위는 `--scope` 로 고릅니다. 기본값은 `user` 이고, `project` 와 `local` 도 쓸 수 있습니다. 설치한 뒤에는 Claude Code 를 다시 시작합니다.

## 서비스 레포에 적용하기

사람이 한 번 설치하는 대신, 서비스 레포가 bcode 를 스스로 켜게 할 수 있습니다. 이렇게 하면 팀원이 따로 설치하지 않아도 됩니다.

1. `scripts/new_service.py` 에 `--with-claude-settings` 를 붙여 실행하면 서비스 레포에 `.claude/settings.json` 이 만들어집니다. 나머지 인자와 순서는 `new-service` 스킬에 있습니다.
2. 이미 있는 레포에는 `templates/settings.json` 을 복사해 `.claude/settings.json` 으로 둡니다. `<조직>` 은 GitHub 조직 이름으로 바꿉니다.
3. 팀원이 이 폴더를 Claude Code 에서 열고 신뢰한다고 승인하면 bcode 가 켜집니다.

이 설정은 마켓플레이스 `blueprint` 를 등록하고, `bcode@blueprint` 를 켜고, 비밀 파일을 읽지 못하게 하는 deny 규칙을 함께 넣습니다. `.claude/settings.json` 은 보호 파일이라 AI가 아니라 사람이 만듭니다.

## 켜지면 일어나는 일

- **세션 시작.** `archcheck.toml` 이 있는 레포에서 세션이 시작되면 팀 공통 구조를 쓴다는 안내와 규칙 원천이 나옵니다.
- **저장 직후 검사.** AI가 파일을 쓰거나 고친 직후, 그리고 셸 명령이 끝난 뒤 구조 검사기가 돌고 위반을 바로 알려 줍니다. 위반은 예외로 두지 않고 고칩니다.
- **보호 파일 차단.** `.env`, 키 파일, 생성 코드처럼 AI가 읽거나 고치면 안 되는 파일을 막습니다.
- **스킬.** 판단이 필요한 절차를 스킬로 안내합니다. 진입점은 `arch` 입니다.

| 스킬 | 쓰는 때 |
|---|---|
| `arch` | 코드를 쓰거나 고치기 전. 규칙의 원천과 작업 순서를 안내합니다 |
| `place-feature` | 새 기능이나 파일이 어느 컨텍스트, 어느 계층에 속하는지 정할 때 |
| `fix-violation` | 검사기가 `위반 [A03]` 같은 메시지를 알렸을 때 |
| `change-contract` | OpenAPI, JSON Schema 같은 서비스 사이의 계약을 바꿀 때 |
| `new-service` | 새 서비스나 새 레포를 팀 공통 구조로 시작할 때 |
| `rebuild-service` | 기존 서비스를 팀 공통 구조로 다시 만들 때 |
| `independent-review` | 머지 전에 다른 회사 모델로 독립 리뷰를 돌릴 때 |

읽기 전용 에이전트 `explorer` 와 `arch-reviewer` 도 함께 들어 있습니다. 로컬 훅은 끌 수 있으므로 최종 관문은 CI 입니다. CI 설정은 [도구 안내](index.md)와 `new-service` 스킬에 있습니다.

## 업데이트

마켓플레이스를 새로 받은 뒤 플러그인을 올립니다.

```text
/plugin marketplace update blueprint
```

```bash
claude plugin marketplace update blueprint
claude plugin update bcode@blueprint
```

업데이트는 Claude Code 를 다시 시작해야 적용됩니다. 서비스 레포의 `.claude/settings.json` 은 `ref` 에 적은 태그의 버전을 씁니다. 새 버전을 쓰려면 이 값을 올립니다.

설치된 목록은 `claude plugin list`, 마켓플레이스 목록은 `claude plugin marketplace list` 로 봅니다.
