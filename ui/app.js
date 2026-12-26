// 탭과 문서의 수명, 단축키를 맡는다. 문서 해석은 Rust 엔진(/api/*)이, 그리기는 각 화면 모듈이 한다.
//
// 화면 모듈은 make(el, v, d)로 만들고 아래를 돌려준다. 모두 없어도 되고, 있는 것만 메뉴와 단축키에 나온다.
//   sc                      스크롤되는 요소 (나란히 보기에서 같이 움직인다)
//   zoom(±1|0), zoomBy(k, x, y)   단추 확대, 포인터 자리 기준 확대
//   shown(), resize(), focus(), destroy()
//   state() / restore(s)    보던 자리를 JSON으로. 다시 열 때와 다시 불러올 때 쓴다
//   find                    find.js가 쓰는 찾기 도구
//   goto(): 쪽으로 이동 창, back(): 앞서 보던 자리, side(): 옆 목록, present(처음부터)
//   print() → { css, html }   인쇄할 쪽
//   commands() → [{ name, key, also, run, on, off }]   이 화면에만 있는 기능
//   menu(e) → [{ name, key, run, on, off } | null]     오른쪽 클릭 자리에 맞는 항목. Ctrl+C 항목이 있으면 공통 '복사'는 빠진다
//   keys: [[단축키, 설명]]   화면이 스스로 처리하는 단축키 (도움말에만 쓴다)
//   facts() → [[이름, 값, 주의?]]   문서 정보 창에 더할 것. 주의가 참이면 위쪽에 따로 알린다
//   goPage(i), page(), count()   있으면 검색 상자에서 쪽 번호로 간다
import { $, esc, icon, calm, sleep, clamp, perFrame, api, win, link, sheet, load, save, prefs, setPref, glide, morph, toast, menu, combo, typing, copyText, mid } from '/base.js';
import { bookView } from '/book.js';
import { pagesView } from '/word.js';
import { deckView } from '/deck.js';
import { textView, imageView, pdfView } from '/plain.js';
import * as finder from '/find.js';
import { print } from '/print.js';
import { drawStart } from '/start.js';
import * as panels from '/panels.js';

const VIEWS = { pages: pagesView, slides: deckView, book: bookView, image: imageView, text: textView, pdf: pdfView };
const root = document.documentElement, stage = $('#stage'), start = $('#start'), tabs = $('#tabs'), grip = $('#grip');

/** 열린 문서들: { path, name, kind, el, tab, state, status, id, view, stamp, info, peek }. status: idle → loading → ready | error | locked. peek: 폴더를 훑을 때 돌려쓰는 미리 보기 탭 */
export const docs = [];
/** 화면에 보이는 문서 (나란히 보기면 [왼쪽, 오른쪽]). cur는 조작 대상. */
export let panes = [], cur = null;
let split = false, together = false;
/** 최근에 본 차례 */
export let used = [];
/** 방금 닫은 문서 */
const closed = [];
/** 실제 창 안에서 도는가. 브라우저 개발 화면에는 창 기능이 없다. */
export let native = false, version = '';

// ───────── 보던 자리 ─────────
const places = load('places', {});
function keepPlace(d) {
  const s = d?.status === 'ready' && d.view?.state?.();
  if (!s) return;
  d.state = s;
  places[d.path] = { s, t: Date.now() };
  // 마지막으로 본 300개만 기억한다.
  const all = Object.keys(places);
  if (all.length > 300) delete places[all.reduce((a, b) => places[a].t < places[b].t ? a : b)];
  save('places', places);
}
/** 최근 문서와 보던 자리를 모두 지우고, 되돌리는 함수를 준다. */
export function forget() {
  const was = { ...places }, list = recent(), paths = last.paths;
  for (const k in places) delete places[k];
  last.paths = [];
  const keep = l => { save('recent', l); save('places', places); if (!began) save('session', last); };
  keep([]);
  return () => { Object.assign(places, was); last.paths = paths; keep(list); };
}
let keepT;
stage.addEventListener('scroll', e => {
  clearTimeout(keepT);
  keepT = setTimeout(() => panes.forEach(keepPlace), 400);
  // 따로 움직인 자리도 적어 두어야 다시 켰을 때 한꺼번에 따라가지 않는다.
  if (together && panes.length > 1) follow(e.target); else seen.set(e.target, [e.target.scrollTop, e.target.scrollLeft]);
}, { capture: true, passive: true });
addEventListener('pagehide', () => panes.forEach(keepPlace));

/** 같이 스크롤: 한쪽이 움직인 만큼 다른 쪽도 움직인다. */
const seen = new WeakMap();
function follow(sc) {
  const i = panes.findIndex(d => d.view?.sc === sc), other = panes[1 - i]?.view?.sc;
  if (i < 0 || !other) return;
  const was = seen.get(sc) ?? [sc.scrollTop, sc.scrollLeft], now = [sc.scrollTop, sc.scrollLeft];
  seen.set(sc, now);
  if (sc.dataset.led) return void delete sc.dataset.led;
  const y = other.scrollTop, x = other.scrollLeft;
  other.scrollTop += now[0] - was[0];
  other.scrollLeft += now[1] - was[1];
  if (other.scrollTop !== y || other.scrollLeft !== x) { other.dataset.led = 1; seen.set(other, [other.scrollTop, other.scrollLeft]); }
}

// ───────── 탭·화면 배치 ─────────
function refresh() {
  for (const d of docs) {
    d.el.hidden = !panes.includes(d);
    d.el.classList.toggle('cur', d === cur);
    d.tab.ariaSelected = d === cur;
    d.tab.classList.toggle('pane', panes.includes(d));
    d.tab.tabIndex = d === (cur ?? docs[0]) ? 0 : -1;
  }
  tabs.classList.toggle('two', panes.length > 1);
  // 떼었다 다시 붙이면 스크롤이 풀리고 문서 전체를 다시 배치하므로 순서만 바꾼다.
  panes.forEach((d, i) => { d.el.style.order = i * 2; });
  start.hidden = panes.length > 0;
  grip.hidden = panes.length < 2;
  stage.classList.toggle('two', panes.length > 1);
  const b = $('#split');
  b.disabled = !cur;
  b.ariaPressed = panes.length > 1;
  root.dataset.kind = cur?.kind ?? '';
  document.title = cur ? `${cur.name} - BetterMS` : 'BetterMS';
  $('#home').ariaPressed = !cur;
  marks();
  cur?.tab.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' });
  panels.follow(cur);
  // 아무것도 열지 않고 닫으면 지난번 목록을 남겨 둔다.
  if (began ||= docs.length > 0) save('session', { paths: [...new Set(docs.map(d => d.path))], cur: cur?.path });
}
let began = false;
/** 마지막 탭의 끝. scrollWidth에는 아직 미끄러지는 중인 표시 막대까지 들어간다. */
const tail = () => { const t = docs.at(-1)?.tab; return t ? t.offsetLeft + t.offsetWidth : 0; };
function marks() {
  const more = $('#more'), was = more.hidden;
  glide($('.glide', tabs), cur?.tab);
  more.hidden = tail() <= tabs.clientWidth + (was ? 1 : more.offsetWidth);
  $('span', more).textContent = docs.length;
  more.title = more.ariaLabel = `열린 문서 ${docs.length}개`;
  fade();
}
/** 가려진 탭이 있는 쪽 끝을 흐린다. */
const fade = perFrame(() => { tabs.classList.toggle('l', tabs.scrollLeft > 1); tabs.classList.toggle('r', tabs.scrollLeft + tabs.clientWidth < tail() - 1); });
tabs.addEventListener('scroll', fade, { passive: true });
// 탭이 자라나는 동안이나 글꼴이 오기 전에 잰 폭은 틀리므로 끝나면 다시 잰다.
tabs.addEventListener('animationend', marks);
document.fonts.ready.then(marks);
/** 탭 자리를 바꾸는 일(f)을 하고, 밀려난 탭들을 있던 자리에서 미끄러뜨린다. */
function flip(f, but) {
  const was = docs.map(d => [d, d.tab.offsetLeft]);
  f();
  if (calm.matches) return;
  const easing = getComputedStyle(root).getPropertyValue('--spring');
  for (const [d, x] of was) if (d !== but && d.tab.isConnected && x !== d.tab.offsetLeft) d.tab.animate([{ transform: `translateX(${x - d.tab.offsetLeft}px)` }, {}], { duration: 500, easing });
}
/** 초점을 지금 문서로. 읽는 중이거나 열지 못한 문서는 누를 곳이나 화면 자체에 둔다. */
export function focus() {
  if (!cur) $('#sift').focus({ preventScroll: true });
  else if (cur.view?.focus) cur.view.focus();
  else ($('.fail input, .fail .main', cur.el) ?? cur.el).focus();
}
/** 초점이 있던 자리(box)가 사라졌으면 문서로 돌린다. */
export function regain(box) {
  const at = document.activeElement;
  if (at === document.body || box.contains(at)) focus();
}
/** 화면이 바뀐 뒤 초점을 문서로. 파일 목록이나 탭, 메뉴를 자판으로 훑는 동안에는 빼앗지 않는다. */
function enter() {
  const at = document.activeElement;
  if (tabs.contains(at)) cur?.tab.focus({ preventScroll: true });
  else if (!$('#folder').contains(at) && !$('#menu').contains(at)) focus();
}

export function show(d) {
  // 여는 사이에 닫은 문서는 보이지 않는다.
  if (d?.gone) return;
  // 떠나는 문서의 메뉴를 남기면 닫힐 때 초점이 그 문서로 돌아간다.
  $('#menu').hidePopover();
  if (d && panes.includes(d)) { if (cur === d) refresh(); else focusPane(d); return enter(); }
  panes.forEach(p => { keepPlace(p); p.left = Date.now(); });
  if (!d) panes = [];
  else {
    d.el.classList.toggle('back', !!cur && docs.indexOf(d) < docs.indexOf(cur));
    panes = split && panes.length > 1 ? panes.with(panes.indexOf(cur), d) : [d];
  }
  cur = d;
  if (d) used = [d, ...used.filter(x => x !== d)];
  finder.moved();
  refresh();
  if (!d) drawStart();
  if (d?.status === 'idle') fill(d);
  d?.view?.shown?.();
  panes.forEach(p => p.view?.resize?.());
  enter();
}

/** 나란히 놓을 문서를 정한다. at: 조작할 문서 */
function lay(list, at = cur) {
  split = list.length > 1;
  panes = list;
  if (split) panes.forEach(settle);
  focusPane(at);
  for (const p of panes) if (p.status === 'idle') fill(p);
  refresh();
  panes.forEach(p => { p.view?.shown?.(); p.view?.resize?.(); });
  enter();
}
export function toggleSplit() {
  if (panes.length > 1) lay([cur]);
  else if (cur) lay([cur, used.find(d => d !== cur) ?? docs.find(d => d !== cur) ?? add(cur.path, { twin: true })]);
}
/** 나란히 보기 단추와 경계를 오른쪽 클릭했을 때 */
const splitMenu = () => [
  ...commands().filter(c => c.name.startsWith('나란히')),
  { head: '옆에 볼 문서' },
  ...docs.filter(d => d !== cur).map(d => ({ name: d.name, kind: d.kind, on: panes.length > 1 && panes.includes(d), run: () => partner(d) })),
];
function partner(d) {
  if (panes.length < 2 || panes.includes(d)) return beside(d, cur);
  lay(panes.map(p => p === cur ? p : d));
}
const swap = () => lay(panes.toReversed());
grip.ondblclick = () => { stage.style.removeProperty('--cut'); panes.forEach(d => d.view?.resize?.()); };
grip.onpointerdown = e => {
  grip.setPointerCapture(e.pointerId);
  const fit = perFrame(() => panes.forEach(d => d.view?.resize?.()));
  const { left, width } = stage.getBoundingClientRect();
  grip.onpointermove = e => { stage.style.setProperty('--cut', clamp((e.clientX - left) / width * 100, 18, 82) + '%'); fit(); };
  grip.onpointerup = grip.onpointercancel = () => { grip.onpointermove = null; };
};
grip.onkeydown = e => {
  const by = { ArrowLeft: -3, ArrowRight: 3 }[e.key];
  if (by) { stage.style.setProperty('--cut', clamp((parseFloat(stage.style.getPropertyValue('--cut')) || 50) + by, 18, 82) + '%'); panes.forEach(d => d.view?.resize?.()); }
};

export function close(d) {
  const i = docs.indexOf(d);
  if (i < 0) return;
  keepPlace(d);
  d.gone = true;
  flip(() => { d.tab.remove(); docs.splice(i, 1); }, d);
  if (d.status !== 'error' && !d.peek) closed.push({ path: d.path, i });
  used = used.filter(x => x !== d);
  if (d.id) api('close', { id: d.id }).catch(() => {});
  d.view?.destroy?.();
  d.el.remove();
  const seen = panes.includes(d);
  panes = panes.filter(p => p !== d);
  if (panes.length < 2) split = false;
  if (cur === d) show(panes[0] ?? used[0] ?? docs[Math.min(i, docs.length - 1)] ?? null);
  else refresh();
  // 남은 문서가 넓어진 자리에 다시 맞춘다.
  if (seen) panes.forEach(p => p.view?.resize?.());
  regain(d.el);
}
const closeAll = list => { for (const d of list) if (d !== cur) close(d); if (list.includes(cur)) close(cur); };
function reopen() {
  const c = closed.pop();
  if (!c) return toast('다시 열 탭이 없습니다');
  show(docs.find(d => d.path === c.path) ?? add(c.path, { at: c.i }));
}

// ───────── 열기 ─────────
const ICONS = { docx: /^(docx|docm|dotx)$/, xlsx: /^(xlsx|xlsm|xltx|csv|tsv)$/, pptx: /^(pptx|pptm|ppsx|potx)$/, hwp: /^hwpx?$/, pdf: /^pdf$/, image: /^(png|jpe?g|gif|webp|bmp|svg)$/ };
/** 아직 읽지 않은 파일의 아이콘을 이름만 보고 고른다. */
export const kindOf = name => Object.keys(ICONS).find(k => ICONS[k].test(name.split('.').pop().toLowerCase())) ?? 'text';

/** 탭만 만든다. 내용은 처음 볼 때 읽는다. */
export function add(path, { at = docs.length, twin, peek } = {}) {
  // 맥에서 온 파일 이름은 한글이 자모로 풀려 있다.
  const name = path.split(/[\\/]/).pop().normalize('NFC');
  const d = { path, name, kind: kindOf(name), status: 'idle', state: places[path]?.s, was: !!places[path], peek };
  if (twin) d.twin = true;
  d.el = Object.assign(document.createElement('section'), { className: 'view', id: `view-${++made}`, role: 'tabpanel', tabIndex: -1, hidden: true });
  d.el.addEventListener('pointerdown', () => { settle(d); focusPane(d); }, true);
  // 화면 자체에 온 초점은 자판이 듣는 곳으로 넘긴다.
  d.el.addEventListener('focusin', e => { focusPane(d); if (e.target === d.el) d.view?.focus?.(); });
  d.tab = document.createElement('div');
  d.tab.className = peek ? 'tab peek' : 'tab';
  d.tab.role = 'tab';
  d.tab.setAttribute('aria-controls', d.el.id);
  d.tab.ondblclick = () => settle(d);
  dress(d);
  d.tab.onpointerdown = e => { if (e.button === 0 && !e.target.closest('button')) { document.activeElement.blur(); show(d); drag(d, e); } };
  // 누른 탭이 초점을 가져가지 않아야 바로 문서를 자판으로 움직인다.
  d.tab.onmousedown = e => e.preventDefault();
  d.tab.onauxclick = e => { if (e.button === 1) close(d); };
  d.tab.oncontextmenu = e => menu(tabMenu(d), e);
  d.tab.onkeydown = e => {
    const i = docs.indexOf(d), to = { ArrowRight: docs[i + 1], ArrowLeft: docs[i - 1], Home: docs[0], End: docs.at(-1) }[e.key];
    if (to) { show(to); to.tab.focus({ preventScroll: true }); }
    else if (e.key === 'Enter' || e.key === ' ') { show(d); focus(); }
    else if (e.key === 'Delete') { close(d); (cur ?? docs[0])?.tab.focus(); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  docs.splice(at, 0, d);
  stage.append(d.el);
  docs[at + 1] ? docs[at + 1].tab.before(d.tab) : tabs.append(d.tab);
  return d;
}
let made = 0;
/** 미리 보기 탭을 보통 탭으로 굳힌다. */
export function settle(d) {
  if (!d.peek) return;
  d.peek = false;
  d.tab.classList.remove('peek');
  if (d.status === 'ready') remember(d);
}
function focusPane(d) { if (cur !== d && panes.includes(d)) { cur = d; used = [d, ...used.filter(x => x !== d)]; refresh(); finder.moved(); } }
function dress(d) {
  d.el.dataset.kind = d.tab.dataset.kind = d.kind;
  d.el.ariaLabel = d.tab.ariaLabel = d.name;
  d.tab.title = d.path;
  d.tab.innerHTML = `${icon(d.kind, 'fi')}${mid(d.name)}<button aria-label="${esc(d.name)} 닫기" title="닫기 (Ctrl+W)" tabindex="-1">${icon('x')}</button>`;
  $('button', d.tab).onclick = () => close(d);
}

/** 탭 끌어서 옮기기. 잡은 탭은 포인터를 따라오고 나머지는 비켜 준다. */
function drag(d, e) {
  const bar = $('.glide', tabs), x0 = e.clientX, grab = x0 - d.tab.getBoundingClientRect().left;
  let on = false;
  const move = e => {
    if (!on && Math.abs(e.clientX - x0) < 6) return;
    if (!on) { on = true; settle(d); tabs.classList.add('sorting'); d.tab.classList.add('lift'); d.tab.setPointerCapture(e.pointerId); }
    const box = tabs.getBoundingClientRect();
    if (e.clientX < box.left + 24) tabs.scrollLeft -= 12; else if (e.clientX > box.right - 24) tabs.scrollLeft += 12;
    const x = clamp(e.clientX - grab - box.left + tabs.scrollLeft, 0, tabs.scrollWidth - d.tab.offsetWidth), i = docs.indexOf(d);
    const over = by => { const t = docs[i + by]?.tab; return t && (x - t.offsetLeft) * by > -d.tab.offsetWidth / 2; };
    const by = over(-1) ? -1 : over(1) ? 1 : 0;
    if (by) flip(() => { docs[i + by].tab[by < 0 ? 'before' : 'after'](d.tab); [docs[i], docs[i + by]] = [docs[i + by], d]; }, d);
    d.tab.style.translate = `${x - d.tab.offsetLeft}px`;
    bar.style.transform = `translate(${x}px,0)`;
  };
  const up = () => {
    removeEventListener('pointermove', move);
    if (!on) return;
    const dx = d.tab.style.translate;
    d.tab.style.translate = '';
    d.tab.classList.remove('lift');
    tabs.classList.remove('sorting');
    if (!calm.matches) d.tab.animate([{ translate: dx }, {}], { duration: 500, easing: getComputedStyle(root).getPropertyValue('--spring') });
    refresh();
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up, { once: true });
  addEventListener('pointercancel', up, { once: true });
}

async function ask(d, more) {
  const v = await api('open', { path: d.path, ...more });
  // 오래 걸리는 첫 시트는 화면이 멈추는 전환 효과 바깥에서 미리 받는다.
  if (v.type === 'book') {
    const at = d.state?.at ?? v.active;
    v.active = v.sheets[at] ? at : v.active;
    try { v.first = await sheet(v.id, v.active); } catch (e) { api('close', { id: v.id }).catch(() => {}); throw e; }
  }
  return v;
}

/** 탭의 내용을 읽어 그린다. `seed`가 있으면 그 종이가 첫 쪽으로 자라난다. */
async function fill(d, { seed, ...more } = {}) {
  d.status = 'loading';
  const job = ask(d, { ...d.more, ...more }).then(v => ({ v }), error => ({ error }));
  // 금방 열리는 파일에는 진행 표시를 깜빡이지 않는다.
  const wait = sleep(140).then(() => {
    if (d.status !== 'loading' || d.gone || $('.lock', d.el)) return;
    d.el.innerHTML = `<div class="wait" role="status">${icon(d.kind, 'fi')}<span>${esc(d.name)} 여는 중</span><i></i><button class="btn">취소</button></div>`;
    $('button', d.el).onclick = () => close(d);
    if (d === cur) regain(d.el);
  });
  const { v, error } = await job;
  if (d.gone) return void (v && api('close', { id: v.id }).catch(() => {}));
  if (error) return error.locked ? locked(d, error) : failed(d, error);
  const old = d.kind;
  Object.assign(d, { id: v.id, kind: v.kind, stamp: v.stamp, info: v.info, type: v.type, status: 'ready' });
  // 암호는 바뀐 파일을 다시 읽을 때 쓰려고 탭이 열려 있는 동안만 둔다.
  if (more.password) d.more = more;
  if (old !== d.kind) dress(d);
  await draw(d, v, seed);
  void wait;
}

async function draw(d, v, seed) {
  let first, typing;
  const paint = async () => {
    if (seed) { seed.style.viewTransitionName = ''; if (!panes.includes(d)) show(d); }
    typing = $('#find', d.el)?.contains(document.activeElement);
    d.el.innerHTML = '';
    try {
      d.view = await VIEWS[v.type](d.el, v, d);
      if (d.state) d.view.restore?.(d.state);
    } catch (e) {
      console.error(e);
      api('close', { id: v.id }).catch(() => {});
      return failed(d, e);
    }
    first = seed && $('.pg, .slide, .cv, .pic, .txt', d.el);
    if (first) first.style.viewTransitionName = 'paper';
    if (d === cur) enter();
  };
  if (seed) {
    seed.style.viewTransitionName = 'paper';
    await morph(paint);
    if (first) first.style.viewTransitionName = '';
  } else await paint();
  if (d.gone) return d.view?.destroy?.();
  if (d.status !== 'ready') return;
  refresh();
  finder.moved(d);
  if (typing) $('#find input', d.el)?.focus();
  if (!d.peek) remember(d);
  if (d.was && !d.peek && d === cur && d.state && d.view.away?.()) toast('지난번에 보던 곳입니다', { key: 'place', ms: 4500, act: ['처음으로', () => { d.view.top?.(); d.view.focus?.(); }] });
  d.was = false;
}

function failed(d, e) {
  d.status = 'error';
  d.view = null;
  d.el.innerHTML = `<div class="fail" role="alert">${icon(d.kind, 'fi')}<h2>${esc(d.name)}</h2><p>${esc(e.message)}</p><div><button class="btn main again">다시 시도</button>${native ? '<button class="btn launch">다른 앱으로 열기</button>' : ''}<button class="btn end">탭 닫기</button></div></div>`;
  $('.again', d.el).onclick = () => fill(d);
  $('.end', d.el).onclick = () => close(d);
  if (native) $('.launch', d.el).onclick = () => win('launch', { path: d.path });
  refresh();
  if (d === cur) enter();
}

function locked(d, e) {
  const again = d.status === 'loading' && $('.lock', d.el);
  d.status = 'locked';
  d.el.innerHTML = `<form class="fail lock">${icon(d.kind, 'fi')}<h2>${esc(d.name)}</h2><p id="lock-${docs.indexOf(d)}" role="alert">${esc(e.message)}</p><label>암호<input type="password" autocomplete="off" aria-describedby="lock-${docs.indexOf(d)}"></label><div><button class="btn main">열기</button><button type="button" class="btn end">탭 닫기</button></div></form>`;
  $('.end', d.el).onclick = () => close(d);
  $('form', d.el).onsubmit = e => {
    e.preventDefault();
    const b = $('.main', d.el), password = $('input', d.el).value;
    if (!password) return $('input', d.el).focus();
    b.disabled = true;
    b.textContent = '여는 중';
    fill(d, { password });
  };
  refresh();
  if (d === cur) enter();
  if (again && !calm.matches) $('input', d.el).animate([{ transform: 'translateX(-6px)' }, { transform: 'translateX(5px)' }, { transform: 'none' }], 220);
}

/** 문서를 연다. 이미 열려 있으면 그 탭으로 간다. peek: 미리 보기 탭 하나를 돌려쓴다. back: 앞 문서로 거슬러 간다 */
export async function openPath(path, from, { peek, back } = {}) {
  const same = docs.find(d => d.path === path);
  if (same) { if (!peek) settle(same); return show(same); }
  if (peek) {
    // 옆 화면에 있는 미리 보기를 돌려쓰면 그쪽 화면이 닫힌다.
    if (cur && !cur.peek) panes.forEach(settle);
    const old = docs.find(d => d.peek), d = add(path, { at: old || cur ? docs.indexOf(old ?? cur) + (back ? 0 : 1) : undefined, peek });
    if (old) d.tab.style.animation = 'none';
    show(d);
    if (old) close(old);
    return;
  }
  const seed = from && !calm.matches && $('.fi', from);
  const d = add(path);
  if (!seed) return void show(d);
  // 최근 목록에서 열면 목록을 둔 채 잠깐 기다렸다가 종이가 자라나게 한다.
  const done = fill(d, { seed });
  await Promise.race([done, sleep(400)]);
  if (d.status !== 'ready' && !panes.includes(d)) { seed.style.viewTransitionName = ''; show(d); }
}
export function openAll(paths = []) {
  if (paths.length === 1) return void openPath(paths[0]);
  // 여러 개를 한꺼번에 열면 첫 문서만 바로 읽고 나머지는 탭을 누를 때 읽는다.
  const list = paths.map(p => docs.find(d => d.path === p) ?? add(p));
  if (list[0]) show(list[0]);
}
export async function pick() {
  const r = await win('pick');
  if (r) openAll(r.files);
  else if (!native) { const p = prompt('파일 경로'); if (p) openPath(p); }
}

// ───────── 다시 불러오기 ─────────
export async function reload(d = cur, more) {
  if (!d) return;
  if (d.status !== 'ready') return void (d.status !== 'loading' && fill(d));
  // 처음 그리는 중이면 아직 화면이 없다.
  if (d.busy || !d.view) return;
  d.busy = true;
  const held = $('#menu:popover-open');
  try {
    keepPlace(d);
    const v = await ask(d, { ...d.more, ...more });
    if (d.gone) return void api('close', { id: v.id }).catch(() => {});
    const old = d.id;
    d.more = { ...d.more, ...more };
    Object.assign(d, { id: v.id, stamp: v.stamp, info: v.info });
    // 읽는 사이에 연 메뉴는 곧 사라질 화면에 대고 일한다.
    if (!held && panes.includes(d)) $('#menu').hidePopover();
    d.view.destroy?.();
    await draw(d, v);
    api('close', { id: old }).catch(() => {});
    return d.status === 'ready';
  } catch (e) {
    toast(e.locked ? `${d.name}: 암호가 걸린 문서입니다. 탭을 닫고 다시 열어 주세요.` : `${d.name}: ${e.message}`, { key: 'reload' + d.path });
  } finally { d.busy = false; }
}
/** 탭은 그대로 두고 문서만 바꾼다 (그림 넘겨 보기). v: 이미 읽어 둔 응답 */
export async function become(d, v, back) {
  if (d.busy) return void api('close', { id: v.id }).catch(() => {});
  d.busy = true;
  keepPlace(d);
  if (panes.includes(d)) $('#menu').hidePopover();
  const { id, view, path } = d;
  Object.assign(d, { path: v.path, name: v.name, kind: v.kind, id: v.id, stamp: v.stamp, info: v.info, state: places[v.path]?.s, more: undefined });
  d.el.classList.toggle('back', back);
  dress(d);
  view.destroy?.();
  await draw(d, v);
  d.busy = false;
  // 넘겨 본 그림마다 최근 문서에 쌓지 않고, 지금 그림 하나만 남긴다.
  save('recent', recent().filter(r => r.path !== path || r.pin));
  api('close', { id }).catch(() => {});
}
/** 최근에 본 셋을 뺀 탭을 3분 넘게 안 보면 화면과 엔진의 문서를 놓아 준다. 다시 볼 때 보던 자리로 읽는다. */
function doze() {
  for (const d of used.slice(3)) {
    // 자리를 되살릴 수 없는 화면(PDF), 없어진 파일, 쓰는 중인 문서는 그대로 둔다.
    if (d.status !== 'ready' || !d.view?.state || d.busy || d.peek || panes.includes(d) || Date.now() - d.left < 180000 || d.tab.matches('.lost')) continue;
    if ($('#find', d.el) || [...d.el.querySelectorAll('audio, video')].some(m => !m.paused)) continue;
    api('close', { id: d.id }).catch(() => {});
    d.view.destroy?.();
    d.el.replaceChildren();
    Object.assign(d, { view: null, id: null, status: 'idle' });
  }
}
/** 다른 프로그램이 저장하면 알아차린다. 저장이 끝나 두 번 연속 같을 때만 움직인다. */
async function watch() {
  doze();
  const list = docs.filter(d => d.status === 'ready');
  if (document.hidden || !list.length) return;
  const now = await api('stat', { paths: list.map(d => d.path) }).catch(() => null);
  now?.forEach((s, i) => {
    const d = list[i], key = String(s), view = d.view;
    d.tab.classList.toggle('lost', !s);
    if (!s || key === String(d.stamp)) return void (d.next = null);
    // 로그처럼 뒤에 덧붙기만 한 글은 쓰는 도중이라도 덧붙은 만큼만 읽는다.
    if (prefs.reload && view?.grow && s[1] > d.stamp[1]) return void view.grow().then(ok => { if (ok) d.stamp = s; else view.grow = null; });
    if (d.next !== key) return void (d.next = key);
    // 열어 둔 메뉴와 시트의 필터 상자, 쪽 번호 칸은 지금 화면에 대고 일하므로 다 쓴 다음에 읽는다.
    if (prefs.reload && $('#menu:popover-open, .view:not([hidden]) :is(.bpop:popover-open, input:is(.n, .at))')) return;
    const was = d.stamp;
    d.stamp = s;
    if (prefs.reload) reload(d).then(ok => {
      if (ok) toast(`${d.name}: 바뀐 내용을 불러왔습니다`, { key: 'reload' + d.path });
      // 저장하는 프로그램이 잠깐 붙들고 있을 수 있다. 망가진 파일을 끝없이 읽지 않도록 다섯 번까지만 다시 읽는다.
      else if ((d.tries = d.bad === key ? d.tries + 1 : 1) < 5) { d.bad = key; d.stamp = was; }
    });
    else toast(`${d.name}: 파일이 바뀌었습니다`, { key: 'reload' + d.path, ms: 12000, act: ['다시 불러오기', () => reload(d)] });
  });
}
setInterval(watch, 1500);

// ───────── 최근 문서 ─────────
/** [{ path, name, kind, t, pin }] 새것부터 */
export const recent = () => load('recent', []);
export function remember(d) {
  const all = recent(), pin = all.find(r => r.path === d.path)?.pin;
  save('recent', [{ path: d.path, name: d.name, kind: d.kind, t: Date.now(), pin }, ...all.filter(r => r.path !== d.path)].filter((r, i) => i < 60 || r.pin));
}

// ───────── 명령·단축키 ─────────
const turn = by => { if (docs.length) show(docs.at((cur ? docs.indexOf(cur) + by : Math.min(by, 0)) % docs.length)); };
const v = name => cur?.view?.[name];
export const reveal = d => win('reveal', { path: d.path });
function tabMenu(d) {
  const i = docs.indexOf(d);
  return [
    { name: '닫기', key: 'Ctrl+W', run: () => close(d) },
    { name: '다른 탭 모두 닫기', off: docs.length < 2, run: () => { show(d); closeAll(docs.filter(x => x !== d)); } },
    { name: '오른쪽 탭 닫기', off: i === docs.length - 1, run: () => closeAll(docs.slice(i + 1)) },
    null,
    { name: '옆에 나란히 보기', off: d === cur && docs.length < 2, run: () => beside(d) },
    { name: '다시 불러오기', key: 'Ctrl+R', run: () => reload(d) },
    null,
    ...(native ? [{ name: '폴더에서 보기', run: () => reveal(d) }, { name: '다른 앱으로 열기', run: () => win('launch', { path: d.path }) }] : []),
    { name: '경로 복사', run: () => copyText(d.path, '경로를 복사했습니다') },
    { name: '문서 정보', run: () => panels.info(d) },
  ];
}
function beside(d, stay = d) {
  const other = d === cur ? used.find(x => x !== d) ?? docs.find(x => x !== d) : cur;
  if (other) lay([other, d], stay);
}

/** 지금 쓸 수 있는 모든 명령. 단축키, 검색 상자(Ctrl+K), 도움말(F1)이 이 목록 하나를 본다. */
export const commands = () => [
  { group: '파일', name: '파일 열기', key: 'Ctrl+O', run: pick },
  { group: '파일', name: '같은 폴더의 파일', key: 'Ctrl+Shift+E', off: !cur, on: !!prefs.folder, run: panels.folder },
  { group: '파일', name: '같은 폴더의 다음 파일', key: 'Alt+PageDown', off: !cur, run: () => panels.neighbor(1) },
  { group: '파일', name: '같은 폴더의 이전 파일', key: 'Alt+PageUp', off: !cur, run: () => panels.neighbor(-1) },
  { group: '파일', name: '인쇄 또는 PDF로 저장', key: 'Ctrl+P', off: !v('print'), run: () => print(cur) },
  { group: '파일', name: '다시 불러오기', key: 'Ctrl+R', off: !cur, run: () => { $('#menu').hidePopover(); reload(); } },
  { group: '파일', name: '문서 정보', key: 'Ctrl+I', off: !cur, run: () => panels.info(cur) },
  { group: '탭', name: '탭 닫기', key: 'Ctrl+W', also: ['Ctrl+F4'], off: !cur, run: () => close(cur) },
  { group: '탭', name: '닫은 탭 다시 열기', key: 'Ctrl+Shift+T', off: !closed.length, run: reopen },
  { group: '탭', name: '다음 탭', key: 'Ctrl+Tab', off: docs.length < 2, run: () => turn(1) },
  { group: '탭', name: '이전 탭', key: 'Ctrl+Shift+Tab', off: docs.length < 2, run: () => turn(-1) },
  { group: '탭', name: '1~8번째 탭, 마지막 탭', key: 'Ctrl+1~9', help: true },
  { group: '보기', name: '나란히 보기', key: 'Ctrl+\\', off: !cur, on: panes.length > 1, run: toggleSplit },
  { group: '보기', name: '나란히 보기 좌우 바꾸기', off: panes.length < 2, run: swap },
  { group: '보기', name: '나란히 보기 같이 스크롤', off: panes.length < 2, on: together, run: () => { together = !together; toast(together ? '두 문서가 같이 움직입니다' : '따로 스크롤합니다', { key: 'together' }); } },
  { group: '보기', name: '옆 목록', key: 'Ctrl+B', off: !v('side'), run: () => v('side')() },
  { group: '보기', name: '확대', key: 'Ctrl+=', also: ['Ctrl+Shift+='], off: !v('zoom'), run: () => v('zoom')(1) },
  { group: '보기', name: '축소', key: 'Ctrl+-', off: !v('zoom'), run: () => v('zoom')(-1) },
  { group: '보기', name: '원래 크기', key: 'Ctrl+0', off: !v('zoom'), run: () => v('zoom')(0) },
  { group: '보기', name: '전체 화면', key: 'F11', on: full, run: fullscreen },
  { group: '보기', name: '어두운 화면', on: root.classList.contains('dark'), run: () => setPref('theme', root.classList.contains('dark') ? 'light' : 'dark') },
  { group: '이동', name: '찾기', key: 'Ctrl+F', off: !v('find'), run: () => finder.open(cur) },
  { group: '이동', name: '다음 결과', key: 'F3', off: !v('find'), run: () => finder.step(cur, 1) },
  { group: '이동', name: '이전 결과', key: 'Shift+F3', off: !v('find'), run: () => finder.step(cur, -1) },
  { group: '이동', name: '쪽으로 이동', key: 'Ctrl+G', off: !v('goto'), run: () => v('goto')() },
  { group: '이동', name: '보던 자리로 돌아가기', key: 'Alt+ArrowLeft', off: !v('back'), run: () => v('back')() },
  { group: '이동', name: '다음 영역으로', key: 'F6', run: () => region(1) },
  { group: '이동', name: '이전 영역으로', key: 'Shift+F6', run: () => region(-1) },
  { group: '발표', name: '처음부터 발표', key: 'F5', off: !v('present'), run: () => v('present')(true) },
  { group: '발표', name: '지금 슬라이드부터 발표', key: 'Shift+F5', off: !v('present'), run: () => v('present')(false) },
  { group: '도움', name: '검색', key: 'Ctrl+K', run: () => panels.palette() },
  { group: '도움', name: '단축키 보기', key: 'F1', run: () => panels.help() },
  { group: '도움', name: '설정', key: 'Ctrl+,', run: () => panels.settings() },
  ...(v('commands')?.() ?? []).map(c => ({ group: '이 문서', ...c })),
];
let full = false;
async function fullscreen() {
  full = native ? !full : !document.fullscreenElement;
  if (native) await win('full', { on: full });
  else await (full ? root.requestFullscreen() : document.exitFullscreen()).catch(() => {});
}

/** 제목 표시줄 → 파일 목록 → 옆 목록 → 문서 → 단추 줄 차례로 초점을 옮긴다. */
function region(by) {
  const el = cur?.el, list = [$('#bar'), $('#folder'), ...(el ? [$('.side.on', el), $('#find', el), $('.scroll, .sc, iframe', el) ?? el, $('.dock, .foot', el)] : [start])].filter(x => x?.checkVisibility());
  const at = list.findLastIndex(x => x.contains(document.activeElement));
  const to = list.at((at < 0 ? by < 0 ? -1 : 0 : at + by) % list.length);
  const inner = to.matches('.scroll, .sc, iframe') ? to : $('[aria-selected=true], [aria-current=true]', to) ?? $('button:not(:disabled, [tabindex="-1"]), input', to);
  inner?.focus({ focusVisible: true });
}

addEventListener('keydown', e => {
  if (e.defaultPrevented || e.isComposing || !$('#show').hidden) return;
  // 창이 떠 있는 동안에는 뒤에 있는 문서를 건드리지 않는다.
  if ($('#panel').open) return panels.keydown(e);
  if (e.key === 'Escape' && cur && $('#bar').contains(document.activeElement)) return focus();
  const k = combo(e), mod = /^(Ctrl|Alt)|^(Shift\+)?F\d/.test(k);
  if (!mod && typing(e)) return;
  if (/^Ctrl\+[1-9]$/.test(k)) { const d = k.endsWith('9') ? docs.at(-1) : docs[+k.at(-1) - 1]; if (d) show(d); }
  else {
    const c = commands().find(c => c.run && (c.key === k || c.also?.includes(k)));
    if (c) { if (!c.off) c.run(); }
    // 문서 화면에 맞지 않는 브라우저 기본 동작(저장, 새 창, 소스 보기 등)은 막는다.
    else if (!/^Ctrl\+(Shift\+)?[SNUJHDLE]$/.test(k)) return;
  }
  e.preventDefault();
});
addEventListener('wheel', e => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  const d = panes.find(p => p.el.contains(e.target)) ?? cur;
  // 휠은 한 칸이 100쯤, 터치패드로 벌리는 동작은 훨씬 잘게 들어온다.
  d?.view?.zoomBy?.(Math.abs(e.deltaY) >= 50 ? (e.deltaY < 0 ? 1.1 : 1 / 1.1) : Math.exp(-e.deltaY * .01), e.clientX, e.clientY);
}, { passive: false });
tabs.addEventListener('wheel', e => { if (!e.ctrlKey) tabs.scrollLeft += e.deltaY || e.deltaX; }, { passive: true });
// 창뿐 아니라 옆에 파일 목록이 열리고 닫힐 때도 크기가 바뀐다.
new ResizeObserver(() => { panes.forEach(d => d.view?.resize?.()); marks(); cur?.tab.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }).observe(stage);
addEventListener('contextmenu', e => {
  if (e.defaultPrevented || typing(e)) return;
  e.preventDefault();
  const d = panes.find(p => p.el.contains(e.target));
  if (!d?.view || e.target.closest('.dock, #find')) return;
  const s = getSelection(), on = !s.isCollapsed && d.el.contains(s.anchorNode), text = on ? s.toString().trim() : '', short = text && text.length < 60 && !text.includes('\n'), all = commands();
  // 고른 글 없이 화면이 스스로 복사하는 것(모두 고른 큰 글)은 화면의 복사 처리기에서 받아 온다.
  const grab = () => { const c = new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }); e.target.dispatchEvent(c); return c.clipboardData.getData('text/plain'); };
  const own = d.view.menu?.(e) ?? [], copy = on ? () => toast(document.execCommand('copy') ? '복사했습니다' : '클립보드에 복사하지 못했습니다', { key: 'copy', ms: 1800 }) : grab() && (() => copyText(grab()));
  menu([
    ...(copy && !own.some(x => x?.key === 'Ctrl+C') ? [{ name: '복사', key: 'Ctrl+C', run: copy }] : []),
    ...(short && d.view.find ? [{ name: `'${text.length > 20 ? text.slice(0, 20) + '…' : text}' 찾기`, run: () => finder.open(d, text) }] : []),
    null,
    ...own,
    null,
    ...all.filter(c => ['Ctrl+F', 'Ctrl+P', 'Ctrl+I'].includes(c.key) && !c.off),
  ], e);
});
// 문서 안의 링크: 바깥 주소는 기본 브라우저로. 책갈피(#)는 각 화면이 먼저 처리한다.
addEventListener('click', e => {
  const a = e.target.closest?.('a[href]');
  if (!a || e.defaultPrevented) return;
  e.preventDefault();
  const h = a.getAttribute('href');
  if (!h.startsWith('#')) link(h);
});
// 화면 전환이 도는 동안 누른 것은 모두 뿌리 요소에 떨어진다. 그 때문에 초점까지 잃지는 않게 한다.
root.addEventListener('mousedown', e => { if (e.target === root) e.preventDefault(); });
// 메뉴를 부른 것이 그사이 다시 그려져 사라졌으면 초점이 돌아갈 곳이 없다.
$('#menu').addEventListener('toggle', e => { if (e.newState === 'closed') setTimeout(() => { if (!e.target.matches(':popover-open')) regain(e.target); }); });
// PDF 화면(iframe)을 누르면 이쪽에는 아무 이벤트도 오지 않으므로 초점이 옮겨 간 것으로 안다.
addEventListener('blur', () => setTimeout(() => { const d = panes.find(p => p.el.contains(document.activeElement)); if (d) focusPane(d); }));

// ───────── 창 ─────────
const sys = matchMedia('(prefers-color-scheme: dark)');
const theme = () => { root.classList.toggle('dark', prefs.theme === 'dark' || prefs.theme === 'system' && sys.matches); root.dataset.tone = prefs.tone; };
sys.onchange = theme;
addEventListener('prefs', e => { if (['theme', 'tone'].includes(e.detail)) morph(theme); if (e.detail === 'ui') win('scale', { ui: prefs.ui }); });
theme();
$('#home').onclick = () => show(null);
$('#add').onclick = pick;
$('#split').onclick = toggleSplit;
$('#split').oncontextmenu = grip.oncontextmenu = e => { e.preventDefault(); e.stopPropagation(); if (cur) menu(splitMenu(), e); };
$('#more').onclick = e => menu(docs.map(d => ({ name: d.name, kind: d.kind, on: d === cur, run: () => show(d) })), e);
$('#search').onclick = () => panels.palette();
$('#look').onclick = e => menu(panels.lookMenu(), e);
$('#win').onclick = e => { const b = e.target.closest('button'); if (b) win(b.dataset.op); };

/** Rust 창이 부르는 함수들. */
window.bms = {
  drag: on => { document.body.classList.toggle('dragging', on); },
  drop: paths => { document.body.classList.remove('dragging'); $('#panel').close(); openAll(paths); },
  max: on => {
    const b = $('#win [data-op=max]');
    b.ariaLabel = b.title = on ? '이전 크기로' : '최대화';
    $('use', b).setAttribute('href', on ? '#i-restore' : '#i-max');
  },
};

/** 지난번에 열려 있던 문서들 */
export const last = load('session', { paths: [] });
export const openLast = () => { const list = last.paths.map(p => docs.find(d => d.path === p) ?? add(p)); last.paths = []; show(list.find(d => d.path === last.cur) ?? list[0] ?? null); };
const hello = await win('hello');
native = !!hello;
version = hello?.ver ?? '';
$('#win').hidden = !native;
if (prefs.ui !== 1) win('scale', { ui: prefs.ui });
const files = hello?.files ?? new URLSearchParams(location.search).getAll('open');
if (files.length) openAll(files);
// 여기까지 오는 사이에 끌어다 놓은 문서가 있으면 그것을 본다.
else if (!docs.length) { if (prefs.restore && last.paths.length) openLast(); else show(null); }
