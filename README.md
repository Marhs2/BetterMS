# Papertab

Word, Excel, PowerPoint, 한글, PDF를 한 창에서 탭으로 열고 고치는 Windows·Mac 프로그램입니다. Office나 한글이 없어도 됩니다.

![Papertab에서 엑셀 파일을 연 화면. 위에 Word, 한글, PowerPoint, PDF 문서가 탭으로 함께 열려 있다](assets/readme/excel.webp)

| PowerPoint | 한글과 PDF 나란히 보기 |
|---|---|
| ![슬라이드 목록과 편집 도구가 있는 PowerPoint 화면](assets/readme/powerpoint.webp) | ![왼쪽에 한글 공문, 오른쪽에 PDF 보고서를 놓은 화면](assets/readme/split.webp) |

## 빠르기

켜서 문서 내용이 처음 보일 때까지 걸린 시간입니다.

| 문서 | Papertab | LibreOffice |
|---|---|---|
| Excel, 작은 표 | **0.13초** | 0.93초 |
| Excel, 50만 칸 | **0.50초** | 1.89초 |
| Word, 241쪽 | **0.31초** | 1.55초 |
| PowerPoint, 150장 | **0.25초** | 2.56초 |
| 한글(hwpx), 183쪽 | **0.76초** | 재지 않음 |
| PDF, 300쪽 | **0.14초** | 재지 않음 |
| csv, 50MB | **1.68초** | 재지 않음 |

메모리도 적게 씁니다. 위의 작은 Excel, Word, PowerPoint 문서를 연 뒤 Papertab은 32~73MB, LibreOffice는 158~224MB를 썼습니다. Windows 설치 파일은 11MB입니다.

<sub>Papertab 0.4.6과 LibreOffice 26.8.3을 같은 Windows 서버(4코어, 메모리 16GB, 그래픽카드 없음)에서 5번씩 잰 가운데 값입니다. Excel 50만 칸은 2번 잰 평균입니다. 컴퓨터와 문서에 따라 다릅니다.</sub>

## 설치

[Releases](https://github.com/Marhs2/Papertab/releases)에서 맨 위 버전의 파일을 받습니다.

| 컴퓨터 | 파일 | 방법 |
|---|---|---|
| Windows 10·11 (64비트) | `Papertab_버전_x64-setup.exe` | 실행해서 설치 |
| Windows, 설치 없이 | `Papertab_버전_x64-portable.zip` | 압축을 풀고 `Papertab.exe` 실행 |
| Mac (M1 이상) | `Papertab_버전_mac.dmg` | 열어서 응용 프로그램 폴더로 옮기기 |

처음 열 때 막히면 이렇게 합니다.

- Mac: 시스템 설정 → 개인정보 보호 및 보안 → "그래도 열기"
- Windows: "추가 정보" → "실행"

예전 이름은 BetterMS입니다. 전에 설치한 앱은 자동 업데이트로 이어집니다. 버전마다 달라진 것은 [변경 로그](CHANGELOG.md)에 있습니다.

## 고칠 수 있는 것

| 종류 | 기능 |
|---|---|
| Word | 글, 글자·문단 서식, 스타일, 표(칸 합치기, 배경색, 테두리), 그림, 링크, 쪽 나누기, 용지와 여백, 머리글·바닥글, 쪽 번호, 메모, 변경 내용 추적, 서식 유지 붙여넣기 |
| Excel | 값, 수식, 서식, 행·열·시트 추가와 삭제, 정렬, 그림 넣기·복사·이동·크기·순서·삭제, 링크, 메모, 드롭다운 목록, 조건부 서식, 차트, 피벗 테이블, 틀 고정, 필터, csv |
| PowerPoint | 글, 도형(회전, 줄 맞추기, 묶기), 표, 그림, 링크, 발표자 노트, 화면 전환, 애니메이션, 슬라이드 추가·복제·삭제·순서 |
| 한글 (hwp, hwpx) | 글, 서식, 스타일, 목록, 표(칸 합치기, 배경색, 테두리), 그림, 링크, 용지와 여백, 머리말·꼬리말, 쪽 번호, 메모, 서식 유지 붙여넣기 |
| PDF | 형광펜, 밑줄, 취소선, 메모 |
| 텍스트, Markdown | 글. Markdown은 읽기 모양과 원문을 오가며 고치기 |

PDF를 빼면 모두 새 문서를 만들고 찾아 바꿀 수 있습니다.

한글의 옛 형식(hwp)에는 메모와 쪽 번호, 새 머리말을 넣을 수 없습니다. 배포용이거나 전자 서명한 hwp와 그림 파일은 보기만 됩니다. 중요한 파일은 복사본으로 고치세요.

## 그 밖의 기능

- **자동 업데이트**: 새 버전을 받아 서명을 확인하고, 앱을 끌 때 바꿉니다. 설정에서 끌 수 있고, `portable.zip`은 받는 곳만 알려 줍니다.
- **자동 복구**: 저장하지 않은 내용은 프로그램이 갑자기 꺼져도 다시 열 때 되살립니다.
- **나란히 보기**: 문서 두 개를 한 창에 놓고 봅니다.
- **발표**: 발표자 보기와 노트, 슬라이드 속 영상과 소리 재생
- **암호 문서**: 암호가 걸린 Word, Excel, PowerPoint, PDF를 암호로 엽니다.
- **인쇄**: 종이로 뽑거나 PDF로 저장합니다.
- **화면**: 어두운 모드와 종이 색

## 열 수 있는 파일

| 종류 | 확장자 |
|---|---|
| Word | docx docm dotx doc dot |
| Excel | xlsx xlsm xltx xls xlt csv tsv |
| PowerPoint | pptx pptm ppsx potx ppt pps pot |
| 한글 | hwp hwpx |
| 그 밖 | pdf png jpg gif webp bmp svg txt log md json xml |

옛 Office 파일(doc, xls, ppt)을 고치면 새 형식(docx, xlsx, pptx)으로 따로 저장하고 원본은 그대로 둡니다. Office 95 이전 파일과 한글 97 이전 파일은 열지 못합니다.

## 단축키

| 키 | 동작 |
|---|---|
| Ctrl+O | 파일 열기 |
| Ctrl+S | 저장 |
| Ctrl+Z | 되돌리기 |
| Ctrl+K | 기능, 탭, 최근 문서 찾기 |
| Ctrl+F | 문서에서 찾기 |
| Ctrl+`\` | 나란히 보기 |
| Ctrl+P | 인쇄, PDF로 저장 |
| F5 | 발표 |
| F1 | 모든 단축키 |

Mac에서는 Ctrl 대신 ⌘를 누릅니다.

## 빌드

[Rust](https://rustup.rs)가 필요합니다.

Mac에서는 앱과 dmg가 `native/target/mac/`에 생깁니다.

```
bash native/mac.sh
```

Windows에서는 `native/target/release/Papertab.exe`가 생깁니다.

```
cd native
cargo build --release
```

보기 전용인 이전 Windows 버전(WebView2)은 [Bun](https://bun.sh)도 설치하고 저장소 맨 위 폴더에서 `bunx --bun @tauri-apps/cli@2 build`로 빌드합니다.
