# 함께 들어 있는 외부 자료

| 파일 | 출처 | 라이선스 |
|---|---|---|
| `assets/shapes.xml` | Apache POI 5.4.1의 `presetShapeDefinitions.xml` (공백만 줄임) | Apache-2.0 |
| `ui/pretendard.woff2` | Pretendard Variable | SIL OFL 1.1 (`assets/PRETENDARD-LICENSE.txt`) |

`ui/hwp.ttf`는 외부 글꼴이 아닙니다. 한글의 빈칸 폭을 맞추려고 빈칸 하나만 넣어 `assets/hwp-space.py`로 만든 파일입니다.

Apache POI
Copyright 2003-2025 The Apache Software Foundation
This product includes software developed at The Apache Software Foundation (https://www.apache.org/).
Licensed under the Apache License, Version 2.0: https://www.apache.org/licenses/LICENSE-2.0

Rust 의존성 목록은 `Cargo.lock`에 있습니다. 암호가 걸린 Office 문서는 office-crypto(MIT, https://github.com/udbhav1/office-crypto)로 풉니다.
