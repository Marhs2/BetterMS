# Papertab

Word, Excel, PowerPoint, 한글, PDF를 한 창에서 탭으로 열고 고치는 Windows·Mac 프로그램입니다. Office나 한글이 없어도 됩니다.

![Papertab에서 엑셀 파일을 연 화면. 위에 Word, 한글, PowerPoint, PDF 문서가 탭으로 함께 열려 있다](assets/readme/excel.webp)

| PowerPoint | 한글과 PDF 나란히 보기 |
|---|---|
| ![슬라이드 목록과 편집 도구가 있는 PowerPoint 화면](assets/readme/powerpoint.webp) | ![왼쪽에 한글 공문, 오른쪽에 PDF 보고서를 놓은 화면](assets/readme/split.webp) |

## 성능

실행 후 문서 내용이 처음 표시될 때까지 걸린 시간입니다.

| 문서 | Papertab | LibreOffice |
|---|---|---|
| Excel, 50만 칸 | **0.50초** | 1.89초 |
| Word, 241쪽 | **0.31초** | 1.55초 |
| PowerPoint, 150장 | **0.25초** | 2.56초 |

메모리는 위의 Word, PowerPoint 문서 기준으로 Papertab 43~73MB, LibreOffice 213 ~ 224MB를 사용합니다.

<sub>Papertab 0.4.6, LibreOffice 26.8.3, 동일한 Windows 서버에서 측정. PC와 문서에 따라 다를 수 있습니다.</sub>

## 설치

[Releases](https://github.com/Marhs2/Papertab/releases)에서 최신 버전을 받습니다.

| 환경 | 파일 |
|---|---|
| Windows 설치용 | `Papertab_버전_x64-setup.exe` |
| Windows 무설치 | `Papertab_버전_x64-portable.zip` |
| Mac (M1 이상) | `Papertab_버전_mac.dmg` |

처음 실행할 때 차단되면 다음과 같이 허용합니다.

- Windows: "추가 정보" → "실행"
- Mac: 시스템 설정 → 개인정보 보호 및 보안 → "그래도 열기"

## 편집 기능

| 종류 | 기능 |
|---|---|
| Word | 서식, 스타일, 표, 그림, 링크, 머리글·바닥글, 메모, 변경 내용 추적 |
| Excel | 수식, 서식, 정렬, 필터, 차트, 피벗 테이블, 조건부 서식, 드롭다운 목록, 메모, 그림 |
| PowerPoint | 도형, 표, 그림, 발표자 노트, 화면 전환, 애니메이션 |
| 한글 | 서식, 스타일, 표, 그림, 링크, 머리말·꼬리말, 메모 |
| PDF | 형광펜, 밑줄, 취소선, 메모 |

그 밖에 나란히 보기, 발표자 보기, 찾아 바꾸기, 자동 복구, 인쇄와 PDF 저장, 어두운 모드, 자동 업데이트를 지원합니다.

## 지원 파일 형식

| 종류 | 확장자 |
|---|---|
| Word | docx docm dotx doc dot |
| Excel | xlsx xlsm xltx xls xlt csv tsv |
| PowerPoint | pptx pptm ppsx potx ppt pps pot |
| 한글 | hwp hwpx |
| 기타 | pdf txt md log json xml |
| 보기 전용 | png jpg gif webp bmp svg |

- doc, xls, ppt를 편집하면 docx, xlsx, pptx로 따로 저장합니다.
- hwp에는 메모와 새 머리말을 넣을 수 없습니다. 배포용이거나 전자 서명한 hwp는 보기만 됩니다.

## 단축키

| 키 | 동작 |
|---|---|
| Ctrl+K | 기능, 탭, 최근 문서 찾기 |
| Ctrl+`\` | 나란히 보기 |
| F5 | 발표 |
| F1 | 모든 단축키 |

Mac에서는 Ctrl 대신 ⌘를 누릅니다.

## 빌드

[Rust](https://rustup.rs)가 필요합니다.

```
# Mac
bash native/mac.sh

# Windows
cd native
cargo build --release
```

[변경 로그](CHANGELOG.md)
