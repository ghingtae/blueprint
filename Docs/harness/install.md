# bcode 설치와 사용

bcode 는 blueprint 의 구조를 AI가 지키게 하는 Claude Code 플러그인입니다. 이름은 bluecode 를 줄인 것입니다. 구조 검사기, 훅, 스킬, 에이전트가 한 묶음으로 들어 있습니다. 레포 이름은 `tool-rust-blueprint-bcode`, 마켓플레이스 이름은 `blueprint`, 플러그인 이름은 `bcode` 입니다. 레포의 예전 이름은 `blueprint` 이고, 예전 주소로 설치했다면 아래 "예전 주소로 등록한 컴퓨터"를 봅니다.

## 전제

- 레포 `ghingtae/tool-rust-blueprint-bcode` 는 공개 레포라 따로 권한이나 로그인이 필요 없습니다.
- 따로 설치할 것은 없습니다. 실행 파일이 플러그인에 들어 있습니다. macOS, Linux, Windows 의 x64 와 ARM64 를 지원합니다. TypeScript 서비스만 Node.js 가 필요합니다. TypeScript 7 을 쓰는 서비스는 `npm install -D typescript6@npm:typescript@6` 과 `npm rebuild typescript` 도 차례로 한 번 실행합니다. 7 에는 검사기가 쓰는 파서가 없어서 6 을 함께 설치하고, 둘째 명령으로 `tsc` 를 7 로 되돌립니다. 나중에 `typescript6` 만 갱신했을 때도 둘째 명령을 다시 실행합니다.

## 설치

Claude Code 2.1.275 이상에서는 한 줄로 설치합니다.

```text
/plugin install bcode --marketplace ghingtae/tool-rust-blueprint-bcode#stable
```

그보다 낮은 버전에서는 마켓플레이스를 먼저 추가하고 플러그인을 설치합니다.

```text
/plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable
/plugin install bcode@blueprint
```

터미널에서도 같은 일을 할 수 있습니다.

```bash
claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable
claude plugin install bcode@blueprint
```

설치 범위는 `--scope` 로 고릅니다. 기본값은 `user` 이고, `project` 와 `local` 도 쓸 수 있습니다. 설치한 뒤에는 Claude Code 를 다시 시작합니다.

`stable` 은 리뷰와 검사를 통과한 버전만 올라가는 브랜치입니다. **설치한 뒤 자동 업데이트를 한 번 켭니다.** `/plugin` 을 입력하고 **Marketplaces** 탭에서 `blueprint` 를 골라 자동 업데이트를 켜면, 그 뒤로는 새 버전을 저절로 받습니다.

그 화면에 자동 업데이트 항목이 없으면 Claude Code 자체의 자동 업데이트가 꺼진 컴퓨터입니다. 플러그인만 저절로 받게 하려면 셸 설정에 환경 변수를 더합니다. macOS 의 zsh 라면 다음을 한 번 실행하고, **새 터미널 창에서** Claude Code 를 다시 켭니다. 이미 열려 있던 창에는 적용되지 않습니다. 그다음 같은 화면에서 `blueprint` 의 자동 업데이트를 켭니다. 환경 변수만으로는 켜지지 않습니다.

```bash
echo 'export FORCE_AUTOUPDATE_PLUGINS=1' >> ~/.zshrc
```

## 처음 쓴다면

Claude Code 에서 `/bcode:help` 를 입력합니다. 쓸 수 있는 명령과 말하는 예가 한 화면에 나옵니다.

스킬 이름을 외울 필요는 없습니다. "쿠폰 적용 기능을 만들어 줘"처럼 평소 말로 하면 맞는 스킬이 쓰입니다.

## 서비스 레포에 적용하기

서비스 레포에 설정을 두면 그 레포에서 일하는 모든 사람이 같은 bcode 를 씁니다. 각자의 플러그인은 `stable` 을 따라 새 버전으로 올라가고, CI 의 검사는 `arch.yml` 에 적은 버전으로 고정됩니다. 구조 검사는 레포 최상위의 `archcheck.toml` 을 보고 합니다. 이 파일이 없으면 저장 직후와 셸 명령 뒤의 구조 검사 훅은 아무것도 검사하지 않고 끝납니다. 생성 코드 보호(A09)도 생성 코드 위치를 이 파일에서 읽으므로 동작하지 않습니다. `.env` 같은 비밀 파일과 Claude Code 설정 보호(A10)만 이 파일과 상관없이 늘 동작합니다.

**새 레포.** `<blueprint>/bin/bcode new-service` 에 `--with-claude-settings` 를 붙여 실행합니다. `archcheck.toml`, `CLAUDE.md`, CI 워크플로, `.claude/settings.json` 이 함께 만들어집니다. 이어서 `setup` 스킬이 커밋·푸시 전 검사를 붙입니다. 인자와 순서는 `new` 스킬에 있습니다.

**이미 있는 레포.**

1. `templates/archcheck.toml` 을 레포 최상위에 복사하고, 소스 루트(`[[root]]`)와 컨텍스트 목록(`contexts`)을 그 레포에 맞게 적습니다. 기존 코드를 구조에 맞게 옮기는 일은 `rebuild` 스킬이 안내합니다.
2. `templates/settings.json` 을 `.claude/settings.json` 으로 복사하고 `<조직>` 을 `ghingtae` 로 바꿉니다.
3. `templates/arch.yml` 을 `.github/workflows/arch.yml` 로 복사하고 `<조직>` 을 `ghingtae` 로 바꿉니다. 이것만으로는 검사가 돌기만 하고 머지를 막지는 않습니다. GitHub 레포 설정의 브랜치 보호 규칙(또는 ruleset)에서 `main`(과 `develop`)에 이 워크플로의 검사를 필수 상태 검사로 지정해야, 검사에 실패한 PR 을 머지할 수 없습니다.
4. 레포 최상위에서 `<blueprint>/bin/bcode check` 를 돌려 설정이 읽히는지 확인합니다.
5. Claude 에게 "커밋 전에 검사하게 해 줘"라고 말합니다. `setup` 스킬이 그 레포의 명령을 찾아 pre-commit 과 pre-push 를 만들고, 돌려서 통과하는지 확인합니다. 이미 bcode 를 쓰던 레포도 이 단계만 하면 됩니다.

**빌드에서도 막기.** AI 나 플러그인을 쓰지 않는 사람이 고쳐도, 구조를 어기면 빌드가 실패하게 합니다. 배포 태그를 의존성으로 받으면 검사기가 함께 옵니다. 아래 표의 언어를 모두 지원하고, Claude 에게 "빌드에서도 막아 줘"라고 하면 `setup` 스킬이 넣습니다.

| 언어 | 넣는 곳 | 막히는 때 |
|---|---|---|
| React(Vite) | `vite.config.ts` | `vite build` |
| Next.js, Node.js 서버 | `package.json` 의 `build` | `npm run build` |
| Rust | `app` 의 `Cargo.toml`, `build.rs` | `app` 을 빌드할 때 |
| Swift | `Package.swift` | Xcode 와 `swift build` |
| Kotlin, Java (Gradle) | `build.gradle.kts` | 코드를 컴파일할 때 |
| Python | `pyproject.toml` | `pytest` 를 시작할 때 |

각 빌드는 자기 언어의 소스만 검사합니다. 언어가 여럿인 레포에서는 언어마다 넣습니다. 그래서 서버를 빌드하는 곳에 웹의 폴더나 Node.js 가 없어도 됩니다. `archcheck.toml` 이 틀렸으면 어느 언어의 빌드든 실패합니다.

이미 있는 레포라면 구조를 다 맞춘 뒤에 넣습니다. 위반이 하나라도 남아 있으면 그때부터 빌드되지 않습니다.

Vite 는 패키지를 설치하고 `vite.config.ts` 의 `plugins` 맨 앞에 넣습니다.

```bash
npm install -D github:ghingtae/tool-rust-blueprint-bcode#v0.4.0
```

```ts title="vite.config.ts"
import { bcode } from "bcode/vite";

export default defineConfig({ plugins: [bcode(), react()] });
```

`vite build` 에서만 검사합니다. 개발 서버(`vite dev`)와 테스트는 검사하지 않습니다.

Next.js 와 Node.js 서버는 같은 패키지를 설치하고, `package.json` 의 `build` 맨 앞에서 검사합니다. `&&` 뒤에는 쓰던 빌드 명령(`next build`, `tsc`, `nest build`)을 그대로 둡니다.

```json title="package.json"
{
  "scripts": {
    "build": "bcode check --lang typescript && next build"
  }
}
```

`npm run build` 에서만 검사합니다. `npx next build` 처럼 빌드 도구를 바로 부르면 막지 못합니다. Dockerfile 과 배포 설정에서도 `npm run build` 를 부르게 합니다.

Rust 는 실행 파일을 만드는 `app` crate 에 넣습니다. 다른 crate 만 따로 빌드하면(`cargo build -p ordering-domain`) 검사하지 않습니다. 검사하는 폴더 안에 빌드 폴더(`target`)가 있으면 바뀐 것이 없어도 빌드할 때마다 `app` 을 다시 컴파일합니다. `archcheck.toml` 의 `path` 를 `path = "crates"` 처럼 한 줄로 적지 않은 경우에도 그럴 수 있습니다. `cargo vendor` 로 받은 의존성에는 검사기가 들어 있지 않아 빌드가 실패합니다.

```toml title="Cargo.toml"
[build-dependencies]
bcode-build = { git = "https://github.com/ghingtae/tool-rust-blueprint-bcode", tag = "v0.4.0" }
```

```rust title="build.rs"
fn main() {
    bcode_build::check();
}
```

Swift 는 `Package.swift` 에 의존을 적고, 앱이 늘 쓰는 target 하나에 플러그인을 붙입니다. 하나에만 붙여도 레포의 Swift 소스를 모두 검사합니다. Xcode 는 플러그인을 붙인 target 이 빌드에 들 때만 검사하므로, 그 target 을 쓰지 않는 scheme 을 빌드하면 막지 못합니다. `swift build` 는 어느 target 을 빌드해도 검사합니다.

```swift title="Package.swift"
dependencies: [
    .package(url: "https://github.com/ghingtae/tool-rust-blueprint-bcode", exact: "0.4.0"),
],
targets: [
    .target(
        name: "OrderingDomain",
        path: "Sources/ordering/domain",
        plugins: [.plugin(name: "Bcode", package: "tool-rust-blueprint-bcode")]
    ),
]
```

Xcode 는 처음 빌드할 때 이 플러그인을 믿을지 묻습니다. 사람이 확인하고 허용합니다. 터미널에서 `xcodebuild` 로 빌드하면 묻지 않고 실패하므로 `-skipPackagePluginValidation` 을 붙입니다. 이 옵션은 그 빌드가 쓰는 플러그인을 모두 확인 없이 허용합니다.

Kotlin 과 Java 는 최상위 `build.gradle.kts` 에 적습니다. 모든 모듈에 적용되고, 두 언어를 함께 검사합니다.

```kotlin title="build.gradle.kts"
buildscript {
    repositories {
        ivy("https://raw.githubusercontent.com/ghingtae/tool-rust-blueprint-bcode") {
            patternLayout { artifact("v[revision]/libraries/gradle/[artifact].[ext]") }
            metadataSources { artifact() }
            content { includeGroup("io.github.ghingtae") }
        }
    }
}

plugins {
    // 쓰던 플러그인을 그대로 둡니다.
}

val bcode = buildscript.dependencies.create("io.github.ghingtae:bcode:0.4.0@gradle")
apply(from = buildscript.configurations.detachedConfiguration(bcode).singleFile)
```

Spring Initializr 가 기본으로 만드는 `build.gradle` 이면 이렇게 적습니다.

```groovy title="build.gradle"
buildscript {
    repositories {
        ivy {
            url = 'https://raw.githubusercontent.com/ghingtae/tool-rust-blueprint-bcode'
            patternLayout { artifact 'v[revision]/libraries/gradle/[artifact].[ext]' }
            metadataSources { artifact() }
            content { includeGroup 'io.github.ghingtae' }
        }
    }
}

plugins {
    // 쓰던 플러그인을 그대로 둡니다.
}

def bcode = buildscript.dependencies.create('io.github.ghingtae:bcode:0.4.0@gradle')
apply from: buildscript.configurations.detachedConfiguration(bcode).singleFile
```

`buildscript` 는 `plugins` 보다 위에 적습니다. 이미 있으면 그 안에 `ivy` 부분만 더합니다. 처음 빌드할 때 GitHub 에서 스크립트와 실행 파일을 하나씩 받고, 그 뒤에는 인터넷이 없어도 빌드됩니다. 검사만 하려면 `./gradlew bcodeCheck` 를 실행합니다. Gradle 9.9.4 로 확인했고, 다른 버전은 아직 확인하지 않았습니다. Maven 빌드는 아직 막지 못합니다.

Python 은 빌드 단계가 없으므로 테스트가 막습니다. 설치만 하면 `pytest` 가 시작할 때 저절로 검사합니다.

```bash
uv add --dev "bcode @ git+https://github.com/ghingtae/tool-rust-blueprint-bcode@v0.4.0"
```

테스트를 돌리지 않고 서버를 켜거나 배포하면 막지 못합니다. Docker 이미지를 만들 때도 막으려면, 개발용 의존성을 설치하는 빌드 단계에서 `archcheck.toml` 과 소스를 복사한 뒤 `RUN uv run bcode check --lang python` 을 실행합니다.

`vite.config.ts`, `package.json`, `build.rs` 에서 검사를 빼는 것은 AI가 혼자 하지 못하고 사람에게 묻습니다. `Cargo.toml`, `Package.swift`, Gradle 설정, `pyproject.toml` 은 의존을 더할 때마다 고치는 파일이라 묻지 않습니다. 그래서 거기서 bcode 를 지우거나 `Cargo.toml` 에 `build = false` 를 적으면 검사가 빠집니다. PR 에서 이 파일들이 바뀌면 그 줄을 봅니다. 사람이 직접 빼는 것은 막지 않습니다.

**blueprint 를 포크해 쓰는 경우.** 포크에도 `stable` 브랜치를 만들고 다음을 모두 포크로 맞춥니다. 하나라도 원본을 가리키면 CI 와 각자의 Claude Code 가 서로 다른 검사기를 씁니다.

- `.claude-plugin/plugin.json` 의 `repository`(새 버전 알림이 보는 곳)
- `.claude/settings.json` 의 `repo`
- `.github/workflows/arch.yml` 의 `uses:` 줄(계정과 `@태그`), `harness_repo`, `harness_ref`
- 아래 팀원 등록 명령의 `ghingtae/tool-rust-blueprint-bcode#stable`
- 새 레포라면 `bcode new-service` 의 `--org` 와 `--harness-ref`
- 빌드에서 막는 라이브러리를 쓰면 위 예시의 주소와, `libraries/gradle/bcode.gradle` 에 적힌 주소

**팀원마다 한 번.** 레포에 설정을 커밋해도 팀원 컴퓨터에 플러그인이 저절로 내려받아지지는 않습니다(Claude Code 2.1.349 이후 동작). 처음 쓰는 컴퓨터에는 `blueprint` 마켓플레이스도 등록되어 있지 않습니다. 각 팀원은 레포를 받은 뒤 레포 폴더에서 한 번 실행합니다. 마켓플레이스는 레포의 `.claude/settings.json` 에 적힌 `ref` 와 같은 `stable` 로 등록합니다.

```bash
claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable
claude plugin install bcode@blueprint --scope project
```

이 설정은 마켓플레이스 `blueprint` 를 등록하고, `bcode@blueprint` 를 켜고, 비밀 파일을 읽지 못하게 하는 deny 규칙을 함께 넣습니다. `.claude/settings.json` 은 보호 파일이라 AI가 아니라 사람이 만듭니다.

**예전 이름으로 켜 둔 레포.** v0.1.0 시절 설정은 `blueprint@blueprint` 를 켜고 `ref` 가 `v0.1.0` 입니다. 그 태그의 마켓플레이스에는 새 이름이 없고, 이미 등록된 마켓플레이스는 설정 파일의 `ref` 를 바꿔도 등록할 때의 태그를 계속 씁니다. 그래서 등록 자체를 `stable` 로 바꿉니다.

1. 레포의 `.claude/settings.json` 에서 `ref` 를 `stable` 로, `enabledPlugins` 의 `blueprint@blueprint` 를 `bcode@blueprint` 로 바꿉니다.
2. 각자 컴퓨터에서 등록된 태그를 확인합니다. `claude plugin marketplace list --json` 에서 `blueprint` 의 `ref` 를 봅니다.
3. `ref` 가 `stable` 이 아니면 사용자 범위의 등록만 지우고 `stable` 로 다시 등록합니다. `--scope user` 를 빼면 레포의 `.claude/settings.json` 에 적힌 선언까지 지워지므로 반드시 붙입니다.

    ```bash
    claude plugin marketplace remove blueprint --scope user
    claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable
    ```

    레포 설정(프로젝트 범위)에만 등록되어 있던 컴퓨터에서는 첫 줄이 등록이 없다는 오류로 끝납니다. 그 오류는 무시하고 둘째 줄을 실행합니다. 두 명령은 따로 실행하고, `&&` 로 잇지 않습니다.

4. 태그와 상관없이 이 레포에서 플러그인을 설치합니다. 프로젝트 범위 설치는 레포를 받은 폴더마다 따로 해야 합니다.

    ```bash
    claude plugin install bcode@blueprint --scope project
    ```

5. `/plugin` 의 **Marketplaces** 탭에서 `blueprint` 의 자동 업데이트를 켭니다.

마켓플레이스에는 `renames` 로 `blueprint` 를 `bcode` 로 잇는 설정도 들어 있어, v0.2.0 이후 태그를 쓰는 동안 예전 이름이 남아 있으면 새 이름으로 옮겨집니다.

## 켜지면 일어나는 일

- **세션 시작.** `archcheck.toml` 이 있는 레포에서 세션이 시작되면 팀 공통 구조를 쓴다는 안내와 규칙 원천이 나옵니다.
- **말할 때마다 `mode` 확인.** 같은 레포에서 메시지를 보낼 때마다, 코드를 고치는 일이면 `mode` 스킬로 시작하라고 AI 에게 한 줄로 알립니다. 대화가 길어져도 순서를 건너뛰지 않게 하려는 것입니다.
- **저장 직후 검사.** AI가 파일을 쓰거나 고친 직후, 그리고 셸 명령이 끝난 뒤 구조 검사기가 돌고 위반을 바로 알려 줍니다. 위반은 예외로 두지 않고 고칩니다.
- **보호 파일 차단.** `.env`, 키 파일, 생성 코드처럼 AI가 읽거나 고치면 안 되는 파일을 막습니다.
- **설정 변경은 사람에게 묻기.** `archcheck.toml` 이 있는 레포에서 AI가 `archcheck.toml`, `package.json`, `vite.config.*`, `build.rs`, `.github/workflows/`, `.githooks/`, `CODEOWNERS` 를 고치려 하면 확인 창이 뜹니다. 규칙을 느슨하게 하는 변경인지 보고 승인합니다.
- **커밋·푸시 전 검사.** `setup` 스킬로 켠 레포에서는 커밋할 때 구조 검사, 린트, 테스트를, 푸시할 때 빌드까지 이 컴퓨터에서 먼저 합니다. GitHub 를 기다리지 않고 틀린 것을 알 수 있습니다. 레포를 새로 받은 컴퓨터에서는 한 번 켜야 하고, 꺼져 있으면 세션을 시작할 때 알려 줍니다. `git commit --no-verify` 로 건너뛸 수 있지만, 건너뛴 결과는 건너뛴 사람이 책임집니다.
- **문서 비교.** `docs` 스킬로 문서를 만든 레포에서는 `Docs/structure.md` 와 `Docs/api/` 가 코드에서 다시 만든 것과 다르면 커밋과 PR 검사가 막힙니다. 업무 규칙을 적은 `Docs/domains/` 는 파일이 있는지만 저절로 보고, 내용은 리뷰가 봅니다.
- **병합 전 확인.** `archcheck.toml` 이 있는 레포에서 AI는 그 코드를 실행해서 확인한 기록과 통과한 독립 리뷰 기록이 모두 있을 때만 PR 을 합칩니다. 코드가 바뀌면 옛 기록은 쓰이지 않습니다. 이 확인을 거치지 않고 바로 합치려 하면 확인 창이 뜹니다.
- **스킬.** 판단이 필요한 절차를 스킬로 안내합니다. 진입점은 `mode` 이고, 나머지는 때가 되면 `mode` 가 부릅니다.

| 스킬 | 쓰는 때 |
|---|---|
| `help` | 쓰는 법을 모를 때. 명령 목록과 말하는 예를 한 화면으로 보여 줍니다 |
| `mode` | 코드를 만들고 고치는 모든 일. 기능, 버그, 정리, API 변경을 시작부터 PR 까지 이끕니다. 코드를 둘 자리와 구조 위반도 여기서 다룹니다 |
| `check` | 고치기 전에 다른 곳이 깨지는지 알고 싶을 때 |
| `test` | 테스트만 따로 만들 때. 되풀이되는 실수를 막을 때도 씁니다 |
| `docs` | 구조, API, 업무 규칙 문서를 만들거나 코드와 맞는지 볼 때. 기능을 만들 때는 `mode` 가 스스로 맞춥니다 |
| `status` | 하던 일, 열린 PR, 정할 것을 한눈에 보고 싶을 때 |
| `new` | 새 서비스나 새 레포를 팀 공통 구조로 시작할 때 |
| `rebuild` | 기존 서비스를 팀 공통 구조로 다시 만들 때 |
| `review` | 머지 전에 작성자가 아닌 모델에게 독립 리뷰를 맡길 때. 리뷰어도 직접 빌드하고 실행합니다. Codex 가 먼저이고, 한도 등으로 돌지 못하면 Claude Fable 이 대신합니다 |
| `setup` | 커밋·푸시 전 검사, CI, dev·stg·prod 배포 워크플로를 만들 때. `new` 와 `rebuild` 가 끝에 스스로 부릅니다. 커밋이 막혔을 때도 씁니다. 이름과 순서는 [레포 이름과 워크플로](conventions.md)에 있습니다 |
| `deploy` | 합쳐 둔 코드를 배포할 때. `develop` → `release` → `main` → 버전 태그 순서를 지킵니다 |

읽기 전용 에이전트 `explorer` 와 `arch-reviewer`, Codex 를 대신하는 리뷰어 `reviewer` 도 함께 들어 있습니다. 로컬 훅은 끌 수 있으므로 최종 관문은 CI 입니다. CI 설정은 [도구 안내](index.md)와 `new` 스킬에 있습니다.

## 업데이트

**저절로.** 마켓플레이스를 `stable` 로 등록하고 자동 업데이트를 켰다면 할 일이 없습니다. 대화형 세션에서 첫 메시지를 보내면 최대 10분을 무작위로 기다린 뒤 새 버전을 받기 시작하고, 다음에 Claude Code 를 켤 때 적용합니다. 바로 적용하려면 `/reload-plugins` 를 입력합니다. 환경 변수 `DISABLE_UPDATES`, `DISABLE_AUTOUPDATER`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` 가운데 하나를 켰다면 자동으로 받지 않습니다(`FORCE_AUTOUPDATE_PLUGINS=1` 을 함께 켜면 받습니다).

**직접.** 지금 바로 받으려면 터미널에서 실행하고 Claude Code 를 다시 시작합니다. 레포 폴더에 `--scope project` 로 설치했다면 그 폴더에서 둘째 줄에 `--scope project` 를 붙입니다.

```bash
claude plugin marketplace update blueprint
claude plugin update bcode@blueprint
```

첫 줄을 빼면 새 버전이 있어도 "이미 최신"이라고 나옵니다. 둘째 줄은 컴퓨터에 받아 둔 목록만 보기 때문입니다.

**v0.2.2 까지 설치한 컴퓨터는 한 번만 바꿉니다.** 예전 안내는 `#v0.2.2` 처럼 태그로 등록하거나 `#` 없이 등록했습니다. 태그는 새 버전으로 넘어가지 않고, `#` 이 없으면 배포 전의 `main` 을 받습니다.

1. 등록을 확인합니다. `claude plugin marketplace list --json` 에서 `blueprint` 의 `ref` 를 봅니다. `stable` 이면 3번과 4번을 건너뜁니다. 아니면 `claude plugin list` 에서 bcode 의 `Scope` 를 적어 둡니다.
2. 서비스 레포의 `.claude/settings.json` 에 `blueprint` 가 있으면 `ref` 를 `stable` 로 바꾸고 `source` 옆에 `"autoUpdate": true` 를 더합니다. 레포마다 한 번이고, 사람이 고쳐 커밋합니다.
3. 각자 컴퓨터에서 등록을 바꿉니다. 한 줄씩 실행합니다. 첫 줄은 이 마켓플레이스에서 설치한 bcode 를 범위와 상관없이 저장 데이터까지 지울 수 있습니다. bcode 가 저장하는 것은 새 버전 확인 기록뿐이라 잃을 것은 없습니다.

    ```bash
    claude plugin marketplace remove blueprint --scope user
    claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable
    ```

4. 1번에서 적어 둔 범위로 다시 설치합니다. 프로젝트와 로컬 범위는 그 레포 폴더에서, 받은 폴더마다 실행합니다.

    ```bash
    claude plugin install bcode@blueprint                   # 사용자 범위
    claude plugin install bcode@blueprint --scope project   # 프로젝트 범위
    claude plugin install bcode@blueprint --scope local     # 로컬 범위
    ```

5. `/plugin` 의 **Marketplaces** 탭에서 `blueprint` 의 자동 업데이트를 켭니다.

**예전 주소로 등록한 컴퓨터.** v0.2.6 까지는 레포 이름이 `blueprint` 였습니다. 예전 주소로 등록했어도 GitHub 이 새 주소로 이어 주므로 업데이트는 계속 됩니다. 새 주소로 옮기려면 바로 위의 3번과 4번을 합니다. 지우지 않고 새 주소를 더하면 등록된 주소와 다르다는 오류로 끝납니다.

서비스 레포에서는 두 파일을 고칩니다.

- `.github/workflows/arch.yml` 의 `uses:` 와 `harness_repo`, 두 곳의 버전. GitHub Actions 는 이름이 바뀐 레포를 이어 준다고 보장하지 않으므로 먼저 고칩니다.
- `.claude/settings.json` 의 `repo`. 보호 파일이라 사람이 고칩니다.

**새 버전 알림.** 새 버전이 있는데 옛 버전을 쓰고 있으면 세션을 시작할 때 한 줄로 알려 줍니다. 하루에 한 번 뒤에서 GitHub 의 공개 파일을 확인하고 다음 세션에서 알리므로, 세션 시작이 늦어지지 않습니다. 보내는 정보는 없습니다. 환경 변수 `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` 을 켜면 확인하지 않습니다.

**CI 의 검사는 저절로 올라가지 않습니다.** 어제 통과한 코드가 오늘 갑자기 막히지 않게 하기 위해서입니다. 새 버전으로 올릴 때는 `.github/workflows/arch.yml` 의 `uses:` 줄의 태그와 `harness_ref` 를 함께 바꾸는 PR 을 만들고, 검사가 통과하는지 본 뒤 병합합니다. 그 전까지는 로컬과 CI 의 검사기 버전이 다를 수 있습니다.

설치된 목록은 `claude plugin list`, 마켓플레이스 목록은 `claude plugin marketplace list` 로 봅니다.
