; 설치 프로그램. 관리자 권한 없이 이 사용자에게만 설치하고, 지금 앱(BetterMS)과 나란히 둘 수 있다.
; cargo build --release 뒤에: makensis -INPUTCHARSET UTF8 -DVERSION=0.1.0 installer.nsi
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include x64.nsh
!include FileFunc.nsh
; "연결 프로그램"에 올릴 확장자 목록(EachExt)을 지금 앱과 함께 쓴다.
!include "..\installer.nsh"

!define NAME "Papertab"
!define EXE "Papertab.exe"
; 이름을 바꾸기 전의 것. 레지스트리 자리로는 계속 써서, 전에 설치한 것을 찾고 골라 둔 기본 앱도 잃지 않는다.
!define ID "BetterMS Native"
!define OLDEXE "betterms-native.exe"
!define PROGID "BetterMS.Native"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"

Name "${NAME}"
OutFile "target\release\Papertab_${VERSION}_x64-setup.exe"
InstallDir "$LOCALAPPDATA\${NAME}"
InstallDirRegKey HKCU "${UNINST}" "InstallLocation"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "FileDescription" "${NAME} Setup"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
; 바탕 화면 바로 가기는 MUI의 "읽어 보기" 칸을 빌려 묻는다.
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DESKTOP)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Desktop
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "English"

LangString DESKTOP ${LANG_KOREAN} "바탕 화면에 바로 가기 만들기"
LangString DESKTOP ${LANG_ENGLISH} "Create a desktop shortcut"
LangString BUSY ${LANG_KOREAN} "${NAME}이 열려 있습니다. 창을 닫은 뒤 [다시 시도]를 누르세요."
LangString BUSY ${LANG_ENGLISH} "${NAME} is open. Close its window, then choose Retry."
LangString FAIL ${LANG_KOREAN} "${NAME}을 설치하지 못했습니다. 창을 모두 닫은 뒤 다시 해 주세요."
LangString FAIL ${LANG_ENGLISH} "${NAME} could not be installed. Close all its windows and try again."
LangString OLD ${LANG_KOREAN} "${NAME}은 64비트 Windows 10 이상에서 쓸 수 있습니다."
LangString OLD ${LANG_ENGLISH} "${NAME} needs 64-bit Windows 10 or later."

; 앱이 스스로 새 버전으로 바꿀 때 `/S /RUN`이나 `/S /WAIT`로 부른다. 앱이 끝나기를 30초까지 기다리고 설치한다. `/RUN`은 다시 켠다.
Var Wait
Var Again
; 옛 이름의 앱이 있는 폴더. 없으면 비어 있다.
Var Was

; 실행 중인 파일은 쓰기로 열리지 않는다.
!macro WaitClosed FILE
  ${If} ${FileExists} "${FILE}"
    ${Do}
      ClearErrors
      FileOpen $0 "${FILE}" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      ${If} $Wait > 0
        IntOp $Wait $Wait - 1
        Sleep 500
        ${Continue}
      ${EndIf}
      ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(BUSY)" /SD IDCANCEL IDCANCEL`
        SetErrorLevel 2
        Quit
      ${EndIf}
    ${Loop}
  ${EndIf}
!macroend

!macro AddNative EXT
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
!macroend
!macro DelNative EXT
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
!macroend
; 탐색기에 연결이 바뀌었다고 알린다. (SHCNE_ASSOCCHANGED)
!macro Refresh
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(OLD)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RUN" $1
  ${IfNot} ${Errors}
    StrCpy $Again 1
    StrCpy $Wait 60
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/WAIT" $1
  ${IfNot} ${Errors}
    StrCpy $Wait 60
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${OLDEXE}"
    StrCpy $Was $INSTDIR
  ${EndIf}
  ; 직접 고른 폴더는 그대로 두고, 옛 이름의 기본 폴더만 새 이름으로 옮긴다.
  ${If} $INSTDIR == "$LOCALAPPDATA\${ID}"
    StrCpy $INSTDIR "$LOCALAPPDATA\${NAME}"
  ${EndIf}
FunctionEnd

; 이미 있는 바로 가기만 새 파일로 돌린다.
!macro Aim LINK
  ${If} ${FileExists} "${LINK}"
    CreateShortcut "${LINK}" "$INSTDIR\${EXE}"
  ${EndIf}
!macroend

Function Desktop
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
FunctionEnd

Section
  !insertmacro WaitClosed "$INSTDIR\${EXE}"
  ${If} $Was != ""
    !insertmacro WaitClosed "$Was\${OLDEXE}"
  ${EndIf}
  SetOutPath "$INSTDIR"
  ; 풀다가 컴퓨터가 꺼져도 쓰던 앱이 남게, 옆에 다 푼 다음 한 번에 바꾼다. (REPLACE_EXISTING | WRITE_THROUGH)
  File "/oname=${EXE}.new" "target\release\${EXE}"
  System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${EXE}.new", w "$INSTDIR\${EXE}", i 9) i .r0'
  ${If} $0 = 0
    Delete "$INSTDIR\${EXE}.new"
    MessageBox MB_OK|MB_ICONSTOP "$(FAIL)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  File "..\THIRD_PARTY.md"
  File "..\assets\PRETENDARD-LICENSE.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"

  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "${NAME}"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  !insertmacro EachExt AddNative
  !insertmacro Refresh

  WriteRegStr HKCU "${UNINST}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Papertab"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST}" "EstimatedSize" $0

  ; 새것을 다 넣은 다음에 옛 이름의 것을 치운다. 우리가 넣은 파일만 지운다.
  ${If} $Was != ""
    ${If} ${FileExists} "$DESKTOP\${ID}.lnk"
      Delete "$DESKTOP\${ID}.lnk"
      CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
    ${EndIf}
    Delete "$SMPROGRAMS\${ID}.lnk"
    !insertmacro Aim "$DESKTOP\${NAME}.lnk"
    ; 작업 표시줄에 고정한 것
    !insertmacro Aim "$QUICKLAUNCH\User Pinned\TaskBar\${NAME}.lnk"
    !insertmacro Aim "$QUICKLAUNCH\User Pinned\TaskBar\${ID}.lnk"
    Delete "$Was\${OLDEXE}"
    ${If} $Was != $INSTDIR
      Delete "$Was\THIRD_PARTY.md"
      Delete "$Was\PRETENDARD-LICENSE.txt"
      Delete "$Was\uninstall.exe"
      RMDir "$Was"
    ${EndIf}
  ${EndIf}
  ${If} $Again = 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
SectionEnd

; 넣은 파일만 지운다. 최근 문서와 설정은 지금 앱과 같은 폴더에 있어 남긴다.
Section Uninstall
  !insertmacro WaitClosed "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\THIRD_PARTY.md"
  Delete "$INSTDIR\PRETENDARD-LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  !insertmacro EachExt DelNative
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  !insertmacro Refresh
  DeleteRegKey HKCU "${UNINST}"
SectionEnd
