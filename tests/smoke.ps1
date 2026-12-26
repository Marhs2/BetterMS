# 설치 없이 exe를 띄워 창, 탭, 문서 내용이 실제로 나오는지 확인하고 화면을 남긴다.
# 화면 낭독기가 쓰는 UI 자동화로 읽으므로 앱에 시험용 장치가 필요 없다.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int cx, int cy, bool redraw);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
'@
New-Item -ItemType Directory -Force smoke | Out-Null
$exe = Resolve-Path target/release/betterms.exe
$samples = (Resolve-Path tests/samples).Path
$uia = [System.Windows.Automation.AutomationElement]

function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$PWD/smoke/$name.png")
}
function Fail($why) {
  Shot 'failed'
  "창 제목: '$($app.MainWindowTitle)'"
  try { $e = $uia::FocusedElement.Current; "초점: '$($e.Name)' $($e.ClassName) $($e.ControlType.ProgrammaticName) pid $($e.ProcessId)" } catch { "초점을 읽지 못함: $_" }
  try { "보이는 것: " + ((All | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -First 60) -join ' | ') } catch { "읽기 실패: $_" }
  Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Measure-Object | ForEach-Object { "WebView2 프로세스: $($_.Count)" }
  throw "실패: $why"
}
function Title($want, $tries = 300) {
  foreach ($i in 1..$tries) {
    $app.Refresh()
    if ($app.MainWindowTitle -eq $want) { return }
    Start-Sleep -Milliseconds 50
  }
  Fail "창 제목이 '$want'이어야 한다"
}
function All {
  $uia::FromHandle($app.MainWindowHandle).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)
}
# PDF 글자는 띄어쓰기 없이 읽히므로 공백을 빼고 견준다.
function Find($text) {
  $text = $text -replace '\s'
  foreach ($i in 1..30) {
    try { $e = All | Where-Object { ($_.Current.Name -replace '\s') -like "*$text*" } | Select-Object -First 1; if ($e) { return $e } } catch { }
    Start-Sleep -Milliseconds 500
  }
}
function Check($name, $text) {
  if (Find $text) { "확인: $name" } else { Fail $name }
}
function Press($name) {
  (Find $name).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Until($why, [scriptblock]$test) {
  foreach ($i in 1..50) {
    if (& $test) { return }
    Start-Sleep -Milliseconds 200
  }
  Fail $why
}
# SendKeys는 맨 앞 창으로 간다. 우리 창이 앞에 온 것을 보고 나서 누른다. 화면 자판처럼 자판의 자리(code)가 빈 글쇠가 간다.
function Keys($keys) {
  Until '창이 맨 앞으로 와야 한다' {
    [Win.Api]::SetForegroundWindow($app.MainWindowHandle) | Out-Null
    [Win.Api]::GetForegroundWindow() -eq $app.MainWindowHandle
  }
  [System.Windows.Forms.SendKeys]::SendWait($keys)
}
function Focused { try { $uia::FocusedElement.Current.Name } catch { } }
function Box { "$($uia::FromHandle($app.MainWindowHandle).Current.BoundingRectangle)" }
function Placed($name) {
  Until "$name (자리 $place, 지금 $(Box))" { (Box) -eq $place }
  "확인: $name ($place)"
}

$app = Start-Process $exe -PassThru
# 첫 실행은 WebView2가 프로필을 새로 만들어, 느린 기계에서는 15초를 넘긴다. 걸린 시간은 아래에 남는다.
Title 'BetterMS' 1800
"측정: 실행부터 창이 보일 때까지 $([math]::Round(((Get-Date) - $app.StartTime).TotalMilliseconds))ms"
Check '시작 화면' '파일을 여기에 놓으세요'
Shot '1-home'
[Win.Api]::MoveWindow($app.MainWindowHandle, 60, 40, 900, 640, $true) | Out-Null
$place = Box

$docs = [ordered]@{ '보고서.docx' = '하반기 운영 보고서'; '매출.xlsx' = '2026-01-01'; '발표.pptx' = '2027 제품 계획'; '보고서.pdf' = '하반기 운영 보고서' }
foreach ($f in $docs.Keys) {
  Start-Process $exe -ArgumentList "`"$samples\$f`""
  $t = Get-Date
  Title "$f - BetterMS"
  "측정: $f 탭이 뜰 때까지 $([math]::Round(((Get-Date) - $t).TotalMilliseconds))ms"
  Check "$f 내용" $docs[$f]
  Start-Sleep 1
  Shot "2-$f"
}
if (@(Get-Process betterms).Count -ne 1) { Fail '창이 하나여야 한다' }
$app.Refresh()
$web = (Get-Process msedgewebview2 | Measure-Object PrivateMemorySize64 -Sum).Sum
"측정: exe $([math]::Round((Get-Item $exe).Length / 1MB, 1))MB, 문서 4개를 연 메모리 엔진 $([math]::Round($app.PrivateMemorySize64 / 1MB))MB + 화면 $([math]::Round($web / 1MB))MB"

# 마지막에 연 PDF 안에 초점이 있어도 앱 단축키가 듣는다.
Keys '^{TAB}'
Title '보고서.docx - BetterMS'
'확인: PDF에서 다음 탭으로'
Set-Clipboard '담당자'
Keys '^f'
Until '찾기 상자에 초점이 있어야 한다' { (Focused) -eq '이 문서에서 찾기' }
Keys '^v'
Check '붙여넣어 찾기' '/ 40'
Shot '3-find'
Keys '{ESC}'
Keys '^k'
# 글을 치는 동안에도 낭독기에는 골라 둔 결과가 초점으로 읽힌다.
Until '검색 상자의 결과에 초점이 있어야 한다' { try { $uia::FocusedElement.Current.ControlType.ProgrammaticName -eq 'ControlType.ListItem' } catch { } }
Keys 'pptx'
Start-Sleep 1
Shot '4-search'
Keys '{ENTER}'
Title '발표.pptx - BetterMS'
'확인: 검색 상자로 탭 옮기기'

# 창 단추: 최대화 뒤 닫기
$before = $uia::FromHandle($app.MainWindowHandle).Current.BoundingRectangle.Width
Press '최대화'
Start-Sleep 1
$after = $uia::FromHandle($app.MainWindowHandle).Current.BoundingRectangle.Width
if ($after -eq $before) { Fail "최대화 (폭 $before 그대로)" }
"확인: 최대화 (폭 $before -> $after)"
[Win.Api]::ShowWindow($app.MainWindowHandle, 9) | Out-Null
Placed '최대화를 풀면 원래 자리'
# 창을 내리면 화면(WebView2)이 메모리를 내놓고, 되돌리면 그대로 이어진다.
function Held { [math]::Round((Get-Process msedgewebview2 | Measure-Object WorkingSet64 -Sum).Sum / 1MB) }
$held = Held
[Win.Api]::ShowWindow($app.MainWindowHandle, 6) | Out-Null
Start-Sleep 8
"측정: 화면이 쥔 메모리 ${held}MB, 창을 내린 뒤 $(Held)MB"
[Win.Api]::ShowWindow($app.MainWindowHandle, 9) | Out-Null
Start-Sleep 1
Placed '창을 내렸다 올리면 원래 자리'
Check '창을 내렸다 올린 화면' '창 닫기'
$close = All | Where-Object { $_.Current.Name -eq '창 닫기' } | Select-Object -Last 1
$close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
'확인: 닫기'

# 첫 실행은 WebView2가 프로필을 새로 만든다. 평소 속도는 다시 켜서 잰다.
foreach ($i in 1..3) {
  Start-Sleep 2
  $app = Start-Process $exe -PassThru
  Title 'BetterMS'
  "측정: 다시 켤 때 창이 보일 때까지 $([math]::Round(((Get-Date) - $app.StartTime).TotalMilliseconds))ms"
  if ($i -eq 1) {
    Placed '다시 켜도 같은 자리'
    Check '지난번 문서 단추' '지난번 문서'
    Shot '5-again'
    [Win.Api]::ShowWindow($app.MainWindowHandle, 3) | Out-Null
    Until '최대화되어야 한다' { [Win.Api]::IsZoomed($app.MainWindowHandle) }
  }
  if ($i -eq 2) {
    Until '최대화한 채로 켜져야 한다' { [Win.Api]::IsZoomed($app.MainWindowHandle) }
    [Win.Api]::ShowWindow($app.MainWindowHandle, 9) | Out-Null
    Placed '최대화한 채로 켜고 풀면 원래 자리'
  }
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
}

# 탐색기에서 여럿을 골라 열면 문서마다 프로그램이 켜진다. 창이 준비되기 전에 온 것도 모두 탭이 된다.
$many = '보고서.docx', '매출.xlsx', '발표.pptx'
foreach ($f in $many) { Start-Process $exe -ArgumentList "`"$samples\$f`"" }
Until '하나만 남아야 한다' { @(Get-Process betterms -ErrorAction SilentlyContinue).Count -eq 1 }
$app = Get-Process betterms
# 본 창보다 먼저 생기는 숨은 창(한 번만 켜지게 하는 것)을 본 창으로 알지 않도록 제목까지 본다.
Until '창이 떠야 한다' { $app.Refresh(); $app.MainWindowTitle -like '*BetterMS' }
foreach ($f in $many) { Check "한꺼번에 연 $f" $f }
Shot '6-many'
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }

# 설치 파일: 설치, 연결 프로그램 등록, 설치된 앱으로 문서 열기, 제거
$class = 'HKCU:\Software\Classes\BetterMS.Document'
$setup = (Get-Item target/release/bundle/nsis/*_x64-setup.exe | Sort-Object LastWriteTime)[-1].FullName
$p = Start-Process $setup -ArgumentList '/S' -PassThru -Wait
if ($p.ExitCode) { throw "실패: 설치 (종료 코드 $($p.ExitCode))" }
$installed = (Get-ItemProperty "$class\shell\open\command").'(default)' -replace '^"(.+?)".*', '$1'
$dir = Split-Path $installed
"확인: 설치 ($((Get-ChildItem $dir -Recurse -File | ForEach-Object { $_.FullName.Substring($dir.Length + 1) }) -join ', '))"
function Listed { [bool](Get-ItemProperty 'HKCU:\Software\Classes\.hwpx\OpenWithProgids' -ErrorAction SilentlyContinue).PSObject.Properties['BetterMS.Document'] }
if (-not (Listed)) { throw '실패: 연결 프로그램 목록에 없다' }
'확인: 연결 프로그램 등록'
$app = Start-Process $installed -ArgumentList "`"$samples\보고서.docx`"" -PassThru
Title '보고서.docx - BetterMS'
Check '설치된 앱으로 문서 열기' '하반기 운영 보고서'
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
Start-Process "$dir\uninstall.exe" -ArgumentList '/S' -Wait
foreach ($i in 1..40) { if (-not (Test-Path $installed) -and -not (Test-Path $class) -and -not (Listed)) { break }; Start-Sleep -Milliseconds 500 }
if ((Test-Path $installed) -or (Test-Path $class) -or (Listed)) { throw '실패: 제거한 뒤에도 파일이나 등록이 남았다' }
'확인: 제거'
