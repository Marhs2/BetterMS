$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int cx, int cy, bool redraw);
'@
$exe = Resolve-Path target/release/betterms.exe
$samples = (Resolve-Path tests/samples).Path
$uia = [System.Windows.Automation.AutomationElement]
function J($x) { bun tests/probe/cdp.js $x }
$state = "(()=>{const a=document.activeElement;return [a?.tagName+'.'+a?.className+'#'+a?.id,'hasFocus '+document.hasFocus(),document.title,'find '+!!document.querySelector('#find')+' '+(document.querySelector('#find input')?.value??'')+' panel '+(document.querySelector('#panel')?.open?document.querySelector('#panel input')?.value+'!':''),'log '+(window.__l??[]).splice(0).join(' ')].join(' | ')})()"
function S($why) { Start-Sleep -Milliseconds 500; $f = try { $n = $uia::FocusedElement.Current.Name; $n.Substring(0, [math]::Min(40, $n.Length)) } catch { '?' }; Write-Host "  [$why] $(J $state) || UIA '$f'" }
function Keys($k) { foreach ($i in 1..20) { [Win.Api]::SetForegroundWindow($app.MainWindowHandle) | Out-Null; if ([Win.Api]::GetForegroundWindow() -eq $app.MainWindowHandle) { break }; Start-Sleep -Milliseconds 100 }; [System.Windows.Forms.SendKeys]::SendWait($k) }
function Click($x, $y) { [Win.Api]::SetCursorPos($x, $y) | Out-Null; [Win.Api]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Win.Api]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
$log = "window.__l=[];for(const k of ['keydown','focus','blur'])addEventListener(k,e=>__l.push(Math.round(performance.now())+k+(e.isTrusted?'':'*')+':'+(e.code??'')+'@'+(e.target===window?'win':(e.target.tagName??'doc')+'.'+(e.target.className??''))),true);1"
function OpenApp($name, $fix = '', $click = $false, $docs = @('보고서.docx')) {
  $env:BMS_FIX = $fix
  Write-Host "== $name"
  $script:app = Start-Process $exe -ArgumentList ($docs | ForEach-Object { "`"$samples\$_`"" }) -PassThru
  foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -like '* - BetterMS') { break }; Start-Sleep -Milliseconds 100 }
  Start-Sleep 2
  [Win.Api]::MoveWindow($app.MainWindowHandle, 60, 40, 900, 640, $true) | Out-Null
  J $log | Out-Null
  J "addEventListener('blur',()=>setTimeout(()=>{if(document.activeElement?.tagName==='IFRAME')fetch('/api/win',{method:'POST',body:JSON.stringify({op:'inner',on:true})})}));addEventListener('focus',()=>fetch('/api/win',{method:'POST',body:JSON.stringify({op:'inner',on:false})}));1" | Out-Null
  # 창 시험과 같은 순서: 떠 있는 앱에 PDF를 보낸다.
  Start-Process $exe -ArgumentList "`"$samples\보고서.pdf`""
  foreach ($i in 1..100) { $app.Refresh(); if ($app.MainWindowTitle -like '*.pdf - BetterMS') { break }; Start-Sleep -Milliseconds 100 }
  Start-Sleep 3
  S 'PDF를 연 뒤'
  if ($click) { Click 500 420; S 'PDF를 누른 뒤' }
}
function CloseApp { Stop-Process $app -Force; Start-Sleep 2 }
function All { $uia::FromHandle($app.MainWindowHandle).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) }
$regain = "addEventListener('focus',()=>setTimeout(()=>{const a=document.activeElement;if(a===document.body||!a.checkVisibility()){__l.push('regain');document.querySelector('.view.cur .scroll')?.focus()}}));1"
# 창 시험과 같은 간격으로 누른다. 사이에 화면을 살피면 간격이 달라지므로 끝난 뒤에 기록을 읽는다.
function Quick($how, $clip, $wait = 0) {
  J "__l.push('--탭');1" | Out-Null
  Keys '^{TAB}'
  foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -eq '보고서.docx - BetterMS') { break }; Start-Sleep -Milliseconds 50 }
  if ($clip) { Set-Clipboard '담당자' }
  Start-Sleep -Milliseconds $wait
  Keys '^f'
  S "$how Ctrl+F"; Start-Sleep 1; Keys 'abc'; S 'abc'; Keys '{ESC}'; Keys '^f'; S '다시 Ctrl+F'; CloseApp
}
$four = @('보고서.docx', '매출.xlsx', '발표.pptx')
foreach ($n in 1..2) {
  OpenApp "바로 $n"; Quick '바로' $false
  OpenApp "클립보드 $n"; Quick '클립보드' $true
  OpenApp "UIA $n"; [void]@(All).Count; Quick 'UIA' $true
  OpenApp "넷 UIA $n" '' $false $four; [void]@(All).Count; Quick '넷 UIA' $true
}
OpenApp "넷 UIA 300ms" '' $false $four; [void]@(All).Count; Quick '넷 UIA 300ms' $true 300
OpenApp "넷 UIA 1s" '' $false $four; [void]@(All).Count; Quick '넷 UIA 1s' $true 1000
foreach ($n in 1..2) {
  OpenApp "되찾기 $n" '' $false $four; [void]@(All).Count; J $regain | Out-Null; Quick '되찾기' $true
  OpenApp "되찾기 handled $n" 'handled' $false $four; [void]@(All).Count; J $regain | Out-Null; Quick '되찾기 handled' $true
  OpenApp "handled move $n" 'handled,move' $false $four; [void]@(All).Count; Quick 'handled move' $true
}
exit 0
