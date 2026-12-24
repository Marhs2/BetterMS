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
$state = "(()=>{const a=document.activeElement;return [a?.tagName+'.'+a?.className+'#'+a?.id,'hasFocus '+document.hasFocus(),document.title,'find '+!!document.querySelector('#find')+' '+(document.querySelector('#find input')?.value??''),'log '+(window.__l??[]).splice(0).join(' ')].join(' | ')})()"
function S($why) { Start-Sleep -Milliseconds 500; $f = try { $n = $uia::FocusedElement.Current.Name; $n.Substring(0, [math]::Min(40, $n.Length)) } catch { '?' }; Write-Host "  [$why] $(J $state) || UIA '$f'" }
function Keys($k) { foreach ($i in 1..20) { [Win.Api]::SetForegroundWindow($app.MainWindowHandle) | Out-Null; if ([Win.Api]::GetForegroundWindow() -eq $app.MainWindowHandle) { break }; Start-Sleep -Milliseconds 100 }; [System.Windows.Forms.SendKeys]::SendWait($k) }
function Click($x, $y) { [Win.Api]::SetCursorPos($x, $y) | Out-Null; [Win.Api]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Win.Api]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
$log = "window.__l=[];for(const k of ['keydown','focus','blur'])addEventListener(k,e=>__l.push(k+(e.isTrusted?'':'*')+':'+(e.code??'')+'@'+(e.target===window?'win':(e.target.tagName??'doc')+'.'+(e.target.className??''))),true);1"
function OpenApp($name, $fix = '', $docs = @('보고서.docx', '보고서.pdf')) {
  $env:BMS_FIX = $fix
  Write-Host "== $name"
  $script:app = Start-Process $exe -ArgumentList ($docs | ForEach-Object { "`"$samples\$_`"" }) -PassThru
  foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -like '* - BetterMS') { break }; Start-Sleep -Milliseconds 100 }
  Start-Sleep 2
  [Win.Api]::MoveWindow($app.MainWindowHandle, 60, 40, 900, 640, $true) | Out-Null
  J $log | Out-Null
  J "addEventListener('blur',()=>setTimeout(()=>{if(document.activeElement?.tagName==='IFRAME')fetch('/api/win',{method:'POST',body:JSON.stringify({op:'inner',on:true})})}));addEventListener('focus',()=>fetch('/api/win',{method:'POST',body:JSON.stringify({op:'inner',on:false})}));1" | Out-Null
  if ($docs.Count -eq 1) { Click 500 420; S '문서를 누른 뒤'; return }
  # PDF 탭으로 가서 PDF 안을 누른다.
  J "[...document.querySelectorAll('[role=tab]')].find(t=>/pdf/.test(t.textContent))?.querySelector('span')?.click();1" | Out-Null
  Start-Sleep 3
  Click 500 420
  S 'PDF를 누른 뒤'
}
function CloseApp { Stop-Process $app -Force; Start-Sleep 2 }
function Keyboard($how) { S $how; Keys '^f'; S 'Ctrl+F'; Keys 'abc'; S 'abc'; Keys '{ESC}'; Keys '^k'; S 'Ctrl+K'; CloseApp }

OpenApp '0 PDF 없이' '' @('보고서.docx'); Keyboard '그대로'
OpenApp '1 지금대로 Ctrl+Tab'; Keys '^{TAB}'; Keyboard '탭 옮김'
OpenApp '2 handled' 'handled'; Keys '^{TAB}'; Keyboard '탭 옮김'
OpenApp '3 move' 'move'; Keys '^{TAB}'; Keyboard '탭 옮김'
OpenApp '4 handled move' 'handled,move'; Keys '^{TAB}'; Keyboard '탭 옮김'
OpenApp '5 옮긴 뒤 blur, focus'; Keys '^{TAB}'; Start-Sleep 1; J "document.querySelector('iframe')?.blur();window.focus();document.querySelector('.view.cur .scroll').focus();1"; Keyboard '초점 되찾기'
OpenApp '6 옮긴 뒤 iframe을 없앤다'; Keys '^{TAB}'; Start-Sleep 1; J "document.querySelector('iframe')?.remove();document.querySelector('.view.cur .scroll').focus();1"; Keyboard '없앤 뒤'
OpenApp '7 마우스로 탭을 누른다'; Click 160 58; Keyboard '누른 뒤'
OpenApp '8 Ctrl+1로 옮긴다'; Keys '^1'; Keyboard '탭 옮김'
OpenApp '9 Ctrl+1로 옮긴다 handled' 'handled'; Keys '^1'; Keyboard '탭 옮김'
exit 0
