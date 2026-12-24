# 설치 없이 exe를 띄워 창, 탭, 문서 내용이 실제로 나오는지 확인하고 화면을 남긴다.
# 화면 낭독기가 쓰는 UI 자동화로 읽으므로 앱에 시험용 장치가 필요 없다.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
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
  try { "보이는 것: " + ((All | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -First 60) -join ' | ') } catch { "읽기 실패: $_" }
  Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Measure-Object | ForEach-Object { "WebView2 프로세스: $($_.Count)" }
  throw "실패: $why"
}
function Title($want) {
  foreach ($i in 1..300) {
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

$app = Start-Process $exe -PassThru
Title 'BetterMS'
"측정: 실행부터 창이 보일 때까지 $([math]::Round(((Get-Date) - $app.StartTime).TotalMilliseconds))ms"
Check '시작 화면' '파일을 여기에 놓으세요'
Shot '1-home'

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

# 창 단추: 최대화 뒤 닫기
$before = $uia::FromHandle($app.MainWindowHandle).Current.BoundingRectangle.Width
Press '최대화'
Start-Sleep 1
$after = $uia::FromHandle($app.MainWindowHandle).Current.BoundingRectangle.Width
if ($after -eq $before) { Fail "최대화 (폭 $before 그대로)" }
"확인: 최대화 (폭 $before -> $after)"
$close = All | Where-Object { $_.Current.Name -eq '닫기' } | Select-Object -Last 1
$close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
'확인: 닫기'

# 첫 실행은 WebView2가 프로필을 새로 만든다. 평소 속도는 다시 켜서 잰다.
foreach ($i in 1..3) {
  Start-Sleep 2
  $app = Start-Process $exe -PassThru
  Title 'BetterMS'
  "측정: 다시 켤 때 창이 보일 때까지 $([math]::Round(((Get-Date) - $app.StartTime).TotalMilliseconds))ms"
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
}

# 설치 파일: 설치, 연결 프로그램 등록, 설치된 앱으로 문서 열기, 제거
$class = 'HKCU:\Software\Classes\BetterMS.Document'
$setup = (Get-Item target/release/bundle/nsis/*_x64-setup.exe | Sort-Object LastWriteTime)[-1].FullName
$p = Start-Process $setup -ArgumentList '/S' -PassThru -Wait
if ($p.ExitCode) { throw "실패: 설치 (종료 코드 $($p.ExitCode))" }
$installed = (Get-ItemProperty "$class\shell\open\command").'(default)' -replace '^"(.+?)".*', '$1'
$dir = Split-Path $installed
"확인: 설치 ($((Get-ChildItem $dir -Recurse -File | ForEach-Object { $_.FullName.Substring($dir.Length + 1) }) -join ', '))"
$app = Start-Process $installed -ArgumentList "`"$samples\보고서.docx`"" -PassThru
Title '보고서.docx - BetterMS'
Check '설치된 앱으로 문서 열기' '하반기 운영 보고서'
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(10000)) { Fail '창이 닫혀야 한다' }
Start-Process "$dir\uninstall.exe" -ArgumentList '/S' -Wait
foreach ($i in 1..40) { if (-not (Test-Path $installed) -and -not (Test-Path $class)) { break }; Start-Sleep -Milliseconds 500 }
if ((Test-Path $installed) -or (Test-Path $class)) { throw '실패: 제거한 뒤에도 파일이나 등록이 남았다' }
'확인: 제거'
