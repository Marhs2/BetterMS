// 발표 화면. 슬라이드 그리기, 단계 계산, 슬라이드 고르기는 발표자 창(aside.js)도 함께 쓴다.
import { $, esc, calm, clamp, combo, load, save, say, menu, morph, win } from '/base.js';

/** 선 그림. 발표 화면과 발표자 창은 app.js 없이도 돌아야 해서 index.html의 그림을 쓰지 않는다. */
const LINES = {
  prev: 'M10 3L5 8l5 5', next: 'M6 3l5 5-5 5', all: 'M2.5 3h4.5v4H2.5zM9 3h4.5v4H9zM2.5 9h4.5v4H2.5zM9 9h4.5v4H9z', dot: 'M8 8h.01M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2',
  pen: 'M3 13l.7-3L10.8 2.9l2.3 2.3L6 12.3zM9.3 4.4l2.3 2.3', rub: 'M6 13.5L2.5 10 9 3.5 13 7.5 7 13.5zM5.7 6.8l4 4M7 13.5h6.5', dark: 'M2 3h12v8.5H2zM6 14h4',
  help: 'M6 6a2 2 0 1 1 2.8 1.9c-.5.3-.8.6-.8 1.3M8 11.7h.01', end: 'M4 4l8 8M12 4l-8 8',
};
export const pic = n => `<svg class="ln" viewBox="0 0 16 16" aria-hidden="true"><path d="${LINES[n]}"/></svg>`;

// ───────── 슬라이드 한 장 ─────────
/** 같은 슬라이드를 여러 곳에 그릴 때 그러데이션·자르기의 id가 겹치지 않게 앞말을 붙인다. 슬라이드의 글은 건드리지 않게 속성만 찾는다. */
const own = (html, tag) => html.replace(/(\bid="|="url\(#|href="#)/g, `$1${tag}`);
const PLAYER = /<(video|audio)\b[^>]*><\/\1><button class="run"[^>]*><\/button>/g;
/** still: 재생기를 빼고 누를 수도 없는, 보기만 하는 그림 (작은 그림, 인쇄, 발표자 창) */
export const paper = (v, i, tag, { style = '', still } = {}) => `<div class="slide"${still ? ' inert' : ''} style="${style}width:${v.w}px;height:${v.h}px">${own(still ? v.slides[i].html.replace(PLAYER, (_, m) => m === 'video' ? '<i class="run"></i>' : '') : v.slides[i].html, tag)}</div>`;
/** 작은 그림은 보일 때 채운다. */
export function lazy(list, v, tag, root) {
  const io = new IntersectionObserver(es => es.forEach(e => {
    if (!e.isIntersecting) return;
    e.target.innerHTML = paper(v, list.indexOf(e.target), tag, { still: true });
    io.unobserve(e.target);
  }), { root, rootMargin: '300px' });
  list.forEach(e => { e.className = 'mini'; e.style = `--sw:${v.w}px;aspect-ratio:${v.w}/${v.h}`; io.observe(e); });
}
/** 엔진은 파일을 토막 내어 주지 않으므로, 통째로 받아 두어야 재생 중에 앞뒤로 옮길 수 있다. 문서를 닫을 때 놓아 준다. */
const files = new Map();
const hold = src => files.get(src) ?? files.set(src, fetch(src).then(r => r.blob()).then(b => URL.createObjectURL(b))).get(src);
export const forget = v => { for (const [src, url] of files) if (src.includes(`/m/${v.id}/`)) { files.delete(src); url.then(URL.revokeObjectURL, () => {}); } };
/** 영상과 소리를 쓸 수 있게 한다: 재생 단추를 잇고, 소리 막대를 슬라이드 안에 놓고, 재생하지 못하는 파일은 그렇다고 알린다. */
export function tune(root, v) {
  for (const a of root.querySelectorAll('.sp > audio')) {
    const [x, y, w, h] = ['left', 'top', 'width', 'height'].map(k => parseFloat(a.parentNode.style[k]));
    a.style.left = clamp(x + w / 2 - 150, 8, v.w - 308) - x + 'px';
    a.style.top = (y + h + 56 > v.h ? -50 : h + 6) + 'px';
  }
  for (const b of root.querySelectorAll('.run')) b.onclick = () => { const m = b.previousSibling; if (m.paused) m.play().catch(() => {}); else m.pause(); };
  root.addEventListener('play', async ({ target: m }) => {
    // 영상만의 전체 화면은 나올 때 창의 전체 화면까지 풀어 발표가 창으로 돌아가 버린다.
    if (m.localName === 'video' && !m.controls) { m.controls = true; m.controlsList = 'nofullscreen'; m.nextSibling.remove(); m.focus({ preventScroll: true }); }
    if (m.src.startsWith('blob:')) return;
    m.pause();
    m.src = await hold(m.src).catch(() => 'blob:');
    // 받는 동안 슬라이드를 떠났거나 발표를 시작했으면 보이지 않는 곳에서 소리를 내지 않는다.
    if (m.isConnected && (!S || S.veil !== 'over' && S.el?.contains(m))) m.play().catch(() => {});
  }, true);
  root.addEventListener('error', e => {
    if (!e.target.matches?.('video, audio')) return;
    e.target.nextSibling?.remove();
    const what = e.target.localName === 'audio' ? '소리는' : '영상은';
    e.target.replaceWith(Object.assign(document.createElement('span'), { className: 'nomedia', textContent: `이 ${what} 여기서 재생할 수 없습니다` }));
    root.dispatchEvent(new Event('nomedia'));
  }, true);
}
/** 링크가 가리키는 슬라이드 번호. 발표를 끝내는 링크는 null. */
export function aim(v, go, at, was = at) {
  const open = v.slides.flatMap((s, i) => s.hidden ? [] : i);
  return { next: open.find(i => i > at) ?? at, prev: open.findLast(i => i < at) ?? at, first: open[0] ?? 0, last: open.at(-1) ?? v.slides.length - 1, back: was, end: null }[go] ?? (go === 'end' ? null : Math.max(-1, v.slides.findIndex(s => s.part === go)));
}

// ───────── 단계 ─────────
/** 이 슬라이드에서 누를 때마다 일어나는 일들과, 들어올 때 이미 지난 단계 수 */
export const plan = (s, on) => on && s.steps || [];
export const floor = (s, on) => on && s.auto ? 1 : 0;
const spot = (root, { s, p }) => {
  const box = root.querySelector(`[data-s="${CSS.escape(s)}"]`);
  if (!box) return [];
  if (p === 'bg') return [...box.children].filter(e => e.localName === 'svg');
  return p ? [...box.querySelectorAll('[data-p]')].filter(e => e.dataset.p >= p[0] && e.dataset.p <= p[1]) : [box];
};
/** n번째 단계까지 지난 모습으로 만든다. 앞뒤 어디로 가든 늘 처음부터 다시 셈한다. n이 null이면 모두 보인다. */
export function pose(root, v, s, n) {
  const all = new Map();
  s.steps?.forEach((step, i) => step.forEach(f => spot(root, f).forEach(e => {
    if (!all.has(e)) all.set(e, { to: [0, 0] });
    const now = all.get(e), show = { in: true, out: false }[f.do];
    if (show != null) { now.on ??= !show; if (i < n) now.on = show; }
    else if (f.do === 'mv' && i < n) now.to = f.to;
  })));
  for (const [e, { on = true, to: [x, y] }] of all) { e.classList.toggle('off', !on && n != null); e.style.translate = x || y ? `${x * v.w}px ${y * v.h}px` : ''; }
}
const EASE = 'cubic-bezier(.2,.8,.2,1)';
/** 한 단계의 움직임. `pose`로 바꾸기 직전에 부른다. 취소하면 곧바로 끝난 모습이 된다. */
function act(root, v, step, wait = 0) {
  const moves = [];
  for (const f of step) for (const e of spot(root, f)) {
    const m = e.querySelector?.('video, audio');
    if (m && ['play', 'stop', 'toggle'].includes(f.do)) { if (f.do === 'play' || f.do === 'toggle' && m.paused) m.play().catch(() => {}); else m.pause(); }
    if (calm.matches) continue;
    const x = (f.from & 2 && 1) - (f.from & 8 && 1), y = (f.from & 4 && 1) - (f.from & 1 && 1) || (x ? 0 : 1);
    const away = {
      appear: { opacity: 0 }, fade: { opacity: 0 }, fly: { translate: `${x * v.w}px ${y * v.h}px` },
      wipe: { clipPath: `inset(${y > 0 ? 100 : 0}% ${x < 0 ? 100 : 0}% ${y < 0 ? 100 : 0}% ${x > 0 ? 100 : 0}%)` },
    }[f.fx];
    const here = { clipPath: f.fx === 'wipe' ? 'inset(-10%)' : 'none' };
    const o = { duration: f.fx === 'appear' ? 1 : clamp(f.ms, 150, 1000), delay: f.at + wait, easing: EASE, fill: 'backwards' };
    const go = k => moves.push(e.animate(k, o));
    if (f.do === 'in') go([away, here]);
    else if (f.do === 'out') go([{ ...here, visibility: 'visible' }, { ...away, visibility: 'visible' }]);
    else if (f.do === 'mv') go([{ translate: e.style.translate || '0px 0px' }, { translate: `${f.to[0] * v.w}px ${f.to[1] * v.h}px` }]);
    // shortcut: 강조는 색이나 크기를 그대로 따르지 않고 한 번 도드라지기만 한다. 강조가 뜻을 담는 문서가 많으면 종류별로 나눈다.
    else if (f.do === 'em') go([{ scale: 1 }, { scale: 1.07 }, { scale: 1 }]);
  }
  return moves;
}

// ───────── 슬라이드 고르기 ─────────
/** 모든 슬라이드를 펼쳐 놓고 고른다. 숨긴 슬라이드도 고를 수 있다. */
export function overview(v, at, pick, close) {
  const el = Object.assign(document.createElement('div'), { className: 'tiles', role: 'dialog', ariaLabel: '슬라이드 고르기' });
  el.innerHTML = v.slides.map((s, i) => `<button${i === at ? ' aria-current="true"' : ''} aria-label="슬라이드 ${i + 1} ${esc(s.title)}${s.hidden ? ' (숨김)' : ''}"><span></span><b>${i + 1}</b> ${s.hidden ? '숨김' : ''}</button>`).join('');
  const all = [...el.children];
  lazy(all.map(b => b.firstChild), v, 'g', el);
  el.onclick = e => { const b = e.target.closest('button'); e.stopPropagation(); if (b) pick(all.indexOf(b)); else close(); };
  // 빈 곳을 눌러 초점이 빠지면 글쇠가 뒤의 슬라이드를 넘긴다.
  el.onmousedown = e => e.preventDefault();
  el.onkeydown = e => {
    const i = Math.max(0, all.indexOf(document.activeElement)), row = Math.max(1, all.findIndex(b => b.offsetTop > all[0].offsetTop));
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1, ArrowDown: i + row, ArrowUp: i - row, PageDown: i + row * 3, PageUp: i - row * 3, Home: 0, End: all.length - 1 }[e.key];
    if (to != null) all[clamp(to, 0, all.length - 1)].focus();
    else if (e.key === 'Tab') all.at((i + (e.shiftKey ? -1 : 1)) % all.length).focus();
    else if (e.key === 'Escape' || combo(e) === 'G') close();
    else if (!['Enter', ' '].includes(e.key)) return;
    e.stopPropagation();
    if (!['Enter', ' '].includes(e.key)) e.preventDefault();
  };
  // 문서에 붙은 뒤에 지금 슬라이드로 간다.
  queueMicrotask(() => { all[at]?.focus(); all[at]?.scrollIntoView({ block: 'center' }); });
  return el;
}

// ───────── 발표 ─────────
export const KEYS = [
  ['Enter · Space · →', '다음'], ['Backspace · ←', '이전'], ['숫자 Enter', '그 번호의 슬라이드로 (숨긴 슬라이드도)'], ['Home · End', '처음 · 마지막 슬라이드'],
  ['G', '슬라이드 고르기'], ['B 또는 .', '검은 화면'], ['W 또는 ,', '흰 화면'], ['Ctrl+휠', '확대와 축소 (+와 −도), 끌어서 옮기기'],
  ['L 또는 길게 누르기', '레이저 포인터'], ['P', '펜'], ['Ctrl+E', '지우개'], ['E', '모두 지우기'], ['Ctrl+Z', '마지막 선 지우기'], ['F11', '전체 화면'], ['Esc', '끝내기'],
];
const INKS = [['빨강', '#e5252a'], ['파랑', '#1f6feb'], ['노랑', '#ffd21f'], ['검정', '#111111'], ['흰색', '#ffffff']];
const box = document.getElementById('show');
/** 돌고 있는 발표 하나. 없으면 null.
 *  v, view, d: 문서 · at: 지금 슬라이드 · n: 지난 단계 수 · veil: '' | black | white | over · tool: '' | dot | pen | rub */
let S = null, stepped = load('stepped', true), ink = INKS[0][1];
export const showing = d => S?.d === d;

const total = () => S.v.slides.length;
const now = () => S.v.slides[S.at];
const steps = () => plan(now(), stepped);
const beyond = by => by > 0 ? S.v.slides.findIndex((s, i) => i > S.at && !s.hidden) : S.v.slides.findLastIndex((s, i) => i < S.at && !s.hidden);

/** first: 첫 슬라이드부터, aside: 발표자 창도 연다 */
export async function present(d, v, view, { first, aside }) {
  if (S) return;
  const seen = v.slides.findIndex(s => !s.hidden), here = view.page();
  if (seen < 0) return;
  // 보고 있던 슬라이드가 숨긴 것이면 그것을 보여 주려는 뜻이다.
  S = { d, v, view, at: first ? seen : here, n: 0, veil: '', tool: '', typed: '', ink: new Map(), zoom: { k: 1, x: 0, y: 0 }, moves: [], off: new AbortController(), since: null };
  S.was = S.at;
  S.n = floor(now(), stepped);
  // 발표에 가려지면 멈출 길이 없다.
  document.querySelectorAll('video, audio').forEach(m => m.pause());
  const me = S;
  const many = !aside && (await win('screens'))?.n > 1;
  let r = (aside || many) && await win('present', { on: true, force: !!aside });
  me.aside = !!r;
  if (!r && aside) { r = window.open('/aside.html', 'bms-aside', 'popup,width=1180,height=760'); me.popup = r; }
  if (!r) await full(true);
  if (S !== me) return;
  build();
  fit();
  enter({ by: 0, still: true });
  listen();
  const from = view.root.children[S.at];
  from.classList.remove('lo');
  from.style.viewTransitionName = 'slide';
  for (const e of ['#bar', '#stage']) $(e).inert = true;
  morph(() => {
    from.style.viewTransitionName = '';
    if (S !== me) return;
    box.hidden = false;
    box.focus();
  });
}
async function full(on) {
  const me = S;
  me.full = on;
  const r = await win('full', { on });
  me.web = !r;
  // 발표하기 전에 전체 화면이었는지. 끝나면 그대로 되돌린다.
  me.before ??= !!(r ? r.was : document.fullscreenElement);
  if (!r) await (on ? document.documentElement.requestFullscreen?.() : document.fullscreenElement && document.exitFullscreen())?.catch(() => {});
}

function build() {
  const b = (n, k, name, more = '') => `<button data-k="${k}" title="${name}" aria-label="${name}"${more}>${pic(n)}</button>`;
  box.innerHTML = `<div class="screen"><svg class="ink" viewBox="0 0 ${S.v.w} ${S.v.h}" aria-hidden="true"></svg></div><div class="veil" hidden></div><i class="dot" hidden></i><p class="tell" role="status"></p>
    <div class="deskbar"><div class="tray" role="group" aria-label="펜" hidden>${INKS.map(([name, c]) => `<button class="ink-c" data-c="${c}" title="${name}" aria-label="${name}" style="--c:${c}"></button>`).join('')}<i></i>${b('rub', 'Ctrl+E', '지우개 (Ctrl+E)', ' aria-pressed="false"')}<button data-k="E" title="이 슬라이드의 선 모두 지우기 (E)">모두 지우기</button></div>
    <div class="bar" role="toolbar" aria-label="발표 도구">${b('prev', 'PageUp', '이전')}<output></output>${b('next', 'PageDown', '다음')}<i></i>${b('all', 'G', '슬라이드 고르기 (G)')}${b('dot', 'L', '레이저 포인터 (L)', ' aria-pressed="false"')}${b('pen', 'P', '펜 (P)', ' aria-pressed="false"')}${b('dark', 'B', '검은 화면 (B)')}${S.v.slides.some(s => s.steps) ? `<button data-k="steps" title="누를 때마다 하나씩 보입니다. 끄면 처음부터 모두 보입니다." aria-pressed="${stepped}">단계별로 보이기</button>` : ''}<i></i>${b('help', 'F1', '단축키 (F1)')}<button data-k="end" title="발표 끝내기 (Esc)">${pic('end')}끝내기</button></div></div>`;
}

const fit = () => {
  const { v } = S, z = S.z = Math.min(innerWidth / v.w, innerHeight / v.h);
  box.style.setProperty('--z', z);
  S.w = v.w * z; S.h = v.h * z;
  $('.screen', box).style.cssText = `width:${S.w}px;height:${S.h}px;left:${S.x = (innerWidth - S.w) / 2}px;top:${S.y = (innerHeight - S.h) / 2}px`;
  zoom(1);
  look();
};

// ───────── 넘기기 ─────────
const layer = i => {
  const t = document.createElement('div');
  t.innerHTML = paper(S.v, i, `x${i}-`);
  tune(t.firstChild, S.v);
  return t.firstChild;
};
/** 지금 슬라이드를 화면에 올린다. by: 1 앞으로, -1 뒤로, 0 건너뛰기. 앞선 움직임은 바로 끝내므로 빨리 눌러도 쌓이지 않는다. */
function enter({ by, still }) {
  const screen = $('.screen', box), old = S.el, s = now(), list = steps();
  const el = S.near?.i === S.at ? S.near.el : layer(S.at);
  S.near = null;
  settle();
  for (const e of [...screen.children]) if (e !== old && e.matches('.slide')) e.remove();
  old?.querySelectorAll('video, audio').forEach(m => m.pause());
  el.classList.remove('near');
  $('.ink', box).before(el);
  S.el = el;
  zoom(1);
  // 문서에 전환이 없으면 짧게 겹쳐 바꾼다. 뒤로 갈 때는 온 길을 되밟는다.
  const kind = !by ? 'fade' : (by > 0 ? s : S.v.slides[S.was]).trans || 'fade';
  const move = old && old !== el && !still && !calm.matches && kind !== 'cut';
  if (move) {
    const [x, y] = ({ l: [1, 0], r: [-1, 0], u: [0, 1], d: [0, -1] }[kind[5]] ?? [0, 0]).map(n => n * (by < 0 ? -1 : 1));
    const o = { duration: kind === 'fade' ? 220 : 420, easing: EASE }, at = (a, b) => `${a * S.w}px ${b * S.h}px`;
    if (kind === 'fade') S.moves.push(el.animate([{ opacity: 0 }, { opacity: 1 }], o));
    else S.moves.push(old.animate([{ translate: '0px 0px' }, { translate: at(-x, -y) }], o), el.animate([{ translate: at(x, y) }, { translate: '0px 0px' }], o));
    S.moves[0].finished.then(() => old.remove(), () => {});
  } else if (old !== el) old?.remove();
  // 저절로 시작하는 첫 단계
  if (by >= 0 && s.auto && S.n === 1 && stepped) S.moves.push(...act(el, S.v, list[0], move ? 250 : 0));
  pose(el, S.v, s, stepped ? S.n : null);
  const g = S.ink.get(S.at) ?? S.ink.set(S.at, []).get(S.at);
  $('.ink', box).replaceChildren(...g.map(l => l.el));
  look();
  say(`슬라이드 ${S.at + 1} ${s.title}`);
  // 다음 슬라이드를 미리 그려 두면 그림이 늦게 뜨지 않는다.
  const me = S, next = beyond(1);
  cancelIdleCallback(S.idle);
  S.idle = requestIdleCallback(() => {
    if (S !== me || next < 0 || S.near) return;
    S.near = { i: next, el: layer(next) };
    S.near.el.classList.add('near');
    screen.prepend(S.near.el);
  });
}
const settle = () => { S.moves.forEach(a => a.cancel()); S.moves = []; };

function go(i, { by = 0, done } = {}) {
  if (!S.v.slides[i]) return;
  S.since ??= Date.now();
  S.veil = '';
  if (i !== S.at) S.was = S.at;
  S.at = i;
  S.n = done ? steps().length : floor(now(), stepped);
  enter({ by });
}
function step(by) {
  // 가린 화면에서는 가리개만 걷는다.
  if (S.veil && !(S.veil === 'over' && by > 0)) { S.veil = ''; return look(); }
  if (S.veil) return end();
  const list = steps(), n = S.n + by;
  if (n >= floor(now(), stepped) && n <= list.length) {
    S.since ??= Date.now();
    settle();
    if (by > 0) S.moves = act(S.el, S.v, list[S.n]);
    S.n = n;
    pose(S.el, S.v, now(), n);
    return look();
  }
  const to = beyond(by);
  if (to >= 0) return go(to, { by, done: by < 0 });
  // 마지막에서 한 번 더 눌러도 창이 드러나지 않는다.
  if (by > 0) { S.veil = 'over'; S.el.querySelectorAll('video, audio').forEach(m => m.pause()); look(); }
}
const VEIL = { over: '<p>발표가 끝났습니다. Esc를 누르면 돌아갑니다</p>' };
/** 번호, 가리개, 도구 단추를 지금 상태에 맞추고 발표자 창에 알린다. */
function look() {
  const veil = $('.veil', box);
  if (veil.dataset.v !== S.veil) { veil.dataset.v = S.veil; veil.hidden = !S.veil; veil.innerHTML = VEIL[S.veil] ?? ''; }
  $('output', box).textContent = `${S.at + 1} / ${total()}`;
  box.dataset.tool = S.tool || (S.zoom.k > 1 ? 'pan' : '');
  $('.tray', box).hidden = !['pen', 'rub'].includes(S.tool);
  const on = (k, v) => { const b = $(`[data-k="${k}"]`, box); if (b) b.ariaPressed = v; };
  on('L', S.tool === 'dot'); on('P', S.tool === 'pen'); on('Ctrl+E', S.tool === 'rub'); on('steps', stepped);
  box.querySelectorAll('.ink-c').forEach(b => { b.ariaPressed = S.tool === 'pen' && b.dataset.c === ink; });
  if (S.tool !== 'dot') $('.dot', box).hidden = true;
  tell({ op: 'at', at: S.at, n: S.n, veil: S.veil, since: S.since, stepped });
}
const note = text => { const p = $('.tell', box); clearTimeout(S.noteT); p.textContent = text; if (text) S.noteT = setTimeout(() => { S.typed = ''; p.textContent = ''; }, 3500); };

// ───────── 확대 ─────────
/** k배로. x, y: 그대로 있어야 할 화면의 자리 */
function zoom(k, x = innerWidth / 2, y = innerHeight / 2) {
  const z = S.zoom, px = x - S.x, py = y - S.y;
  k = clamp(k, 1, 8);
  if (k < 1.02) k = 1;
  S.zoom = { k, ...bound(px - (px - z.x) * k / z.k, py - (py - z.y) * k / z.k, k) };
  spread();
}
const bound = (x, y, k) => ({ x: clamp(x, S.w * (1 - k), 0), y: clamp(y, S.h * (1 - k), 0) });
const spread = () => { const { k, x, y } = S.zoom; $('.screen', box).style.transform = k === 1 ? '' : `translate(${x}px,${y}px) scale(${k})`; box.dataset.tool = S.tool || (k > 1 ? 'pan' : ''); };

// ───────── 펜 ─────────
const point = e => { const r = $('.screen', box).getBoundingClientRect(); return [(e.clientX - r.left) / r.width * S.v.w, (e.clientY - r.top) / r.height * S.v.h]; };
/** 점들을 부드럽게 잇는다. 점 하나만 찍어도 보인다. */
const curve = p => p.length < 2 ? `M${p[0]}h.01` : `M${p[0]}` + p.slice(1).map((q, i) => `Q${p[i]} ${(p[i][0] + q[0]) / 2},${(p[i][1] + q[1]) / 2}`).join('') + `L${p.at(-1)}`;
const lines = () => S.ink.get(S.at);
const drop = l => { lines().splice(lines().indexOf(l), 1); l.el.remove(); };
function rub([x, y]) {
  const near = ([ax, ay], [bx, by]) => { const dx = bx - ax, dy = by - ay, t = clamp(((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1), 0, 1); return Math.hypot(ax + dx * t - x, ay + dy * t - y) < 14; };
  for (const l of [...lines()]) if (l.p.some((q, i) => near(l.p[i - 1] ?? q, q))) drop(l);
}

// ───────── 입력 ─────────
const toggle = t => { S.tool = S.tool === t ? '' : t; if (t === 'dot') spotlight(S.mouse); look(); };
function spotlight(e) {
  const i = $('.dot', box);
  i.hidden = !e;
  if (e) i.style.translate = `${e.clientX}px ${e.clientY}px`;
}
function pick() {
  if (S.all) return shut();
  S.all = overview(S.v, S.at, i => { shut(); go(i); }, shut);
  box.append(S.all);
}
const shut = () => { S.all?.remove(); S.all = null; box.focus(); };
function help() {
  const old = $('.keys', box);
  if (old) return old.remove(), box.focus();
  box.insertAdjacentHTML('beforeend', `<div class="keys" role="dialog" aria-label="발표 단축키" tabindex="-1"><h2>발표 단축키</h2><dl>${KEYS.map(([k, t]) => `<div><dt>${k}</dt><dd>${t}</dd></div>`).join('')}</dl></div>`);
  $('.keys', box).focus();
}
const DO = {
  'Ctrl+E': () => toggle('rub'), E: () => { for (const l of [...lines()]) drop(l); }, 'Ctrl+Z': () => { if (lines().length) drop(lines().at(-1)); },
  G: pick, L: () => toggle('dot'), 'Ctrl+L': () => toggle('dot'), P: () => toggle('pen'), 'Ctrl+P': () => toggle('pen'),
  B: () => veil('black'), '.': () => veil('black'), W: () => veil('white'), ',': () => veil('white'),
  Home: () => go(aim(S.v, 'first', S.at)), End: () => go(aim(S.v, 'last', S.at)), F1: help, 'Shift+/': help,
  // 발표자 창과 함께면 창이 이미 청중 화면을 채우고 있다. 풀면 슬라이드가 그 화면을 떠난다.
  F11: () => S.aside || full(!S.full),
  '=': () => zoom(S.zoom.k * 1.25), '-': () => zoom(S.zoom.k / 1.25), 'Ctrl+0': () => zoom(1),
  steps: () => { stepped = !stepped; save('stepped', stepped); settle(); S.n = steps().length; pose(S.el, S.v, now(), stepped ? S.n : null); look(); },
  end: () => end(),
  Escape: () => {
    if (S.typed) return void (S.typed = '', note(''));
    if ($('.keys', box)) return help();
    if (S.all) return shut();
    if (S.zoom.k > 1) return zoom(1);
    if (S.tool) return toggle(S.tool);
    if (S.veil && S.veil !== 'over') return step(-1);
    end();
  },
};
for (const k of ['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter']) DO[k] = () => step(1);
for (const k of ['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace', 'Shift+ ']) DO[k] = () => step(-1);
for (const k of ['=', '-']) DO['Ctrl+' + k] = DO[k];
DO['Shift+='] = DO['Ctrl+Shift+='] = DO['='];
// 다시 누르면 새로 고침이 되는 브라우저 기본 동작만 막는다.
DO.F5 = DO['Shift+F5'] = () => {};
const veil = k => { S.veil = S.veil === k ? '' : k; look(); };
/** 누른 키를 처리한다. 발표자 창에서 누른 키도 여기로 온다. */
function press(k) {
  if (/^\d$/.test(k)) { S.typed = (S.typed + k).slice(-4); note(`${S.typed}번 슬라이드로 가려면 Enter`); return true; }
  if (k === 'Enter' && S.typed) {
    const n = +S.typed;
    S.typed = '';
    note(S.v.slides[n - 1] ? '' : `${total()}번까지 있습니다`);
    go(n - 1);
    return true;
  }
  if (!DO[k]) return false;
  if (S.typed && k !== 'Escape') { S.typed = ''; note(''); }
  DO[k]();
  return true;
}

function listen() {
  const o = { signal: S.off.signal }, me = S, on = (t, f, more) => box.addEventListener(t, f, { ...o, ...more });
  let idle, wheel = 0, held, from, line;
  const wake = () => {
    box.classList.add('move');
    clearTimeout(idle);
    // 막대 위에 있는 동안은 숨기지 않는다.
    idle = setTimeout(() => $('.deskbar:hover', box) ? wake() : box.classList.remove('move'), 2000);
  };
  // 펜을 들었거나 확대했을 때는 링크 위에서도 긋고 끌 수 있다.
  const free = e => !e.target.closest(`${['pen', 'rub'].includes(S.tool) || S.zoom.k > 1 ? '' : 'a, '}video, audio, button, .deskbar, .tiles, .keys`);
  on('pointerdown', e => {
    S.mute = false;
    // 가린 화면에서는 긋거나 지우는 것이 보이지 않는다.
    if (e.button || S.veil || !free(e)) return;
    from = [e.clientX, e.clientY];
    if (S.tool === 'pen') {
      line = { p: [point(e)], el: document.createElementNS('http://www.w3.org/2000/svg', 'path') };
      line.el.setAttribute('stroke', ink);
      line.el.setAttribute('d', curve(line.p));
      lines().push(line);
      $('.ink', box).append(line.el);
    } else if (S.tool === 'rub') rub(point(e));
    else if (S.zoom.k === 1 && S.tool !== 'dot') held = setTimeout(() => { S.mute = true; S.tool = 'dot'; spotlight(S.mouse ?? e); held = 'on'; look(); }, 350);
    if (S.tool) box.setPointerCapture(e.pointerId);
  });
  on('pointermove', e => {
    S.mouse = e;
    if (S.tool === 'dot') spotlight(e);
    if (!line && (e.movementX || e.movementY)) wake();
    if (!from || S.veil) return;
    if (line) { for (const c of e.getCoalescedEvents?.() ?? [e]) line.p.push(point(c)); line.el.setAttribute('d', curve(line.p)); }
    else if (S.tool === 'rub') rub(point(e));
    else if (S.zoom.k > 1 && !S.tool) {
      S.zoom = { k: S.zoom.k, ...bound(S.zoom.x + e.clientX - from[0], S.zoom.y + e.clientY - from[1], S.zoom.k) };
      from = [e.clientX, e.clientY];
      S.mute = true;
      box.setPointerCapture(e.pointerId);
      spread();
    }
  });
  const up = () => { from = line = null; if (held === 'on') { S.tool = ''; look(); } else clearTimeout(held); held = 0; };
  on('pointerup', up);
  on('pointercancel', up);
  on('click', e => {
    const b = e.target.closest('.deskbar button'), a = e.target.closest('a[data-go]');
    if (b) {
      if (b.dataset.c) { ink = b.dataset.c; S.tool = 'pen'; look(); } else press(b.dataset.k);
      // 마우스로 누른 단추에 초점이 남으면 다음 스페이스가 그 단추를 다시 누른다.
      if (e.detail && S && !S.all && !$('.keys', box)) box.focus();
      return;
    }
    if (S.mute || ['pen', 'rub'].includes(S.tool)) return e.preventDefault();
    if (a) { e.preventDefault(); const to = aim(S.v, a.dataset.go, S.at, S.was); return to == null ? end() : go(to, { by: { next: 1, prev: -1 }[a.dataset.go] }); }
    if ($('.keys', box)) return help();
    if (free(e) && S.zoom.k === 1) step(1);
  });
  // 마우스로 누른 링크는 어느 단추로 눌렀든 초점을 받지 않는다. 초점이 남으면 스페이스는 듣지 않고 Enter는 링크를 또 연다.
  on('mousedown', e => { if (e.target.closest('a')) { e.preventDefault(); box.focus(); } });
  on('dragstart', e => e.preventDefault());
  on('contextmenu', e => {
    e.preventDefault();
    if (e.target.closest('.tiles, .deskbar')) return;
    const t = (name, k, more) => ({ name, key: k, run: () => press(k), ...more });
    menu([t('다음', 'PageDown'), t('이전', 'PageUp'), t('슬라이드 고르기', 'G'), null, t('레이저 포인터', 'L', { on: S.tool === 'dot' }), t('펜', 'P', { on: S.tool === 'pen' }), t('검은 화면', 'B', { on: S.veil === 'black' }), null, t('단축키', 'F1'), { name: '발표 끝내기', key: 'Esc', run: end }], e);
  });
  on('wheel', e => {
    if (e.target.closest('.tiles')) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.ctrlKey) return zoom(S.zoom.k * (Math.abs(e.deltaY) >= 50 ? (e.deltaY < 0 ? 1.2 : 1 / 1.2) : Math.exp(-e.deltaY * .01)), e.clientX, e.clientY);
    if (Math.abs(e.deltaY) > 3 && Date.now() - wheel > 350) { wheel = Date.now(); step(Math.sign(e.deltaY)); }
  }, { passive: false });
  addEventListener('keydown', e => {
    if (e.isComposing || $('#menu').matches(':popover-open')) return;
    const k = combo(e), t = document.activeElement;
    if (S.all?.contains(t)) return;
    // 초점이 단추나 링크에 있으면 그것을 누르는 키다.
    if ((k === 'Enter' && !S.typed || k === ' ') && t.closest('#show a, #show button, #show video, #show audio')) return;
    if (press(k)) { e.preventDefault(); e.stopPropagation(); }
  }, { ...o, capture: true });
  addEventListener('resize', fit, o);
  document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && S?.full && S.web) end(); }, o);
  // 발표 중에 화면이 꺼지거나 잠기지 않게 한다. 창을 가렸다 다시 보이면 새로 얻어야 한다.
  const awake = () => { if (!document.hidden) navigator.wakeLock?.request('screen').then(l => { if (S === me) S.lock = l; else l.release(); }, () => {}); };
  awake();
  document.addEventListener('visibilitychange', awake, o);
  // 발표자 창. 이 잠금은 발표가 도는 동안만 잡고 있어, 발표 창이 갑자기 닫혀도 발표자 창이 알아챈다.
  S.ch = new BroadcastChannel('bms-show');
  S.ch.onmessage = ({ data: m }) => {
    if (m.op === 'hello') { S.ch.postMessage({ op: 'deck', name: S.d.name, v: { w: S.v.w, h: S.v.h, slides: S.v.slides } }); look(); }
    else if (m.go != null) go(m.go);
    else if (m.key) press(m.key);
  };
  tell({ op: 'start' });
  navigator.locks?.request('bms-show', () => S === me && new Promise(r => { S.free = r; }));
}
const tell = m => S.ch?.postMessage(m);

/** 발표를 끝내고 보여 주던 슬라이드로 돌아간다. */
async function end() {
  const { view, at, off, ch, aside, popup } = S, was = S;
  settle();
  tell({ op: 'bye' });
  ch.close();
  S.free?.();
  S.lock?.release();
  cancelIdleCallback(S.idle);
  clearTimeout(S.noteT);
  off.abort();
  popup?.close();
  if (aside) win('present', { on: false });
  if (was.full !== was.before) await full(was.before);
  S = null;
  for (const e of ['#bar', '#stage']) $(e).inert = false;
  view.goPage(at, false);
  const to = view.root.children[at];
  to.classList.remove('lo');
  await morph(() => {
    box.hidden = true;
    box.className = box.innerHTML = '';
    to.style.viewTransitionName = 'slide';
    // 발표하는 동안 다른 문서가 열렸으면 그 문서가 앞에 있다. 암호를 묻고 있을 수도 있다.
    ($('.view.cur .fail input') ?? $('.view.cur'))?.focus();
  });
  to.style.viewTransitionName = '';
}

/** 발표하는 동안 파일이 바뀌면 보던 자리를 지킨 채 새 내용으로 잇는다. */
export function swap(v, view) {
  Object.assign(S, { v, view, near: null, at: Math.min(S.at, v.slides.length - 1), was: 0 });
  S.n = Math.min(S.n, steps().length);
  fit();
  enter({ by: 0, still: true });
  tell({ op: 'start' });
}
