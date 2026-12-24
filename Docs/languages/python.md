# Python AI 서비스

이 페이지는 상품 추천 API 하나로 Python AI 서비스의 폴더를 설명합니다. 학습된 모델도 데이터베이스처럼 **바깥에 있는 것**으로 다룹니다.

## 먼저 알아둘 말

| Python 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| 모듈 | `.py` 파일 하나 | 파일 하나 |
| 패키지 | 모듈이 든 폴더. import할 때 점으로 잇는다 | 폴더, 네임스페이스 |
| `Protocol` | 구현 없이 약속만 적은 타입 | interface, trait |
| ONNX | 학습된 모델을 담는 파일 형식 | 해당 없음 |

## 폴더

```text
src/
├── recommendation/
│   ├── domain/
│   │   ├── features.py                입력 특징과 그 규칙
│   │   └── ranking.py                 점수를 추천 목록으로 바꾸는 후처리 규칙
│   ├── application/
│   │   ├── score_port.py              "점수를 매겨 달라"는 약속
│   │   └── recommend.py               추천하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   └── http_router.py         HTTP 요청 처리
│   │   └── outbound/
│   │       └── onnx_score_adapter.py  모델을 불러 추론
│   └── infrastructure/
│       └── assembly.py                조립
├── app/
│   └── main.py                        실행 시작점
└── core/                              공통 기본 타입 (필요할 때 만든다)
```

- **AI 코드가 모두 domain에 가지는 않습니다.** 무엇을 입력으로 쓰고 점수를 어떻게 해석하는지는 업무 규칙이라 domain입니다. 모델 파일을 읽고 추론을 돌리는 코드는 adapter/outbound입니다.
- **재학습은 adapter/outbound 안에서 끝납니다.** 입력 특징과 출력의 상품 순서가 같다면 모델 파일만 바꾸면 됩니다. 상품 순서가 바뀌면 `PRODUCTS`도 함께 바꿉니다.
- **import는 컨텍스트 이름부터 적습니다.** `from recommendation.domain...`으로 쓰고 `from src...`로 쓰지 않습니다.

## 코드

### domain: 업무 규칙

```python title="src/recommendation/domain/features.py"
from dataclasses import dataclass


@dataclass(frozen=True)
class CustomerFeatures:
    purchase_count: int
    days_since_last_order: int

    def __post_init__(self) -> None:
        if self.purchase_count < 0 or self.days_since_last_order < 0:
            raise ValueError("횟수와 날짜는 0보다 작을 수 없다")
```

```python title="src/recommendation/domain/ranking.py"
def top_products(scores: dict[str, float], limit: int) -> list[str]:
    return sorted(scores, key=lambda product: scores[product], reverse=True)[:limit]
```

### application: 일의 순서

```python title="src/recommendation/application/score_port.py"
from typing import Protocol

from recommendation.domain.features import CustomerFeatures


class ScorePort(Protocol):
    def score(self, features: CustomerFeatures) -> dict[str, float]: ...
```

```python title="src/recommendation/application/recommend.py"
from recommendation.application.score_port import ScorePort
from recommendation.domain.features import CustomerFeatures
from recommendation.domain.ranking import top_products


class RecommendUseCase:
    def __init__(self, model: ScorePort) -> None:
        self._model = model

    def execute(self, features: CustomerFeatures) -> list[str]:
        return top_products(self._model.score(features), limit=3)
```

### adapter/inbound: 바깥이 먼저 부르는 코드

```python title="src/recommendation/adapter/inbound/http_router.py"
from fastapi import APIRouter
from pydantic import BaseModel, NonNegativeInt

from recommendation.application.recommend import RecommendUseCase
from recommendation.domain.features import CustomerFeatures


class RecommendRequest(BaseModel):
    purchase_count: NonNegativeInt
    days_since_last_order: NonNegativeInt


def create_router(recommend: RecommendUseCase) -> APIRouter:
    router = APIRouter()

    @router.post("/recommendations")
    def handle(request: RecommendRequest) -> list[str]:
        return recommend.execute(
            CustomerFeatures(request.purchase_count, request.days_since_last_order)
        )

    return router
```

### adapter/outbound: 바깥을 부르는 코드

domain 값을 모델이 받는 숫자 배열로 바꾸고, 모델 출력을 다시 상품별 점수로 바꿉니다.

```python title="src/recommendation/adapter/outbound/onnx_score_adapter.py"
import numpy as np
import onnxruntime as ort

from recommendation.domain.features import CustomerFeatures


class OnnxScoreAdapter:
    def __init__(self, model_path: str, products: list[str]) -> None:
        self._session = ort.InferenceSession(model_path)
        self._products = products

    def score(self, features: CustomerFeatures) -> dict[str, float]:
        row = [[features.purchase_count, features.days_since_last_order]]
        name = self._session.get_inputs()[0].name
        output = self._session.run(None, {name: np.array(row, dtype=np.float32)})[0]
        return dict(zip(self._products, output[0].tolist(), strict=True))
```

### infrastructure와 app: 조립과 시작

```python title="src/recommendation/infrastructure/assembly.py"
from fastapi import APIRouter

from recommendation.adapter.inbound.http_router import create_router
from recommendation.adapter.outbound.onnx_score_adapter import OnnxScoreAdapter
from recommendation.application.recommend import RecommendUseCase


def recommendation_router(model_path: str, products: list[str]) -> APIRouter:
    return create_router(RecommendUseCase(OnnxScoreAdapter(model_path, products)))
```

```python title="src/app/main.py"
import os

from fastapi import FastAPI

from recommendation.infrastructure.assembly import recommendation_router

app = FastAPI()
app.include_router(
    recommendation_router(os.environ["MODEL_PATH"], os.environ["PRODUCTS"].split(","))
)
```

`src/`를 import 시작점으로 두고 실행합니다.

```bash
uvicorn app.main:app --app-dir src
```

## 잘못된 의존을 막는 방법

Python은 컴파일 단계에서 폴더 사이의 import를 막지 않습니다. 그래서 bcode가 `import` 문을 읽어 막습니다. domain에서는 표준 라이브러리만 쓸 수 있습니다. `numpy`나 `torch`를 domain에서 import하면 [A08](../harness/rules.md#a08) 위반입니다.

## bcode 설정

`python`에는 서비스가 쓰는 버전을 적습니다. 위반이 있으면 테스트도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

```toml title="archcheck.toml"
contexts = ["recommendation"]

[[root]]
path = "src"
lang = "python"
python = "3.12"
```
