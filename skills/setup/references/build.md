# 빌드에서도 막기

플러그인을 쓰지 않는 사람이나 다른 AI 가 고쳐도, 구조를 어기면 빌드가 실패하게 한다. 배포 태그를 의존성으로 받으면 검사기가 함께 온다.

1. **넣을 곳을 찾는다.** 구조 검사를 먼저 돌린다. 위반이 남아 있으면 넣지 않고 그것부터 고치자고 한다. 넣는 순간부터 빌드가 되지 않기 때문이다. 각 빌드는 자기 언어의 소스만 검사하므로 `archcheck.toml` 의 `lang` 마다 하나씩 넣는다. 이미 있으면 버전만 본다.
2. **넣는다.** 언어마다 적을 글은 `../../../Docs/harness/install.md` 의 "빌드에서도 막기"에 있다. 외워서 쓰지 않고 그 글을 옮긴다. 의존성을 하나 내려받는 일이므로, 사용자가 이 설정이나 새 프로젝트를 부탁한 것이 아니면 먼저 묻는다. 이미 있던 파일에서는 필요한 줄만 더하고 나머지는 그대로 둔다. `vite.config.ts`, `package.json`, `build.rs` 는 고칠 때 훅이 사람에게 묻는다.
   - Rust 의 `app` crate 나 Swift 의 target 처럼 넣을 자리가 아직 없으면 만들지 않는다. 첫 코드를 만들 때 넣는다고 알린다.
   - Swift 는 앱의 scheme 이 늘 쓰는 target 에 붙인다. Xcode 는 그 target 이 빌드에 들 때만 검사한다.
   - Kotlin 과 Java 는 최상위 `build.gradle.kts` 나 `build.gradle` 에 한 번만 넣는다. 모듈마다 넣지 않고, 두 언어가 함께 있어도 한 번이다. Maven 을 쓰는 레포면 아직 막는 곳이 없다고 알린다.
   - Next.js 와 Node.js 서버는 `package.json` 의 `build` 앞에 붙인다. Dockerfile 이나 배포 설정이 `next build` 를 바로 부르면 막지 못하므로, 있으면 `npm run build` 로 바꾸자고 한다.
   - Python 은 빌드 단계가 없어 `pytest` 를 시작할 때 막는다. `pytest` 를 쓰지 않는 레포면 막는 곳이 없다고 알린다.
3. **막는지 본다.** 그냥 빌드해서 통과하는 것을 보고, domain 의 새 임시 파일에 그 계층이 쓸 수 없는 import 를 한 줄 넣어 실패하는 것을 본 뒤 임시 파일을 지운다. 둘 다 보기 전에는 됐다고 하지 않는다. Swift 를 `xcodebuild` 로 빌드하면 `-skipPackagePluginValidation` 이 필요하다. Xcode 의 허용 단추는 사람이 누른다.
4. `CLAUDE.md` 의 명령에 "빌드: `<명령>`. 구조를 어기면 실패한다"를 적는다.

버전을 올릴 때는 의존성 도구의 명령으로 올리고 `bcode version` 으로 확인한다. npm 은 `package.json` 의 숫자만 바꾸면 옛 것이 그대로 남는다.
