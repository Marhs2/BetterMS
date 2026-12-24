$src = Get-Content tests/smoke.ps1 -Raw
# 창 시험의 앞부분(도우미 함수까지)을 그대로 쓴다.
$head = $src.Substring(0, $src.IndexOf('$app = Start-Process $exe -PassThru'))
Invoke-Expression $head
$ErrorActionPreference = 'Continue'
function J($x) { bun tests/probe/cdp.js $x }
$state = "(()=>{const a=document.activeElement;return [a?.tagName+'.'+a?.className+'#'+a?.id+' '+(a?.ariaLabel??''),'hasFocus '+document.hasFocus(),document.title,'find '+!!document.querySelector('#find')+' '+(document.querySelector('#find input')?.value??''),'log '+(window.__l??[]).splice(0).join(' ')].join(' | ')})()"
$log = "window.__l=[];{const F=HTMLElement.prototype.focus;HTMLElement.prototype.focus=function(o){F.call(this,o);__l.push(Math.round(performance.now())+'>focus():'+this.tagName+'.'+this.className+(document.activeElement===this?'':' X '+document.activeElement?.tagName)+(document.hasFocus()?'':' nofocus'))}}for(const k of ['keydown','focus','blur'])addEventListener(k,e=>__l.push(Math.round(performance.now())+k+(e.isTrusted?'':'*')+':'+(e.key??'')+'@'+(e.target===window?'win':(e.target.tagName??'doc')+'.'+(e.target.className??''))),true);1"
$fix = "addEventListener('blur',e=>{if(e.target.tagName==='IFRAME')setTimeout(()=>{const a=document.activeElement;if(a===document.body||!a.checkVisibility()){__l.push('fix');(document.querySelector('.view.cur #find input')??document.querySelector('.view.cur .scroll')).focus()}})},true);1"
$docs = [ordered]@{ '보고서.docx' = '하반기 운영 보고서'; '매출.xlsx' = '2026-01-01'; '발표.pptx' = '2027 제품 계획'; '보고서.pdf' = '하반기 운영 보고서' }
foreach ($n in 1..5) { foreach ($how in '그대로', '고침') {
  Write-Host "== $how $n"
  $app = Start-Process $exe -PassThru
  foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -eq 'BetterMS') { break }; Start-Sleep -Milliseconds 50 }
  Start-Sleep 1
  [Win.Api]::MoveWindow($app.MainWindowHandle, 60, 40, 900, 640, $true) | Out-Null
  J $log | Out-Null
  if ($how -eq '고침') { J $fix | Out-Null }
  foreach ($f in $docs.Keys) {
    Start-Process $exe -ArgumentList "`"$samples\$f`""
    foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -eq "$f - BetterMS") { break }; Start-Sleep -Milliseconds 50 }
    [void](Find $docs[$f])
    Start-Sleep 1
  }
  Write-Host "  [연 뒤] $(J $state)"
  Keys '^{TAB}'
  foreach ($i in 1..300) { $app.Refresh(); if ($app.MainWindowTitle -eq '보고서.docx - BetterMS') { break }; Start-Sleep -Milliseconds 50 }
  Set-Clipboard '담당자'
  Keys '^f'
  Start-Sleep 2
  Write-Host "  [Ctrl+F] UIA '$(Focused)' $(J $state)"
  Stop-Process $app -Force; Start-Sleep 2
} }
exit 0
