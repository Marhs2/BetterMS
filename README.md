# BetterMS

Word, Excel, PowerPoint, 한글, PDF를 한 창에서 탭으로 여는 Windows 뷰어입니다. Office나 한글이 없어도 열립니다. 보기 전용이라 원본을 고치지 않습니다.

## 설치

[Releases](https://github.com/Marhs2/BetterMS/releases/latest)에서 받습니다.

- `x64-setup.exe`: 설치해서 쓰기
- `x64-portable.zip`: 압축을 풀고 `betterms.exe` 실행

## 열 수 있는 파일

| 종류 | 확장자 |
|---|---|
| Word | docx docm dotx |
| Excel | xlsx xlsm xltx csv tsv |
| PowerPoint | pptx pptm ppsx potx |
| 한글 | hwp hwpx |
| 그 밖 | pdf png jpg gif webp bmp svg txt log md json xml |

doc, xls, ppt, 한글 97 같은 옛 형식은 열지 못합니다.

## 단축키

| 키 | 동작 |
|---|---|
| Ctrl+O | 파일 열기 |
| Ctrl+K | 기능, 탭, 최근 문서 찾기 |
| Ctrl+F | 문서에서 찾기 |
| Ctrl+`\` | 나란히 보기 |
| Ctrl+P | 인쇄, PDF로 저장 |
| F5 | 발표 |
| F1 | 모든 단축키 |

## 빌드

Windows에서 [Rust](https://rustup.rs)(MSVC)와 [Bun](https://bun.sh)을 설치한 뒤 실행합니다.

```
cargo test
bunx --bun @tauri-apps/cli@2 build
```

글꼴과 도형 정의의 출처는 [THIRD_PARTY.md](THIRD_PARTY.md)에 있습니다.
