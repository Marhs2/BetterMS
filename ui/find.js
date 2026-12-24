// 찾기 (Ctrl+F). 모든 화면이 같은 상자를 쓰고, 화면마다 찾는 방법만 다르다.
//   view.find = {
//     search(q, { exact }) → 결과 배열 (Promise 가능). 결과마다 { where, text, at, len }: 자리 이름, 앞뒤 문장, 그 안에서 찾은 글자의 위치
//     near(list) → 지금 보는 자리에서 가장 가까운 다음 결과의 번호
//     show(i), clear()
//   }
import { $, esc, icon, perFrame, sleep, say } from '/base.js';

let doc = null, box = null, list = [], at = -1, last = '', exact = false, turn = 0;

function build() {
  box = document.createElement('div');
  box.id = 'find';
  box.role = 'search';
  box.innerHTML = `<div>${icon('find')}<input type="text" placeholder="이 문서에서 찾기" aria-label="이 문서에서 찾기" spellcheck="false"><output></output>
    <button class="ib case" aria-pressed="false" aria-label="대소문자 구분" title="대소문자 구분">Aa</button><button class="ib prev" aria-label="이전 결과" title="이전 (Shift+Enter)">${icon('up')}</button><button class="ib next" aria-label="다음 결과" title="다음 (Enter)">${icon('down')}</button><button class="ib all" aria-pressed="false" aria-label="결과 목록" title="결과 목록">${icon('list')}</button><button class="ib end" aria-label="찾기 닫기" title="닫기 (Esc)">${icon('x')}</button></div><ol hidden></ol>`;
  const input = $('input', box), ol = $('ol', box);
  let t;
  input.oninput = () => { clearTimeout(t); t = setTimeout(run, input.value.length < 2 ? 220 : 90); };
  box.onkeydown = e => {
    if (e.key === 'Escape') close();
    else if (e.key === 'Enter' && e.target === input && !e.isComposing) { clearTimeout(t); step(doc, e.shiftKey ? -1 : 1); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  $('.case', box).onclick = e => { exact = !exact; e.currentTarget.ariaPressed = exact; run(); };
  $('.prev', box).onclick = () => step(doc, -1);
  $('.next', box).onclick = () => step(doc, 1);
  $('.end', box).onclick = close;
  $('.all', box).onclick = e => { ol.hidden = !ol.hidden; e.currentTarget.ariaPressed = !ol.hidden; drawList(); };
  ol.onclick = e => { const b = e.target.closest('button'); if (b) go(+b.dataset.i); };
  ol.onscroll = perFrame(() => { if (ol.scrollTop + ol.clientHeight > ol.scrollHeight - 200) more(); });
}

const count = () => {
  const o = $('output', box);
  o.textContent = !last ? '' : list.length ? `${at + 1} / ${list.length}${list.more ? '+' : ''}` : '없음';
  box.classList.toggle('none', !!last && !list.length);
};
function more() {
  const ol = $('ol', box), from = ol.children.length;
  ol.insertAdjacentHTML('beforeend', list.slice(from, from + 100).map((h, i) => `<li><button data-i="${from + i}"><small>${esc(h.where)}</small><span>${esc(h.text.slice(0, h.at))}<mark>${esc(h.text.slice(h.at, h.at + h.len))}</mark>${esc(h.text.slice(h.at + h.len))}</span></button></li>`).join(''));
}
function drawList() {
  const ol = $('ol', box);
  if (ol.hidden) return;
  ol.innerHTML = '';
  more();
  mark();
}
function mark() {
  const ol = $('ol', box);
  if (ol.hidden) return;
  while (ol.children.length <= at && ol.children.length < list.length) more();
  $('[aria-current]', ol)?.removeAttribute('aria-current');
  const b = $(`[data-i="${at}"]`, ol);
  if (b) { b.ariaCurrent = 'true'; b.scrollIntoView({ block: 'nearest' }); }
}
function go(i) {
  at = i;
  doc.view.find.show(i);
  count();
  mark();
}
async function run() {
  const me = ++turn, f = doc?.view?.find;
  if (!f) return;
  last = $('input', box).value;
  f.clear();
  list = [];
  at = -1;
  if (last) {
    const slow = sleep(150).then(() => { if (me === turn && !list.length) $('output', box).textContent = '찾는 중'; });
    const r = await f.search(last, { exact });
    if (me !== turn) return;
    void slow;
    list = r;
    if (list.length) return go(f.near(list)), drawList();
    say(`'${last}' 결과가 없습니다`);
  }
  count();
  drawList();
}

export function open(d, text) {
  if (!d?.view?.find) return;
  if (!box) build();
  const input = $('input', box), picked = text ?? getSelection().toString().trim();
  if (doc !== d) { doc?.view?.find?.clear(); doc = d; list = []; }
  if (box.parentNode !== d.el) d.el.append(box);
  if (picked && !picked.includes('\n') && picked.length < 100) input.value = picked;
  input.focus();
  input.select();
  if (input.value && (input.value !== last || !list.length)) run();
}
function close() {
  const d = doc;
  d?.view?.find?.clear();
  box?.remove();
  doc = null;
  list = [];
  turn++;
  d?.view?.focus?.();
}
/** 다음·이전 결과. 상자가 닫혀 있으면 마지막으로 찾던 말로 연다. */
export function step(d, by) {
  if (doc !== d || !box?.isConnected) return open(d);
  if ($('input', box).value !== last || !last) return run();
  if (list.length) { go((at + by + list.length) % list.length); say(`${at + 1} / ${list.length}`); }
}
/** 다른 탭으로 옮기거나 문서를 다시 읽으면 상자를 치운다. */
export function moved() { if (doc && box?.isConnected) close(); }

// ───────── DOM으로 그린 문서에서 찾기 ─────────
const BLOCK = '.p, p, td, li, .slide, .txt > div, .sp';
/** roots(): 찾을 요소들, where(요소): 결과의 자리 이름 */
export function domFind(view, roots, where) {
  let nodes, starts, text, hits = [];
  // 글자 마디를 한 줄로 이어 붙여 두면 굵은 글씨 등으로 나뉜 낱말도 찾는다.
  const index = () => {
    nodes = []; starts = [];
    const parts = [];
    let n = 0, prev;
    for (const r of roots()) for (const w = document.createTreeWalker(r, NodeFilter.SHOW_TEXT); w.nextNode();) {
      const t = w.currentNode, b = t.parentElement.closest(BLOCK);
      if (!t.data) continue;
      if (prev && b !== prev) { parts.push('\n'); n++; }
      prev = b;
      nodes.push(t); starts.push(n); parts.push(t.data);
      n += t.data.length;
    }
    text = parts.join('');
  };
  const spot = (i, end) => {
    let lo = 0, hi = starts.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; starts[m] < i || !end && starts[m] === i ? lo = m : hi = m - 1; }
    return [nodes[lo], Math.min(i - starts[lo], nodes[lo].data.length)];
  };
  const range = i => { const [a, ao] = spot(hits[i].i), [b, bo] = spot(hits[i].i + hits[i].len, true); return { startContainer: a, startOffset: ao, endContainer: b, endOffset: bo }; };
  const live = i => { const r = range(i), o = document.createRange(); o.setStart(r.startContainer, r.startOffset); o.setEnd(r.endContainer, r.endOffset); return o; };
  return {
    reset: () => { text = null; },
    search(q, { exact }) {
      if (text == null) index();
      // 소문자로 바꾸면 길이가 달라지는 글자(İ)가 있으면 자리가 어긋나므로 그대로 견준다.
      const low = text.toLowerCase(), t = exact || low.length !== text.length ? text : low, s = exact ? q : q.toLowerCase();
      hits = [];
      for (let i = t.indexOf(s); i >= 0; i = t.indexOf(s, i + s.length)) hits.push({ i, len: s.length });
      CSS.highlights?.set('find', new Highlight(...hits.slice(0, 20000).map((_, i) => new StaticRange(range(i)))));
      return hits.map(h => {
        const a = Math.max(text.lastIndexOf('\n', h.i - 1) + 1, h.i - 30), e = text.indexOf('\n', h.i + h.len), z = Math.min(e < 0 ? text.length : e, h.i + h.len + 60);
        return { get where() { return where(spot(h.i)[0].parentElement); }, text: text.slice(a, z), at: h.i - a, len: h.len };
      });
    },
    near() {
      const top = view.sc.getBoundingClientRect().top;
      let lo = 0, hi = hits.length;
      while (lo < hi) { const m = (lo + hi) >> 1; live(m).getBoundingClientRect().bottom < top ? lo = m + 1 : hi = m; }
      return lo === hits.length ? 0 : lo;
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
    clear() { CSS.highlights?.delete('find'); CSS.highlights?.delete('find-at'); },
  };
}
