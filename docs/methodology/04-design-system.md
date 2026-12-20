---
title: "디자인 시스템과 디자인 콘셉트"
subtitle: "승인된 디자인이 언제나 구현 가능하도록 하는 팀의 운영 방법"
author: "김경태"
affiliation: "개발팀"
date: "2026-12-14"
keywords: ["디자인 시스템", "디자인 토큰", "디자인 콘셉트", "디자인 원칙", "디자인 근거", "shadcn/ui", "Material 3", "Human Interface Guidelines", "디자인 승인"]
abstract: |
  소규모 제품 팀에서는 기획이 디자인을 먼저 승인하고 개발이 뒤따른다. 이때 디자이너가 개발자와 공유하지 않은 요소로 화면을 그리면, 승인은 끝났는데 구현이 어렵거나 비용이 큰 디자인이 남는다. 이 글은 이 문제를 디자인 시스템과 디자인 콘셉트라는 두 수단으로 다룬다. 먼저 스타일 가이드에서 패턴 라이브러리를 거쳐 디자인 시스템에 이르는 개념의 흐름과 구성 요소를 정리하고, 디자인 시스템을 도입할 때의 효과와 비용을 함께 검토한다. 이어 팀의 기본 선택인 React와 shadcn/ui, Jetpack Compose와 Material 3, SwiftUI와 Human Interface Guidelines, 그리고 Figma Variables에서 세 플랫폼으로 이어지는 토큰 체계를 설명하고, 각 선택을 짧은 코드와 실제로 그려진 화면으로 대조해 보인다. 다음으로 승인 전에 리드 개발자가 구현 가능성을 확인하는 운영 규칙을 제시한다. 이 규칙은 팀의 모든 서비스에 크기와 관계없이 같게 적용한다. 마지막으로 팀이 '디자인 스토리'라고 불러 온 원칙 층을 다룬다. 이 이름은 표준 용어가 아니므로 디자인 콘셉트, 디자인 원칙, 디자인 근거라는 기존 용어에 대응시키고, 콘셉트가 색과 형태와 글꼴과 문구를 실제로 이끈 사례를 검토한다. 콘셉트는 기획과 팀의 피드백을 세부 수정에서 방향에 대한 논의로 옮기는 역할을 한다.
---

## 1. 서론

디자이너와 개발자는 같은 화면을 보면서도 서로 다른 것을 본다. 디자이너에게 화면은 색과 간격과 위계의 구성이고, 개발자에게는 컴포넌트와 상태와 데이터의 조합이다. 이 차이는 대부분의 팀에서 회의와 수정으로 메워진다. 그런데 디자인을 먼저 승인하고 개발이 뒤따르는 팀에서는 이 차이를 메울 기회가 줄어든다. 기획이 시안을 승인하면, 승인된 시안이 화면 구현의 기준이 되기 때문이다(「명세 주도 개발(SDD)과 작업분해구조(WBS)」 5.2절).

승인 이후에 구현의 어려움이 드러나면 선택지는 좋지 않다. 승인된 모습대로 만들려면 예상하지 못한 시간을 들여야 하고, 모습을 바꾸려면 기획에게 다시 승인을 받아야 한다. 두 경우 모두 일정이 밀리고, 다른 기능에 쓸 시간이 줄어든다. 우리 팀의 경험으로는 표준 차트 라이브러리가 지원하지 않는 형태의 차트 하나가 몇 주의 작업이 된 적이 있다. 화면에서는 작은 그림 하나였지만 축 계산, 반응형 배치, 접근성 처리를 모두 새로 만들어야 했다.

또 하나의 어려움은 '디자인 시스템'이라는 이름으로 건네지는 자료의 실체다. 회사의 브랜드 자료나 이전 서비스에서 쓰던 디자인 자료는 대개 메인 컬러 몇 개와 글자 크기 표 정도이며, 코드와 연결된 컴포넌트를 갖춘 경우는 드물다. 그래서 이런 자료만으로는 승인된 화면이 구현 가능한지 판단할 근거가 생기지 않는다.

이 글은 소규모 제품 팀(리드 개발자, 프런트엔드·앱 개발자, 디자이너)이 이 문제를 다루기 위해 쓰는 방법을 정리한다. 2장에서 디자인 시스템의 정의와 계보를, 3장에서 구성 요소를, 4장에서 효과와 비용을 다룬다. 5장은 브랜드 가이드와 디자인 시스템을 구분하고, 6장은 팀의 기본 기술 선택을, 7장은 그 선택을 코드와 실제 화면으로 보인다. 8장은 운영 규칙을 설명하고, 9장에서는 팀이 '디자인 스토리'라고 불러 온 원칙 층을 기존 용어와 대조한 뒤 디자인 콘셉트로 운영하는 방법과 사례를 다룬다. 예시는 시리즈의 다른 글과 같이 가상의 '온라인 주문 서비스'(주문, 장바구니, 결제, 배송 조회 화면과 관리자 화면)를 쓴다.

## 2. 디자인 시스템의 정의와 계보

Nielsen Norman Group은 디자인 시스템(design system)을 재사용 가능한 컴포넌트와 패턴으로 규모 있는 디자인을 관리하기 위한 표준의 완전한 집합으로 정의한다[1]. 같은 글은 그 내용을 스타일 가이드, 컴포넌트 라이브러리, 패턴 라이브러리로 나누어 설명한다. 스타일 가이드는 브랜드와 문구의 기준을, 컴포넌트 라이브러리는 이름과 속성과 상태를 갖춘 UI 요소를, 패턴 라이브러리는 요소를 묶어 반복되는 문제를 푸는 방식을 담는다[1].

정의는 관점에 따라 강조점이 다르다. Kholmatova는 디자인 시스템을 패턴의 모음이 아니라 패턴과 그것을 쓰는 사람들의 공유된 실천이 맞물린 것으로 보고, 그 목적을 팀이 같은 이름으로 같은 것을 가리키게 하는 공유 언어에 둔다[2]. Frost는 인터페이스를 원자, 분자, 유기체, 템플릿, 페이지의 다섯 단계로 나누는 아토믹 디자인(Atomic Design)을 제안했다[3]. 작은 부품이 먼저 정해져야 큰 화면이 일관된다는 생각이 이 구분의 바탕에 있다. Curtis는 디자인 시스템이 한 번 만들고 끝나는 프로젝트가 아니라 다른 제품을 섬기는 제품이라고 말한다[4]. 시스템을 쓰는 제품 팀을 고객으로 두고 계속 운영해야 한다는 뜻이다.

개념의 흐름은 대략 스타일 가이드에서 패턴 라이브러리를 거쳐 디자인 시스템으로 이어진다. 초기의 스타일 가이드는 로고 사용법과 색상표를 담은 인쇄물이나 PDF였다. 웹 제품이 커지면서 반복되는 화면 조각을 모은 패턴 라이브러리가 생겼고, 이후 그 조각이 실제 코드와 연결되고 변경 절차까지 갖추면서 디자인 시스템이라는 이름이 자리 잡았다. 표 1은 이 흐름에서 자주 인용되는 사례를 정리한 것이다.

**표 1.** 디자인 시스템의 대표 사례

| 사례 | 시기 | 특징 | 출처 |
|---|---|---|---|
| Salesforce Lightning Design System | 2013년 정리 시작, 2015년 SLDS로 개칭 | 패턴 라이브러리, 토큰, CSS 프레임워크를 결합. '디자인 토큰'이라는 용어가 이곳에서 나옴 | [5][6] |
| Google Material Design | 2014년 발표 | "Material is the metaphor"라는 원칙에서 출발해 여러 플랫폼에 하나의 체계를 적용 | [9] |
| IBM Carbon | 2010년대 중반 이후 | 코드, 디자인 도구, 인터페이스 지침, 기여자 공동체를 포함한 오픈소스 시스템 | [15] |
| Material 3 | Material의 세 번째 판 | 토큰을 참조, 시스템, 컴포넌트의 세 단계로 구분 | [8] |

Salesforce의 기록은 이 흐름을 구체적으로 보여 준다. 2013년 모바일 제품 출시를 준비하며 패턴과 스타일 가이드를 정리하기 시작했고, 2015년 초 패턴 라이브러리와 토큰과 CSS 프레임워크를 묶은 체계를 내놓은 뒤 이름을 Lightning Design System으로 바꾸었다[5]. IBM은 Carbon을 동작하는 코드와 디자인 도구, 지침, 기여자 공동체를 포함한 오픈소스 디자인 시스템으로 소개한다[15]. 두 사례 모두 그림 지침에서 출발해 코드와 운영 절차를 갖춘 형태로 옮겨 갔다.

## 3. 디자인 시스템의 구성 요소

![그림 1. 디자인 시스템의 층 구조. 디자인 콘셉트와 원칙이 가장 아래에서 다른 층의 판단 근거가 된다.](Figures/ds_1_layers.svg)

이 글에서는 디자인 시스템을 원칙, 토큰, 컴포넌트, 패턴, 문서, 거버넌스의 여섯 요소로 본다(그림 1). 앞의 네 요소는 추상에서 구체로 쌓이는 층이고, 문서와 거버넌스는 모든 층에 걸쳐 작동한다.

디자인 원칙은 개별 결정을 평가하는 기준이다. 원칙이 없으면 버튼의 모서리를 둥글게 할지, 표의 줄무늬를 넣을지 같은 결정이 그때그때 취향으로 정해진다. 원칙이 있으면 같은 질문을 "이 선택이 우리가 정한 방향에 맞는가"로 바꾸어 물을 수 있다. 이 팀은 원칙 층을 한 문장의 디자인 콘셉트와 거기서 나온 원칙으로 운영하며, 9장에서 따로 다룬다.

디자인 토큰(design token)은 색, 글자 크기, 간격, 모서리 반경 같은 디자인 결정을 이름이 붙은 값으로 저장한 것이다. 이 용어는 Salesforce에서 나왔다. Salesforce는 네이티브 앱과 웹 앱 모두에서 쓰이는 스타일 값을 부르기 위해 이 이름을 골랐다고 기록하며[5], 당시 이 작업에 참여한 Jina Anne은 디자인 값을 하나의 데이터 파일에 담아 여러 플랫폼용 코드를 생성하게 한 실험이 출발점이었다고 설명한다[6]. 토큰 파일의 형식은 W3C Design Tokens Community Group이 2025년 10월 *Design Tokens Format Module 2025.10*으로 정리했다[7]. 다만 이 문서는 최종 커뮤니티 그룹 보고서(Final Community Group Report)이며, 스스로 W3C 표준이 아니고 표준화 과정에 있지도 않다고 밝힌다[7]. 팀은 이 형식을 참고 구조로 삼되, 실제 호환 여부는 도구에서 내보낸 결과로 확인한다.

토큰은 보통 세 단계로 나눈다. Material 3는 원재료 값을 담는 참조 토큰(reference token), 그 값에 역할을 붙이는 시스템 토큰(system token), 특정 컴포넌트의 속성을 가리키는 컴포넌트 토큰(component token)을 구분한다[8]. 예를 들어 `brand.500`은 의미 없는 색 값이고, `color.primary`는 "주요 동작에 쓰는 색"이라는 역할이며, `button.container`는 버튼 배경이 그 역할을 따른다는 연결이다. 단계를 나누는 이유는 변경의 범위를 통제하기 위해서다. 브랜드 색을 바꿀 때는 참조 토큰만, 주요 버튼의 색 역할을 바꿀 때는 시스템 토큰만 고치면 된다.

컴포넌트는 버튼, 입력란, 배지, 표, 대화상자처럼 이름과 속성과 상태가 정해진 재사용 부품이다[1]. 디자인 시스템에서 컴포넌트는 디자인 파일과 코드에 같은 이름, 같은 상태 목록으로 존재해야 한다. 온라인 주문 서비스의 주문 상태 배지라면 '결제 대기', '배송 중', '배송 완료', '취소'의 네 상태가 Figma의 변형(variant)과 코드의 속성 값에 똑같이 있어야 한다. 패턴은 컴포넌트를 묶어 반복되는 문제를 푸는 방식으로, 주문 목록의 필터와 표, 결제 양식의 오류 안내, 장바구니가 비었을 때의 안내가 여기에 속한다[1][3].

문서는 각 요소를 언제 쓰고 언제 쓰지 않는지를 적은 것이고, 거버넌스(governance)는 누가 무엇을 바꿀 수 있으며 바꾼 내용을 어떻게 기록하고 배포하는지에 대한 규칙이다. Curtis의 표현을 빌리면 디자인 시스템도 담당자와 요청 창구와 버전 기록을 갖춘 제품이어야 한다[4]. 세 명 규모의 팀이라도 토큰 하나를 바꿀 때 누가 승인하고 어디에 기록하는지는 정해 두어야 한다.

## 4. 효과와 비용

가장 먼저 드러나는 효과는 일관성이다. 같은 부품을 쓰므로 화면마다 버튼의 모양이나 상태 색이 달라지지 않는다[1]. 속도에 대한 실증 자료도 있다. Figma의 Slack은 디자이너들이 디자인 시스템을 사용할 수 있을 때 같은 과제를 34% 빨리 마쳤다는 실험 결과를 보고했다[13]. 그러나 이 실험은 과제에 잘 맞고 최신 상태로 관리된 시스템을 썼으므로, 저자도 이 수치를 실제 환경에서 기대할 수 있는 상한으로 읽어야 한다고 적었다[13]. 디자이너가 "카드 안에 배지"라고 말하면 개발자가 같은 코드를 떠올리는 공유 언어의 효과는 수치로 나타내기 어렵지만, 회의와 수정 요청의 횟수에서 체감된다[2]. 접근성을 고려해 만든 컴포넌트를 쓰면 키보드 이동이나 초점 표시를 화면마다 다시 구현하지 않아도 된다는 점도 있다.

비용도 작지 않다. 디자인 시스템을 만들고 유지하려면 시간이 들고, 규모가 큰 조직은 전담 팀을 둔다[1]. 소규모 팀이 서비스마다 시스템을 새로 만드는 것은 현실적이지 않고, 모든 서비스에 같은 구조를 쓴다는 팀의 방침과도 맞지 않는다. 또 시스템은 표현의 폭을 좁힌다. 같은 부품으로 만든 화면은 서로 비슷해 보이고, 서비스마다 원하는 독특한 인상을 내기 어려울 때가 있다. 팀은 이 두 비용에 대해 다음과 같이 대응한다. 시스템은 처음부터 만들지 않고 이미 성숙한 것을 채택하며, 팀이 직접 만드는 것은 토큰과 운영 규칙으로 한정한다. 표현의 제약은 8장의 커스텀 요소 표시와 공수 추정 절차로 관리하고, 인상의 차이는 9장의 디자인 콘셉트와 토큰 값으로 만든다.

## 5. 브랜드 가이드와 디자인 시스템의 구분

회사나 기획이 디자인 시스템이라고 부르며 건네는 자료는 대부분 브랜드 가이드에 가깝다. 로고 사용 규정, 메인 컬러와 보조 컬러, 제목과 본문의 글자 크기 정도가 담겨 있다. 이 자료는 브랜드를 일관되게 보이게 하는 데는 충분하지만, 버튼이 눌렸을 때와 비활성일 때 어떻게 보이는지, 표의 행이 선택되었을 때 무엇이 바뀌는지, 그리고 그 모습이 어떤 코드로 구현되는지는 알려 주지 않는다. 표 2는 두 자료의 차이를 정리한 것이다.

**표 2.** 브랜드 가이드와 디자인 시스템의 비교

| 구분 | 브랜드 가이드 | 디자인 시스템 |
|---|---|---|
| 주된 내용 | 로고, 메인 컬러, 글꼴, 글자 크기 | 원칙, 토큰, 컴포넌트, 패턴, 문서 |
| 상태 정의 | 대개 없음 | 기본, 눌림, 비활성, 오류 등 정의 |
| 코드 연결 | 없음 | 디자인과 같은 이름의 코드 컴포넌트 |
| 변경 절차 | 개정판 배포 | 토큰과 컴포넌트의 버전 관리 |
| 승인 판단에 대한 쓸모 | 브랜드 적합성 판단 | 구현 가능성까지 판단 |

이 구분이 실무에서 의미를 갖는 이유는 승인의 근거가 달라지기 때문이다. 브랜드 가이드만으로 승인된 디자인은 "브랜드에 맞는가"는 확인했지만 "만들 수 있는가"는 확인하지 않은 상태다. 그래서 팀은 브랜드 가이드를 토큰 값의 입력으로 받아들이고, 구조는 팀의 디자인 시스템을 그대로 쓴다.

## 6. 팀의 기본 선택

### 6.1 웹: React와 shadcn/ui

웹은 React(TypeScript)와 shadcn/ui로 만든다. shadcn/ui는 스스로를 컴포넌트 라이브러리가 아니라 컴포넌트 라이브러리를 만드는 방법이라고 설명하며, 첫 번째 원칙으로 열린 코드(open code)를 든다[10]. 패키지를 설치해 내부 부품을 불러 쓰는 일반 라이브러리와 달리, 명령줄 도구로 컴포넌트의 소스 코드를 프로젝트 저장소에 복사해 넣는다. 서비스의 요구에 맞춰 컴포넌트를 고칠 때 라이브러리의 내부 구현과 싸울 필요가 없다는 점이 서비스마다 화면 요구가 다른 팀에 특히 유리하다. 반대로 복사한 코드는 팀의 코드가 되므로, 원본의 개선을 받아들이는 일도 팀이 직접 해야 한다.

키보드 조작과 초점 관리 같은 동작은 헤드리스(headless) 프리미티브 라이브러리가 맡는다. 현재 shadcn/ui는 Radix UI, Base UI, React Aria를 지원하며, 2026년 7월 변경 기록부터 새 프로젝트의 기본값을 Base UI로 바꾸었다[10]. 기본값이 바뀌었으므로 팀은 프로젝트를 만들 때 어떤 프리미티브를 쓸지 명시적으로 정하고 기록한다. 같은 이름의 컴포넌트라도 프리미티브에 따라 속성과 동작이 조금씩 다르기 때문이다. 색은 `--primary`와 `--primary-foreground`처럼 배경과 그 위 글자 색을 짝으로 갖는 CSS 변수로 관리하고, 차트 색은 `--chart-1`부터 `--chart-5`까지의 변수로 둔다[10]. 차트는 Recharts를 기반으로 한 shadcn/ui의 차트 컴포넌트를 쓴다. 관리자 화면의 일별 매출 막대 차트나 주문 상태별 비율 차트는 이 범위 안에서 그린다.

### 6.2 Android: Jetpack Compose와 Material 3

Android 앱은 Kotlin과 Jetpack Compose로 만들고 Material 3 컴포넌트를 쓴다. Compose의 `MaterialTheme`은 색 체계(colorScheme), 글자 체계(typography), 형태(shapes)로 이루어진다[11]. 색은 `primary`, `onPrimary`, `surface` 같은 역할 이름에 값을 넣는 방식이어서, 3장의 시스템 토큰과 자연스럽게 대응한다. Material 3는 Android의 기본 디자인 언어이므로 터치 영역의 크기나 시스템 글자 크기 설정에 대한 대응을 따로 만들 일이 적다.

### 6.3 iOS: SwiftUI와 Human Interface Guidelines

iOS 앱은 Swift와 SwiftUI로 만들고 Apple의 Human Interface Guidelines(HIG)를 따른다[32]. HIG는 Material 3와 마찬가지로 플랫폼 회사가 직접 정한 하나의 디자인 언어이며, 컴포넌트마다 언제 쓰고 언제 쓰지 말아야 하는지와 그 이유를 함께 적는다. 기획이나 디자이너가 "왜 iOS에서는 이렇게 하느냐"고 물을 때 HIG의 해당 항목을 근거로 보여 줄 수 있다는 점이 운영에서 쓸모 있다.

SwiftUI의 기본 부품(`NavigationStack`, `List`, `Form`, `TabView`, `Button`의 `.borderedProminent` 스타일 등)은 HIG를 이미 따르도록 만들어져 있다. 글자는 `.headline`, `.body`, `.caption` 같은 글자 스타일로 지정해 사용자가 기기에서 고른 글자 크기(Dynamic Type)를 따르게 하고, 색은 고정값 대신 `.primary`, `.secondary` 같은 의미 색과 앱의 강조색(`AccentColor`)을 써서 어두운 모드에 자동으로 대응하게 한다[33]. 이 범위 안에서 그리면 터치 영역, 글자 크기 설정, 어두운 모드에 대한 대응을 따로 만들 일이 적다. Android에서 Material 3가 주는 이점과 같다.

Material 3와 다른 점도 있다. HIG에는 Material의 참조, 시스템, 컴포넌트 토큰 같은 공개된 토큰 이름 체계가 없다. 대신 시스템이 제공하는 의미 색(`label`, `secondaryLabel`, `systemBackground`, `systemRed` 등)과 앱이 정하는 강조색이 그 자리를 맡는다. 그래서 iOS의 토큰 다리는 6.4절의 대응표에 iOS 열을 하나 더하고, 시스템 의미 색으로 충분한 역할은 그대로 쓰며, 브랜드 색처럼 앱이 정하는 값만 Asset Catalog의 이름 있는 색으로 내보낸다.

### 6.4 토큰 다리

![그림 2. 세 단계 토큰이 Figma Variables에서 웹, Compose, SwiftUI로 이어지는 흐름. 값은 자리표시자로 나타냈다.](Figures/ds_2_token_flow.svg)

세 플랫폼의 토큰은 Figma Variables 한 곳에서 정의한다(그림 2). 참조 토큰과 시스템 토큰을 Figma 변수로 만들고, 웹에는 CSS 변수로, Android에는 Compose의 색 상수와 `lightColorScheme`으로, iOS에는 밝은 값과 어두운 값을 함께 가진 Asset Catalog 색으로 내보낸다. 내보내기 형식은 DTCG 형식[7]을 참고한다. 표 3은 시스템 토큰과 세 플랫폼의 이름이 어떻게 대응하는지 보여 준다.

**표 3.** 시스템 토큰과 플랫폼별 이름의 대응

| 시스템 토큰 | 웹 (shadcn/ui CSS 변수) | Android (Compose ColorScheme) | iOS (SwiftUI) |
|---|---|---|---|
| color.primary | `--primary` | `primary` | `AccentColor` (`.tint`) |
| color.on-primary | `--primary-foreground` | `onPrimary` | 강조색 위 글자(`.borderedProminent`가 자동 지정) |
| color.surface | `--background` | `surface` | `systemBackground` |
| color.on-surface | `--foreground` | `onSurface` | `label` (`.primary`) |
| color.error | `--destructive` | `error` | `systemRed` (`.red`) |

대응이 완전히 일대일은 아니다. Material 3에는 `primaryContainer`, `surfaceVariant`처럼 shadcn/ui에 직접 대응하는 변수가 없는 역할이 많고, iOS는 강조색 위 글자색처럼 시스템이 대신 정하는 역할이 있다. 팀은 대응표에 없는 역할을 쓸 때 표에 한 줄을 추가하고 다른 플랫폼에도 같은 이름의 값을 만든다. 이 대응표를 관리하는 일이 토큰 다리의 실제 비용이다.

### 6.5 하나의 크로스플랫폼 라이브러리를 쓰지 않는 이유

웹과 앱에 같은 라이브러리를 쓰면 대응표가 필요 없다. 웹에서 Material 계열 라이브러리인 MUI를 쓰는 방안이 대표적이다. 그러나 MUI의 Material Design 3 지원을 다루는 이슈 #29345는 2021년 10월에 열린 뒤 아직 닫히지 않았다[14]. 웹에서 Material 3를 완전한 형태로 쓰기는 아직 어렵다는 뜻이다. 반대로 앱을 웹 기술로 만들면 카메라나 백그라운드 작업 같은 네이티브 기능을 다루기 불리해진다. 그래서 팀은 플랫폼마다 그 플랫폼에서 가장 성숙한 체계를 쓰고, 플랫폼 사이의 일관성은 토큰으로 맞춘다. 웹은 shadcn/ui, Android는 Material 3, iOS는 HIG다. 결과적으로 웹과 두 앱의 버튼은 픽셀 단위로 같지 않다. 같은 색 역할과 모서리 단계를 공유하되 각 플랫폼의 관례를 따르며, 팀은 이 차이를 기획에게 미리 설명한다. 특히 iOS 사용자에게 Material 모양의 버튼이나 Android 사용자에게 iOS 모양의 내비게이션을 보여 주면, 사용자는 기기의 다른 앱과 다르게 동작하는 화면을 배워야 한다. 디자인은 플랫폼마다 다르게 두는 대신, 코드의 폴더와 이름은 세 플랫폼에서 같게 맞춘다(「읽히는 구조를 위한 클린 아키텍처」 9.3절).

### 6.6 브랜드는 값으로 바꾼다

팀의 기본 토큰은 중립적인 값으로 시작한다. 서비스의 브랜드가 정해지면 참조 토큰의 값만 그 브랜드의 메인 컬러와 글꼴로 바꾼다. 시스템 토큰과 컴포넌트 토큰은 참조 토큰을 가리키고 있으므로 구조는 그대로 두고 화면 전체의 인상이 바뀐다. 이 방식 덕분에 디자인은 브랜드가 확정되기 전에도 시작할 수 있다. 다만 브랜드의 메인 컬러가 흰 배경 위 글자 색으로 쓰기에 대비가 부족한 경우가 흔하므로, 값을 바꿀 때마다 8장의 대비 확인을 다시 한다.

## 7. 코드와 화면으로 보는 기본 선택

6장의 선택이 실제로 무엇을 뜻하는지는 코드 몇 줄과 그 코드가 그리는 화면을 나란히 놓으면 분명해진다. 이 장의 코드는 온라인 주문 서비스를 예로 팀이 작성한 짧은 예시이고, 그림은 각 라이브러리의 공식 문서와 예제에서 2026년 10월 8일에 캡처한 것이다. 그림 속 문구는 문서의 예시 문구이므로 코드의 문구와 다르지만, 같은 컴포넌트가 같은 구조로 그려진다는 점을 확인하는 데는 충분하다.

### 7.1 웹 컴포넌트: Card, Badge, Button

아래 코드는 주문 상태 카드를 shadcn/ui의 Card, Badge, Button으로 조합한 것이다. 컴포넌트는 명령줄 도구로 복사해 넣은 `@/components/ui` 아래의 파일에서 불러온다[10][16].

```tsx
import { Card, CardHeader, CardTitle, CardAction, CardContent, CardFooter } from "@/components/ui/card"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Truck } from "lucide-react"

<Card>
  <CardHeader>
    <CardTitle>주문 #1024</CardTitle>
    <CardAction><Badge variant="secondary"><Truck /> 배송 중</Badge></CardAction>
  </CardHeader>
  <CardContent>도착 예정 10월 10일</CardContent>
  <CardFooter><Button className="w-full">배송 조회</Button></CardFooter>
</Card>
```

![그림 3. shadcn/ui Card 문서의 미리보기. 머리(CardHeader)의 제목과 오른쪽 동작(CardAction), 본문(CardContent), 버튼이 놓인 바닥(CardFooter)의 구조가 위 코드와 같다. (출처: ui.shadcn.com/docs/components/card, 2026-10-08 캡처)](Figures/ds_ex_1_shadcn_card.png)

코드와 그림 3을 대조하면 컴포넌트 이름이 곧 화면의 영역 이름이라는 점이 보인다. `CardHeader` 안의 `CardAction`은 제목 오른쪽 끝에 놓이며, 그림에서는 'Sign Up' 링크가, 주문 카드에서는 상태 배지가 그 자리를 차지한다. 디자이너가 Figma에서 같은 이름의 영역으로 카드를 그리면, 개발자는 시안을 보고 어떤 컴포넌트를 어떤 순서로 조합할지 바로 알 수 있다. 3장에서 말한 공유 언어가 코드 수준에서 작동하는 모습이다.

### 7.2 차트: shadcn/ui 차트와 Recharts

관리자 화면의 일별 매출 막대 차트는 다음과 같이 작성한다. shadcn/ui는 차트 컴포넌트가 Recharts v3를 쓰며 Recharts를 감싸지 않는다고 밝힌다[16]. `ChartContainer`는 색과 이름표를 정하는 설정만 맡고, 막대와 축은 Recharts의 컴포넌트를 그대로 조합한다.

```tsx
import { Bar, BarChart, CartesianGrid, XAxis } from "recharts"
import { ChartContainer, ChartTooltip, ChartTooltipContent, type ChartConfig } from "@/components/ui/chart"

const data = [{ day: "월", sales: 186 }, { day: "화", sales: 305 }]
const config = { sales: { label: "매출", color: "var(--chart-1)" } } satisfies ChartConfig

<ChartContainer config={config} className="h-[200px] w-full">
  <BarChart data={data}>
    <CartesianGrid vertical={false} />
    <XAxis dataKey="day" />
    <ChartTooltip content={<ChartTooltipContent />} />
    <Bar dataKey="sales" fill="var(--color-sales)" radius={4} />
  </BarChart>
</ChartContainer>
```

![그림 4. shadcn/ui 차트 모음의 막대 차트. 왼쪽부터 기본, 가로, 다중 계열 막대 차트이다. (출처: ui.shadcn.com/charts, 2026-10-08 캡처)](Figures/ds_ex_2_shadcn_bar_charts.png)

설정의 `sales` 항목에 지정한 색은 `--color-sales`라는 CSS 변수로 바뀌어 막대에 적용된다. 그 값은 다시 6.1절의 `--chart-1` 토큰을 가리키므로, 서비스의 브랜드 색이 바뀌어도 차트 코드는 고치지 않는다. 그림 4의 세 차트는 같은 데이터 구조에 `layout` 속성이나 `Bar` 요소의 개수만 달리한 것이다. 8장의 운영 규칙에서 차트를 이 모음 안에서 고르게 하는 이유가 여기에 있다. 모음 안의 차트는 코드가 이미 있고, 모음 밖의 차트는 축 계산부터 새로 작성해야 한다.

### 7.3 아이콘: Lucide와 Material Symbols

shadcn/ui의 기본 아이콘 세트는 Lucide다. shadcn/ui 저장소의 기본 설정은 `iconLibrary` 값을 `lucide`로 두며, 프로젝트를 만들 때 Tabler Icons, HugeIcons, Phosphor Icons, Remix Icon으로 바꿀 수 있다[17]. Lucide는 Feather Icons에서 갈라져 나온 오픈소스 아이콘 세트로 ISC 라이선스를 따른다[18]. 아이콘 하나가 React 컴포넌트 하나이므로 다음과 같이 필요한 것만 불러 쓴다(그림 5).

```tsx
import { ShoppingCart, Truck, CreditCard } from "lucide-react"

<ShoppingCart className="size-4" aria-hidden="true" />
<Truck size={16} strokeWidth={1.5} />
<CreditCard className="size-4 text-muted-foreground" />
```

![그림 5. Lucide 아이콘 목록의 일부. 장바구니, 카드, 배송 등 주문 서비스에 필요한 아이콘이 같은 선 굵기와 모서리 처리로 그려져 있다. (출처: lucide.dev/icons, ISC 라이선스, 2026-10-08 캡처)](Figures/ds_ex_4_lucide_icons.png)

Android에서는 Material Symbols를 쓴다. Android 개발자 문서는 Compose의 Material Icons 라이브러리를 더 이상 유지·권장하지 않으며, 그 이유로 오래된 모양과 크게 늘어나는 빌드 시간을 든다[20]. 대신 Google Fonts의 아이콘 페이지에서 Material Symbols 아이콘을 Android용 XML로 내려받아 `res/drawable`에 넣고 `painterResource`로 불러오도록 권한다[20]. Material Symbols는 채움(Fill), 굵기(Weight), 강조(Grade), 광학 크기(Optical Size)를 조절할 수 있는 가변 아이콘이며, 내려받기 전에 이 값을 정하면 웹의 Lucide와 선 굵기를 맞출 수 있다(그림 6)[19].

```kotlin
Icon(
    painter = painterResource(R.drawable.shopping_cart_24),
    contentDescription = stringResource(R.string.cart)
)
```

![그림 6. Google Fonts의 Material Symbols 검색 화면. 왼쪽은 채움, 굵기, 강조, 광학 크기를 조절하는 패널이고, 오른쪽은 'shopping'으로 검색한 결과다. (출처: fonts.google.com/icons, Apache 2.0, 2026-10-08 캡처)](Figures/ds_ex_5_material_symbols.png)

두 세트는 그림이 서로 다르므로, 팀은 표 3의 토큰 대응표 옆에 아이콘 대응표를 함께 둔다. `ShoppingCart`와 `shopping_cart`, `Truck`과 `local_shipping`처럼 같은 의미의 아이콘을 짝지어 적어 두면, 디자이너가 한 플랫폼의 시안에 쓴 아이콘을 다른 플랫폼에서 찾느라 시간을 들이지 않는다.

### 7.4 Android 컴포넌트: Compose와 Material 3

같은 주문 상태 카드를 Compose와 Material 3로 작성하면 다음과 같다. Material 3의 카드는 채움(`Card`), 떠 있음(`ElevatedCard`), 외곽선(`OutlinedCard`)의 세 종류이고, 상태 표시에는 칩, 주요 동작에는 채운 버튼인 `Button`을 쓴다[21]. Material 3에는 `FilledButton`이라는 이름의 함수가 없고 채운 버튼은 `Button`이라는 점에 유의한다.

```kotlin
@Composable
fun OrderStatusCard(onTrack: () -> Unit) {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp)) {
            Text("주문 #1024", style = MaterialTheme.typography.titleMedium)
            AssistChip(
                onClick = {}, label = { Text("배송 중") },
                leadingIcon = { Icon(painterResource(R.drawable.ic_shipping), null) }
            )
            Text("도착 예정 10월 10일", style = MaterialTheme.typography.bodyMedium)
            Button(onClick = onTrack, Modifier.fillMaxWidth()) { Text("배송 조회") }
        }
    }
}
```

![그림 7. Compose Material 3 컴포넌트. 윗줄은 채움, 떠 있음, 외곽선 카드이고, 아랫줄은 보조 칩, 선택된 필터 칩, 채운 버튼, 외곽선 버튼이다. (출처: Android Developers의 Card, Chip, Button 문서 이미지를 필자가 한 장으로 배치, Apache 2.0, 2026-10-08 확인)](Figures/ds_ex_6_m3_compose_components.png)

7.1절의 웹 코드나 그림 7과 비교하면 구조는 같고 부품의 이름과 모양이 다르다. 웹의 Badge 자리에 Android에서는 AssistChip이 오고, 버튼의 모서리는 Material 3의 관례대로 완전히 둥글다. 6.5절에서 말한 "같은 역할, 다른 관례"가 이 정도의 차이다. 색은 두 쪽 모두 표 3의 시스템 토큰을 따르므로 같은 브랜드 색으로 칠해진다.

### 7.5 iOS 컴포넌트: SwiftUI

같은 주문 상태 카드를 SwiftUI로 작성하면 다음과 같다. SwiftUI에는 Material의 칩이나 shadcn/ui의 Badge에 해당하는 부품이 따로 없으므로, 상태 표시는 `Label`에 강조색을 옅게 깐 배경을 입혀 만든다. 주요 동작은 `.borderedProminent` 스타일의 버튼이며, 강조색 위의 글자색은 시스템이 정한다. 아래 코드는 iOS 17 SDK로 타입 검사를 통과한 것이다.

```swift
struct OrderStatusCard: View {
    let onTrack: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("주문 #1024").font(.headline)
            Label("배송 중", systemImage: "shippingbox")
                .font(.caption)
                .padding(.horizontal, 8).padding(.vertical, 4)
                .background(.tint.opacity(0.12), in: Capsule())
            Text("도착 예정 10월 10일")
                .font(.subheadline).foregroundStyle(.secondary)
            Button(action: onTrack) {
                Text("배송 조회").frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
        }
        .padding(16)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
    }
}
```

아이콘은 SF Symbols를 쓴다[34]. SF Symbols는 시스템 글꼴인 San Francisco와 같은 굵기 단계를 가지므로, 글자 스타일을 바꾸면 아이콘의 굵기와 크기도 함께 맞춰진다. 7.3절의 아이콘 대응표에는 SF Symbols 열을 더해 `ShoppingCart`, `shopping_cart`, `cart`처럼 세 플랫폼의 이름을 짝지어 둔다. SF Symbols는 Apple 플랫폼의 앱 안에서만 쓸 수 있으므로 웹이나 Android 시안에 옮겨 쓰지 않는다[34].

7.1절과 7.4절의 코드와 비교하면 세 플랫폼의 카드는 같은 정보와 같은 순서를 가지고, 부품의 이름과 모양만 각 플랫폼의 관례를 따른다. 카드 이름 `OrderStatusCard`도 세 플랫폼에서 같다.

### 7.6 실제 화면

부품이 모이면 어떤 화면이 되는지는 공식 예제에서 확인할 수 있다. 그림 8은 shadcn/ui가 공개한 대시보드 예제로, 지표 카드와 배지, 영역 차트, 상태 배지가 들어간 데이터 표가 모두 이 장에서 본 컴포넌트로 이루어져 있다[16]. 온라인 주문 서비스의 관리자 화면에 필요한 요소, 곧 매출과 주문 수 요약, 기간별 추이, 주문 목록이 거의 같은 배치로 들어간다. 이 예제의 소스 코드도 공개되어 있으므로, 팀은 관리자 화면의 시안을 그리기 전에 이 예제를 출발점으로 삼을 수 있다.

![그림 8. shadcn/ui 대시보드 예제. 지표 카드, 영역 차트, 탭, 상태 배지가 있는 데이터 표로 구성된다. (출처: ui.shadcn.com/examples/dashboard, MIT 라이선스, 2026-10-08 캡처)](Figures/ds_ex_3_shadcn_dashboard.png)

Android 쪽 사례로는 Google의 Now in Android 앱이 있다. 이 앱은 Kotlin과 Jetpack Compose만으로 만든 실제 동작 앱이며, Material 3 지침에 따라 디자인되었고 디자인 파일도 함께 공개되어 있다[22]. 동적 색(dynamic color)을 지원하는 기기에서는 사용자의 현재 색 테마에 따른 색을, 지원하지 않는 기기에서는 미리 정한 기본 테마 색을 쓰며, 두 테마 모두 어두운 모드를 지원한다[22]. 그림 9에서 하단 내비게이션 바, 카드, 칩, 목록 항목 같은 Material 3 컴포넌트가 휴대전화와 펼친 폴더블 화면에서 각각 어떻게 배치되는지 볼 수 있다.

![그림 9. Now in Android 앱의 화면. 왼쪽부터 관심 주제 선택, 저장한 글, 펼친 폴더블 기기의 관심 주제 화면이다. (출처: github.com/android/nowinandroid README, Apache 2.0, 2026-10-08 확인)](Figures/ds_ex_7_nowinandroid.png)

## 8. 운영 규칙

![그림 10. 승인 후 구현 불가가 드러나는 흐름과, 콘셉트에서 출발해 시스템 안에서 디자인하는 흐름의 비교](Figures/ds_3_process.svg)

운영 규칙의 목적은 하나다. 승인된 디자인은 언제나 구현할 수 있어야 한다. 그림 10의 (가)는 이 규칙이 없을 때의 흐름이다. 되돌림이 개발 착수 뒤에 일어나므로 이미 만든 코드가 버려지고 승인을 다시 받아야 한다. (나)에서도 되돌림은 일어나지만, 그 시점이 승인 전으로 앞당겨진다.

가장 기본이 되는 규칙은 디자이너가 디자이너와 개발자 모두 알고 있는 컴포넌트로만 디자인한다는 것이다. 여기서 '알고 있다'는 Figma 라이브러리와 코드 양쪽에 같은 이름으로 존재한다는 뜻이다. 차트는 정해진 차트 세트, 곧 shadcn/ui 차트가 제공하는 막대, 선, 영역, 원형, 레이더 등의 범위 안에서만 고른다(7.2절). 온라인 주문 서비스의 관리자 화면에서 매출 추이를 보여 줄 때 선 차트나 영역 차트로 충분하다면, 시각적으로 더 화려한 형태를 새로 그리지 않는다.

시스템 밖의 요소가 필요할 때도 있다. 이때 디자이너는 해당 요소를 Figma에서 커스텀 요소로 표시하고, 리드 개발자가 승인 전에 구현 기간을 추정한다. 추정이 붙은 커스텀 요소는 기획에게 대체안과 함께 제시한다. 예를 들어 "배송 경로를 지도 위에 애니메이션으로 표시하는 화면은 약 2주가 추가로 들며, 단계 표시 컴포넌트로 대신하면 추가 기간이 없다"는 식이다. 기획이 비용을 알고 고른 커스텀 요소는 범위에 포함되어 WBS의 작업 패키지가 되고, 그렇지 않은 요소는 승인본에 들어가지 않는다.

시안의 승인은 기획이 하고, 승인 요청 전에 리드 개발자가 시스템 밖의 요소가 모두 커스텀으로 표시되고 추정되었는지 확인한다. 관리자 화면 몇 장짜리 작은 서비스도 같은 절차를 거친다. 승인 요청에는 "이 디자인은 팀이 정한 디자인 시스템 위에서 구현됩니다"라는 문장을 명시한다. 이 문장이 있으면 웹과 앱의 미세한 차이나 표준 컴포넌트의 기본 동작이 승인 뒤에 수정 요청으로 돌아오지 않는다. 기획이 직접 그린 화면 초안이나 이전 서비스, 다른 팀의 디자인을 가져온 경우에도 그대로 승인 대상으로 삼지 않고, 팀의 시스템으로 다시 그린 뒤 승인을 받는다. 다시 그리는 데 시간이 들지만, 가져온 시안에 숨어 있는 구현 불가 요소를 이 단계에서 찾을 수 있다. 승인된 디자인은 명세 주도 개발 문서의 해당 기능 명세에 연결한다.

토큰을 바꾸는 절차도 정해 둔다. 토큰 변경은 디자이너가 제안하고 리드 개발자가 영향 범위를 확인한 뒤 반영한다. 내보낸 토큰 파일은 코드와 같은 저장소에 있으므로, 변경은 PR로 올리고 다른 코드처럼 다른 회사 모델(Codex)의 독립 리뷰를 거쳐 병합한다(「구조를 지키게 하는 AI 하네스」 5.4절). 참조 토큰의 값 변경은 화면 전체에 영향을 주므로 변경 기록에 이유를 남기고, 웹, Android, iOS의 내보내기 결과를 같은 날 함께 갱신한다. 시스템 토큰의 연결을 바꾸거나 새 역할을 추가할 때는 표 3의 대응표를 먼저 고친다.

접근성 확인은 토큰 단계에서 한다. WCAG 2.2의 성공 기준 1.4.3은 일반 텍스트에 4.5:1 이상의 명도 대비를 요구한다[12]. 팀은 `primary`와 `on-primary`처럼 짝을 이루는 시스템 토큰마다 대비를 계산해 기록하고, 기준에 못 미치는 짝은 승인 전에 고친다. 주문 상태 배지처럼 색으로 상태를 구분하는 컴포넌트에는 색 외에 글자 표시를 함께 둔다.

다국어를 지원하는 서비스라면 문구 길이도 확인한다. 한국어로 맞춘 버튼과 표 머리글은 영어나 독일어로 바뀌면 길이가 크게 늘어 줄바꿈이나 잘림이 생긴다. 디자이너는 가장 긴 언어의 문구로 주요 화면을 한 번 배치해 보고, 잘림을 허용할 위치와 줄바꿈할 위치를 디자인에 표시한다.

## 9. 디자인 콘셉트

### 9.1 '디자인 스토리'라는 이름과 기존 용어

팀은 그동안 원칙 층을 '디자인 스토리'라고 불러 왔다. 그러나 디자인 연구 문헌과 주요 디자인 시스템 문서를 확인한 결과, 디자인 스토리는 정의가 합의된 용어가 아니다. 팀 안에서 쓰던 작업용 이름이며, 같은 대상을 가리키는 기존 용어가 여럿 있다. 또 '스토리'라는 말은 소프트웨어 개발에서는 사용자 스토리를, UX에서는 스토리보드처럼 사용자의 경험을 순서대로 서술하는 도구를 먼저 떠올리게 하므로, 명세 문서와 함께 읽힐 때 혼동을 낳을 수 있다. 표 4는 팀의 방식과 가까운 기존 용어를 정리한 것이다.

**표 4.** 팀의 원칙 층과 가까운 기존 용어

| 용어 | 가리키는 대상 | 팀의 방식에서 해당하는 부분 | 출처 |
|---|---|---|---|
| 디자인 콘셉트(design concept), 핵심 디자인 아이디어(core design idea) | 설계 초기에 결과를 미리 그려 보게 하고 이후 과정을 조절하는 압축된 지도 원리 | 한 문장의 콘셉트와 그 설명 | [31] |
| 디자인 원칙(design principles) | 디자인 결정의 틀을 정하고 팀 사이 결정의 일관성을 돕는 가치 진술 | 키워드와 '하지 않을 것' | [28] |
| 디자인 근거(design rationale) | 설계 결정의 이유를 명시적으로 기록한 것 | 시안의 각 결정에 붙이는 이유 | [27] |
| 디자인 언어(design language) | 여러 제품의 재료, 색, 형태, 패턴, 배치를 일관되게 이끄는 전체 체계나 양식 | 콘셉트가 토큰과 컴포넌트로 구현된 결과 | [29] |
| 디자인 브리프(design brief) | 디자이너가 고객과 협의해 만드는, 범위와 기능과 미감과 일정과 예산을 담은 프로젝트 문서 | 콘셉트를 만들 때의 입력 | [30] |

가장 가까운 것은 디자인 콘셉트다. Krzywinski와 Bongard는 문제가 잘 정의되지 않은 설계 과정에서 처음으로 굳어지는 지식 단위를 핵심 디자인 아이디어라 부르고, 이것이 결과를 예상하게 하면서 설계 과정의 흐름을 조절하는 압축된 지도 원리로 작동한다고 설명한다[31]. 팀이 화면을 그리기 전에 적는 한 문장이 정확히 이 역할을 한다. 다만 디자인 콘셉트는 실무와 교육에서 널리 쓰이는 말이지만 연구 문헌에서 정의가 하나로 고정되어 있지는 않다. 이에 비해 디자인 원칙과 디자인 근거는 정의가 비교적 분명하다. Nielsen Norman Group은 디자인 원칙을 디자인 결정의 틀을 정하고 같은 제품을 다루는 팀들의 결정을 일관되게 돕는 가치 진술로 정의한다[28]. 디자인 근거는 설계 결정의 이유를 명시적으로 기록한 것을 가리키며, Kunz와 Rittel의 IBIS(1970), MacLean 등의 QOC(1989)처럼 이유를 질문과 선택지와 기준의 구조로 기록하는 연구 전통을 갖는다[27].

나머지 용어는 범위가 다르다. 디자인 언어는 콘셉트에서 출발해 만들어진 결과로서의 양식을 가리키므로 콘셉트보다 넓고 구체적이다[29]. 디자인 브리프는 범위와 예산까지 담은 프로젝트 문서여서, 콘셉트는 브리프를 읽고 만든 산출물에 가깝다[30]. 마케팅의 브랜드 스토리텔링은 고객에게 전하는 이야기이고, 팀의 콘셉트는 디자인 결정을 내리기 위한 내부 기준이라는 점에서 쓰임이 다르다.

이를 근거로 팀은 문서에서 다음 이름을 쓴다. 한 문장과 그 설명은 디자인 콘셉트(design concept), 콘셉트에서 나온 키워드와 하지 않을 것은 디자인 원칙(design principles), 시안의 각 결정에 붙이는 이유는 디자인 근거(design rationale)라고 적는다. '디자인 스토리'는 기획이나 다른 부서에 콘셉트를 풀어 설명할 때의 말로 남겨 둔다. 이 글도 이하에서는 디자인 콘셉트라는 이름을 쓴다.

### 9.2 원칙 층으로서의 콘셉트

디자인 콘셉트는 화면을 그리기 전에 적는 짧은 문장과 그 설명이며, 색과 형태와 글꼴이 왜 그러한지 말해 준다. 예를 들어 "맑은 바다와 모래사장을 보는 듯한 시원한 느낌"은 휴식과 관련된 서비스에서 나올 법한 콘셉트 문장이다. "새벽 시장처럼 빠르고 활기찬 주문", "잘 정리된 서랍처럼 찾기 쉬운 관리 화면" 같은 문장도 같은 역할을 한다. 이 문장들은 형식의 예시일 뿐이며, 어떤 문장이 맞는지는 서비스마다 새로 정한다.

콘셉트 문서에는 다섯 가지가 들어간다. 한 문장의 콘셉트, 그 콘셉트가 이 서비스에 맞는 이유, 콘셉트를 풀어 쓴 서너 개의 키워드, 색과 형태와 글꼴 각각에 대한 이유, 그리고 하지 않을 것이다. 앞의 두 가지가 콘셉트이고, 키워드와 하지 않을 것이 원칙이며, 색과 형태와 글꼴의 이유가 근거의 출발점이 된다. 하지 않을 것을 적는 이유는 나중의 판단을 쉽게 하기 위해서다. 온라인 주문 서비스의 콘셉트가 "빠르고 활기찬 주문"이라면, "결제 단계에서 장식적인 애니메이션을 넣지 않는다"는 항목이 그 방향을 구체적으로 보여 준다. 키워드가 다섯 개를 넘으면 서로 충돌하기 시작하므로 서너 개로 줄인다.

### 9.3 화면보다 콘셉트를 먼저 보인다

디자이너는 기획에게 화면 시안을 보여 주기 전에 콘셉트를 먼저 보여 준다. 콘셉트 문장과 키워드, 그리고 그것을 표현할 대표 색과 글꼴과 형태의 견본을 한 장에 담아 합의를 받는다. 이 단계에서 기획이 "우리 서비스는 빠름보다 신뢰가 중요하다"고 답한다면, 화면을 하나도 그리지 않은 상태에서 방향을 바꿀 수 있다. 화면이 수십 장 그려진 뒤에 같은 말을 듣는 것과 비교하면 비용 차이가 크다.

콘셉트가 합의되면 화면 시안은 콘셉트를 근거로 설명된다. "이 표의 행 간격을 넓게 둔 것은 '찾기 쉬운'이라는 키워드 때문입니다"처럼 각 결정에 이유가 붙는다. 팀은 이 이유를 시안의 주석이나 결정 기록에 디자인 근거로 남긴다. 이유가 붙은 결정은 기획이 동의하지 않을 때도 논의의 대상이 결정 자체가 아니라 이유가 된다.

### 9.4 피드백의 수준이 바뀐다

콘셉트가 없는 디자인은 세부에 대한 피드백을 부른다. 승인하는 사람이 판단할 기준이 화면 자체밖에 없으므로 "제목을 더 크게", "이 파란색을 조금 진하게" 같은 요청이 나온다. 이런 요청을 하나씩 반영하면 처음의 위계와 균형이 조금씩 무너지고, 몇 차례 수정 뒤에는 누구의 의도도 담기지 않은 화면이 남는다. 반대로 콘셉트가 있으면 피드백이 큰 그림에 대한 질문으로 바뀐다. "이 콘셉트가 우리 서비스에 맞는가", "키워드 중 '활기찬'이 우리 사용자층에 맞는가" 같은 질문이다. 이런 피드백은 콘셉트를 고치고, 고쳐진 콘셉트를 따라 화면 전체가 일관되게 바뀐다. 표 5는 두 종류의 피드백을 비교한 것이다.

**표 5.** 세부 피드백과 콘셉트 피드백의 비교

| 구분 | 세부 피드백 | 콘셉트 피드백 |
|---|---|---|
| 전형적인 문장 | "제목을 더 크게 해 주세요" | "이 서비스에는 활기보다 차분함이 맞을 것 같습니다" |
| 판단 기준 | 개인의 취향, 화면 한 장 | 합의된 콘셉트와 키워드 |
| 반영 범위 | 지적된 요소 하나 | 콘셉트를 따라 전체 화면 |
| 반복될 때의 결과 | 위계와 균형이 무너짐 | 방향이 다듬어짐 |
| 디자이너의 대응 | 그대로 반영하거나 설득 | 콘셉트를 고치고 다시 적용 |

세부 피드백이 모두 나쁜 것은 아니다. 오탈자나 잘린 문구, 대비 부족처럼 명백한 결함에 대한 지적은 세부여도 바로 반영한다. 문제가 되는 것은 취향에 근거한 세부 요청이 방향 없이 쌓이는 경우다. 이때 디자이너는 요청을 거절하기보다 "이 요청은 콘셉트의 어느 부분과 관련이 있는가"를 되물어 논의를 콘셉트 수준으로 옮긴다.

### 9.5 콘셉트가 디자인을 이끈 사례

이 방식에는 선례가 있다. Google은 2014년 Material Design 사양의 첫 원칙으로 "Material is the metaphor"를 두고, 화면의 물질이 종이와 잉크에 대한 연구에서 영감을 얻었다고 설명했다[9]. 그림자와 겹침과 움직임에 대한 이후의 결정은 모두 이 은유에서 나왔다. 은유가 있었기 때문에 그림자에 대한 논의는 "그림자를 조금 줄이자"가 아니라 "이것이 종이가 겹친 것처럼 보이는가"라는 질문으로 진행될 수 있었다.

규모가 작은 제품에서도 같은 장치를 볼 수 있다. 미국의 달걀 브랜드 Happy Egg의 웹사이트는 "happy hen. happy egg."라는 한 문장을 중심으로 짜여 있다(그림 11)[23]. 문구에서는 이 문장이 가장 큰 제목으로 쓰이고, 바로 위 띠의 "free range eggs from happy hens"와 그 아래 세 아이콘의 설명인 '돌보는 가족 농장', '밖에서 지내는 행복한 닭', '맛있는 주황색 노른자'가 문장을 풀어 쓴 키워드 역할을 한다. 'Find Happy', 'Crack Open Happy', 'Add some happy to your day'처럼 버튼과 제목도 같은 단어를 되풀이한다. 색은 노른자를 떠올리게 하는 노랑에서 주황, 빨강으로 이어지는 범위에 집중되어 있고, 띠의 경계는 직선이 아니라 둥근 물결로 처리되어 있다. 제목은 둥근 획의 소문자 산세리프로 적혀 부드러운 인상을 주며, 사진 틀에도 주황색 그림자 면이 붙어 같은 색 범위를 반복한다.

![그림 11. Happy Egg 웹사이트의 첫 화면 아래 부분. 콘셉트 문장이 제목이 되고, 세 아이콘이 그 문장을 풀어 쓴 키워드가 된다. 띠의 경계는 물결 모양이다. (출처: happyegg.com, 2026-10-08 캡처, 할인 팝업을 닫은 상태)](Figures/ds_ex_8_happyegg_story.png)

콘셉트는 컴포넌트의 모양에까지 내려간다. 화면 오른쪽 위의 'Find Happy' 버튼은 둥근 사각형이 아니라 아래쪽이 홈으로 나뉜 달걀 상자(carton)의 윤곽을 하고 있다(그림 12의 왼쪽). 'taste the difference' 영역은 노른자 색을 4부터 13까지의 단계로 늘어놓고, 연한 노른자를 'Sad Eggs', 짙은 주황 노른자를 'Happy Eggs'로 이름 붙인 뒤 제품 상자의 색과 연결한다(그림 12의 오른쪽). 이 단계표 아래의 작은 상자 아이콘도 버튼과 같은 상자 윤곽을 쓴다. 문구, 색, 형태, 컴포넌트가 모두 "행복한 닭이 낳은 노른자가 진한 달걀"이라는 한 가지 설명으로 돌아가므로, 이 사이트의 어떤 요소에 대해서도 "왜 이 모양인가"라는 질문에 같은 답을 할 수 있다. 콘셉트로 운영되는 디자인이 도달하려는 상태가 이것이다.

![그림 12. 달걀 상자 모양의 'Find Happy' 버튼(왼쪽)과 노른자 색 단계표(오른쪽). 단계표 아래의 상자 아이콘도 버튼과 같은 윤곽을 쓴다. (출처: happyegg.com, 2026-10-08 캡처, 두 영역을 필자가 한 장으로 배치)](Figures/ds_ex_9_happyegg_details.png)

Airbnb의 2014년 리브랜딩은 콘셉트가 회사 차원의 정체성 전체를 다시 짠 사례다. Airbnb의 공식 연표는 2014년 7월 16일 리브랜딩과 함께 소속감의 상징으로 Bélo를 소개했다고 기록하며, 공동 창업자들의 글은 "모든 사람이 어디에서나 소속될 수 있는 세상"을 회사의 비전으로 적는다[24]. 작업을 맡은 DesignStudio는 'belong anywhere'라는 브랜드 원칙에서 Bélo라는 상징을 만들었고, 이 상징은 팔을 머리 위로 든 사람, 위치 표시, 뒤집힌 하트의 세 가지, 곧 사람과 장소와 사랑을 나타내면서 A 자를 닮도록 설계되었다[25]. 함께 쓰는 글꼴은 로마자에 익숙하지 않은 사용자도 쉽게 읽도록 단순한 것으로 골랐고, 누구나 온라인 도구로 상징을 자기 식으로 바꿔 만들 수 있게 했다[25]. 웹 화면은 배치를 단순하게 바꾸고 같은 구성을 모바일 앱에 옮겨 일관성을 맞추었다[25]. 당시 DesignStudio의 책임자는 Airbnb가 그때까지 브랜드를 "디자인 언어로서 어떻게 작동하는지" 생각해 본 적이 없었다고 말했는데[25], 이는 콘셉트가 먼저 정해지고 디자인 언어가 그 뒤에 만들어진다는 9.1절의 구분과 같은 순서다.

국내 사례로는 배달의민족의 글꼴이 있다. 운영사인 우아한형제들은 2012년 한나체를 시작으로 거의 해마다 글꼴을 만들어 공개해 왔는데, 각 글꼴의 출처를 오래된 간판에서 찾는다[26]. 한나체는 아크릴 판 위에 시트지를 붙여 칼로 잘라낸 1960~70년대 간판을, 주아체는 붓으로 직접 그린 손글씨 간판을, 도현체는 작도 후 아크릴판을 잘라 만든 옛 간판을, 을지로체는 무명의 간판 글씨 장인이 그린 을지로 일대 가게들의 간판을 바탕으로 만들었다고 소개한다(그림 13)[26]. 한나체 Pro는 잘 쓰이지 않는 글자 조합을 음식 그림으로 바꾸어, 타이핑하다 보면 음식 그림이 나타나도록 했다[26]. 동네 가게의 간판과 음식이라는 일관된 소재가 글꼴이라는 한 요소를 통해 브랜드 전체의 말투를 정한 경우다.

![그림 13. 우아한형제들 글꼴 페이지의 을지로체와 한나체 Pro 소개. 을지로체는 을지로 일대의 간판을, 한나체 Pro는 음식 그림이 숨은 글꼴이라는 설명과 함께 보인다. (출처: woowahan.com/fonts, 2026-10-08 캡처)](Figures/ds_ex_10_baemin_fonts.png)

세 사례는 규모와 범위가 다르지만 공통점이 있다. 짧은 문장이나 소재 하나가 먼저 정해지고, 색과 형태와 글꼴과 문구가 그것을 근거로 설명된다. 팀이 다루는 서비스는 이들보다 작고 시간도 짧으므로 상징이나 전용 글꼴을 새로 만들 일은 드물다. 대신 같은 원리를 토큰 값과 컴포넌트의 선택과 문구의 범위 안에서 적용한다.

### 9.6 콘셉트도 시스템 안에 있다

콘셉트는 디자인 시스템을 벗어날 근거가 되지 않는다. 콘셉트를 표현하는 수단은 토큰의 값, 컴포넌트의 선택과 배치, 여백과 위계이며, 시스템에 없는 컴포넌트가 필요하다면 8장의 커스텀 표시와 공수 추정 절차를 거친다. Happy Egg의 달걀 상자 버튼처럼 모양이 특별한 컴포넌트는 팀의 기준으로는 커스텀 요소에 해당하며, 승인 전에 구현 기간을 추정해 기획에게 제시해야 한다. 접근성 규칙도 그대로 적용된다. "옅고 부드러운 느낌"이라는 콘셉트가 본문 글자의 대비를 4.5:1 아래로 낮추는 근거가 될 수는 없다[12]. 콘셉트가 시스템과 충돌할 때 디자이너는 콘셉트를 지키는 다른 표현을 찾고, 그래도 어렵다면 그 사실을 기획에게 알리고 콘셉트를 조정한다.

## 10. 결론

이 글은 기획이 디자인을 승인한 뒤 개발하는 소규모 팀이 승인된 디자인의 구현 가능성을 지키기 위해 모든 서비스에 같게 쓰는 방법을 정리했다. 팀은 디자인 시스템을 새로 만들지 않고 웹에서는 shadcn/ui와 Lucide를, Android에서는 Material 3와 Material Symbols를, iOS에서는 Human Interface Guidelines와 SF Symbols를 채택하며, 세 플랫폼을 Figma Variables의 세 단계 토큰과 아이콘 대응표로 잇는다. 7장에서 본 것처럼 이 선택에서는 짧은 코드가 곧바로 공식 예제와 같은 화면이 되므로, 디자이너는 양쪽이 아는 컴포넌트로만 디자인하고 시스템 밖의 요소는 승인 전에 표시하고 리드 개발자가 공수를 추정한다. 팀이 '디자인 스토리'라고 불러 온 원칙 층은 표준 용어가 아니므로, 문서에서는 디자인 콘셉트, 디자인 원칙, 디자인 근거로 나누어 적는다. 디자인은 콘셉트에서 출발해 피드백이 방향에 대해 이루어지도록 한다. 이 방법에는 대응표 관리, 가져온 시안의 재작업, 표현의 제약이라는 비용이 따르며, 팀은 이 비용을 승인 이후의 재작업보다 작은 것으로 판단한다.

## 참고문헌

[1] Fessenden, T. (2021). Design Systems 101. Nielsen Norman Group. https://www.nngroup.com/articles/design-systems-101/

[2] Kholmatova, A. (2017). Design Systems: A Practical Guide to Creating Design Languages for Digital Products. Smashing Media. https://www.smashingmagazine.com/design-systems-book/

[3] Frost, B. (2016). Atomic Design, Chapter 2: Atomic Design Methodology. Brad Frost Web. https://atomicdesign.bradfrost.com/chapter-2/

[4] Curtis, N. (n.d.). A Design System isn't a Project. It's a Product, Serving Products. EightShapes, Medium. https://medium.com/eightshapes-llc/a-design-system-isn-t-a-project-it-s-a-product-serving-products-74dcfffef935

[5] Salesforce (n.d.). Learn How and Why We Developed SLDS. Lightning Design System Basics, Trailhead. https://trailhead.salesforce.com/content/learn/modules/lightning-design-system-basics/learn-how-and-why-we-developed-slds

[6] Anne, J. (2019). Smashing Podcast Episode 3 With Jina Anne: What Are Design Tokens?. Smashing Magazine. https://www.smashingmagazine.com/2019/11/smashing-podcast-episode-3/

[7] W3C Design Tokens Community Group (2025). Design Tokens Format Module 2025.10, Final Community Group Report. https://www.designtokens.org/TR/2025.10/format/

[8] Google (n.d.). Material Theming: Reference, System and Component Tokens. Material Web. https://material-web.dev/theming/material-theming/

[9] Google (2014). Material Design: Introduction, Principles. Archived copy (2016). https://webarchive.library.unt.edu/web/20160706101945/http://www.google.com/design/spec/material-design/introduction.html

[10] shadcn (2026). shadcn/ui Documentation: Introduction, Theming, Changelog. https://ui.shadcn.com/docs

[11] Android Developers (n.d.). Material Design 3 in Compose. Google. https://developer.android.com/develop/ui/compose/designsystems/material3

[12] W3C (2024). Web Content Accessibility Guidelines (WCAG) 2.2, Success Criterion 1.4.3 Contrast (Minimum). W3C Recommendation. https://www.w3.org/TR/WCAG22/#contrast-minimum

[13] Slack, C. (2019). Measuring the Value of Design Systems. Figma Blog. https://www.figma.com/blog/measuring-the-value-of-design-systems/

[14] MUI (2021). Material Design 3 (Material You) support, Issue #29345. GitHub. https://github.com/mui/material-ui/issues/29345

[15] IBM (n.d.). What is Carbon?. Carbon Design System. https://carbondesignsystem.com/all-about-carbon/what-is-carbon/

[16] shadcn (2026). shadcn/ui: Card, Chart 문서와 Charts, Dashboard 예제. https://ui.shadcn.com/docs/components/chart

[17] shadcn (2026). shadcn-ui/ui, apps/v4/registry/config.ts (DEFAULT_CONFIG). GitHub. https://github.com/shadcn-ui/ui/blob/main/apps/v4/registry/config.ts

[18] Lucide Contributors (2026). Lucide Icons. Lucide. https://lucide.dev/icons

[19] Google (n.d.). Material Symbols and Icons. Google Fonts. https://fonts.google.com/icons

[20] Android Developers (n.d.). Material icons. Google. https://developer.android.com/develop/ui/compose/graphics/images/material

[21] Android Developers (n.d.). Card, Chip, Button. Compose Components. Google. https://developer.android.com/develop/ui/compose/components/card

[22] Android (n.d.). Now in Android App. GitHub. https://github.com/android/nowinandroid

[23] The Happy Egg Co. (n.d.). Happy Egg. https://happyegg.com

[24] Airbnb (2018). The Airbnb Story Timeline. Airbnb Newsroom. https://news.airbnb.com/wp-content/uploads/sites/4/2018/08/The-Airbnb-Story-Timeline-EN-GLOBAL.pdf

[25] Dezeen (2014). Airbnb rebrand by DesignStudio aims for visual consistency. Dezeen. https://www.dezeen.com/2014/07/16/airbnb-rebrand-designstudio-logo-belo/

[26] 우아한형제들 (n.d.). 글꼴. https://www.woowahan.com/fonts

[27] Wikipedia contributors (2026). Design rationale. Wikipedia. https://en.wikipedia.org/wiki/Design_rationale

[28] Rosala, M. (2020). Design Principles 101. Nielsen Norman Group. https://www.nngroup.com/videos/design-principles-101/

[29] Wikipedia contributors (2026). Design language. Wikipedia. https://en.wikipedia.org/wiki/Design_language

[30] Wikipedia contributors (2026). Design brief. Wikipedia. https://en.wikipedia.org/wiki/Design_brief

[31] Krzywinski, J., & Bongard, K. (2007). Core Design Idea (CDI) as Nucleus for Individual, Innovative Design Solutions. IASDR 2007, The Hong Kong Polytechnic University. https://www.sd.polyu.edu.hk/iasdr/proceeding/papers/core%20design%20idea%20(cdi)%20as%20nucleus%20for%20individual,%20innovative%20design%20solutions.pdf

[32] Apple (n.d.). Human Interface Guidelines. Apple Developer. https://developer.apple.com/design/human-interface-guidelines

[33] Apple (n.d.). Color; Typography. Human Interface Guidelines. Apple Developer. https://developer.apple.com/design/human-interface-guidelines/color

[34] Apple (n.d.). SF Symbols. Apple Developer. https://developer.apple.com/sf-symbols/
