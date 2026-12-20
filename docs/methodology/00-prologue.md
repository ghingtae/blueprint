---
title: "들어가며: 컴퓨터는 원래 사람이었다"
subtitle: "개발 용어에 남은 옛이야기에서, 모든 서비스가 같은 설계도를 쓰는 이유와 그것을 지키게 하는 도구 bcode까지"
author: "김경태"
affiliation: "개발팀"
date: "2026-12-21"
keywords: ["컴퓨터의 역사", "개발 용어 어원", "버그", "천공 카드", "아키텍처 통일", "AI 코딩", "bcode", "pstack"]
abstract: |
  1편을 읽기 전에 조금 멀리서 출발한다. 컴퓨터는 원래 계산하는 사람의 직업 이름이었고, 코드를 "짠다"는 말과 "버그"라는 말에는 각각 옛이야기가 있다. 그 이야기를 따라오면 지금 우리가 서 있는 자리가 보인다.
  도구가 바뀔 때마다 일하는 방식이 바뀌었다. AI는 여러 언어를 배우는 부담을 거의 없앴고, 이제 한 사람이 백엔드, 웹, 앱, AI를 모두 만들 수 있다. 그런데 서로 만든 것을 합치는 일은 여전히 어렵다. 언어가 아니라 구조가 다르기 때문이다.
  이 책은 모든 서비스가 같은 설계도(blueprint)로 지어지게 하고, 그 설계도를 사람이 매번 확인하는 대신 AI가 검사하게 한다. 그 검사 도구가 bcode다.
---

## 1. 컴퓨터는 원래 사람이었다

"컴퓨터"는 원래 기계가 아니라 사람을 부르는 말이었다. 영어 문헌에서 계산하는 사람을 computer라고 부른 기록은 17세기 초까지 거슬러 올라간다. 흔히 1613년 Richard Brathwait의 책에 나온 "the truest computer"를 첫 용례로 든다 [1][2]. 계산하는 기계를 가리킨 용례는 19세기 중엽부터 보이고, 지금처럼 프로그램을 넣어 돌리는 전자 기계를 뜻하게 된 것은 2차 대전 뒤다 [3].

![그림 1. 계산원들. 20세기 중반까지 계산은 사람이 손과 기계식 계산기로 하는 직업이었다.](Figures/p0_1_human_computers.jpg)

사람 컴퓨터는 실제로 큰 조직을 이루었다. 하버드 천문대는 1881년부터 여성들을 computer로 고용해 별을 찍은 유리 건판을 분석하게 했다. 임금은 남성 조교보다 훨씬 낮았다. 1900년 무렵 여성 계산원의 시급은 25센트였고 남성 조교는 그 다섯 배쯤 받았다는 기록이 있다. 그래도 이 자리에서 Henrietta Swan Leavitt과 Annie Jump Cannon 같은 천문학자가 나왔다 [4][5]. 미국 항공자문위원회(NACA, NASA의 전신)의 랭글리 연구소는 1935년 다섯 명으로 계산원 팀을 만들었다. 1946년까지 약 400명을 훈련해 배치했다. NASA는 이 직업을 "손으로 수식과 계산을 하는 사람"이라고 설명한다 [6].

이 직업이 사라진 이유는 단순하다. 기계가 같은 계산을 더 빠르고 더 정확하게 했기 때문이다. 기계는 계산원의 일을 넘겨받으면서 그 직업의 이름까지 가져갔다. 우리가 매일 쓰는 "컴퓨터"라는 말은 그 사람들의 직함이다.

계산원이 하던 일은 기계를 다루는 일로 이어졌다. 2차 대전 중 펜실베이니아 대학 무어 스쿨에서는 여성 계산원들이 포탄 궤적을 손으로 계산해 표로 만들었다. 1945년, 그중 여섯 명이 최초의 범용 전자 컴퓨터 ENIAC의 첫 프로그래머로 뽑혔다. Kathleen McNulty, Jean Jennings, Betty Snyder, Marlyn Wescoff, Frances Bilas, Ruth Lichterman이다. 1946년 2월 공개 시연에서는 그중 Jean Jennings와 Betty Snyder가 짠 탄도 계산 프로그램이 돌아갔다. 그런데 언론과 군은 이들의 공로를 제대로 소개하지 않았다. 뒤에 나온 육군 모집 광고에서는 같은 사진 속 여성들이 잘려 나가기도 했다 [7][8][25]. 첫 프로그래머는 원래 계산원이었다.

## 2. 코드를 "짠다"

우리는 코드를 "짠다"고 말한다. 국립국어원 우리말샘은 '짜다'를 이렇게 풀이한다 [9].

- 실이나 끈 따위를 씨와 날로 결어서 천 따위를 만들다.
- 계획이나 일정 따위를 세우다.
- 부분을 맞추어 전체를 꾸며 만들다.

"코드를 짠다"가 어느 뜻에서 왔는지 밝힌 기록은 찾지 못했다. 그런데 천을 짜는 뜻과 코드가 실제로 만난 역사가 있다.

![그림 2. 자카드 직기. 구멍 뚫린 카드가 이어진 순서대로 무늬가 짜여 나온다.](Figures/p0_2_jacquard_loom.jpg)

1804년 무렵 프랑스의 Joseph-Marie Jacquard는 구멍 뚫린 카드로 무늬를 제어하는 직기를 완성했다. 카드의 구멍 위치에 따라 어느 실을 들어 올릴지 정해지고, 카드를 바꾸면 같은 직기가 다른 무늬를 짠다 [10][11]. 무늬를 기계 밖의 카드에 적어 두고 기계가 그 카드를 읽어 실행한다. 지금의 프로그램과 같은 생각이다.

영국의 Charles Babbage는 이 카드를 계산 기계에 쓰려고 했다. 1830년대에 설계한 해석기관(Analytical Engine)은 끝내 완성되지 못했지만, 카드로 계산 순서를 넣도록 설계되었다. 1843년 Ada Lovelace는 이 기계를 설명하는 글에 이렇게 적었다 [12].

> We may say most aptly, that the Analytical Engine *weaves algebraical patterns* just as the Jacquard-loom weaves flowers and leaves.
>
> 자카드 직기가 꽃과 잎을 짜듯이, 해석기관은 대수의 무늬를 짠다고 말하는 것이 가장 알맞다.

180년 전에 이미 계산 순서를 "짠다"고 쓴 셈이다.

영어 code의 뿌리는 라틴어 codex다. 원래 나무 줄기를 뜻했고, 나무판을 엮은 책을 거쳐 법전을 뜻하게 되었다 [13]. 19세기에는 모스 부호처럼 신호를 정해 둔 체계를 code라고 불렀다. 1945년 폰 노이만의 EDVAC 보고서는 기계가 읽는 명령의 형식을 code라고 불렀다 [14]. 그 무렵에는 문제를 풀 계획을 세우는 일을 programming, 그 계획을 기계 명령으로 옮기는 일을 coding이라고 나누어 부르기도 했다. program이라는 말은 그리스어 prographein(앞에 써서 알림)에서 온 공고문, 공연 순서표라는 뜻이었다. 기계가 할 동작의 순서를 program이라고 부른 용례는 1930년대 말 계산 기계의 제어 장치 설계에서부터 보이고, 1945년 무렵 ENIAC에서도 이 뜻으로 썼다 [15].

## 3. 버그는 나방보다 먼저 있었다

"버그"의 유래로 가장 유명한 이야기는 이렇다. 1947년 9월 9일, 하버드 대학의 Mark II 계산기가 멈췄다. 살펴보니 Panel F의 70번 계전기에 나방 한 마리가 끼어 있었다. 운영팀은 나방을 작업 일지에 테이프로 붙이고 옆에 이렇게 적었다 [16][17].

> First actual case of bug being found.
>
> 실제로 벌레(bug)를 찾아낸 첫 사례.

![그림 3. 작업 일지에 붙은 나방. 이 일지는 지금 미국 스미스소니언 국립미국역사박물관에 있다.](Figures/p0_3_moth_logbook.jpg)

이 일지는 지금 스미스소니언 국립미국역사박물관이 소장하고 있다 [16]. 그런데 일지의 문장을 다시 읽어 보면 반전이 있다. "실제로" 벌레를 찾아낸 "첫" 사례라고 적었다. 기계의 결함을 bug라고 부르는 말이 이미 있었기 때문에 이 메모가 농담이 된다.

실제로 Thomas Edison은 1870년대에 이미 이 말을 썼다. 1878년 편지에서 그는 발명 과정을 이렇게 설명했다. 처음에는 직관이 번뜩이고, 그다음 어려움이 생기며, 작은 결함과 문제들이 드러나는데 이것을 사람들이 'Bugs'라고 부른다는 것이다. 그런 결함을 잡는 데 몇 달의 관찰과 노력이 든다고 적었다 [18][19]. 엔지니어들 사이에 이미 퍼져 있던 은어를 에디슨이 널리 알린 것으로 보인다.

이 이야기에는 흔히 섞이는 오해가 두 가지 더 있다. 하나는 그레이스 호퍼가 나방을 직접 찾았다는 것이다. 호퍼는 그 팀에 있었고 나중에 여러 강연에서 이 이야기를 하며 유명하게 만들었지만, 일지를 쓴 사람은 호퍼가 아닐 가능성이 크다 [17][20]. 다른 하나는 "디버깅"이 이 사건에서 나왔다는 것이다. 1945년 항공기 엔진 시험을 다룬 영국 왕립항공학회지에 이미 "debugging"이 나온다 [20].

정리하면 나방은 버그라는 말을 만들지 않았다. 이미 있던 말을 문자 그대로 보여 주었을 뿐이다. 그래도 이 나방 덕분에 "버그"는 개발자라면 누구나 아는 말이 되었다.

## 4. 카드 한 장이 코드 한 줄이던 시절

자카드의 카드는 20세기에 다시 돌아왔다. 1890년 미국 인구조사는 Herman Hollerith의 천공 카드로 집계했고, 1928년 IBM은 80열짜리 카드를 내놓았다. IBM은 이 카드를 두고 "카드 한 장이 코드 한 줄, 약 80바이트"라고 설명한다 [21]. 프로그래머는 카드 천공기로 한 줄씩 구멍을 뚫어 카드 뭉치를 만들고, 그 뭉치를 계산실에 맡겨 실행했다. 코드를 말 그대로 한 장씩 짰다.

![그림 4. 천공 카드 상자를 나르는 프로그래머. 상자를 떨어뜨리면 프로그램의 순서가 뒤섞였다.](Figures/p0_4_punch_cards.jpg)

카드 뭉치를 바닥에 떨어뜨리면 프로그램의 순서가 섞였다. 마침 IBM 704에서 돌던 초기 FORTRAN은 카드의 1~72열만 코드로 읽었다. 704의 카드 판독기가 한 번에 72열까지만 읽을 수 있었기 때문이다. 프로그래머는 남는 73~80열에 일련번호를 찍어 두었다가, 뭉치를 쏟으면 카드 정렬기에 넣어 순서를 되살렸다 [22]. 지금의 Intel Fortran 컴파일러도 기본 설정에서는 고정 형식 소스의 73~80열을 읽지 않는다 [23]. 카드는 사라졌지만 카드를 떨어뜨리던 시절의 흔적은 컴파일러에 남아 있다.

## 5. 도구가 바뀌면 일이 바뀐다

계산원이 하던 계산을 기계가 넘겨받자, 사람은 기계에게 무엇을 계산할지 알려 주는 일을 맡았다. 카드를 뚫던 일은 화면에 코드를 치는 일이 되었고, 기계어는 사람이 읽기 쉬운 언어가 되었다. 도구가 바뀔 때마다 같은 사람이 하는 일의 양이 늘었다.

그러는 동안 개발은 언어와 플랫폼에 따라 갈라졌다. 서버는 Rust나 Java, 웹은 TypeScript와 React, iOS는 Swift, Android는 Kotlin, AI는 Python을 쓴다. 언어마다 문법, 도구, 관례가 달라서 하나를 익히는 데 몇 달에서 몇 년이 걸렸다. 그래서 백엔드 개발자, 프론트엔드 개발자, 앱 개발자, ML 엔지니어가 각자의 영역을 맡는 것이 자연스러웠다.

![그림 5. AI의 도움으로 한 사람이 서버, 웹, 앱, AI 모델을 함께 만든다.](Figures/p0_5_one_person_many_roles.jpg)

AI 코딩 도구는 이 벽을 거의 없앴다. 문법을 몰라도 AI에게 의도를 설명하면 그 언어로 코드가 나오고, 모르는 도구의 사용법도 바로 물어볼 수 있다. 언어를 새로 배우는 데 드는 시간이 크게 줄었다. 이제 한 사람이 백엔드, 웹, 앱, AI를 모두 만들 수 있다. 계산원의 일을 기계가 넘겨받았을 때처럼, 언어를 익히는 일을 AI가 넘겨받았다.

## 6. 혼자 다 만들 수 있게 되자 생긴 문제

한 사람이 모든 영역을 만들 수 있게 되었는데도 여럿이 함께 만드는 일은 여전히 어렵다. 내가 만든 서버에 동료가 만든 앱을 붙이고, 동료가 만든 AI 워커를 내가 고치려고 하면 문제가 드러난다. 언어는 AI가 읽어 주지만, 무엇이 어디에 있고 어떤 순서로 흘러가는지는 사람마다 다르게 짜여 있다.

![그림 6. 집마다 설계가 다른 마을(왼쪽)에서는 길과 수도관이 이어지지 않는다. 같은 설계도로 지은 마을(오른쪽)에서는 처음 온 사람도 길을 찾는다.](Figures/p0_6_two_cities.jpg)

같은 주문 기능이라도 어떤 사람은 화면 코드 안에서 할인을 계산하고, 어떤 사람은 서버 컨트롤러에서 계산한다. 어떤 레포는 기능별로 폴더를 나누고, 어떤 레포는 기술별로 나눈다. 결제 대행사를 부르는 코드가 어떤 곳에서는 주문 저장 함수 한가운데 있고, 어떤 곳에서는 따로 떨어져 있다. 그러면 남의 코드를 고칠 때마다 그 사람의 머릿속 지도를 먼저 알아내야 한다. AI도 마찬가지다. AI는 매번 처음 보는 사람처럼 코드를 읽기 때문에, 레포마다 구조가 다르면 매번 그 구조부터 추측한다.

결국 협업을 막는 것은 언어가 아니라 구조다. 언어의 벽은 AI가 허물었지만, 구조가 제각각인 문제는 AI가 대신 풀어 주지 않는다. 오히려 한 사람이 빠르게 많은 코드를 만들수록 제각각인 구조도 빠르게 늘어난다.

## 7. 같은 설계도, blueprint

건축에서는 이 문제를 설계도로 푼다. 집을 짓는 사람이 바뀌어도 설계도가 같으면 문과 배관이 같은 자리에 온다. 이 책이 하는 일도 같다. 백엔드, 웹, 앱, AI 어느 서비스든 같은 설계도로 짓는다. 그 설계도를 blueprint라고 부른다.

설계도는 백엔드, 웹, 앱, AI를 모두 만들어 본 경험에서 나왔다. 언어와 플랫폼이 달라도 코드가 하는 일은 몇 가지로 나뉜다. 업무 규칙이 있고, 사용자가 하려는 일의 흐름이 있고, 바깥 세상(화면, API, 데이터베이스, 외부 서비스)과 주고받는 번역이 있고, 그것들을 조립하는 설정이 있다. 이 넷을 모든 서비스에서 같은 이름의 같은 자리에 두면, 누가 어느 레포를 열어도 어디를 봐야 할지 안다.

| 설계도의 약속 | 다루는 편 |
|---|---|
| 업무 경계(컨텍스트)를 최상위 폴더로 나누고, 그 안에 같은 계층을 둔다 | 1편 클린 아키텍처 |
| 업무 경계를 어디서 나눌지, 업무 규칙을 어떤 말로 부를지 정한다 | 2편 도메인 주도 설계(DDD) |
| 만들 것을 명세로 먼저 적고, 일을 쪼개 추적한다 | 3편 명세 주도 개발과 WBS |
| 화면은 같은 디자인 부품과 토큰으로 만든다 | 4편 디자인 시스템 |
| 이 약속을 AI가 지키게 한다 | 5편 AI 하네스 |

같은 설계도를 쓰면 얻는 것이 분명하다. 다른 사람이 만든 레포를 열어도 같은 자리에서 같은 것을 찾는다. 서버 개발자가 앱 레포에서 할인 표시 규칙을 찾을 때, 서버에서 찾던 그 자리를 앱에서도 연다. AI도 레포마다 구조를 추측할 필요가 없다. 한 서비스에서 찾은 실수를 검사로 만들면 다음 날부터 모든 서비스가 그 실수를 막는다.

## 8. 사람이 매번 확인하지 않는다: bcode

설계도를 정해도 지키지 않으면 소용이 없다. 사람이 리뷰할 때마다 "이 코드는 이 폴더에 있으면 안 됩니다"라고 지적할 수도 있지만, 코드를 만드는 속도가 빨라진 만큼 확인할 양도 늘었다. 지시문에 규칙을 적어 AI에게 부탁하는 방법도 있다. 그런데 언어 모델은 지시문을 대부분 지키지만 항상 지키지는 않는다. 반드시 지켜야 하는 규칙은 부탁이 아니라 검사로 만들어야 한다. 5편은 이것을 "프롬프트에 쓴 규칙은 조언이다"라고 정리한다.

![그림 7. 같은 설계도 위에서 검사관이 어긋난 벽을 짚어 준다. 사람은 판단이 필요한 곳만 본다.](Figures/p0_7_ai_inspector.jpg)

AI 코딩 도구에는 이런 검사를 끼워 넣는 자리가 있다. Claude Code를 예로 들면 다음과 같다.

- **훅**은 AI가 파일을 고치기 전이나 고친 직후에 자동으로 돌아가는 프로그램이다. 규칙을 어긴 저장을 막거나, 고친 직후 바로 위반을 알려 준다.
- **스킬**은 판단이 필요한 절차를 적은 문서다. AI가 필요할 때 읽고 그대로 따른다.
- **플러그인**은 훅, 스킬, 에이전트를 한 묶음으로 배포하는 단위다. 설치 한 줄로 팀 전체가 같은 장치를 쓴다.

우리가 개발할 때 쓰는 pstack이 좋은 예다. pstack은 Lauren Tan이 Cursor용으로 만든 스킬 모음이고, Michael Denyer가 Claude Code용으로 옮긴 판이 있다 [24]. 버그를 고칠 때는 먼저 재현하고, 끝냈다고 말하기 전에 실제로 확인하는 것처럼 일하는 방식을 스킬로 묶어 두었다. 사람이 매번 일러 주지 않아도 AI가 같은 방식으로 일한다.

bcode는 같은 방법으로 우리 설계도를 지키게 하는 플러그인이다. blueprint의 code, 곧 bluecode를 줄인 이름이다. bcode가 하는 일은 이렇다.

- 규칙을 파일 하나(`rules.toml`)에 적는다. 규칙마다 무엇을 막는지, 왜 막는지, 어떻게 고치는지가 들어 있다.
- 구조 검사기가 그 규칙으로 코드를 읽는다. Python, TypeScript, Swift, Kotlin은 소스의 import를, Rust는 crate마다 `Cargo.toml`의 의존 목록을 읽어 계층과 업무 경계를 넘는 의존을 찾는다.
- 훅이 AI가 파일을 저장한 직후 검사기를 돌리고, 위반이 있으면 고치는 방법과 함께 AI에게 돌려준다.
- 같은 검사기가 CI에서 다시 돌아 머지를 막는다. 로컬 훅은 끌 수 있으므로 최종 관문은 CI다.
- 판단이 필요한 일(새 기능을 어느 업무 경계에 둘지, 위반을 어떻게 고칠지)은 스킬이 안내한다.

이런 도구를 만드는 순서도 같다. 지키고 싶은 규칙을 먼저 글로 적는다. 그중 기계가 판정할 수 있는 것을 검사기로 만들고, 그 규칙이 막아야 하는 실제 위반 사례를 테스트로 남긴다. 검사기를 훅과 CI에 연결하고, 기계가 판정할 수 없는 것만 스킬로 남긴다. 같은 지적을 두 번 하게 되면 그 규칙을 한 단계 더 확실한 장치로 옮긴다. 자세한 구성은 5편과 [규칙을 지키게 하는 도구](../harness/index.md)에, 설치 방법은 [bcode 설치와 사용](../harness/install.md)에 있다.

계산원의 계산을 기계가 넘겨받았고, 언어를 익히는 일을 AI가 넘겨받았다. 이제 구조를 지키는 확인을 bcode가 넘겨받는다. 사람은 설계도를 정하고, 검사로 판정할 수 없는 판단에 집중한다.

## 9. 이 책을 읽는 순서

| 순서 | 읽을 곳 | 알게 되는 것 |
|---|---|---|
| 1 | [1편 클린 아키텍처](01-clean-architecture.md) | 왜 이 폴더 구조인지, 의존은 왜 안쪽으로만 향하는지 |
| 2 | [2편 도메인 주도 설계](02-ddd.md) | 업무 경계를 어떻게 나누는지 |
| 3 | [3편 명세 주도 개발과 WBS](03-sdd-wbs.md) | 무엇을 만들지 어떻게 적고 추적하는지 |
| 4 | [4편 디자인 시스템](04-design-system.md) | 화면을 같은 부품으로 만드는 방법 |
| 5 | [5편 AI 하네스](05-ai-harness.md) | AI가 구조를 어기지 못하게 하는 설정 |
| 6 | [bcode 설치와 사용](../harness/install.md) | 내 레포에서 bcode를 켜는 방법 |

## 참고문헌

제목을 직접 확인하지 못한 자료는 기관과 주제만 적었다.

[1] Computing History, Richard Braithwaite 의 'computer' 첫 용례. <https://computinghistory.org.uk/det/5829/Richard%20Braithwaite%20first%20uses%20the%20word%20'computer'>

[2] Wikipedia, "Richard Brathwait". <https://en.wikipedia.org/wiki/Richard_Brathwait>

[3] Word Origins, "computer" 항목. <https://www.wordorigins.org/big-list-entries/computer>

[4] Harvard-Smithsonian Center for Astrophysics 도서관, 하버드 천문대의 여성 계산원. <https://library.cfa.harvard.edu/plate-stacks/women-at-hco>

[5] American Institute of Physics, 하버드 천문대 여성 계산원의 노동과 지위. <https://www.aip.org/history/harvard-observatory/labor-status-women-computers>

[6] NASA, 랭글리 연구소의 계산원(1935–1970). <https://www.nasa.gov/history/when-the-computer-wore-a-skirt-langleys-computers-1935-1970/>

[7] Penn Today, ENIAC 의 여성 계산원. <https://penntoday.upenn.edu/news/eniacs-anniversary-nod-its-female-computers>

[8] APS News, ENIAC 의 첫 프로그램(2022년 11월). <https://www.aps.org/apsnews/2022/11/eniac-first-top-secret-program>

[9] 국립국어원 우리말샘, "짜다". <https://opendict.korean.go.kr/search/searchResult?query=%EC%A7%9C%EB%8B%A4>

[10] Computer History Museum, 천공 카드로 제어한 자카드 직기. <https://www.computerhistory.org/storageengine/punched-cards-control-jacquard-loom/>

[11] Columbia University Computing History, 자카드 직기. <https://columbia.edu/cu/computinghistory/jacquard.html>

[12] L. F. Menabrea, "Sketch of the Analytical Engine invented by Charles Babbage", A. A. Lovelace 번역과 주석, Scientific Memoirs 3권, 1843, Note A. <https://www.yorku.ca/pclassic/Lovelace/lovelace.htm>

[13] Online Etymology Dictionary, "code". <https://www.etymonline.com/word/code>

[14] Wikipedia, "First Draft of a Report on the EDVAC". <https://en.wikipedia.org/wiki/First_Draft_of_a_Report_on_the_EDVAC>

[15] Communications of the ACM, 'program' 이라는 말의 기원. <https://cacm.acm.org/opinion/roots-of-program-revisited>

[16] Smithsonian National Museum of American History, 버그가 붙은 작업 일지(소장품 nmah_334663). <https://www.si.edu/object/log-book-computer-bug:nmah_334663>

[17] Computer History Museum, This Day in History 9월 9일. <https://www.computerhistory.org/tdih/September/9/>

[18] IEEE Spectrum, 에디슨과 'bug' 라는 말. <https://spectrum.ieee.org/did-you-know-edison-coined-the-term-bug>

[19] Wikipedia, "Bug (engineering)". <https://en.wikipedia.org/wiki/Bug_(engineering)>

[20] JSTOR Daily, 컴퓨터 버그 이야기의 오해. <https://daily.jstor.org/the-bug-in-the-computer-bug-story>

[21] IBM, 천공 카드의 역사. <https://www.ibm.com/history/punched-card>

[22] Wikipedia, "Computer programming in the punched card era". <https://en.wikipedia.org/wiki/Computer_programming_in_the_punched_card_era>

[23] Intel, Fortran 컴파일러 고정 형식 소스 줄. <https://www.intel.com/content/www/us/en/docs/fortran-compiler/developer-guide-reference/2025-2/fixed-format-lines.html>

[24] Michael Denyer, pstack-claude 레포. <https://github.com/michael-denyer/pstack-claude>

[25] Jennifer S. Light, "When Computers Were Women", Technology and Culture 40권 3호, 1999. <https://cs.brown.edu/courses/cs1951i/lightWhenComputersWereWomen.pdf>
