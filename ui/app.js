// 화면 전체. 문서 해석은 Rust 엔진(/api/*)이 하고, 여기서는 배치와 움직임만 맡는다.
import { bookView } from '/book.js';
import { pagesView, deckView, imageView } from '/reader.js';

export const $ = (s, r = document) => r.querySelector(s);
export const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt()};`);
export const icon = (n, cls = '') => `<svg class="${cls}" aria-hidden="true"><use href="#i-${n}"/></svg>`;
export const calm = matchMedia('(prefers-reduced-motion: reduce)');

export const api = async (name, body = {}) => {
  const r = await fetch('/api/' + name, { method: 'POST', body: JSON.stringify(body) });
  if (!r.ok) throw Error('엔진이 응답하지 않습니다.');
  const v = await r.json();
  if (v?.error) throw Error(v.error);
  return v;
};
/** 창 조작. 브라우저에서 개발할 때는 창이 없으므로 조용히 null. */
export const win = (op, more) => api('win', { op, ...more }).catch(() => null);

/** 표시 막대를 대상 요소 위로 미끄러뜨린다. 탭·시트·목차가 모두 이 움직임을 쓴다. */
export function glide(bar, to) {
  bar.style.opacity = to ? 1 : 0;
  if (!to) return;
  const first = !bar.dataset.on;
  if (first) bar.style.transition = 'none';
  Object.assign(bar.style, { width: to.offsetWidth + 'px', height: to.offsetHeight + 'px', transform: `translate(${to.offsetLeft}px,${bar.parentNode.id === 'tabs' ? 0 : to.offsetTop}px)` });
  if (first) { bar.offsetWidth; bar.style.transition = ''; bar.dataset.on = 1; }
}

let toastT;
export function toast(msg) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('on');
  clearTimeout(toastT);
  toastT = setTimeout(() => t.classList.remove('on'), 5200);
}

/** 모양을 이어 주는 화면 전환. */
export async function morph(update, types = []) {
  if (!document.startViewTransition || calm.matches || document.hidden) return void await update();
  const t = document.startViewTransition({ update, types });
  t.ready.catch(() => {});
  await t.finished.catch(() => {});
}

// ───────── 상태 ─────────
const stage = $('#stage'), start = $('#start'), tabs = $('#tabs');
/** 열린 문서들: { id, name, path, kind, el, tab, view } */
const docs = [];
/** 화면에 보이는 문서 (나란히 보기면 둘). cur는 조작 대상. */
let panes = [], cur = null, split = false;
let used = [];

function refresh() {
  for (const d of docs) {
    d.el.hidden = !panes.includes(d);
    d.el.classList.toggle('cur', d === cur);
    d.tab.setAttribute('aria-selected', d === cur);
    d.tab.tabIndex = d === cur ? 0 : -1;
  }
  panes.forEach(d => stage.append(d.el));
  start.hidden = panes.length > 0;
  stage.classList.toggle('two', panes.length > 1);
  $('#split').disabled = docs.length < 2;
  $('#split').title = docs.length < 2 ? '나란히 보기 (문서를 두 개 이상 열면 쓸 수 있습니다)' : '나란히 보기';
  $('#split').setAttribute('aria-pressed', panes.length > 1);
  document.documentElement.dataset.kind = cur?.kind ?? '';
  document.title = cur ? `${cur.name} - BetterMS` : 'BetterMS';
  glide($('.glide', tabs), cur?.tab);
  cur?.tab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

function show(d) {
  if (!d) panes = [];
  else if (!panes.includes(d)) {
    d.el.classList.toggle('back', cur && docs.indexOf(d) < docs.indexOf(cur));
    if (split && panes.length > 1) panes[panes.indexOf(cur)] = d;
    else panes = [d];
  }
  cur = d;
  if (d) used = [d, ...used.filter(x => x !== d)];
  refresh();
  d?.view?.focus?.();
}

function toggleSplit() {
  split = panes.length < 2;
  if (!split) panes = [cur];
  else {
    const other = used.find(d => d !== cur) ?? docs.find(d => d !== cur);
    cur ??= docs[0];
    panes = [cur, other === cur ? docs[1] : other];
  }
  refresh();
  panes.forEach(d => d.view?.resize?.());
}

async function close(d) {
  const i = docs.indexOf(d);
  if (i < 0) return;
  docs.splice(i, 1);
  used = used.filter(x => x !== d);
  api('close', { id: d.id }).catch(() => {});
  d.view?.destroy?.();
  d.el.remove();
  panes = panes.filter(p => p !== d);
  if (panes.length < 2) split = false;
  const w = d.tab.offsetWidth;
  d.tab.inert = true;
  d.tab.animate([{ width: w + 'px', opacity: 1 }, { width: 0, padding: 0, opacity: 0 }], { duration: calm.matches ? 1 : 180, easing: 'ease-out' }).finished.then(() => {
    d.tab.remove();
    glide($('.glide', tabs), cur?.tab);
  });
  if (cur === d) show(panes[0] ?? used[0] ?? null);
  else refresh();
}

// ───────── 열기 ─────────
export async function openPath(path, from) {
  const same = docs.find(d => d.path === path);
  if (same) return show(same);
  const name = path.split(/[\\/]/).pop();
  const wait = document.createElement('div');
  wait.className = 'wait';
  wait.role = 'status';
  wait.innerHTML = `${icon('text', 'fi')}<span>${esc(name)} 여는 중</span><i></i>`;
  stage.append(wait);
  let v;
  try {
    v = await api('open', { path });
    // 오래 걸리는 첫 시트는 화면이 멈추는 전환 효과 바깥에서 미리 받는다.
    if (v.type === 'book') v.first = await api('sheet', { id: v.id, sheet: v.active });
  } catch (e) {
    wait.remove();
    if (v) api('close', { id: v.id }).catch(() => {});
    toast(`${name}: ${e.message}`);
    return;
  }
  const d = { id: v.id, name: v.name, path, kind: v.kind };
  d.el = Object.assign(document.createElement('section'), { className: 'view' });
  d.el.dataset.kind = v.kind;
  d.el.setAttribute('aria-label', v.name);
  d.el.addEventListener('pointerdown', () => { if (cur !== d) { cur = d; refresh(); } }, true);
  d.tab = document.createElement('div');
  d.tab.className = 'tab';
  d.tab.role = 'tab';
  d.tab.dataset.kind = v.kind;
  d.tab.title = path;
  d.tab.innerHTML = `${icon(v.kind, 'fi')}<span>${esc(v.name)}</span><button aria-label="${esc(v.name)} 닫기" tabindex="-1">${icon('x')}</button>`;
  d.tab.onpointerdown = e => { if (e.button === 0 && !e.target.closest('button')) show(d); };
  d.tab.onauxclick = e => { if (e.button === 1) close(d); };
  d.tab.onkeydown = e => { if (e.key === 'Enter' || e.key === ' ') show(d); };
  $('button', d.tab).onclick = () => close(d);

  // 최근 목록의 종이가 첫 쪽으로 자라난다.
  const seed = from && $('.fi', from);
  if (seed) seed.style.viewTransitionName = 'paper';
  let first;
  await morph(async () => {
    wait.remove();
    if (seed) seed.style.viewTransitionName = '';
    docs.push(d);
    tabs.append(d.tab);
    show(d);
    const make = { pages: pagesView, slides: deckView, book: bookView, image: imageView }[v.type];
    try {
      if (make) d.view = await make(d.el, v, d);
      else if (v.type === 'pdf') d.el.innerHTML = `<iframe src="/m/${v.id}/file.pdf" title="${esc(v.name)}"></iframe>`;
      else d.el.innerHTML = `<div class="scroll" tabindex="0"><pre class="txt">${esc(v.text)}</pre></div>`;
    } catch (e) {
      close(d);
      toast(`${name}: ${e.message}`);
      return;
    }
    first = seed && $('.pg, .slide, .cv, .pic, .txt', d.el);
    if (first) first.style.viewTransitionName = 'paper';
    d.view?.focus?.();
  });
  if (first) first.style.viewTransitionName = '';
  glide($('.glide', tabs), cur?.tab);
  remember(d);
}

const openAll = async paths => { for (const p of paths ?? []) await openPath(p); };
async function pick() {
  const r = await win('pick');
  if (r) openAll(r.files);
  else { const p = prompt('파일 경로'); if (p) openPath(p); }
}

// ───────── 최근 문서 ─────────
const recent = () => { try { return JSON.parse(localStorage.recent ?? '[]'); } catch { return []; } };
function remember(d) {
  localStorage.recent = JSON.stringify([{ path: d.path, name: d.name, kind: d.kind, t: Date.now() }, ...recent().filter(r => r.path !== d.path)].slice(0, 40));
  drawRecent();
}
const rel = new Intl.RelativeTimeFormat('ko', { numeric: 'auto' });
function ago(t) {
  const m = (t - Date.now()) / 6e4;
  return m > -1 ? '방금' : m > -60 ? rel.format(Math.ceil(m), 'minute') : m > -1440 ? rel.format(Math.ceil(m / 60), 'hour') : rel.format(Math.ceil(m / 1440), 'day');
}
function drawRecent() {
  const ol = $('#recent ol');
  ol.innerHTML = recent().map((r, i) => `<li data-kind="${esc(r.kind)}" style="--i:${Math.min(i, 12)}"><button class="open" title="${esc(r.path)}">${icon(r.kind, 'fi')}<span style="min-width:0"><b>${esc(r.name)}</b><small>${esc(r.path.slice(0, -r.name.length - 1))}</small></span><time>${ago(r.t)}</time></button><button class="rm" aria-label="${esc(r.name)} 목록에서 지우기" title="목록에서 지우기">${icon('x')}</button></li>`).join('');
  [...ol.children].forEach((li, i) => {
    const r = recent()[i];
    $('.open', li).onclick = () => openPath(r.path, li);
    $('.rm', li).onclick = () => { localStorage.recent = JSON.stringify(recent().filter(x => x.path !== r.path)); drawRecent(); };
  });
}

// ───────── 창·단축키 ─────────
$('#home').onclick = () => { drawRecent(); show(null); };
$('#add').onclick = $('#drop').onclick = pick;
$('#split').onclick = toggleSplit;
const dark = v => { document.documentElement.classList.toggle('dark', v); };
$('#theme').onclick = () => { const v = !document.documentElement.classList.contains('dark'); localStorage.dark = +v; morph(() => dark(v)); };
const sys = matchMedia('(prefers-color-scheme: dark)');
const theme = () => dark(localStorage.dark ? localStorage.dark === '1' : sys.matches);
sys.onchange = theme;
theme();
$('#win').onclick = e => { const b = e.target.closest('button'); if (b) win(b.dataset.op); };

addEventListener('keydown', e => {
  if (!$('#show').hidden) return;
  const k = e.key.toLowerCase(), c = e.ctrlKey || e.metaKey;
  if (c && k === 'o') pick();
  else if (c && k === 'w') cur && close(cur);
  else if (c && k === 'tab') docs.length && show(docs[(docs.indexOf(cur) + (e.shiftKey ? -1 : 1) + docs.length) % docs.length]);
  else if (c && (k === '=' || k === '+')) cur?.view?.zoom?.(1);
  else if (c && k === '-') cur?.view?.zoom?.(-1);
  else if (c && k === '0') cur?.view?.zoom?.(0);
  else if (c && k === 'f' && cur?.view?.find) cur.view.find();
  else if (k === 'f5') cur?.view?.present?.();
  else if (c && ['r', 'p', 's'].includes(k)) { /* 브라우저 기본 동작만 막는다 */ }
  else return;
  e.preventDefault();
});
addEventListener('wheel', e => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  cur?.view?.zoom?.(e.deltaY < 0 ? 1 : -1);
}, { passive: false });
addEventListener('resize', () => { panes.forEach(d => d.view?.resize?.()); glide($('.glide', tabs), cur?.tab); });
addEventListener('contextmenu', e => { if (!getSelection().toString()) e.preventDefault(); });
// 문서 안의 링크: 바깥 주소는 기본 브라우저로, 책갈피는 그 자리로.
addEventListener('click', e => {
  const a = e.target.closest?.('a[href]');
  if (!a) return;
  e.preventDefault();
  const h = a.getAttribute('href');
  if (h.startsWith('#')) document.getElementById(h.slice(1))?.scrollIntoView({ behavior: calm.matches ? 'auto' : 'smooth', block: 'center' });
  else link(h);
});
export const link = url => { if (/^(https?|mailto):/i.test(url)) win('link', { url }); else toast('이 링크는 열 수 없습니다: ' + url); };

/** Rust 창이 부르는 함수들. */
window.bms = {
  drag: on => { document.body.classList.toggle('dragging', on); if (on && cur) toast('놓으면 새 탭으로 열립니다'); },
  drop: paths => { document.body.classList.remove('dragging'); openAll(paths); },
};

drawRecent();
const hello = await win('hello');
if (hello) { $('#win').hidden = false; openAll(hello.files); }
else openAll(new URLSearchParams(location.search).getAll('open'));
