; "연결 프로그램" 목록에만 올린다. 이미 쓰는 기본 앱(Office 등)은 건드리지 않는다.
!macro EachExt DO
  !insertmacro ${DO} "docx"
  !insertmacro ${DO} "docm"
  !insertmacro ${DO} "dotx"
  !insertmacro ${DO} "doc"
  !insertmacro ${DO} "dot"
  !insertmacro ${DO} "xlsx"
  !insertmacro ${DO} "xlsm"
  !insertmacro ${DO} "xltx"
  !insertmacro ${DO} "xls"
  !insertmacro ${DO} "xlt"
  !insertmacro ${DO} "pptx"
  !insertmacro ${DO} "pptm"
  !insertmacro ${DO} "ppsx"
  !insertmacro ${DO} "potx"
  !insertmacro ${DO} "ppt"
  !insertmacro ${DO} "pps"
  !insertmacro ${DO} "pot"
  !insertmacro ${DO} "hwp"
  !insertmacro ${DO} "hwpx"
  !insertmacro ${DO} "csv"
  !insertmacro ${DO} "tsv"
  !insertmacro ${DO} "pdf"
!macroend
!macro AddExt EXT
  WriteRegStr SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "BetterMS.Document" ""
!macroend
!macro DelExt EXT
  DeleteRegValue SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "BetterMS.Document"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\BetterMS.Document" "" "BetterMS"
  WriteRegStr SHCTX "Software\Classes\BetterMS.Document\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\BetterMS.Document\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !insertmacro EachExt AddExt
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro EachExt DelExt
  DeleteRegKey SHCTX "Software\Classes\BetterMS.Document"
!macroend
