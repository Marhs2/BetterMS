# 설치 없이 exe를 띄워 창, 탭, 문서 화면이 실제로 나오는지 확인하고 화면을 남긴다.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force smoke | Out-Null
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
$exe = Resolve-Path target/release/betterms.exe
$samples = (Resolve-Path tests/samples).Path

function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$PWD/smoke/$name.png")
}
function Title($want) {
  foreach ($i in 1..40) {
    $app.Refresh()
    if ($app.MainWindowTitle -eq $want) { return }
    Start-Sleep -Milliseconds 500
  }
  Shot 'failed'
  throw "창 제목이 '$want'이어야 하는데 '$($app.MainWindowTitle)'입니다."
}
function Page($js) {
  $t = (Invoke-RestMethod http://127.0.0.1:9222/json/list) | Where-Object { $_.type -eq 'page' -and $_.url -like '*bms.localhost*' } | Select-Object -First 1
  $ws = New-Object System.Net.WebSockets.ClientWebSocket
  $none = [Threading.CancellationToken]::None
  $ws.ConnectAsync($t.webSocketDebuggerUrl, $none).Wait()
  $msg = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $js; returnByValue = $true } } | ConvertTo-Json -Depth 5
  $ws.SendAsync([Text.Encoding]::UTF8.GetBytes($msg), 'Text', $true, $none).Wait()
  $buf = New-Object byte[] 65536
  $r = $ws.ReceiveAsync($buf, $none).Result
  $ws.Dispose()
  ([Text.Encoding]::UTF8.GetString($buf, 0, $r.Count) | ConvertFrom-Json).result.result.value
}
function Check($name, $js) {
  foreach ($i in 1..40) {
    # WebView2가 아직 뜨는 중이면 접속이 거절된다. 다시 시도한다.
    try { if (Page "!!($js)") { "확인: $name"; return } } catch { $last = $_ }
    Start-Sleep -Milliseconds 500
  }
  Shot 'failed'
  throw "실패: $name $last"
}

$app = Start-Process $exe -PassThru
Title 'BetterMS'
Check '창 단추가 보인다' '!document.querySelector("#win").hidden'
Check '끌어서 창을 옮길 수 있다' 'getComputedStyle(document.querySelector(".drag")).getPropertyValue("app-region") === "drag"'
Shot '1-home'
$paint = Page 'performance.timeOrigin + performance.getEntriesByType("paint")[0].startTime'
"측정: 실행부터 첫 화면까지 $([math]::Round($paint - ([DateTimeOffset]$app.StartTime).ToUnixTimeMilliseconds()))ms"

$docs = [ordered]@{
  '보고서.docx' = 'document.querySelectorAll(".pg").length === 5'
  '매출.xlsx'   = 'document.querySelector(".cells").innerText.includes("2026-01-01")'
  '발표.pptx'   = 'document.querySelectorAll(".deck .slide").length === 5'
  '보고서.pdf'  = 'document.querySelector("iframe")'
}
foreach ($f in $docs.Keys) {
  Start-Process $exe -ArgumentList "`"$samples\$f`""
  Title "$f - BetterMS"
  Check $f $docs[$f]
  Start-Sleep 2
  Shot "2-$f"
}
Check '문서가 모두 한 창의 탭으로 열렸다' 'document.querySelectorAll(".tab").length === 4'
if (@(Get-Process betterms).Count -ne 1) { throw '창이 여러 개 떴습니다.' }
(Invoke-RestMethod http://127.0.0.1:9222/json/list) | ForEach-Object { "화면: $($_.type) $($_.url)" }

$app.Refresh()
$web = (Get-Process msedgewebview2 | Measure-Object PrivateMemorySize64 -Sum).Sum
"측정: exe $([math]::Round((Get-Item $exe).Length / 1MB, 1))MB, 문서 4개를 연 메모리 엔진 $([math]::Round($app.PrivateMemorySize64 / 1MB))MB + 화면 $([math]::Round($web / 1MB))MB"

# 창 단추: 최대화 뒤 닫기
$wide = Page 'innerWidth'
Page 'document.querySelector("[data-op=max]").click()' | Out-Null
Check '최대화' "innerWidth > $wide || innerWidth >= screen.availWidth - 2"
Page 'setTimeout(() => document.querySelector("[data-op=close]").click())' | Out-Null
if (-not $app.WaitForExit(10000)) { throw '창이 닫히지 않습니다.' }
'확인: 닫기'
