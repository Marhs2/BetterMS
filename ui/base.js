// 화면 전체가 함께 쓰는 작은 도구들. 문서 상태는 모른다.
export const $ = (s, r = document) => r.querySelector(s);
export const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt()};`);
export const icon = (n, cls = '') => `<svg class="${cls}" aria-hidden="true"><use href="#i-${n}"/></svg>`;
export const calm = matchMedia('(prefers-reduced-motion: reduce)');
export const sleep = ms => new Promise(r => setTimeout(r, ms));
export const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const STOPS = [.1, .15, .2, .25, .33, .5, .67, .75, .8, .9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4];
/** 확대 단추가 멈추는 자리. 모든 화면이 같은 단계를 쓴다. */
export const zoomStop = (z, dir) => dir > 0 ? STOPS.find(s => s > z + .005) ?? z : STOPS.findLast(s => s < z - .005) ?? z;
/** 맞은 글자(match.js의 at)를 표시한 HTML. from: t가 원래 이름의 몇 번째 글자부터인가 */
export function lit(t, at, from = 0) {
  if (!at?.size) return esc(t);
  let o = '', was = false;
  for (let i = 0; i < t.length; i++) {
    const on = at.has(from + i);
    if (on !== was) o += on ? '<em>' : '</em>';
    o += esc(t[i]);
    was = on;
  }
  return o + (was ? '</em>' : '');
}
/** 파일 이름에서 남길 끝: 확장자와 그 앞의 짧은 낱말. '지점별 매출 2026.xlsx' → ' 2026.xlsx' */
const tailOf = t => (/[\s_(-][^\s_(-]{1,7}\.[^.]+$/.exec(t) ?? /.{0,3}\.[^.]+$/.exec(t))?.[0].length ?? 0;
/** 길면 가운데를 줄여 끝(확장자, 마지막 폴더)이 늘 보이는 글. tail: 남길 끝 글자 수 */
export const mid = (t, tail = tailOf(t), at) => t.length < 18 || !tail || tail >= t.length ? `<span class="mid">${lit(t, at)}</span>` : `<span class="mid two"><span>${lit(t.slice(0, -tail), at)}</span><span>${lit(t.slice(-tail), at, t.length - tail)}</span></span>`;
export const dirOf = path => path.replace(/[\\/][^\\/]*$/, '');
export const size = n => n < 1024 ? `${n}바이트` : n < 1048576 ? `${Math.round(n / 1024)}KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)}MB` : `${(n / 1073741824).toFixed(1)}GB`;
/** 한 화면에 한 번만 실행한다. */
export const perFrame = f => { let id = 0; return () => { id ||= requestAnimationFrame(() => { id = 0; f(); }); }; };

// ───────── 엔진·창 ─────────
export const api = async (name, body = {}) => {
  const r = await fetch('/api/' + name, { method: 'POST', body: JSON.stringify(body) });
  if (!r.ok) throw Error('엔진이 응답하지 않습니다.');
  const v = await r.json();
  if (v?.error) throw Object.assign(Error(v.error), { locked: v.locked });
  return v;
};
/** 창 조작. 브라우저에서 개발할 때는 창이 없으므로 조용히 null. */
export const win = (op, more) => api('win', { op, ...more }).catch(() => null);
export const link = async url => { if (!/^(https?|mailto):/i.test(url) || (await win('link', { url }))?.ok === false) toast('이 링크는 열 수 없습니다: ' + url); };

const breathe = () => window.scheduler?.yield ? scheduler.yield() : sleep(0);
/** 시트는 첫 줄이 틀, 나머지 줄이 몇천 행씩의 셀이다. 줄마다 쉬어 가며 읽어 창이 멈추지 않는다. */
export async function sheet(id, i, more) {
  const r = await fetch('/api/sheet', { method: 'POST', body: JSON.stringify({ id, sheet: i, ...more }) });
  if (!r.ok) throw Error('엔진이 응답하지 않습니다.');
  const t = await r.text();
  let at = t.indexOf('\n');
  const v = JSON.parse(at < 0 ? t : t.slice(0, at));
  if (v.error) throw Error(v.error);
  /** 행 번호 → 셀 배열(열 순서) */
  v.rows = new Map();
  while (at >= 0) {
    const to = t.indexOf('\n', at + 1);
    for (const [r, cs] of JSON.parse(t.slice(at + 1, to < 0 ? undefined : to))) v.rows.set(r, cs);
    at = to;
    await breathe();
  }
  return v;
}

// ───────── 기억 ─────────
export const load = (k, d) => { try { return JSON.parse(localStorage[k]) ?? d; } catch { return d; } };
export const save = (k, v) => { try { localStorage[k] = JSON.stringify(v); } catch { /* 저장 공간이 차도 보는 데는 지장이 없다 */ } };
/** 사용자가 고른 보기 설정. 바꾸면 `prefs` 이벤트가 난다. */
export const prefs = { theme: 'dark' in localStorage ? (localStorage.dark === '1' ? 'dark' : 'light') : 'system', tone: 'white', ui: 1, restore: false, reload: true, ...load('prefs', {}) };
export function setPref(k, v) {
  prefs[k] = v;
  save('prefs', prefs);
  dispatchEvent(new CustomEvent('prefs', { detail: k }));
}

// ───────── 움직임 ─────────
/** 표시 막대를 대상 요소 위로 미끄러뜨린다. 탭·시트·목차가 모두 이 움직임을 쓴다. */
export function glide(bar, to) {
  bar.style.opacity = to ? 1 : 0;
  if (!to) return;
  const first = !bar.dataset.on;
  if (first) bar.style.transition = 'none';
  Object.assign(bar.style, { width: to.offsetWidth + 'px', height: to.offsetHeight + 'px', transform: `translate(${to.offsetLeft}px,${bar.parentNode.id === 'tabs' ? 0 : to.offsetTop}px)` });
  if (first) { bar.offsetWidth; bar.style.transition = ''; bar.dataset.on = 1; }
}

/** 모양을 이어 주는 화면 전환. */
export async function morph(update, types = []) {
  if (!document.startViewTransition || calm.matches || document.hidden) return void await update();
  const t = document.startViewTransition({ update, types });
  t.ready.catch(() => {});
  await t.updateCallbackDone;
  await t.finished.catch(() => {});
}

// ───────── 알림 ─────────
/** 짧은 알림. `act`는 [단추 이름, 할 일]. 같은 `key`의 알림은 새것으로 바뀐다. */
export function toast(msg, { act, key = msg, ms = act ? 7000 : 3200 } = {}) {
  const box = $('#toasts');
  [...box.children].find(t => t.dataset.key === key)?.remove();
  const t = document.createElement('div');
  t.className = 'toast';
  t.dataset.key = key;
  t.innerHTML = `<span></span>${act ? `<button class="act">${esc(act[0])}</button>` : ''}<button class="x" aria-label="알림 닫기">${icon('x')}</button>`;
  // 한 문장짜리 알림에는 마침표를 찍지 않는다.
  t.firstChild.textContent = /[.] /.test(msg) ? msg : msg.replace(/[.]$/, '');
  let id, from;
  // 눌러도 문서가 초점을 지킨다. 자판으로 들어온 초점은 알림이 사라질 때 돌려준다.
  t.onmousedown = e => e.preventDefault();
  t.addEventListener('focusin', e => { if (!t.contains(e.relatedTarget)) from = e.relatedTarget; });
  const end = () => {
    clearTimeout(id);
    if (t.contains(document.activeElement)) from?.focus({ preventScroll: true });
    t.inert = true;
    t.animate([{}, { opacity: 0, transform: 'translateY(12px)' }], { duration: calm.matches ? 1 : 160, easing: 'ease-in', fill: 'forwards' }).finished.then(() => t.remove());
  };
  const wait = () => { id = setTimeout(end, ms); };
  t.onpointerenter = () => clearTimeout(id);
  t.onpointerleave = wait;
  $('.x', t).onclick = end;
  if (act) $('.act', t).onclick = () => { end(); act[1](); };
  box.append(t);
  while (box.children.length > 4) box.firstChild.remove();
  wait();
}

/** 화면 낭독기에만 들리는 짧은 안내. */
export const say = text => { const e = $('#say'); e.textContent = ''; requestAnimationFrame(() => { e.textContent = text; }); };

/** 클립보드에 넣고 결과를 알린다. */
export const copyText = (text, say = '복사했습니다') => navigator.clipboard.writeText(text).then(() => toast(say, { key: 'copy', ms: 1800 }), () => toast('클립보드에 복사하지 못했습니다', { key: 'copy' }));

// ───────── 메뉴 ─────────
/** 오른쪽 클릭·단추 메뉴. items: { name, key, run, on, off, kind }, { head }(묶음 이름), null(구분선). kind: 앞에 붙일 파일 아이콘. at: 누른 이벤트. */
export function menu(items, at) {
  const box = $('#menu'), back = document.activeElement, by = at.type === 'click' && at.currentTarget;
  items = items.filter((x, i, a) => x || (i && a[i - 1] && a.slice(i).some(Boolean)));
  box.innerHTML = items.map((x, i) => x?.head ? `<h2>${esc(x.head)}</h2>` : x ? `<button role="${x.on == null ? 'menuitem' : 'menuitemradio'}"${x.on == null ? '' : ` aria-checked="${!!x.on}"`} data-i="${i}"${x.kind ? ` data-kind="${x.kind}"` : ''}${x.off ? ' disabled' : ''} tabindex="-1">${x.kind ? icon(x.kind, 'fi') + mid(x.name) : `<span>${esc(x.name)}</span>`}${x.key ? `<kbd>${esc(caps(x.key).join('+'))}</kbd>` : ''}</button>` : '<hr>').join('');
  // 고르는 항목이 하나라도 있으면 모든 이름이 표시 자리만큼 들어가 줄이 맞는다.
  box.classList.toggle('checks', items.some(x => x?.on != null));
  box.onclick = e => { const b = e.target.closest('button'); if (b) { box.hidePopover(); items[b.dataset.i].run(); } };
  box.onkeydown = e => {
    if (e.key === 'Tab' && !e.ctrlKey) { e.preventDefault(); return box.hidePopover(); }
    const all = [...box.querySelectorAll('button:not(:disabled)')], i = all.indexOf(document.activeElement);
    const to = { ArrowDown: i + 1, ArrowUp: i < 0 ? -1 : i - 1, Home: 0, End: -1 }[e.key];
    if (to == null) return;
    e.preventDefault();
    e.stopPropagation();
    all.at(to % all.length)?.focus();
  };
  box.ontoggle = e => { if (e.newState === 'closed' && box.contains(document.activeElement)) back?.focus?.(); };
  box.hidePopover();
  box.showPopover();
  const r = by ? by.getBoundingClientRect() : { left: at.clientX, right: at.clientX, bottom: at.clientY, top: at.clientY };
  const w = box.offsetWidth, h = box.offsetHeight;
  box.style.left = clamp(by && r.right > innerWidth / 2 ? r.right - w : r.left, 6, innerWidth - w - 6) + 'px';
  box.style.top = (r.bottom + h + 6 > innerHeight ? Math.max(6, r.top - h - 4) : r.bottom + 4) + 'px';
  box.querySelector('[aria-checked=true]')?.scrollIntoView({ block: 'nearest' });
  // 포인터로 연 메뉴는 항목을 미리 고르지 않는다.
  if (by ? !at.detail : !at.pointerType) box.querySelector('button:not(:disabled)')?.focus(); else box.focus();
}

// ───────── 단축키 ─────────
const KEYS = { Equal: '=', Minus: '-', Backslash: '\\', Slash: '/', Comma: ',', Period: '.', NumpadAdd: '=', NumpadSubtract: '-', Numpad0: '0' };
/** 눌린 키를 `Ctrl+Shift+T` 꼴로 적는다. 한글 입력 상태에서도 같도록 자판의 자리를 본다. */
export function combo(e) {
  // 화면 자판이나 원격 제어로 누르면 자리가 비어 온다. 그때는 글쇠 번호를 본다.
  const at = e.code || String.fromCharCode(e.keyCode), k = KEYS[at] ?? (/^((Key|Digit).|[0-9A-Z])$/.test(at) ? at.slice(-1) : e.key);
  return [(e.ctrlKey || e.metaKey) && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', k].filter(Boolean).join('+');
}
const CAPS = { ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', 방향키: '↑ ↓ ← →', PageUp: 'PgUp', PageDown: 'PgDn', Escape: 'Esc', '=': '+' };
/** 단축키를 자판에 적힌 이름으로 나눈다: `Alt+ArrowLeft` → ['Alt', '←'] */
export const caps = k => k.split(/\+(?=.)/).map(s => s.split(' / ').map(x => CAPS[x] ?? x).join(' / '));
export const kbd = k => caps(k).map(c => `<kbd>${esc(c)}</kbd>`).join('');
export const typing = e => !!e.target.closest?.('input, textarea, select, [contenteditable]');
