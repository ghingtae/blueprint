---
name: independent-review
description: 머지 전에 다른 회사 모델(Codex, GPT)로 독립 리뷰를 돌린다. 작성자가 아닌 눈이 필요한 리뷰 단계마다 쓴다. "독립 리뷰", "Codex 리뷰" 요청에도 쓴다.
---

# independent-review

작업은 Claude 가 하고 리뷰는 Codex 가 한다. Claude 모델을 바꿔 돌린 리뷰는 독립 리뷰로 세지 않는다.

## 순서

1. 목표 파일을 쓴다. 무엇을 왜 바꿨는지, 이미 확인한 것을 몇 줄로 쓴다. 비밀 값과 고객 데이터는 넣지 않는다.
2. 실행한다. 몇 분 걸리므로 백그라운드로 돌린다.
   ```bash
   scripts/review.sh --repo <레포> --base <기준 커밋> --goal-file <목표 파일> [--out <결과.json>]
   ```
3. 결과 JSON(`merge_ready`, `verdict_reason`, `findings[]`)을 읽는다. 발견마다 직접 확인한다. 맞으면 고치고, 아니면 구체적인 이유를 붙여 기각한다.
4. 고쳤으면 다시 돌린다.
5. 보고에 리뷰어가 Codex 였다는 것, 발견 수, 발견마다의 처리를 쓴다.

## 실패할 때

스크립트가 0 이 아닌 값으로 끝나면 통과가 아니다. 종료 코드 3 은 설치나 로그인 문제이고 4 는 실행 실패다. Claude 리뷰로 대신하지 않는다. `BLOCKED: independent review` 로 두고 원인과 조치를 사람에게 알린다.
