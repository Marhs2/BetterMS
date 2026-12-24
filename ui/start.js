// 처음 화면: 파일 놓는 곳과 최근 문서.
import { $, esc, icon, save } from '/base.js';
import { recent, openPath, pick, last, openLast, docs } from '/app.js';

const rel = new Intl.RelativeTimeFormat('ko', { numeric: 'auto' });
function ago(t) {
  const m = (t - Date.now()) / 6e4;
  return m > -1 ? '방금' : m > -60 ? rel.format(Math.ceil(m), 'minute') : m > -1440 ? rel.format(Math.ceil(m / 60), 'hour') : rel.format(Math.ceil(m / 1440), 'day');
}

$('#drop').onclick = () => pick();
$('#again').onclick = () => openLast();

export function drawStart() {
  const list = recent(), ol = $('#recent ol'), b = $('#again');
  b.hidden = !last.paths.length || docs.length > 0;
  b.textContent = `지난번 문서 ${last.paths.length}개 다시 열기`;
  ol.innerHTML = list.map((r, i) => `<li data-kind="${esc(r.kind)}" style="--i:${Math.min(i, 12)}"><button class="open" title="${esc(r.path)}">${icon(r.kind, 'fi')}<span style="min-width:0"><b>${esc(r.name)}</b><small>${esc(r.path.slice(0, -r.name.length - 1))}</small></span><time>${ago(r.t)}</time></button><button class="rm" aria-label="${esc(r.name)} 목록에서 지우기" title="목록에서 지우기">${icon('x')}</button></li>`).join('');
  [...ol.children].forEach((li, i) => {
    const r = list[i];
    $('.open', li).onclick = () => openPath(r.path, li);
    $('.rm', li).onclick = () => { save('recent', recent().filter(x => x.path !== r.path)); drawStart(); };
  });
}
