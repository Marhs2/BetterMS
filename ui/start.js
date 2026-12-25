// 처음 화면: 파일 놓는 곳, 지난번 문서, 최근 문서.
import { $, esc, icon, save, api, win, menu, toast, copyText, calm, mid, dirOf } from '/base.js';
import { recent, openPath, pick, last, openLast, docs, native, kindOf } from '/app.js';
import { match } from '/match.js';

const start = $('#start'), rows = $('#rows'), sift = $('#sift'), again = $('#again');
const date = o => { const f = new Intl.DateTimeFormat('ko', o); return t => f.format(t); };
const clock = date({ hour: 'numeric', minute: '2-digit' }), weekday = date({ weekday: 'long' }), day = date({ month: 'long', day: 'numeric' }), year = date({ year: 'numeric', month: 'long', day: 'numeric' });
const midnight = (back = 0) => { const d = new Date(); return new Date(d.getFullYear(), d.getMonth(), d.getDate() - back).getTime(); };
/** 묶음 이름과 그 안에서 쓸 시각 표기. 한 주는 월요일에 시작한다. */
function when(t) {
  if (t >= midnight()) { const m = Math.floor((Date.now() - t) / 6e4); return ['오늘', m < 1 ? '방금' : m < 60 ? `${m}분 전` : `${Math.floor(m / 60)}시간 전`]; }
  if (t >= midnight(1)) return ['어제', clock(t)];
  if (t >= midnight((new Date().getDay() + 6) % 7)) return ['이번 주', weekday(t)];
  return ['이전', new Date(t).getFullYear() === new Date().getFullYear() ? day(t) : year(t)];
}

let list = [], lost = new Set();
$('#drop').onclick = () => pick();
again.onclick = () => openLast();

function row(r, i, at) {
  const dir = dirOf(r.path), gone = lost.has(r.path);
  return `<li data-kind="${esc(r.kind)}" data-i="${i}" class="${gone ? 'lost' : ''}${r.pin ? ' pinned' : ''}" style="--i:${Math.min(i, 12)}"><button class="open" title="${esc(r.path)}">${icon(r.kind, 'fi')}<span><b>${mid(r.name, undefined, at)}</b><small>${mid(dir, dir.length - Math.max(dir.lastIndexOf('\\'), dir.lastIndexOf('/')))}</small></span><time>${gone ? '파일이 없습니다' : when(r.t)[1]}</time></button><button class="pin" aria-pressed="${!!r.pin}" aria-label="${esc(r.name)} 고정" title="${r.pin ? '고정 풀기' : '위에 고정'}">${icon('pin')}</button><button class="rm" aria-label="${esc(r.name)} 목록에서 지우기" title="목록에서 지우기 (Delete)">${icon('x')}</button></li>`;
}
function draw() {
  const q = sift.value.trim(), all = recent();
  let groups;
  if (q) {
    list = all.map(r => ({ r, m: match(q, r.name, dirOf(r.path)) })).filter(x => x.m).sort((a, b) => b.m.s - a.m.s);
    groups = { '': list };
  } else {
    list = [...all.filter(r => r.pin), ...all.filter(r => !r.pin)].map(r => ({ r }));
    groups = Object.groupBy(list, x => x.r.pin ? '고정' : when(x.r.t)[0]);
  }
  let i = 0;
  rows.innerHTML = Object.entries(groups).map(([g, l]) => `${g && `<h2>${g}</h2>`}<ol${g ? ` aria-label="${g}"` : ''}>${l.map(x => row(x.r, i++, x.m?.at)).join('')}</ol>`).join('')
    + (q && !list.length ? `<p>'${esc(q)}'에 맞는 최근 문서가 없습니다</p>` : '');
  list = list.map(x => x.r);
  start.classList.toggle('first', !all.length);
  sift.classList.toggle('on', all.length > 8 || !!sift.value);
  const rest = docs.length ? [] : last.paths;
  again.hidden = !rest.length;
  if (rest.length) {
    const names = rest.map(p => p.split(/[\\/]/).pop().normalize('NFC'));
    again.title = names.join('\n');
    again.innerHTML = `<span class="pile" aria-hidden="true">${names.slice(0, 3).map(n => `<i data-kind="${kindOf(n)}">${icon(kindOf(n), 'fi')}</i>`).join('')}</span><span><b>지난번 문서 ${rest.length}개 다시 열기</b><small>${esc(names.join(', '))}</small></span>`;
  }
}
/** 처음 화면을 보일 때마다 부른다. */
export function drawStart() {
  sift.value = '';
  rows.classList.add('enter');
  setTimeout(() => rows.classList.remove('enter'), 900);
  draw();
  check();
  // 바로 치면 찾기가 되도록 늘 찾기 칸에 초점을 둔다. 한글 첫 글자도 온전히 들어간다.
  sift.focus({ preventScroll: true });
}
/** 없어진 파일을 뒤늦게 표시한다. 끊긴 네트워크 드라이브가 나머지를 붙잡지 않도록 드라이브마다 따로 묻는다. */
function check() {
  for (const paths of Object.values(Object.groupBy(recent().map(r => r.path), p => /^(\\\\[^\\]+|.:)?/.exec(p)[0])))
    api('stat', { paths }).then(now => {
      now.forEach((s, i) => { if (s) lost.delete(paths[i]); else lost.add(paths[i]); });
      for (const li of rows.querySelectorAll('li')) {
        const r = list[li.dataset.i], gone = lost.has(r.path);
        if (li.classList.toggle('lost', gone)) $('time', li).textContent = '파일이 없습니다';
      }
    }).catch(() => {});
}

// ───────── 고정·지우기 ─────────
const pin = r => { save('recent', recent().map(x => x.path === r.path ? { ...x, pin: !x.pin } : x)); draw(); at(list.findIndex(x => x.path === r.path), '.pin'); };
function drop(gone, said) {
  const was = recent(), paths = gone.map(r => r.path);
  save('recent', was.filter(r => !paths.includes(r.path)));
  draw();
  toast(said, { key: 'recent', act: ['되돌리기', () => { const now = recent(); save('recent', [...now.filter(r => !was.some(w => w.path === r.path)), ...was]); draw(); sift.focus(); }] });
}
function remove(li) {
  const i = +li.dataset.i, r = recent().find(x => x.path === list[i].path);
  const go = () => { drop([r], `${r.name}: 목록에서 지웠습니다`); if (list.length) at(Math.min(i, list.length - 1)); else sift.focus(); };
  if (calm.matches) return go();
  li.inert = true;
  li.animate([{ height: li.offsetHeight + 'px' }, { height: 0, opacity: 0 }], { duration: 170, easing: 'ease-out', fill: 'forwards' }).finished.then(go);
}
const at = (i, what = '.open') => { const b = $(`[data-i="${i}"] ${what}`, rows); b?.focus(); return b; };

rows.onclick = e => {
  const li = e.target.closest('li'), b = e.target.closest('button');
  if (!b) return;
  const r = list[li.dataset.i];
  if (b.className === 'pin') pin(r); else if (b.className === 'rm') remove(li); else openPath(r.path, li);
};
rows.oncontextmenu = e => {
  const li = e.target.closest('li');
  if (!li) return;
  e.preventDefault();
  const r = list[li.dataset.i], all = recent(), loose = all.filter(x => !x.pin);
  menu([
    { name: '열기', key: 'Enter', run: () => openPath(r.path, li) },
    { name: r.pin ? '고정 풀기' : '위에 고정', run: () => pin(r) },
    null,
    ...(native ? [{ name: '폴더에서 보기', off: lost.has(r.path), run: () => win('reveal', { path: r.path }) }] : []),
    { name: '경로 복사', run: () => copyText(r.path, '경로를 복사했습니다') },
    null,
    { name: '목록에서 지우기', key: 'Delete', run: () => remove(li) },
    loose.length && loose.length < all.length
      ? { name: '고정한 것만 남기고 모두 지우기', run: () => drop(loose, `최근 문서 ${loose.length}개를 목록에서 지웠습니다`) }
      : { name: '모두 지우기', run: () => drop(all, `최근 문서 ${all.length}개를 목록에서 지웠습니다`) },
  ], e);
};
// 빈 곳을 눌러도 바로 쳐서 찾을 수 있어야 한다. 목록에 있던 초점은 그대로 둔다.
start.addEventListener('mousedown', e => {
  if (e.target.closest('button, input')) return;
  e.preventDefault();
  if (!start.contains(document.activeElement)) sift.focus({ preventScroll: true });
});
start.onkeydown = e => {
  if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
  const li = e.target.closest('#rows li'), i = li ? +li.dataset.i : -1;
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { if (!at(i + (e.key === 'ArrowDown' ? 1 : -1))) (e.key === 'ArrowUp' ? sift : document.activeElement).focus(); }
  else if (e.key === 'Delete' && li) remove(li);
  else if (e.key === 'Enter' && e.target === sift && sift.value.trim()) $('.open', rows)?.click();
  else if (e.key === 'Escape' && sift.value) { sift.value = ''; draw(); sift.focus(); }
  // 목록에 있다가 글자를 치면 찾기 칸으로 이어진다.
  else { if (li && e.key.length === 1 && e.key !== ' ') sift.focus(); return; }
  e.preventDefault();
};
sift.oninput = () => {
  // 결과가 줄어도 가운데 맞춘 목록이 위아래로 튀지 않는다.
  const box = $('#recent');
  box.style.minHeight = sift.value ? box.offsetHeight + 'px' : '';
  draw();
};
