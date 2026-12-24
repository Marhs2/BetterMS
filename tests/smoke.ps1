# 설치 없이 exe를 띄워 창과 탭이 실제로 나오는지 확인하고 화면을 남긴다.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force smoke | Out-Null
$exe = Resolve-Path target/release/betterms.exe
$samples = (Resolve-Path tests/samples).Path

function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$PWD/smoke/$name.png")
}
function Title($want) {
  foreach ($i in 1..60) {
    $app.Refresh()
    if ($app.MainWindowTitle -eq $want) { return }
    Start-Sleep -Milliseconds 500
  }
  Shot 'failed'
  throw "창 제목이 '$want'이어야 하는데 '$($app.MainWindowTitle)'입니다."
}

$app = Start-Process $exe -PassThru
Title 'BetterMS'
Start-Sleep 2
Shot '1-home'
foreach ($f in '보고서.docx', '매출.xlsx', '발표.pptx', '보고서.pdf') {
  Start-Process $exe -ArgumentList "`"$samples\$f`""
  Title "$f - BetterMS"
  Start-Sleep 2
  Shot "2-$f"
}
$app.Refresh()
if ((Get-Process betterms).Count -ne 1) { throw '창이 여러 개 떴습니다.' }
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(10000)) { throw '창이 닫히지 않습니다.' }
