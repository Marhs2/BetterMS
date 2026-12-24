# BetterMS

Word, Excel, PowerPoint 문서를 한 창에서 탭으로 여는 Windows 뷰어입니다. 문서를 해석하고 배치하는 엔진은 Rust로 직접 만들었고, 창은 Tauri 2가 맡습니다. Office가 없어도 열립니다.

## 설치

[Releases](https://github.com/Marhs2/BetterMS/releases/latest)에서 `x64-setup.exe`를 받아 실행합니다. 설치하지 않으려면 `x64-portable.zip`을 풀어 `betterms.exe`를 실행합니다.

## 열 수 있는 파일

| 종류 | 확장자 | 보여주는 것 |
|---|---|---|
| Word | docx docm dotx | 쪽 나눔, 머리글·바닥글, 목차, 목록, 표, 그림, 도형, 수식, 각주 |
| Excel | xlsx xlsm xltx csv tsv | 표시 형식, 조건부 서식, 틀 고정, 병합, 차트, 표 스타일, 찾기, 선택 합계 |
| PowerPoint | pptx pptm ppsx potx | 마스터·레이아웃, 도형 187종, 차트, 표, SmartArt, 발표 모드 |
| 한글 | hwp hwpx | 배포용 문서, 표와 셀 병합, 도형·글상자, 다단, 머리말·꼬리말, 쪽 번호, 수식, 각주·미주 |
| 그 밖 | pdf png jpg gif webp bmp svg txt md log json xml | |

보기 전용입니다. 파일을 고치거나 저장하지 않습니다.

아직 안 되는 것: 옛 형식(doc, xls, ppt, 한글 97), 암호가 걸린 파일, EMF·WMF 그림, 수식을 쓰는 조건부 서식, 슬라이드 안의 개체 애니메이션. 각주는 쪽마다가 아니라 문서 끝에 모입니다. 계산된 값이 저장되지 않은 수식은 수식 그대로 보입니다.

## 단축키

| 키 | 동작 |
|---|---|
| Ctrl+O | 파일 열기 |
| Ctrl+W | 탭 닫기 |
| Ctrl+Tab | 다음 탭 |
| Ctrl+휠, Ctrl+`+` `-` `0` | 확대, 축소, 원래 크기 |
| Ctrl+F | 시트에서 찾기 |
| F5 | 발표 시작 (화살표로 넘기고 Esc로 끝냄) |

## 빌드

Windows에서 [Rust](https://rustup.rs)(MSVC)와 [Bun](https://bun.sh)을 설치한 뒤:

```
cargo test
bunx --bun @tauri-apps/cli@2 build
```

`target/release/betterms.exe`와 `target/release/bundle/nsis/`의 설치 파일이 나옵니다. GitHub에 올리면 Actions의 `Windows` 작업이 같은 파일을 만들어 `BetterMS`라는 이름으로 붙여 둡니다. `Cargo.toml`의 버전과 같은 `v0.1.0` 꼴의 태그를 올리면 릴리즈까지 만듭니다.

화면만 고칠 때는 어느 OS에서나 `cargo run --example serve`를 실행하고 `http://127.0.0.1:4173/?open=<파일 경로>`를 엽니다.

## 구조

- `src/lib.rs`: 요청 하나를 받아 응답을 돌려주는 엔진의 입구
- `src/docx.rs` `src/xlsx.rs` `src/pptx.rs`: 형식별 해석
- `src/drawing.rs` `src/chart.rs` `src/numfmt.rs` `src/ooxml.rs`: 도형, 차트, Excel 표시 형식, 공통 XML
- `src/shell.rs`: Tauri 창
- `ui/`: 화면

글꼴과 도형 정의의 출처는 [THIRD_PARTY.md](THIRD_PARTY.md)에 있습니다.
