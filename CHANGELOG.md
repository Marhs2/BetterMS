# 변경 로그

버전마다 달라진 것을 새 버전부터 적습니다. 형식은 [Keep a Changelog](https://keepachangelog.com/ko/1.1.0/)를 따릅니다.

## [0.4.8] - 2026-12-29

### 변경
- CSV: 큰 파일을 여는 시간이 3분의 1로 줄고, 메모리를 4분의 1쯤 덜 씁니다. (50MB 파일 기준)
- Excel: 큰 시트의 메모리를 30%쯤 덜 씁니다. (50만 칸 기준)
- 한글: 긴 문서를 여는 동안 쓰는 메모리를 4분의 1쯤 줄이고, 조금 더 빨리 엽니다.
- Word, PowerPoint: 메모리를 조금 덜 씁니다.

## [0.4.7] - 2026-12-29

### 변경
- 받는 파일이 간단해집니다. 자동 업데이트에 쓰는 서명 파일(`.sig`)을 다음 버전부터 릴리즈에 올리지 않습니다.
- 0.4.6 이하에서 이 버전을 건너뛰면 자동으로 바뀌지 않고 받는 곳만 알려 줍니다. 한 번 직접 설치하면 다시 자동으로 바뀝니다.

## [0.4.6] - 2026-12-29

### 변경
- 받는 파일, 앱 파일, Windows 설치 폴더의 이름도 Papertab으로 바뀌었습니다. 전에 설치한 앱은 자동 업데이트로 그대로 이어지고, 바탕 화면과 작업 표시줄의 바로 가기도 새 파일을 엽니다.
- Mac: 자동 업데이트로 받은 앱은 한 번 켰다 끄면 파일 이름이 `BetterMS.app`에서 `Papertab.app`으로 바뀝니다.
- 전에 설치한 앱이 찾을 수 있게 이 버전만 옛 이름(`BetterMS-native`)의 파일도 함께 올립니다. 내용은 같습니다.

## [0.4.5] - 2026-12-29

### 변경
- 프로그램 이름이 BetterMS에서 **Papertab**으로 바뀌었습니다. 창 제목, 메뉴, 바로 가기, 설치된 프로그램 목록에 새 이름이 보입니다.
- 최근 문서, 설정, 자동 업데이트는 그대로 이어집니다. 받는 파일 이름과 설치 폴더는 바뀌지 않습니다.
- Word: 변경 내용을 기록할 때 이름을 Papertab으로 적습니다. 전에 BetterMS로 적은 것도 이어서 고칠 수 있습니다.

## [0.4.4] - 2026-12-29

### 추가
- 받아 둔 새 버전을 앱을 끌 때 자동으로 바꿉니다. 다음에 켜면 새 버전입니다. 설정에서 끌 수 있습니다.

### 변경
- 새 버전을 하루에 한 번이 아니라 앱을 켤 때마다, 켜 둔 동안에는 6시간마다 찾습니다.
- 이미 알린 새 버전을 되풀이해 알리지 않습니다.

### 수정
- Windows: 설치하는 도중에 컴퓨터가 꺼져도 쓰던 앱이 남습니다.

## [0.4.3] - 2026-12-29

### 수정
- Excel: 필터가 표 중간의 빈 줄에서 멈춰 아래쪽 자료가 걸러지지 않던 문제
- Excel: 필터를 저장한 뒤 아래에 더한 자료가 걸러지지 않던 문제
- Excel: 표 전체를 고르고 필터를 켜도 일부만 걸리던 문제
- Excel: 필터 단추를 마우스로 열고 값을 치면 골라 둔 칸의 값이 바뀌던 문제

### 제거
- Mac: Intel Mac용 빌드. 이제 Apple Silicon(M1 이상)에서만 돕니다.

## [0.4.2] - 2026-12-29

### 추가
- 자동 업데이트. 새 버전을 찾아 받아 두고, 누르면 바꾼 뒤 보던 문서를 다시 엽니다.
- 받은 파일의 서명을 확인해, 맞지 않으면 설치하지 않습니다.
- Windows 무설치판(portable)은 새 버전이 나왔다고 알리고 받는 곳을 엽니다.

0.4.1은 파일 없이 게시되어 0.4.2가 대신합니다.

## [0.4.0] - 2026-12-29

### 추가
- Word·한글: 표 칸 합치기와 나누기, 배경색, 테두리
- Word·한글: 용지 크기와 여백, 머리글·바닥글, 쪽 번호, 메모
- Word·한글: 서식, 표, 그림을 그대로 붙여넣기
- Word: 변경 내용 기록과 반영
- Excel: 피벗 테이블, 차트, 조건부 서식, 드롭다운 목록, 메모
- PowerPoint: 발표자 노트, 도형 회전·줄 맞추기·묶기, 화면 전환, 애니메이션
- PDF: 암호가 걸린 문서 열기, 형광펜, 밑줄, 취소선, 메모
- 한글: 옛 형식(hwp) 고치기. 메모, 쪽 번호, 새 머리말은 hwpx에서만 됩니다.
- 옛 Office 파일(doc, xls, ppt) 열기
- 텍스트와 Markdown 고치기

### 변경
- Excel: 틀 고정과 필터를 파일에 저장합니다.

## [0.3.0] - 2026-12-28

### 추가
- 새 Word, Excel, PowerPoint, 한글 문서 만들기
- 찾아 바꾸기
- 저장하지 않고 꺼진 문서 되살리기
- 링크 넣기, 고치기, 빼기
- 한글(hwpx) 고치기: 글, 글자·문단 서식, 스타일, 목록, 표
- Word·한글: 그림 넣기, 크기 바꾸기
- Excel: 그림 넣기, 복사, 붙여넣기, 앞뒤 순서
- Excel: 그림·도형·차트 옮기기, 크기 바꾸기, 지우기

### 수정
- Excel: 그림 위 글상자와 큰 제목의 글자가 잘리던 문제
- Excel: 테두리가 있는 표의 글이 옆 칸으로 넘치던 문제

## [0.2.0] - 2026-12-28

### 추가
- Word 고치기: 글, 글자·문단 서식, 스타일, 표, 쪽 나누기
- Excel 고치기: 값, 수식, 서식, 행·열·시트 추가와 삭제, 정렬, csv
- PowerPoint 고치기: 글, 도형, 표, 그림, 슬라이드 추가·복제·삭제·순서

## [0.1.0] - 2026-12-28

WebView2 없이 도는 네이티브 버전의 첫 시험판입니다. 보기만 됩니다.

### 추가
- Windows와 Mac에서 Word, Excel, PowerPoint, 한글, PDF, 텍스트, Markdown, 그림을 탭으로 열기
- 나란히 보기, 찾기, 인쇄와 PDF로 저장, 최근 문서
- PowerPoint: 발표 화면, 발표자 보기, 영상과 소리 재생
- Excel: 정렬, 필터, 틀 고정
- 암호가 걸린 Office 문서 열기

## 이전 Windows 버전 (WebView2)

보기 전용 버전입니다. 버전 번호를 따로 셉니다.

### [v0.2.0] - 2026-12-25

- 추가: 한글 문서(hwp, hwpx) 열기, 나란히 보기, 찾은 결과 목록, 인쇄와 PDF 저장, 발표자 보기
- 추가: Excel 정렬과 필터, Word 메모와 바뀐 곳 보기, 암호가 걸린 문서 열기
- 변경: 큰 파일을 더 빨리 엽니다.

### [v0.1.0] - 2026-12-24

- 추가: Word, Excel, PowerPoint, PDF를 한 창에서 탭으로 보기

[0.4.8]: https://github.com/Marhs2/Papertab/compare/native-v0.4.7...native-v0.4.8
[0.4.7]: https://github.com/Marhs2/Papertab/compare/native-v0.4.6...native-v0.4.7
[0.4.6]: https://github.com/Marhs2/Papertab/compare/native-v0.4.5...native-v0.4.6
[0.4.5]: https://github.com/Marhs2/Papertab/compare/native-v0.4.4...native-v0.4.5
[0.4.4]: https://github.com/Marhs2/Papertab/compare/native-v0.4.3...native-v0.4.4
[0.4.3]: https://github.com/Marhs2/Papertab/compare/native-v0.4.2...native-v0.4.3
[0.4.2]: https://github.com/Marhs2/Papertab/compare/native-v0.4.0...native-v0.4.2
[0.4.0]: https://github.com/Marhs2/Papertab/compare/native-v0.3.0...native-v0.4.0
[0.3.0]: https://github.com/Marhs2/Papertab/compare/native-v0.2.0...native-v0.3.0
[0.2.0]: https://github.com/Marhs2/Papertab/compare/native-v0.1.0...native-v0.2.0
[0.1.0]: https://github.com/Marhs2/Papertab/releases/tag/native-v0.1.0
[v0.2.0]: https://github.com/Marhs2/Papertab/compare/v0.1.0...v0.2.0
[v0.1.0]: https://github.com/Marhs2/Papertab/releases/tag/v0.1.0
