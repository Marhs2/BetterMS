# BetterMS

Word, Excel, PowerPoint, 한글 문서를 한 창에서 탭으로 여는 Windows 뷰어입니다. 문서를 해석하고 배치하는 엔진은 Rust로 직접 만들었고, 창은 Tauri 2가 맡습니다. Office나 한글이 없어도 열립니다.

보기 전용입니다. 파일을 고치지 않고, 여는 동안 잠그지 않습니다. 문서는 이 PC 안에서만 읽고 광고와 로그인이 없습니다.

## 설치

[Releases](https://github.com/Marhs2/BetterMS/releases/latest)에서 `x64-setup.exe`를 받아 실행합니다. 설치하지 않으려면 `x64-portable.zip`을 풀어 `betterms.exe`를 실행합니다.

## 열 수 있는 파일

| 종류 | 확장자 | 보여주는 것 |
|---|---|---|
| Word | docx docm dotx | 쪽 나눔, 머리글·바닥글, 목차, 목록, 표, 그림, 도형, 수식, 각주, 바뀐 곳과 메모 |
| Excel | xlsx xlsm xltx csv tsv | 표시 형식, 조건부 서식, 틀 고정, 병합, 차트, 표 스타일, 메모, 링크 |
| PowerPoint | pptx pptm ppsx potx | 마스터·레이아웃, 도형 187종, 차트, 표, 수식, SmartArt, 노트, 메모, 차례로 나타나는 개체, 영상·소리 |
| 한글 | hwp hwpx | 배포용 문서, 표와 셀 병합, 도형·글상자, 다단, 머리말·꼬리말, 쪽 번호, 수식, 각주·미주 |
| 그 밖 | pdf png jpg gif webp bmp svg txt log md json xml | |

암호가 걸린 docx, xlsx, pptx는 암호를 물어봅니다.

아직 안 되는 것: 옛 형식(doc, xls, ppt, 한글 97), EMF·WMF 그림, 스파크라인, 수식이나 다른 칸을 보는 조건부 서식과 빈 칸·오류·날짜·아이콘 조건부 서식, 칸에 맞춰 글자를 줄이는 서식, 클릭한 개체에 반응하는 슬라이드 애니메이션. 각주는 쪽마다가 아니라 문서 끝에 모입니다. 계산된 값이 저장되지 않은 수식은 수식 그대로 보입니다.

## 할 수 있는 것

- 어디서나: 나란히 보기, 전체 찾기(결과 목록과 스크롤 막대 표시), 인쇄와 PDF 저장, 보던 자리 기억, 바뀐 파일 다시 불러오기, 같은 폴더의 다음 파일로 넘기기, 종이 색(흰색, 미색, 회색, 어둡게). PDF는 내장 뷰어가 보여 주므로 결과 목록, 자리 기억, 종이 색이 없고, 슬라이드와 그림의 색은 바꾸지 않습니다.
- 시트: 원본을 건드리지 않는 정렬과 필터, 열 너비 맞춤, 행을 목록으로 보기, 고른 칸의 합계·평균, 숨은 시트와 행 보기
- Word: 바뀐 곳과 메모 켜고 끄기, 각주 말풍선, 두 쪽씩 보기, 읽기 화면
- 발표: 발표자 보기(다음 슬라이드, 노트, 시계), 펜과 레이저 포인터, 슬라이드 고르기, 검은 화면과 흰 화면, 유인물 인쇄

## 단축키

`Ctrl+K`를 누르면 기능, 열린 탭, 최근 문서를 이름이나 초성으로 찾습니다. `F1`에 공통 단축키와 지금 문서의 단축키가 모두 나옵니다.

| 키 | 동작 |
|---|---|
| Ctrl+O | 파일 열기 |
| Ctrl+W, Ctrl+Shift+T | 탭 닫기, 닫은 탭 다시 열기 |
| Ctrl+Tab, Ctrl+1~9 | 탭 옮기기 |
| Ctrl+`\` | 나란히 보기 |
| Ctrl+F, F3 | 찾기, 다음 결과 |
| Ctrl+P | 인쇄 또는 PDF로 저장 |
| Ctrl+휠, Ctrl+`+` `-` `0` | 확대, 축소, 원래 크기 |
| Alt+PgDn, Alt+PgUp | 같은 폴더의 다음, 이전 파일 |
| F5, Alt+F5 | 발표, 발표자 보기로 발표 |
| F9 | Word와 한글 문서를 읽기 편하게 보기 |

## 빌드

Windows에서 [Rust](https://rustup.rs)(MSVC)와 [Bun](https://bun.sh)을 설치한 뒤:

```
cargo test
bunx --bun @tauri-apps/cli@2 build
```

`target/release/betterms.exe`와 `target/release/bundle/nsis/`의 설치 파일이 나옵니다. GitHub에 올리면 Actions의 `Windows` 작업이 같은 파일을 만들어 `BetterMS`라는 이름으로 붙여 둡니다. `Cargo.toml`의 버전과 같은 `v0.1.0` 꼴의 태그를 올리면 릴리즈까지 만듭니다.

화면만 고칠 때는 어느 OS에서나 `cargo run --example serve`를 실행하고 `http://127.0.0.1:4173/?open=<파일 경로>`를 엽니다. 화면 시험은 `node tests/ui/run.js`로 돌립니다(Playwright와 Chromium 필요).

## 구조

- `src/lib.rs`: 요청 하나를 받아 응답을 돌려주는 엔진의 입구
- `src/docx.rs` `src/xlsx.rs` `src/pptx.rs` `src/hwp5.rs` `src/hwpx.rs`: 형식별 해석 (`src/hwp.rs`는 한글 문서 배치)
- `src/drawing.rs` `src/chart.rs` `src/numfmt.rs` `src/ooxml.rs`: 도형, 차트, Excel 표시 형식, 공통 XML
- `src/shell.rs`: Tauri 창
- `ui/`: 화면

글꼴과 도형 정의의 출처는 [THIRD_PARTY.md](THIRD_PARTY.md)에 있습니다.
