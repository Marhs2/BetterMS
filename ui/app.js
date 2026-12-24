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
//   menu(e) → [{ name, key, run, on, off } | null]     오른쪽 클릭 자리에 맞는 항목
//   keys: [[단축키, 설명]]   화면이 스스로 처리하는 단축키 (도움말에만 쓴다)
import { $, esc, icon, calm, sleep, clamp, perFrame, api, win, link, sheet, load, save, prefs, setPref, glide, morph, toast, menu, combo, typing, copyText } from '/base.js';
import { bookView } from '/book.js';
import { pagesView } from '/word.js';
import { deckView } from '/deck.js';
import { textView, imageView, pdfView } from '/plain.js';
import * as finder from '/find.js';
import { print } from '/print.js';
import { drawStart } from '/start.js';
import * as panels from '/panels.js';

const VIEWS = { pages: pagesView, slides: deckView, book: bookView, image: imageView, text: textView, pdf: pdfView };
const stage = $('#stage'), start = $('#start'), tabs = $('#tabs'), grip = $('#grip');

/** 열린 문서들: { path, name, kind, el, tab, state, status, id, view, stamp, info }. status: idle → loading → ready | error | locked */
export const docs = [];
/** 화면에 보이는 문서 (나란히 보기면 [왼쪽, 오른쪽]). cur는 조작 대상. */
export let panes = [], cur = null;
let split = false, together = false, used = [];
/** 방금 닫은 문서 */
const closed = [];
/** 실제 창 안에서 도는가. 브라우저 개발 화면에는 창 기능이 없다. */
export let native = false;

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
let keepT;
stage.addEventListener('scroll', e => {
  clearTimeout(keepT);
  keepT = setTimeout(() => panes.forEach(keepPlace), 400);
  if (together && panes.length > 1) follow(e.target);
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
  // 떼었다 다시 붙이면 스크롤이 풀리고 문서 전체를 다시 배치하므로 순서만 바꾼다.
  panes.forEach((d, i) => { d.el.style.order = i * 2; });
  start.hidden = panes.length > 0;
  grip.hidden = panes.length < 2;
  stage.classList.toggle('two', panes.length > 1);
  const b = $('#split');
  b.disabled = !cur;
  b.ariaPressed = panes.length > 1;
  document.documentElement.dataset.kind = cur?.kind ?? '';
  document.title = cur ? `${cur.name} - BetterMS` : 'BetterMS';
  $('#home').ariaPressed = !cur;
  marks();
  cur?.tab.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' });
  save('session', { paths: docs.map(d => d.path), cur: cur?.path });
}
const marks = () => { glide($('.glide', tabs), cur?.tab); $('#more').hidden = tabs.scrollWidth <= tabs.clientWidth + 1; };

export function show(d) {
  if (d && panes.includes(d)) { if (cur !== d) { cur = d; refresh(); finder.moved(); } return void d.view?.focus?.(); }
  panes.forEach(keepPlace);
  if (!d) panes = [];
  else {
    d.el.classList.toggle('back', !!cur && docs.indexOf(d) < docs.indexOf(cur));
    panes = split && panes.length > 1 ? panes.with(panes.indexOf(cur), d) : [d];
  }
  cur = d;
  if (d) used = [d, ...used.filter(x => x !== d)];
  else drawStart();
  finder.moved();
  refresh();
  if (d?.status === 'idle') fill(d);
  d?.view?.shown?.();
  panes.forEach(p => p.view?.resize?.());
  d?.view?.focus?.();
}

export async function toggleSplit() {
  if (panes.length > 1) { split = false; panes = [cur]; }
  else {
    if (!cur) return;
    const other = used.find(d => d !== cur) ?? docs.find(d => d !== cur) ?? add(cur.path, { twin: true });
    split = true;
    panes = [cur, other];
    if (other.status === 'idle') fill(other);
  }
  refresh();
  panes.forEach(d => { d.view?.shown?.(); d.view?.resize?.(); });
  cur?.view?.focus?.();
}
const swap = () => { panes.reverse(); refresh(); };
grip.ondblclick = () => { stage.style.removeProperty('--cut'); panes.forEach(d => d.view?.resize?.()); };
grip.onpointerdown = e => {
  grip.setPointerCapture(e.pointerId);
  const fit = perFrame(() => panes.forEach(d => d.view?.resize?.()));
  grip.onpointermove = e => { stage.style.setProperty('--cut', clamp(e.clientX / innerWidth * 100, 18, 82) + '%'); fit(); };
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
  docs.splice(i, 1);
  d.gone = true;
  if (d.status !== 'error') closed.push({ path: d.path, i });
  used = used.filter(x => x !== d);
  if (d.id) api('close', { id: d.id }).catch(() => {});
  d.view?.destroy?.();
  d.el.remove();
  panes = panes.filter(p => p !== d);
  if (panes.length < 2) split = false;
  const w = d.tab.offsetWidth;
  d.tab.inert = true;
  d.tab.animate([{ width: w + 'px', minWidth: 0, opacity: 1 }, { width: 0, minWidth: 0, padding: 0, opacity: 0 }], { duration: calm.matches ? 1 : 180, easing: 'ease-out' }).finished.then(() => { d.tab.remove(); marks(); });
  if (cur === d) show(panes[0] ?? used[0] ?? docs[Math.min(i, docs.length - 1)] ?? null);
  else refresh();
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
export function add(path, { at = docs.length, twin } = {}) {
  const name = path.split(/[\\/]/).pop();
  const d = { path, name, kind: kindOf(name), status: 'idle', state: places[path]?.s, was: !!places[path] };
  if (twin) d.twin = true;
  d.el = Object.assign(document.createElement('section'), { className: 'view', ariaLabel: name });
  d.el.addEventListener('pointerdown', () => focusPane(d), true);
  d.el.addEventListener('focusin', () => focusPane(d));
  d.tab = document.createElement('div');
  d.tab.className = 'tab';
  d.tab.role = 'tab';
  d.tab.title = path;
  dress(d);
  d.tab.onpointerdown = e => { if (e.button === 0 && !e.target.closest('button')) { show(d); drag(d, e); } };
  d.tab.onauxclick = e => { if (e.button === 1) close(d); };
  d.tab.oncontextmenu = e => menu(tabMenu(d), e);
  d.tab.onkeydown = e => {
    const i = docs.indexOf(d), to = { ArrowRight: docs[i + 1], ArrowLeft: docs[i - 1], Home: docs[0], End: docs.at(-1) }[e.key];
    if (to) { show(to); to.tab.focus(); }
    else if (e.key === 'Enter' || e.key === ' ') show(d);
    else if (e.key === 'Delete') { close(d); cur?.tab.focus(); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  docs.splice(at, 0, d);
  stage.append(d.el);
  docs[at + 1] ? docs[at + 1].tab.before(d.tab) : tabs.append(d.tab);
  return d;
}
function focusPane(d) { if (cur !== d && panes.includes(d)) { cur = d; used = [d, ...used.filter(x => x !== d)]; refresh(); finder.moved(); } }
function dress(d) {
  d.el.dataset.kind = d.tab.dataset.kind = d.kind;
  d.tab.innerHTML = `${icon(d.kind, 'fi')}<span>${esc(d.name)}</span><button aria-label="${esc(d.name)} 닫기" title="닫기 (Ctrl+W)" tabindex="-1">${icon('x')}</button>`;
  $('button', d.tab).onclick = () => close(d);
}

/** 탭 끌어서 옮기기 */
function drag(d, e) {
  const x0 = e.clientX;
  let on = false;
  const move = e => {
    if (!on && Math.abs(e.clientX - x0) < 6) return;
    if (!on) { on = true; d.tab.classList.add('lift'); d.tab.setPointerCapture(e.pointerId); }
    const i = docs.indexOf(d), l = docs[i - 1]?.tab, r = docs[i + 1]?.tab;
    const mid = t => { const b = t.getBoundingClientRect(); return b.left + b.width / 2; };
    if (l && e.clientX < mid(l)) { l.before(d.tab); [docs[i - 1], docs[i]] = [d, docs[i - 1]]; }
    else if (r && e.clientX > mid(r)) { r.after(d.tab); [docs[i + 1], docs[i]] = [d, docs[i + 1]]; }
    marks();
  };
  const up = () => { d.tab.classList.remove('lift'); removeEventListener('pointermove', move); if (on) refresh(); };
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
  const job = ask(d, more).then(v => ({ v }), error => ({ error }));
  // 금방 열리는 파일에는 진행 표시를 깜빡이지 않는다.
  const wait = sleep(140).then(() => {
    if (d.status !== 'loading' || d.gone || $('.lock', d.el)) return;
    d.el.innerHTML = `<div class="wait" role="status">${icon(d.kind, 'fi')}<span>${esc(d.name)} 여는 중</span><i></i><button class="btn">취소</button></div>`;
    $('button', d.el).onclick = () => close(d);
  });
  const { v, error } = await job;
  if (d.gone) return void (v && api('close', { id: v.id }).catch(() => {}));
  if (error) return error.locked ? locked(d, error) : failed(d, error);
  const old = d.kind;
  Object.assign(d, { id: v.id, kind: v.kind, stamp: v.stamp, info: v.info, type: v.type, status: 'ready' });
  if (old !== d.kind) dress(d);
  await draw(d, v, seed);
  void wait;
}

async function draw(d, v, seed) {
  let first;
  const paint = async () => {
    if (seed) { seed.style.viewTransitionName = ''; if (!panes.includes(d)) show(d); }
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
    if (d === cur) d.view.focus?.();
  };
  if (seed) {
    seed.style.viewTransitionName = 'paper';
    await morph(paint);
    if (first) first.style.viewTransitionName = '';
  } else await paint();
  if (d.status !== 'ready') return;
  refresh();
  finder.moved();
  remember(d);
  if (d.was && d === cur && d.state && d.view.away?.()) toast('지난번에 보던 곳입니다', { key: 'place', ms: 4500, act: ['처음으로', () => { d.view.top?.(); d.view.focus?.(); }] });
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
  if (d === cur) $('input', d.el).focus();
  if (again && !calm.matches) $('input', d.el).animate([{ transform: 'translateX(-6px)' }, { transform: 'translateX(5px)' }, { transform: 'none' }], 220);
}

/** 문서를 연다. 이미 열려 있으면 그 탭으로 간다. */
export async function openPath(path, from) {
  const same = docs.find(d => d.path === path);
  if (same) return show(same);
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
  if (d.busy) return;
  d.busy = true;
  try {
    keepPlace(d);
    const v = await ask(d, { ...d.more, ...more });
    if (d.gone) return void api('close', { id: v.id }).catch(() => {});
    const old = d.id;
    d.more = { ...d.more, ...more, password: undefined };
    Object.assign(d, { id: v.id, stamp: v.stamp, info: v.info });
    d.view.destroy?.();
    await draw(d, v);
    api('close', { id: old }).catch(() => {});
    return true;
  } catch (e) {
    toast(e.locked ? `${d.name}: 암호가 걸린 문서입니다. 탭을 닫고 다시 열어 주세요.` : `${d.name}: ${e.message}`, { key: 'reload' + d.path });
  } finally { d.busy = false; }
}
/** 탭은 그대로 두고 문서만 바꾼다 (그림 넘겨 보기). v: 이미 읽어 둔 응답 */
export async function become(d, v, back) {
  if (d.busy) return void api('close', { id: v.id }).catch(() => {});
  d.busy = true;
  keepPlace(d);
  const { id, view, path } = d;
  Object.assign(d, { path: v.path, name: v.name, kind: v.kind, id: v.id, stamp: v.stamp, info: v.info, state: places[v.path]?.s, more: undefined });
  d.tab.title = d.path;
  d.el.ariaLabel = d.name;
  d.el.classList.toggle('back', back);
  dress(d);
  view.destroy?.();
  await draw(d, v);
  d.busy = false;
  // 넘겨 본 그림마다 최근 문서에 쌓지 않고, 지금 그림 하나만 남긴다.
  save('recent', recent().filter(r => r.path !== path || r.pin));
  api('close', { id }).catch(() => {});
}
/** 다른 프로그램이 저장하면 알아차린다. 저장이 끝나 두 번 연속 같을 때만 움직인다. */
async function watch() {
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
    d.stamp = s;
    if (prefs.reload) reload(d).then(ok => ok && toast(`${d.name}: 바뀐 내용을 불러왔습니다`, { key: 'reload' + d.path }));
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
const turn = by => { if (docs.length) show(docs[(docs.indexOf(cur) + by + docs.length) % docs.length]); };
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
function beside(d) {
  const other = d === cur ? used.find(x => x !== d) : cur;
  if (!other) return;
  split = true;
  panes = [other, d];
  cur = d;
  if (d.status === 'idle') fill(d);
  refresh();
  panes.forEach(p => { p.view?.shown?.(); p.view?.resize?.(); });
}

/** 지금 쓸 수 있는 모든 명령. 단축키, 검색 상자(Ctrl+K), 도움말(F1)이 이 목록 하나를 본다. */
export const commands = () => [
  { group: '파일', name: '파일 열기', key: 'Ctrl+O', run: pick },
  { group: '파일', name: '같은 폴더의 파일', key: 'Ctrl+Shift+E', off: !cur, run: () => panels.folder(cur) },
  { group: '파일', name: '같은 폴더의 다음 파일', key: 'Alt+PageDown', off: !cur, run: () => panels.neighbor(cur, 1) },
  { group: '파일', name: '같은 폴더의 이전 파일', key: 'Alt+PageUp', off: !cur, run: () => panels.neighbor(cur, -1) },
  { group: '파일', name: '인쇄 또는 PDF로 저장', key: 'Ctrl+P', off: !v('print'), run: () => print(cur) },
  { group: '파일', name: '다시 불러오기', key: 'Ctrl+R', off: !cur, run: () => reload() },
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
  { group: '보기', name: '전체 화면', key: 'F11', run: fullscreen },
  { group: '보기', name: '밝게 / 어둡게', run: () => setPref('theme', document.documentElement.classList.contains('dark') ? 'light' : 'dark') },
  { group: '이동', name: '찾기', key: 'Ctrl+F', off: !v('find'), run: () => finder.open(cur) },
  { group: '이동', name: '다음 결과', key: 'F3', off: !v('find'), run: () => finder.step(cur, 1) },
  { group: '이동', name: '이전 결과', key: 'Shift+F3', off: !v('find'), run: () => finder.step(cur, -1) },
  { group: '이동', name: '쪽으로 이동', key: 'Ctrl+G', off: !v('goto'), run: () => v('goto')() },
  { group: '이동', name: '보던 자리로 돌아가기', key: 'Alt+ArrowLeft', off: !v('back'), run: () => v('back')() },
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
  else await (full ? document.documentElement.requestFullscreen() : document.exitFullscreen()).catch(() => {});
}

addEventListener('keydown', e => {
  if (e.defaultPrevented || e.isComposing || !$('#show').hidden) return;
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
addEventListener('resize', perFrame(() => { panes.forEach(d => d.view?.resize?.()); marks(); }));
addEventListener('contextmenu', e => {
  if (e.defaultPrevented || typing(e)) return;
  e.preventDefault();
  const d = panes.find(p => p.el.contains(e.target));
  if (d?.status !== 'ready' || e.target.closest('.dock, #find')) return;
  const text = getSelection().toString().trim(), short = text && text.length < 60 && !text.includes('\n'), all = commands();
  menu([
    ...(text ? [{ name: '복사', key: 'Ctrl+C', run: () => copyText(text) }] : []),
    ...(short && d.view.find ? [{ name: `'${text.length > 20 ? text.slice(0, 20) + '…' : text}' 찾기`, run: () => finder.open(d, text) }] : []),
    null,
    ...(d.view.menu?.(e) ?? []),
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
// PDF 화면(iframe)을 누르면 이쪽에는 아무 이벤트도 오지 않으므로 초점이 옮겨 간 것으로 안다.
addEventListener('blur', () => setTimeout(() => { const d = panes.find(p => p.el.contains(document.activeElement)); if (d) focusPane(d); }));

// ───────── 창 ─────────
const sys = matchMedia('(prefers-color-scheme: dark)'), root = document.documentElement;
const theme = () => { root.classList.toggle('dark', prefs.theme === 'dark' || prefs.theme === 'system' && sys.matches); root.dataset.tone = prefs.tone; };
sys.onchange = theme;
addEventListener('prefs', e => { if (['theme', 'tone'].includes(e.detail)) morph(theme); if (e.detail === 'ui') win('scale', { ui: prefs.ui }); });
theme();
$('#home').onclick = () => show(null);
$('#add').onclick = pick;
$('#split').onclick = toggleSplit;
$('#split').oncontextmenu = e => menu(commands().filter(c => c.name.startsWith('나란히')), e);
$('#more').onclick = e => menu(docs.map(d => ({ name: d.name, on: d === cur, run: () => show(d) })), e);
$('#search').onclick = () => panels.palette();
$('#look').onclick = e => menu(panels.lookMenu(), e);
$('#win').onclick = e => { const b = e.target.closest('button'); if (b) win(b.dataset.op); };

/** Rust 창이 부르는 함수들. */
window.bms = {
  drag: on => { document.body.classList.toggle('dragging', on); },
  drop: paths => { document.body.classList.remove('dragging'); openAll(paths); },
};

/** 지난번에 열려 있던 문서들 */
export const last = load('session', { paths: [] });
export const openLast = () => { const list = last.paths.map(p => docs.find(d => d.path === p) ?? add(p)); show(list.find(d => d.path === last.cur) ?? list[0] ?? null); };
const hello = await win('hello');
native = !!hello;
$('#win').hidden = !native;
if (prefs.ui !== 1) win('scale', { ui: prefs.ui });
const files = hello?.files ?? new URLSearchParams(location.search).getAll('open');
if (files.length) openAll(files);
else if (prefs.restore && last.paths.length) openLast();
else show(null);
