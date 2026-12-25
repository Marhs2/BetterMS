// 찾기 (Ctrl+F). 모든 화면이 같은 상자를 쓰고, 화면마다 찾는 방법만 다르다.
//   view.find = {
//     search(q, { exact, word }) → 결과들 (Promise 가능). 배열이거나, 많으면 { length, at(i) }만 있어도 된다.
//         결과마다 { where, spot, text, at, len }: 묶음 이름(쪽·시트), 그 안의 자리(칸·줄), 앞뒤 문장, 그 안에서 찾은 글자의 위치
//     word                 단어 단위로도 찾을 수 있으면 true
//     near(list) → 지금 보는 자리에서 가장 가까운 다음 결과의 번호
//     show(i), clear()
//     rect(i) → 화면에서의 자리. 있으면 옮겨 간 결과를 잠깐 둘러 보여주고, 상자가 그 결과를 가리지 않게 한다.
//     y(i) → 스크롤 높이에 견준 자리(0~1). 있으면 스크롤 막대 위에 표시한다. 결과 순서대로 커져야 한다.
//     span() → [처음, 끝)   결과 가운데 지금 스크롤 막대에 해당하는 부분 (여러 시트에서 찾을 때). 없으면 모두.
//   }
import { $, esc, icon, calm, clamp, perFrame, sleep, say, load, save } from '/base.js';
import { cur } from '/app.js';

let doc = null, box = null, list = [], at = -1, last = '', exact = false, word = false, turn = 0;
/** 앞서 찾은 말 (새것부터), 지금 불러온 번호, 불러오기 전에 적던 말 */
let past = load('finds', []), back = -1, draft = '';
const input = () => $('input', box);

function build() {
  box = document.createElement('div');
  box.id = 'find';
  box.role = 'search';
  box.innerHTML = `<div>${icon('find')}<input type="text" placeholder="이 문서에서 찾기" aria-label="이 문서에서 찾기" title="↑ ↓ 앞서 찾은 말" spellcheck="false" autocomplete="off"><output></output>
    <button class="ib case" aria-pressed="false" aria-label="대소문자 구분" title="대소문자 구분">Aa</button><button class="ib word" aria-pressed="false" aria-label="단어 전체가 같을 때만" title="단어 전체가 같을 때만">단어</button><button class="ib prev" aria-label="이전 결과" title="이전 (Shift+Enter)">${icon('up')}</button><button class="ib next" aria-label="다음 결과" title="다음 (Enter)">${icon('down')}</button><button class="ib all" aria-pressed="false" aria-label="결과 목록" title="결과 목록">${icon('list')}</button><button class="ib end" aria-label="찾기 닫기" title="닫기 (Esc)">${icon('x')}</button></div><ol hidden></ol>`;
  const ol = $('ol', box);
  let t;
  // 한글은 마지막 글자가 늘 조합 중이므로 조합이 끝나기를 기다리지 않고 바로 찾는다.
  input().oninput = () => { back = -1; clearTimeout(t); t = setTimeout(run, input().value.length < 2 ? 220 : 90); };
  box.onkeydown = e => {
    // 조합을 끝내는 Enter와 Esc는 글자판의 것이다. 조합이 끝난 뒤의 Enter가 한 번 더 온다.
    if (e.isComposing || e.ctrlKey || e.altKey) return;
    const typing = e.target === input();
    if (e.key === 'Escape') close();
    else if (e.key === 'Enter' && typing) { clearTimeout(t); step(doc, e.shiftKey ? -1 : 1); }
    else if (/^Arrow(Up|Down)$/.test(e.key) && typing) recall(e.key === 'ArrowUp' ? 1 : -1);
    else if (/^Arrow(Up|Down)$/.test(e.key) && ol.contains(e.target)) {
      const all = [...ol.querySelectorAll('button')], to = all.indexOf(e.target) + (e.key === 'ArrowUp' ? -1 : 1);
      (all[to] ?? (to < 0 ? input() : e.target)).focus();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };
  $('.case', box).onclick = e => { exact = !exact; e.currentTarget.ariaPressed = exact; run(); };
  $('.word', box).onclick = e => { word = !word; e.currentTarget.ariaPressed = word; run(); };
  $('.prev', box).onclick = () => step(doc, -1);
  $('.next', box).onclick = () => step(doc, 1);
  $('.end', box).onclick = close;
  $('.all', box).onclick = e => { ol.hidden = !ol.hidden; e.currentTarget.ariaPressed = !ol.hidden; drawList(); if (at >= 0) dodge(); };
  ol.onclick = e => { const b = e.target.closest('button'); if (b) { keep(); go(+b.dataset.i, true); } };
  ol.onscroll = perFrame(() => {
    if (ol.scrollTop + ol.clientHeight > ol.scrollHeight - 200) more(1);
    if (ol.scrollTop < 200) more(-1);
  });
}

/** ↑ ↓: 앞서 찾은 말을 불러온다. 맨 아래는 적던 말이다. */
function recall(by) {
  const to = clamp(back + by, -1, past.length - 1);
  if (to === back) return;
  if (back < 0) draft = input().value;
  back = to;
  input().value = to < 0 ? draft : past[to];
  run();
}
function keep() {
  if (!last || !list.length || past[0] === last) return;
  past = [last, ...past.filter(t => t !== last)].slice(0, 20);
  save('finds', past);
}

function count() {
  $('output', box).textContent = !last ? '' : list.length ? `${(at + 1).toLocaleString()} / ${list.length.toLocaleString()}${list.more ? '+' : ''}` : '없음';
  box.classList.toggle('none', !!last && !list.length);
}

/** 끝까지 가서 반대쪽 끝으로 넘어갔음을 잠깐 알린다. */
function turned(text) {
  $('.turned', box)?.remove();
  const e = Object.assign(document.createElement('p'), { className: 'turned', textContent: text });
  box.append(e);
  e.animate([{ opacity: 0, transform: calm.matches ? 'none' : 'translateY(-6px)' }, { opacity: 1, transform: 'none', offset: .12 }, { opacity: 1, offset: .8 }, { opacity: 0 }], 1500).finished.then(() => e.remove(), () => {});
}

// ───────── 결과 목록 ─────────
/** 목록에 그려 둔 부분. 지금 결과의 둘레만 그리고, 끝에 가까워지면 더 그린다. */
let from = 0, to = 0;
/** [묶음, 묶음 안의 자리] */
const place = i => { const h = list.at(i); return h.spot != null ? [h.where, h.spot] : h.where.split(/!(?=[^!]*$)/); };
function rows(a, b) {
  let html = '', was = a ? place(a - 1)[0] : null;
  for (let i = a; i < b; i++) {
    const h = list.at(i), [g, spot] = place(i);
    if (g && g !== was) html += `<li class="g"><b>${esc(g)}</b><small>${lower(list.length - i, k => place(i + k)[0] !== g).toLocaleString()}개</small></li>`;
    was = g;
    html += `<li><button data-i="${i}">${spot ? `<small>${esc(spot)}</small>` : ''}<span>${esc(h.text.slice(0, h.at))}<mark>${esc(h.text.slice(h.at, h.at + h.len))}</mark>${esc(h.text.slice(h.at + h.len))}</span></button></li>`;
  }
  return html;
}
function more(by) {
  const ol = $('ol', box);
  if (by > 0) { const a = to; to = Math.min(list.length, to + 100); if (to > a) ol.insertAdjacentHTML('beforeend', rows(a, to)); }
  else if (from) {
    const b = from, h = ol.scrollHeight;
    from = Math.max(0, from - 100);
    ol.insertAdjacentHTML('afterbegin', rows(from, b));
    ol.scrollTop += ol.scrollHeight - h;
  }
}
function drawList() {
  const ol = $('ol', box);
  if (ol.hidden) return;
  ol.innerHTML = '';
  from = to = Math.max(0, at - 30);
  more(1);
  mark();
}
function mark() {
  const ol = $('ol', box);
  if (ol.hidden) return;
  if (list.length && (at < from || at >= to)) return drawList();
  $('[aria-current]', ol)?.removeAttribute('aria-current');
  const b = $(`[data-i="${at}"]`, ol);
  if (b) { b.ariaCurrent = 'true'; b.scrollIntoView({ block: 'nearest' }); }
}

// ───────── 스크롤 막대 위의 표시 ─────────
let bar = null, spots = [];
const resized = new ResizeObserver(perFrame(() => ticks()));
/** 화면이 줄의 높이를 바꾸면(줄 바꿈 켜기 등) 부른다. */
export function ticks(again = true) {
  const v = doc?.view, f = v?.find;
  if (!f?.y || !v.sc || !list.length || !box?.isConnected) { resized.disconnect(); bar?.remove(); bar = null; return; }
  if (!bar) {
    bar = Object.assign(document.createElement('canvas'), { className: 'ticks', ariaHidden: 'true' });
    resized.observe(v.sc);
  }
  if (bar.parentNode !== doc.el) doc.el.append(bar);
  const sc = v.sc.getBoundingClientRect(), el = doc.el.getBoundingClientRect(), w = v.sc.offsetWidth - v.sc.clientWidth || 10, h = v.sc.clientHeight, k = devicePixelRatio;
  // 막대 양 끝에는 화살표 단추가 있다.
  const px = y => Math.round((w + y * (h - 2 * w)) * k);
  if (again) {
    // 표시할 점은 많아야 화면 높이만큼이다. 양 끝이 같은 점이면 그 사이는 보지 않고, 다르면 반으로 나눠 본다.
    spots = [];
    const split = (a, b, ya, yb) => {
      if (b - a < 2 || yb - ya < 2) return;
      const m = (a + b) >> 1, y = px(f.y(m));
      split(a, m, ya, y);
      spots.push(y);
      split(m, b, y, yb);
    };
    const [a, b] = f.span?.() ?? [0, list.length];
    if (b > a) { const ya = px(f.y(a)), yb = px(f.y(b - 1)); spots.push(ya, yb); split(a, b - 1, ya, yb); }
  }
  bar.style.cssText = `top:${sc.top - el.top}px;right:${el.right - sc.right}px;width:${w}px;height:${h}px`;
  bar.width = w * k;
  bar.height = h * k;
  const c = bar.getContext('2d'), s = getComputedStyle(bar);
  c.fillStyle = s.color;
  for (const y of new Set(spots)) c.fillRect(w * k * .25, y, w * k * .5, Math.max(2, k * 1.5));
  const [a, b] = f.span?.() ?? [0, list.length];
  if (at >= a && at < b) { c.fillStyle = s.outlineColor; c.fillRect(0, px(f.y(at)) - k, w * k, 3 * k); }
}

// ───────── 찾기 ─────────
/** 옮겨 간 결과를 짧게 둘러 눈이 따라가게 한다. */
function ring(d, i) {
  const r = !calm.matches && d.view?.find?.rect?.(i), el = d.el.getBoundingClientRect();
  if (!r?.width) return;
  const e = document.createElement('i');
  e.className = 'ring';
  e.style.cssText = `left:${r.left - el.left}px;top:${r.top - el.top}px;width:${r.width}px;height:${r.height}px`;
  d.el.append(e);
  e.animate([{ outlineOffset: '16px', opacity: 0 }, { opacity: 1, offset: .5 }, { outlineOffset: '2px', opacity: 0 }], { duration: 420, easing: 'cubic-bezier(.2,.8,.2,1)' }).finished.then(() => e.remove(), () => e.remove());
}
/** 지금 결과가 상자에 가리면 상자 아래로 스크롤한다. 문서 끝이라 더 내릴 수 없으면 상자가 반대쪽으로 비킨다. */
function dodge() {
  const { find, sc } = doc.view;
  const over = () => { const r = find.rect?.(at), b = box.getBoundingClientRect(); return r && r.right > b.left && r.left < b.right && r.bottom > b.top && r.top < b.bottom && b.bottom + 16 - r.top; };
  const by = over();
  if (!by) return;
  sc.scrollTop -= by;
  if (!over()) return;
  box.classList.toggle('left');
  if (over()) box.classList.toggle('left');
}
async function go(i, jump) {
  const d = doc, me = turn;
  at = i;
  count();
  mark();
  await d.view.find.show(i);
  if (me !== turn || at !== i) return;
  dodge();
  ticks(false);
  if (jump) requestAnimationFrame(() => { if (me === turn && at === i) ring(d, i); });
}
/** still: 보던 자리를 옮기지 않고 결과만 다시 센다. */
async function run(still) {
  const me = ++turn, f = doc?.view?.find, was = at, n = list.length;
  if (!f) return;
  last = input().value;
  f.clear();
  list = [];
  at = -1;
  if (last) {
    sleep(150).then(() => { if (me === turn && !list.length && at < 0 && busy === me) $('output', box).textContent = '찾는 중'; });
    busy = me;
    const r = await f.search(last, { exact, word: word && !!f.word });
    if (busy === me) busy = 0;
    if (me !== turn) return;
    list = r;
    if (!list.length) say(`'${last}' 결과가 없습니다`);
  }
  if (!list.length) count();
  else if (still === true) {
    // 결과의 수가 그대로면 보던 결과를 이어 간다. 시트(span)는 고른 칸이 곧 보던 결과라 거기서 찾는다.
    at = !f.span && list.length === n && was >= 0 ? was : Math.max(0, f.near(list));
    // 화면에 있을 때만 다시 칠한다. 다른 곳을 읽고 있으면 자리를 옮기지 않는다.
    const r = !f.span && f.rect?.(at), s = r && doc.view.sc.getBoundingClientRect();
    if (r && r.width && r.top >= s.top + 70 && r.bottom <= s.bottom - 90) {
      // 막 그린 슬라이드는 아직 배치되지 않아 show가 가운데로 옮겨 놓는다.
      const { sc } = doc.view, y = sc.scrollTop;
      f.show(at);
      sc.scrollTop = y;
    }
    count();
  }
  else go(f.near(list));
  drawList();
  // 표시는 결과가 화면에 나온 다음에 그린다.
  requestAnimationFrame(() => { if (me === turn) ticks(); });
}
let busy = 0;

export function open(d, text) {
  if (!d?.view?.find) return;
  if (!box) build();
  const picked = text ?? getSelection().toString().trim();
  if (doc !== d) { doc?.view?.find?.clear(); doc = d; list = []; }
  if (box.parentNode !== d.el) d.el.append(box);
  $('.word', box).hidden = !d.view.find.word;
  if (picked && !picked.includes('\n') && picked.length < 100) input().value = picked;
  back = -1;
  input().focus();
  input().select();
  if (input().value && (input().value !== last || !list.length)) run();
}
/** back: 초점을 보던 문서로 돌린다. */
function close(back = true) {
  const d = doc;
  keep();
  d?.view?.find?.clear();
  box?.remove();
  box?.classList.remove('left');
  doc = null;
  list = [];
  turn++;
  ticks();
  if (back) d?.view?.focus?.();
}
/** 다음·이전 결과. 상자가 닫혀 있으면 마지막으로 찾던 말로 연다. */
export function step(d, by) {
  if (doc !== d || !box?.isConnected) return open(d);
  if (input().value !== last || !last) return run();
  if (!list.length) return;
  keep();
  const to = at < 0 && by < 0 ? -1 : at + by, note = to >= 0 && to < list.length ? '' : by > 0 ? '처음부터 다시' : '끝에서부터 다시';
  go((to + list.length) % list.length, true);
  if (note) turned(note);
  say(`${note} ${at + 1} / ${list.length}`);
}
/** 찾는 동안 글이 뒤로 늘었다. 결과의 수만 바꾸고 보던 결과와 자리는 그대로 둔다. */
export function grown(d) {
  if (d !== doc || !box.isConnected) return;
  at = Math.min(at, list.length - 1);
  count();
  ticks();
  if (!$('ol', box).hidden) more(1);
}
/** 다른 탭으로 옮기면 상자를 치운다. 같은 문서를 다시 읽은 것이면 자리를 옮기지 않고 새 내용에서 다시 찾는다. d: 다시 그린 문서 */
export function moved(d) {
  if (!doc || d && d !== doc) return;
  // 떠나온 문서로 초점을 돌리면 그 문서가 다시 지금 문서가 된다.
  if (box.isConnected) return close(doc === cur);
  if (doc.gone || doc.status !== 'ready' || !doc.view?.find) { doc = null; list = []; return; }
  doc.el.append(box);
  run(true);
}

// ───────── 글에서 찾는 도구 ─────────
/** 0~n-1 가운데 ok가 처음 참이 되는 번호. 없으면 n. (한 번 참이면 그 뒤로 계속 참이어야 한다) */
export function lower(n, ok) {
  let a = 0, b = n;
  while (a < b) { const m = (a + b) >> 1; ok(m) ? b = m : a = m + 1; }
  return a;
}
// 보이지 않는 글자, 풀어 쓴 한글(Mac에서 온 문서), 글자에 얹는 부호, 소문자로 바꾸면 길이가 달라지는 İ
const ODD = /[\u00ad\u200b-\u200d\u2060\ufeff]+|İ|[\u1100-\u115f\ua960-\ua97f][\u1160-\u11a7\ud7b0-\ud7c6]+[\u11a8-\u11ff\ud7cb-\ud7ff]*|[^\u0300-\u036f\u3099\u309a][\u0300-\u036f\u3099\u309a]+/g;
/** 견주기 좋게 고른 글과, 고른 글의 자리를 원래 자리로 되돌리는 함수. 고칠 글자가 없으면 자리는 그대로다. */
function smooth(s, exact) {
  const low = t => (exact ? t : t.toLowerCase()).replaceAll('\u00a0', ' ');
  if (s.search(ODD) < 0) return { t: low(s), back: i => i };
  // 달라진 곳마다 [고른 글의 자리, 원래 자리]를 적어 둔다. 그 사이는 나란히 간다.
  const out = [], f = [0], o = [0];
  let from = 0, n = 0;
  for (const m of s.matchAll(ODD)) {
    const c = /^[\u00ad\u200b-\u200d\u2060\ufeff]/.test(m[0]) ? '' : low(m[0].normalize('NFC')), plain = low(s.slice(from, m.index));
    out.push(plain, c);
    n += plain.length + c.length;
    if (c.length > 1) { f.push(n - c.length + 1); o.push(m.index + m[0].length); }
    from = m.index + m[0].length;
    f.push(n);
    o.push(from);
  }
  out.push(low(s.slice(from)));
  return { t: out.join(''), back: i => { const k = lower(f.length, k => f[k] > i) - 1; return o[k] + i - f[k]; } };
}
const LETTER = /[\p{L}\p{N}_]/u;
/** 글 하나에서 찾는 함수를 만든다. 고르는 일은 처음 찾을 때 한 번만 한다. (q, { exact, word }) → { length, at(i) → [시작, 끝) } */
export function searcher(text) {
  const made = {};
  return (q, { exact, word }) => {
    const { t, back } = made[!!exact] ??= smooth(text, exact), s = smooth(q, exact).t, hits = [];
    if (s) for (let i = t.indexOf(s); i >= 0; i = t.indexOf(s, i + s.length)) if (!word || !(i && LETTER.test(t[i - 1])) && !LETTER.test(t[i + s.length] ?? '')) hits.push(i);
    return { length: hits.length, at: i => [back(hits[i]), back(hits[i] + s.length)] };
  };
}
/** 찾은 자리의 앞뒤 문장 → { text, at, len } */
export function around(text, a, b) {
  const from = Math.max(text.lastIndexOf('\n', a - 1) + 1, a - 30), e = text.slice(b, b + 60).indexOf('\n');
  return { text: text.slice(from, e < 0 ? b + 60 : b + e), at: a - from, len: b - a };
}

// ───────── DOM으로 그린 문서에서 찾기 ─────────
const BLOCK = '.p, p, td, th, li, h1, h2, h3, h4, h5, h6, pre, blockquote, .slide, .sp';
/** roots(): 찾을 요소들, where(요소): 결과의 묶음 이름. 배치를 다시 만들어 글자 요소가 바뀌면 reset()을 부른다. */
export function domFind(view, roots, where) {
  let nodes, starts, text, look = null, hits = { length: 0 }, asked = null;
  // 글자 마디를 한 줄로 이어 붙여 두면 굵은 글씨 등으로 나뉜 낱말도 찾는다. 줄을 바꾼 곳(br)은 띄어쓰기로 친다.
  const index = () => {
    nodes = []; starts = [];
    const parts = [];
    let n = 0, prev;
    for (const r of roots()) for (const w = document.createTreeWalker(r, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT); w.nextNode();) {
      const t = w.currentNode;
      if (t.nodeType === 1) { if (t.nodeName === 'BR') { parts.push(' '); n++; } continue; }
      if (!t.data) continue;
      const b = t.parentElement.closest(BLOCK);
      if (prev && b !== prev) { parts.push('\n'); n++; }
      prev = b;
      nodes.push(t); starts.push(n); parts.push(t.data);
      n += t.data.length;
    }
    text = parts.join('');
    look = searcher(text);
  };
  const spot = (i, end) => {
    const k = Math.max(0, lower(starts.length, k => end ? starts[k] >= i : starts[k] > i) - 1);
    return [nodes[k], clamp(i - starts[k], 0, nodes[k].data.length)];
  };
  const range = i => { const [a, b] = hits.at(i), [s, so] = spot(a), [e, eo] = spot(b, true); return { startContainer: s, startOffset: so, endContainer: e, endOffset: eo }; };
  const live = i => { const r = range(i), o = document.createRange(); o.setStart(r.startContainer, r.startOffset); o.setEnd(r.endContainer, r.endOffset); return o; };
  const seek = () => {
    if (!look) index();
    hits = look(...asked);
    // shortcut: 2만 개까지만 칠한다. 그보다 뒤의 결과도 찾아갈 수 있고 그때 칠해진다. 부족하면 보이는 쪽만 칠하는 방식으로 바꾼다.
    CSS.highlights?.set('find', new Highlight(...Array.from({ length: Math.min(hits.length, 20000) }, (_, i) => new StaticRange(range(i)))));
  };
  return {
    word: true,
    reset() { look = null; if (asked) seek(); },
    search(...q) {
      asked = q;
      seek();
      return { length: hits.length, at: i => { const [a, b] = hits.at(i); return { get where() { return where(spot(a)[0].parentElement); }, ...around(text, a, b) }; } };
    },
    near() {
      const top = view.sc.getBoundingClientRect().top, i = lower(hits.length, i => live(i).getBoundingClientRect().bottom >= top);
      return i % hits.length;
    },
    show(i) {
      const r = live(i), sc = view.sc;
      // 화면 밖이라 아직 배치하지 않은 곳은 먼저 가까이 간 뒤에 잰다.
      const near = r.startContainer.parentElement;
      if (!near.checkVisibility?.({ contentVisibilityAuto: true })) near.scrollIntoView({ block: 'center' });
      const b = r.getBoundingClientRect(), s = sc.getBoundingClientRect();
      if (b.top < s.top + 70 || b.bottom > s.bottom - 90) sc.scrollTop += b.top - s.top - s.height * .35;
      if (b.left < s.left + 20 || b.right > s.right - 20) sc.scrollLeft += b.left - s.left - s.width / 2;
      const h = new Highlight(r);
      h.priority = 1;
      CSS.highlights?.set('find-at', h);
    },
    rect: i => live(i).getBoundingClientRect(),
    y(i) {
      const r = live(i), sc = view.sc;
      // 화면 밖의 슬라이드는 안쪽을 배치하지 않으므로 슬라이드의 자리로 갈음한다.
      const top = (r.startContainer.parentElement.closest('.slide') ?? r).getBoundingClientRect().top;
      return (top - sc.getBoundingClientRect().top + sc.scrollTop) / sc.scrollHeight;
    },
    clear() { asked = null; hits = { length: 0 }; CSS.highlights?.delete('find'); CSS.highlights?.delete('find-at'); },
  };
}
