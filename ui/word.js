// 쪽이 있는 글 문서(Word, 한글). 종이에 나눠 싣는 일은 브라우저의 다단 배치에 맡긴다.
//
// 엔진이 주는 것: { sections: [{ w, h, mt, mb, ml, mr, hd, ft, titlePg, start, nums?, hf, html }], review? }
//   nums      숫자가 아닌 쪽 번호(로마 숫자 등)를 1쪽부터 적은 목록. .pn[data-list]는 그 자리만의 모양이라 이보다 앞선다
//   html, hf  쪽을 나눈 뒤에 채울 자리는 .pn(쪽 번호) .np(모든 쪽 수) .sn(구역의 쪽 수)
//   html      .p 문단과 .wt 표. 제목은 data-h=수준, 탭은 .ts, 번호는 .bu, 각주는 <a href="#n…">와 끝에 모은 .note
//   review    바뀐 곳과 메모가 있을 때만: { people: [이름], changes: [[종류, 사람, 때]], memos: [{ who, at, text, done, replies: [{ who, at, text }] }] }
//             종류: ins del from(옮겨 나감) to(옮겨 옴) fmt(서식만)
//   html 안   <ins|del|span|tr class="rv 종류 w0~w5" data-r=변경 번호>, 문단 끝을 바꾼 흔적은 .rv.pm, 끝을 지운 문단은 .p.gone, 새 쪽에서 시작하는 문단은 .p.break,
//             지운 문단을 빼면 달라지는 번호는 .bu[data-f], 메모가 붙은 글은 .ca[data-c]부터 .cz[data-c]까지, 메모 자리는 .cr[data-c]
import { $, esc, icon, calm, clamp, say, toast } from '/base.js';
import { frame } from '/frame.js';
import { domFind, moved } from '/find.js';

const GAP = 24;
const KIND = { ins: '넣음', del: '지움', from: '옮겨 나감', to: '옮겨 옴', fmt: '서식 바꿈' };
/** 메모가 붙은 글. 문서 여러 개가 한 화면에 있어도 같은 이름을 쓴다. */
const inked = new Highlight(), picked = new Highlight();
picked.priority = 1;
CSS.highlights?.set('memo', inked);
CSS.highlights?.set('memo-at', picked);

export async function pagesView(el, v, d) {
  const was = d?.state ?? {}, rv = v.review;
  // on: 바뀐 곳과 메모 표시, list: 메모 목록, two: 두 쪽씩, read: 읽기 화면
  let on = !!(was.on && rv), list = was.list ?? true, two = !!was.two, read = !!was.read, page = null;
  const build = root => {
    root.textContent = '';
    root.classList.remove('read');
    root.classList.toggle('marked', on);
    el.classList.toggle('reading', read);
    const lay = layoutPages(root, v, { on, two: two && !read, read });
    if (read) reading(root, lay);
    return lay;
  };
  let lay;
  // 한글 문서의 빈칸 폭을 정하는 글꼴이 와야 줄이 제자리에서 나뉜다.
  if (v.kind === 'hwp') await document.fonts.load('1em hwp');
  const view = await frame(el, { side: 'outline', body: root => (lay = build(root)) });
  const { sc, root } = view, base = { state: view.state, restore: view.restore };
  const at = e => (e.getBoundingClientRect().top - root.getBoundingClientRect().top) / view.scale();

  /** 배치를 바꾼다. 보던 글은 그대로 둔다. */
  const relay = (change, to) => {
    // 찾은 자리는 옛 배치의 것이라 찾기 상자를 닫는다.
    if ($('#find', el)) moved();
    unmark();
    const at = view.mark();
    change();
    // 안내 줄과 메모 목록이 자리를 먼저 차지해야 배율과 보던 자리가 맞는다.
    panel();
    painted = null;
    view.update(root => (lay = build(root)), { ...to, at });
    view.find.reset();
    dress();
  };

  // ───────── 찾기와 링크 ─────────
  view.find = domFind(view, () => root.querySelectorAll('.flow, .pg > .anc'), node => `${lay.pageOf(node) + 1}쪽`);
  const { show, clear } = view.find;
  let seeking = false;
  view.find.show = (i, still) => { view.hop(() => { show(i, still); }, seeking); seeking = true; };
  view.find.clear = () => { seeking = false; clear(); };
  const target = a => { const h = a?.getAttribute('href'); return h?.startsWith('#') ? root.querySelector('#' + CSS.escape(h.slice(1))) : null; };
  root.addEventListener('click', e => {
    const a = e.target.closest?.('a[href^="#"]');
    if (!a) return;
    e.preventDefault();
    hideTip();
    const to = target(a);
    if (to) view.hop(() => view.scrollTo(at(to) - 60)); else toast('이 링크가 가리키는 곳이 문서에 없습니다');
  });

  // ───────── 고르고 복사하기 ─────────
  // 본문에서 끌면 쪽마다 되풀이되는 머리글을 건너뛰고, 머리글에서 끌면 머리글을 고른다.
  root.addEventListener('pointerdown', e => root.classList.toggle('pick-hf', !!e.target.closest('.hd, .ft')));
  el.addEventListener('copy', e => {
    const sel = getSelection();
    if (sel.isCollapsed || !root.contains(sel.anchorNode) || !root.contains(sel.focusNode)) return;
    const box = document.createElement('div'), r = sel.getRangeAt(0);
    box.append(r.cloneContents());
    // 떠 있는 글상자는 종이 쪽으로 옮겨 두었으므로 남긴다.
    if (!root.classList.contains('pick-hf')) box.querySelectorAll('.pg').forEach(x => x.replaceWith(...x.querySelectorAll(':scope > .anc')));
    box.querySelectorAll('.pm, .cr').forEach(x => x.remove());
    // 모두 반영한 글로 보는 중이면 넣은 글에 밑줄이 따라가지 않게 한다.
    if (!on) box.querySelectorAll('ins.rv, del.rv').forEach(x => x.replaceWith(...x.childNodes));
    // 종이 색 때문에 바꾼 글자색은 빼고 문서에 적힌 색을 넘긴다.
    box.querySelectorAll('[data-ink]').forEach(x => { x.setAttribute('style', x.dataset.ink); delete x.dataset.ink; });
    // 표 한쪽만 골랐으면 표 껍데기를 다시 씌워야 붙여 넣을 때 표가 된다.
    const html = /^(TR|TD)$/.test(box.firstElementChild?.nodeName) ? `<table>${box.innerHTML}</table>` : box.innerHTML;
    e.clipboardData.setData('text/html', html);
    e.clipboardData.setData('text/plain', plain(box).replace(/\n$/, ''));
    e.preventDefault();
  });

  // ───────── 말풍선: 각주, 바뀐 곳 ─────────
  const tip = Object.assign(document.createElement('div'), { className: 'wtip', popover: 'manual', id: `tip-${v.id}` });
  tip.role = 'tooltip';
  el.append(tip);
  let tipT, tipOn = null;
  const hideTip = () => { clearTimeout(tipT); tipOn?.removeAttribute('aria-describedby'); tipOn = null; if (tip.matches(':popover-open')) tip.hidePopover(); };
  /** 말풍선으로 보일 내용. 없으면 null */
  const about = e => {
    const a = e.closest?.('a[href^="#"]'), note = a && target(a);
    if (note?.classList.contains('note')) {
      const box = document.createElement('div');
      box.className = 'flow';
      box.append(...[...note.childNodes].filter(n => n.nodeName !== 'SUP').map(n => n.cloneNode(true)));
      box.querySelectorAll('[id]').forEach(n => n.removeAttribute('id'));
      return [a, box];
    }
    const r = on && e.closest?.('.rv');
    return r ? [r, whoDid(+r.dataset.r)] : null;
  };
  const showTip = ([a, body]) => {
    if (tipOn === a) return;
    hideTip();
    tipOn = a;
    tip.classList.toggle('paper', typeof body !== 'string');
    tip.replaceChildren(body);
    tip.showPopover();
    a.setAttribute('aria-describedby', tip.id);
    const b = [...a.getClientRects()].at(-1), s = sc.getBoundingClientRect(), w = tip.offsetWidth, h = tip.offsetHeight;
    tip.style.left = clamp(b.left + b.width / 2 - w / 2, s.left + 8, Math.max(s.left + 8, s.right - w - 20)) + 'px';
    tip.style.top = (b.top - h - 8 > s.top ? b.top - h - 8 : b.bottom + 8) + 'px';
  };
  const later = (f, ms) => { clearTimeout(tipT); tipT = setTimeout(f, ms); };
  root.addEventListener('pointerover', e => {
    if (e.pointerType === 'touch') return;
    const what = about(e.target);
    if (what) later(() => showTip(what), what[0] === tipOn ? 0 : 160); else later(hideTip, 220);
  });
  sc.addEventListener('pointerleave', () => later(hideTip, 220));
  tip.addEventListener('pointerenter', () => clearTimeout(tipT));
  tip.addEventListener('pointerleave', () => later(hideTip, 220));
  root.addEventListener('focusin', e => { const what = e.target.matches(':focus-visible') && about(e.target); if (what) showTip(what); });
  root.addEventListener('focusout', hideTip);
  sc.addEventListener('scroll', hideTip, { passive: true });
  el.addEventListener('keydown', e => { if (e.key === 'Escape' && tipOn) { hideTip(); e.stopPropagation(); } }, true);

  // ───────── 바뀐 곳과 메모 ─────────
  const name = who => rv.people[who] || '이름 없음';
  const whoDid = r => { const [k, who, t] = rv.changes[r]; return [name(who), KIND[k], when(t)].filter(Boolean).join(' · '); };
  const count = rv && [['바뀐 곳', rv.changes.filter(c => c[0] !== 'fmt').length], ['서식만 바뀐 곳', rv.changes.filter(c => c[0] === 'fmt').length], ['메모', rv.memos.length]].filter(c => c[1]).map(([k, n]) => `${k} ${n}개`).join(', ');
  const bar = document.createElement('div');
  bar.className = 'wbar';
  bar.role = 'region';
  bar.ariaLabel = '보기 안내';
  sc.before(bar);
  /** 문서 순서대로 놓은 메모 번호 */
  const order = rv ? [...new Set([...root.querySelectorAll('.flow :is(.ca, .cr)')].map(e => +e.dataset.c)), ...rv.memos.keys()].filter((c, i, a) => a.indexOf(c) === i) : [];
  let spans = new Map(), change = -1, memo = -1, cards = null;

  const drawBar = () => {
    const parts = [], i = on && change >= 0 ? stops().findIndex(s => s.r === change) : -1, now = i >= 0 ? `${i + 1} / ${stops().length} · ${whoDid(change)}` : count;
    if (rv) parts.push(on
      ? `<span title="${esc(now)}">${esc(now)}</span>${rv.changes.length ? `<button class="ib" data-do="prev" aria-label="이전 바뀐 곳" title="이전 바뀐 곳 (Shift+F8)">${icon('up')}</button><button class="ib" data-do="next" aria-label="다음 바뀐 곳" title="다음 바뀐 곳 (F8)">${icon('down')}</button>` : ''}${rv.memos.length ? `<button class="act" data-do="list" aria-pressed="${list}">메모 목록</button>` : ''}<button class="act" data-do="mark" title="Ctrl+Shift+M">숨기기</button>`
      : `<span>${esc(count)}${rv.changes.length ? '. 모두 반영한 글입니다' : ''}</span><button class="act" data-do="mark" title="Ctrl+Shift+M">표시하기</button>`);
    if (read) parts.push('<span>머리글과 바닥글 없이 글만 보고 있습니다</span><button class="act" data-do="read" title="F9">쪽으로 보기</button>');
    const focus = bar.contains(document.activeElement) && document.activeElement.dataset.do;
    bar.innerHTML = parts.map(p => `<div>${p}</div>`).join('');
    if (focus) $(`[data-do=${focus}]`, bar)?.focus();
  };
  bar.onclick = e => {
    const act = e.target.closest('button')?.dataset.do;
    if (act === 'mark') setOn(!on);
    else if (act === 'read') setRead(false);
    else if (act === 'list') { list = !list; dress(); view.resize(); }
    else if (act) step(act === 'next' ? 1 : -1);
    // 마우스로 눌렀으면 바로 이어서 자판으로 읽을 수 있게 문서로 돌아간다.
    if (act && e.detail) view.focus();
  };

  /** 메모가 붙은 글의 범위. 끝 표시가 없는 파일은 메모 자리까지로 본다. */
  const measure = () => {
    spans = new Map();
    for (const c of order) {
      const one = cls => $(`.flow .${cls}[data-c="${c}"]`, root), a = one('ca'), z = one('cz') ?? one('cr') ?? a;
      if (!z) continue;
      const r = new Range();
      r.setStartAfter(a ?? z);
      r.setEndBefore(z);
      spans.set(c, { r, e: a ?? z });
      if (!r.collapsed) inked.add(r);
    }
  };
  const unmark = () => { for (const { r } of spans.values()) { inked.delete(r); picked.delete(r); } spans.clear(); };

  const panel = () => {
    bar.hidden = !rv && !read;
    if (on && list && rv.memos.length) $('.reader', el).append(cards ??= memoList()); else cards?.remove();
  };
  const dress = () => {
    unmark();
    panel();
    if (on) {
      root.querySelectorAll('.cr').forEach(e => { e.dataset.n = order.indexOf(+e.dataset.c) + 1; });
      measure();
    }
    if (on) cards?.querySelectorAll('.card').forEach(li => { $('.lost', li).hidden = spans.has(+li.dataset.c); });
    if (!on) change = memo = -1;
    pick(memo);
    drawBar();
    paint();
  };
  const memoList = () => {
    const said = (m, cls, tag = 'p') => `<${tag} class="${cls}"><b class="w${m.who % 6}">${esc(name(m.who))}</b> <time>${esc(when(m.at))}</time></${tag}><p>${esc(m.text) || '(내용 없음)'}</p>`;
    const box = document.createElement('aside');
    box.className = 'memos';
    box.ariaLabel = '메모';
    box.innerHTML = `<h2>메모 ${order.length}<button class="ib" aria-label="메모 목록 닫기" title="메모 목록 닫기">${icon('x')}</button></h2><ol>${order.map((c, i) => {
      const m = rv.memos[c];
      return `<li class="card${m.done ? ' done' : ''}" data-c="${c}"><button class="go" aria-label="메모 ${i + 1}, ${esc(name(m.who))}. 붙은 글로 가기">${i + 1}</button><div>${said(m, 'by')}${m.done ? '<small>해결됨</small>' : ''}${m.replies.map(r => `<div class="re">${said(r, 'by')}</div>`).join('')}<small class="lost" hidden>붙은 글을 본문에서 찾지 못했습니다</small></div></li>`;
    }).join('')}</ol>`;
    box.onclick = e => {
      if (e.target.closest('h2 button')) { list = false; dress(); view.resize(); return view.focus(); }
      const li = e.target.closest('.card');
      if (li && getSelection().isCollapsed) goMemo(+li.dataset.c);
    };
    return box;
  };
  /** 메모 하나를 고른 것으로 표시한다. */
  const pick = c => {
    memo = c;
    picked.clear();
    const s = spans.get(c);
    if (s && !s.r.collapsed) picked.add(s.r);
    cards?.querySelectorAll('.card').forEach(li => { if (+li.dataset.c === c) { li.ariaCurrent = 'true'; li.scrollIntoView({ block: 'nearest', behavior: calm.matches ? 'auto' : 'smooth' }); } else li.removeAttribute('aria-current'); });
  };
  const goMemo = c => {
    pick(c);
    const s = spans.get(c);
    if (s) view.hop(() => reveal(s.e), true);
  };
  /** 이미 잘 보이면 그대로 두고, 아니면 화면 위쪽 3분의 1에 놓는다. */
  const reveal = e => {
    const b = e.getBoundingClientRect(), s = sc.getBoundingClientRect();
    return b.top > s.top + 40 && b.bottom < s.bottom - 100 ? sc.scrollTop : view.scrollTo(at(e) - sc.clientHeight * .3 / view.scale());
  };
  root.addEventListener('click', e => {
    if (!on || e.target.closest('a') || !getSelection().isCollapsed) return;
    const p = document.caretPositionFromPoint?.(e.clientX, e.clientY);
    const hit = e.target.closest('.cr')?.dataset.c ?? [...spans].findLast(([, { r }]) => !r.collapsed && p && r.isPointInRange(p.offsetNode, p.offset))?.[0];
    if (hit != null) pick(+hit); else if (memo >= 0) pick(-1);
  });

  /** 바뀐 곳마다 처음 나오는 요소. 머리글처럼 쪽마다 되풀이되는 것은 첫 쪽만. */
  let found = null;
  const stops = () => {
    if (found?.lay === lay) return found.all;
    const first = new Map();
    for (const e of root.querySelectorAll('.rv')) if (!first.has(e.dataset.r)) first.set(e.dataset.r, e);
    const all = [...first].map(([r, e]) => ({ r: +r, e, y: at(e), n: lay.pageOf(e) })).sort((a, b) => a.n - b.n || a.y - b.y);
    found = { lay, all };
    return all;
  };
  const step = by => {
    if (!rv?.changes.length) return;
    if (!on) setOn(true);
    const all = stops(), y = sc.scrollTop / view.scale(), low = y + sc.clientHeight / view.scale();
    const i = all.findIndex(s => s.r === change);
    // 고른 곳이 화면에 있으면 그다음으로, 아니면 지금 보는 자리에서 가장 가까운 곳으로 간다.
    const near = i >= 0 && all[i].y > y - 60 && all[i].y < low;
    const to = near ? i + by : by > 0 ? all.findIndex(s => s.y > y) : all.findLastIndex(s => s.y < low - 80);
    if (!all[to]) return toast(by > 0 ? '마지막 바뀐 곳입니다' : '첫 바뀐 곳입니다', { key: 'change', ms: 1800 });
    root.querySelectorAll('.rv.now').forEach(e => e.classList.remove('now'));
    change = all[to].r;
    root.querySelectorAll(`.rv[data-r="${change}"]`).forEach(e => e.classList.add('now'));
    view.hop(() => reveal(all[to].e), true);
    drawBar();
    say(`${to + 1} / ${all.length}, ${whoDid(change)}`);
  };
  const stepMemo = by => {
    if (!on) setOn(true);
    if (!list) { list = true; dress(); view.resize(); }
    const i = order.indexOf(memo);
    goMemo(order[clamp(i < 0 ? (by > 0 ? 0 : order.length - 1) : i + by, 0, order.length - 1)]);
    say(`메모 ${order.indexOf(memo) + 1}. ${name(rv.memos[memo].who)}. ${rv.memos[memo].text}`);
  };

  // ───────── 보기 방식 ─────────
  const setOn = x => relay(() => { on = x; });
  /** 보통 쪽 화면의 배율은 다른 방식으로 보고 돌아올 때 되돌린다. */
  const look = change => {
    if (!two && !read) page = base.state();
    change();
    relay(() => {}, two || read || !page ? { mode: 'width' } : page);
  };
  const setTwo = x => look(() => { two = x; read = false; });
  const setRead = x => look(() => { read = x; });
  const setFit = m => { if (read) setRead(false); view.fit(m); };
  const modes = () => [
    { name: '두 쪽씩 보기', key: 'Alt+2', on: two && !read, run: () => setTwo(!two || read) },
    { name: '읽기 편하게 보기', key: 'F9', on: read, run: () => setRead(!read) },
  ];
  const review = () => rv ? [{ name: '바뀐 곳과 메모 표시', key: 'Ctrl+Shift+M', on, run: () => setOn(!on) }] : [];
  view.looks = modes;
  view.commands = () => [
    ...(rv ? [...review(),
      { name: '다음 바뀐 곳', key: 'F8', off: !rv.changes.length, run: () => step(1) },
      { name: '이전 바뀐 곳', key: 'Shift+F8', off: !rv.changes.length, run: () => step(-1) },
      { name: '다음 메모', off: !rv.memos.length, run: () => stepMemo(1) },
      { name: '이전 메모', off: !rv.memos.length, run: () => stepMemo(-1) }] : []),
    ...modes(),
    { name: '쪽 전체 보기', on: !read && view.mode() === 'page', run: () => setFit('page') },
    { name: '폭에 맞춰 보기', on: !read && view.mode() === 'width', run: () => setFit('width') },
    { group: '이동', name: '돌아오기 전 자리로', key: 'Alt+ArrowRight', run: view.forward },
  ];
  view.menu = () => [...review(), ...modes()];
  view.state = () => ({ ...base.state(), on, list, two, read, at: read ? view.mark() : undefined });
  view.restore = s => { base.restore(s); if (s.at && read) view.place(s.at); };

  // ───────── 종이 색 ─────────
  // 화면에 보일 때만 칠한다. 속성이 바뀌는 순간(전환 효과 안)에 맞추려고 설정이 아니라 html의 속성을 본다.
  let painted = null;
  const paint = () => {
    const tone = document.documentElement.dataset.tone;
    if (painted === tone || el.hidden) return;
    painted = tone;
    tint(root, tone, getComputedStyle(el).getPropertyValue('--paper').trim());
  };
  const watch = new MutationObserver(paint);
  watch.observe(document.documentElement, { attributeFilter: ['data-tone'] });
  view.shown = paint;
  view.destroy = () => { watch.disconnect(); unmark(); };

  view.print = () => {
    if (on) toast('바뀐 곳과 메모 표시는 빼고 인쇄합니다');
    return printPages(v);
  };
  dress();
  return view;
}

/** 붙여 넣을 글. 문단은 한 줄, 표는 칸을 탭으로 나눈 한 줄로 만든다. */
function plain(n) {
  if (n.nodeType === 3) return n.data;
  if (n.nodeName === 'BR') return '\n';
  if (n.nodeName === 'svg') return [...n.querySelectorAll('.p')].map(plain).join('');
  const s = [...n.childNodes].map(plain);
  if (n.nodeName === 'TR') return s.map(c => c.trim().replace(/\n+/g, ' ')).join('\t') + '\n';
  return n.matches?.('.p') ? s.join('').replace(/\n$/, '') + '\n' : s.join('');
}

/** Word는 적은 사람의 시각을 그대로 적고 끝에 Z를 붙인다. 시간대를 바꾸지 않고 읽는다. */
function when(t) {
  const d = new Date(String(t ?? '').replace(/Z$/, ''));
  return isNaN(d) ? '' : d.toLocaleString('ko', { dateStyle: 'medium', timeStyle: 'short' });
}

/**
 * on: 바뀐 곳을 그린다, two: 두 쪽씩, read: 읽기 화면으로 바꿀 배치라 그림을 글 속에 둔다,
 * print: 종이 사이를 없애고 쪽 크기를 px 단위로 맞춘다
 */
function layoutPages(root, v, { on, two, read, print } = {}) {
  const cut = new Set(), pages = [], gap = print ? 0 : GAP, per = two ? 2 : 1, edits = !on && v.review?.changes.length;
  let no = 0, k = 0, last = null;
  for (const s of v.sections) {
    const W = print ? Math.floor(s.w) : s.w, H = print ? Math.floor(s.h) : s.h, step = H + gap;
    const hf = Object.fromEntries(Object.entries(s.hf).map(([k, html]) => [k, edits ? settled(html, cut) : html]));
    const box = document.createElement('div');
    box.className = 'pages';
    box.style.width = W * per + gap * (per - 1) + 'px';
    root.append(box);
    // 두 쪽씩 볼 때 앞 구역이 왼쪽에서 끝났으면 오른쪽에서 이어 간다.
    const skip = two && last?.half && last.w === s.w && last.h === s.h ? 1 : 0;
    if (skip) {
      box.style.marginTop = -step + 'px';
      box.style.clipPath = `polygon(-9px 100%, -9px ${step - 9}px, 50% ${step - 9}px, 50% -9px, calc(100% + 9px) -9px, calc(100% + 9px) calc(100% + 9px), -9px calc(100% + 9px))`;
    }
    // 머리글이 여백보다 크면 본문이 그만큼 밀린다.
    const tall = kind => Math.max(0, ...Object.entries(hf).filter(([k]) => k.startsWith(kind)).map(([, html]) => {
      const p = document.createElement('div');
      p.className = 'hd';
      p.style.cssText = `position:absolute;visibility:hidden;width:${s.w - s.ml - s.mr}px`;
      p.innerHTML = html;
      box.append(p);
      const h = p.offsetHeight;
      p.remove();
      return h;
    }));
    const room = s.h * .4;
    const mt = Math.max(s.mt, Math.min(room, s.hd + tall('header'))), mb = Math.max(s.mb, Math.min(room, s.ft + tall('footer')));
    const cw = s.w - s.ml - s.mr, ch = Math.floor(s.h - mt - mb), between = s.ml + s.mr + gap;
    const flow = document.createElement('div');
    flow.className = 'flow';
    flow.style.cssText = `margin:0 0 0 ${s.ml}px;padding-top:${mt}px;width:${cw * per + between * (per - 1)}px`;
    // 한 단이 한 쪽이다. 단 사이 간격이 아래 여백 + 종이 사이 + 위 여백이 된다.
    const body = document.createElement('div');
    body.className = 'body';
    body.style.cssText = `column-count:${per};column-height:${ch}px;row-gap:${step - ch}px;column-wrap:wrap;column-gap:${between}px;column-fill:auto`;
    if (v.kind === 'hwp') body.style.orphans = body.style.widows = 1;
    body.innerHTML = s.html;
    // 배치가 달라져도 같은 문단을 찾을 수 있게 번호를 매긴다.
    for (const p of body.querySelectorAll('.p')) p.k = k++;
    if (edits) settle(body, cut);
    // 쪽을 나눈 뒤에 채울 번호의 자리를 먼저 잡아 두어야 줄이 바뀌지 않는다.
    for (const e of body.querySelectorAll('.pn, .np, .sn')) e.textContent = '0';
    if (skip) body.insertAdjacentHTML('afterbegin', '<div style="height:0;break-after:column"></div>');
    flow.append(body);
    box.append(flow);
    breaks(body);
    tabStops(body);

    const { top, left } = body.getBoundingClientRect(), half = left + cw + between / 2;
    const slot = r => Math.max(0, Math.floor((r.top - top) / step)) * per + (two && r.left > half ? 1 : 0) - skip;
    if (s.pages) fit(body, s.pages, r => Math.floor((r.top - top) / step) * per + (two && r.left > half ? 1 : 0), y => ((y - top) % step) / ch);
    const end = lastRect(body), rows = Math.max(1, Math.ceil((body.offsetHeight - 1) / step), end ? Math.floor((end.bottom - 2 - top) / step) + 1 : 1);
    const right = two && end && end.left > half && Math.floor((end.bottom - 2 - top) / step) + 1 >= rows;
    const count = Math.max(1, two ? rows * 2 - (right ? 0 : 1) - skip : rows);
    box.style.height = Math.ceil((count + skip) / per) * step - gap + 'px';
    last = { w: s.w, h: s.h, half: (count + skip) % 2 === 1 };
    const sheets = [];
    for (let i = 0; i < count; i++) {
      if (s.start != null && i === 0) no = s.start - 1;
      no++;
      const at = i + skip, pg = Object.assign(document.createElement('div'), { no, nums: s.nums });
      pg.className = 'pg';
      pg.style.cssText = `top:${Math.floor(at / per) * step}px;left:${at % per * (W + gap)}px;width:${W}px;height:${H}px`;
      for (const kind of ['header', 'footer']) {
        const html = (i === 0 && s.titlePg) ? hf[kind + '-first'] : (no % 2 === 0 && hf[kind + '-even']) || hf[kind + '-default'];
        if (!html) continue;
        const d = document.createElement('div');
        d.className = kind === 'header' ? 'hd' : 'ft';
        d.style.cssText = `left:${s.ml}px;width:${cw}px;${kind === 'header' ? 'top:' + s.hd : 'bottom:' + s.ft}px`;
        d.innerHTML = html;
        d.querySelectorAll('.pn').forEach(e => number(e, pg));
        pg.append(d);
      }
      box.append(pg);
      sheets.push(pg);
      pages.push(pg);
    }
    box.querySelectorAll('.sn').forEach(e => number(e, { no: sheets.length }));
    if (box.querySelector(':is(.hd, .ft) [data-tabs]')) sheets.forEach(tabStops);
    if (!read) floats(box, sheets, body, r => clamp(slot(r), 0, count - 1), top, step, s, mt);
  }
  root.querySelectorAll('.np').forEach(e => number(e, { no: pages.length }));

  // 화면에서는 틀이 확대해 두었을 수 있어 배율로 나눈다.
  const unit = () => { const r = root.getBoundingClientRect(); return { y: r.top, x: r.left, z: parseFloat(root.style.transform.slice(6)) || 1 }; };
  const yOf = (e, o = unit()) => (e.getBoundingClientRect().top - o.y) / o.z;
  const o = unit(), ps = [...root.querySelectorAll('.flow .p')], heads = outline(root);
  const lay = {
    w: Math.max(...[...root.children].map(b => parseFloat(b.style.width))), sheets: pages,
    tops: pages.map(p => yOf(p, o)), lefts: pages.map(p => (p.getBoundingClientRect().left - o.x) / o.z),
    keep: y => {
      const { x: x0, y: y0, z } = unit();
      if (!ps.length) return [0, 0, y];
      // 문단은 위에서 아래로 놓이므로 반씩 좁혀 찾는다. 오른쪽 쪽의 문단은 왼쪽 쪽보다 뒤에 온다.
      const low = p => { const r = p.getBoundingClientRect(), b = (r.bottom - y0) / z; return two && (r.left - x0) / z > lay.w / 2 ? lay.tops.find(t => t > b) ?? Infinity : b; };
      let lo = 0, hi = ps.length - 1;
      while (lo < hi) { const m = (lo + hi) >> 1; low(ps[m]) > y ? hi = m : lo = m + 1; }
      const p = ps[lo], rs = [...p.getClientRects()].map(r => ({ top: (r.top - y0) / z, h: r.height / z })), all = rs.reduce((a, r) => a + r.h, 0) || 1;
      let part = 0;
      for (const r of rs) {
        if (y < r.top + r.h) return [p.k, y <= r.top ? part / all : (part + y - r.top) / all, Math.min(0, y - r.top)];
        part += r.h;
      }
      return [p.k, 1, y - (rs.at(-1)?.top ?? y) - (rs.at(-1)?.h ?? 0)];
    },
    spot: ([k, f, up]) => {
      if (!ps.length) return up;
      // 읽기 화면에는 종이 여백이 없다.
      if (lay.flow) up = clamp(up, -16, 16);
      const { y: y0, z } = unit(), p = ps.find(p => p.k >= k) ?? ps.at(-1), rs = [...p.getClientRects()];
      let part = f * rs.reduce((a, r) => a + r.height, 0);
      // 다음 쪽으로 이어지는 첫 줄이 반올림 때문에 앞쪽 끝으로 잡히지 않게 조금 봐준다.
      for (const r of rs) { if (part < r.height - .01 || r === rs.at(-1)) return (r.top - y0 + Math.min(part, r.height)) / z + up; part -= r.height; }
      return 0;
    },
    pageOf: e => {
      const r = e.getClientRects()[0] ?? e.getBoundingClientRect(), { x: x0, y: y0, z } = unit();
      return Math.max(0, lay.tops.findLastIndex((t, i) => t <= (r.top - y0) / z + 1 && lay.lefts[i] <= (r.left - x0) / z + 1));
    },
  };
  root.querySelectorAll('.flow .pn, .pg > .anc .pn').forEach(e => number(e, pages[lay.pageOf(e)]));
  lay.side = heads.map(({ e, l }) => {
    const t = e.textContent.replace(/\s+/g, ' ').trim();
    return { cls: 'h', e, title: t, label: `${t}, ${lay.pageOf(e) + 1}쪽`, html: `<span>${esc(t)}</span><small>${lay.pageOf(e) + 1}</small>`, style: `--l:${l}`, y: yOf(e, o) - 20 };
  });
  return lay;
}

/** 쪽 번호를 그 쪽의 모양으로 적는다. data-add: `= 쪽 번호 - 1`처럼 더하고 뺄 수 */
const number = (e, { no, nums }) => { no += +(e.dataset.add ?? 0); e.textContent = e.dataset.list?.split(' ')[no - 1] ?? nums?.[no - 1] ?? no; };

/** 쪽 상자를 걷어 내고 한 줄기로 흐르게 한다. 쪽 번호는 종이에 놓았을 때의 것을 그대로 쓴다. */
function reading(root, lay) {
  const o = root.getBoundingClientRect().top, ps = [...root.querySelectorAll('.flow .p')], firsts = [];
  let i = 0;
  for (const t of lay.tops) {
    while (i < ps.length - 1 && ps[i].getBoundingClientRect().bottom - o <= t) i++;
    firsts.push(ps[i] ?? root);
  }
  for (const e of lay.sheets) e.remove();
  for (const e of root.querySelectorAll('.flow .wt')) {
    if (e.closest('td')) continue;
    const w = document.createElement('div');
    w.className = 'tw';
    e.replaceWith(w);
    w.append(e);
  }
  const ims = [...root.querySelectorAll('.flow .im')].filter(e => !e.parentElement.closest('.im')).map(e => [e, parseFloat(e.style.width) || 0]);
  const tabs = [...root.querySelectorAll('.flow .ts')], sc = root.closest('.scroll');
  root.classList.add('read');
  lay.flow = z => {
    lay.w = Math.min(640, (sc.clientWidth - 80) / z);
    root.style.width = lay.w + 'px';
    for (const [e, w] of ims) e.style.zoom = w > lay.w ? lay.w / w : '';
    for (const t of tabs) t.style.width = '';
    root.querySelectorAll('.flow').forEach(tabStops);
    const y0 = root.getBoundingClientRect().top, y = e => e.getBoundingClientRect().top - y0;
    lay.tops = firsts.map(y);
    lay.lefts = firsts.map(() => 0);
    for (const s of lay.side) s.y = y(s.e) - 20;
  };
}

/** 목차. 제목 스타일이 없으면 굵거나 큰 짧은 문단이 고르게 나올 때만 그것을 제목으로 본다. */
function outline(root) {
  const real = [...root.querySelectorAll('.flow [data-h]')].filter(h => h.textContent.trim());
  if (real.length) return real.map(e => ({ e, l: e.dataset.h }));
  const all = [...root.querySelectorAll('.body > .p')].filter(p => p.textContent.trim());
  const sizeOf = p => Math.max(...[...p.querySelectorAll('span[style]:not(.bu)')].filter(s => s.textContent.trim()).map(s => parseFloat(s.style.fontSize) || 0));
  const sizes = new Map();
  for (const p of all) { const s = sizeOf(p); sizes.set(s, (sizes.get(s) ?? 0) + p.textContent.length); }
  const usual = [...sizes].sort((a, b) => b[1] - a[1])[0]?.[0];
  const heads = all.filter(p => {
    const t = p.textContent.trim(), spans = [...p.querySelectorAll('span[style]:not(.bu)')].filter(s => s.textContent.trim());
    return t.length <= 60 && !/[.,;:。]$|[다요]\.$/.test(t) && /[\p{L}\d]/u.test(t) && spans.length && (sizeOf(p) >= usual * 1.15 || spans.every(s => +s.style.fontWeight >= 600));
  });
  if (heads.length < 3 || heads.length > all.length / 4) return [];
  const steps = [...new Set(heads.map(sizeOf))].sort((a, b) => b - a);
  return heads.map(e => ({ e, l: Math.min(2, steps.indexOf(sizeOf(e))) }));
}

// ───────── 바뀐 곳을 모두 반영한 글 ─────────
/** 지운 것을 없애고 지운 문단 끝을 다음 문단과 잇는다. */
function settle(body, cut) {
  for (const tr of body.querySelectorAll('tr.rv.del')) {
    // 위에서 내려온 세로 병합은 한 줄 줄이고, 이 줄에서 시작한 것은 다음 줄로 넘긴다.
    const rows = [...tr.parentNode.children].filter(e => e.nodeName === 'TR'), i = rows.indexOf(tr);
    rows.slice(0, i).forEach((r, j) => { for (const c of r.cells) if (c.rowSpan > i - j) c.rowSpan--; });
    [...tr.cells].forEach((c, n) => { if (c.rowSpan > 1 && rows[i + 1]) { c.rowSpan--; rows[i + 1].insertBefore(c, rows[i + 1].cells[n] ?? null); } });
    tr.remove();
  }
  const held = new Set();
  for (const d of body.querySelectorAll('del.rv')) {
    const p = d.closest('.p');
    if (p) held.add(p);
    for (const a of d.querySelectorAll('sup > a')) cut.add(a.getAttribute('href').slice(1));
    d.remove();
  }
  // shortcut: 지운 글에 달린 각주는 함께 없애지만 남은 각주 번호는 다시 매기지 않는다. 그런 문서가 나오면 엔진에서 번호를 두 벌 센다.
  for (const n of body.querySelectorAll('.note')) if (cut.has(n.id)) n.remove();
  for (const p of body.querySelectorAll('.p.gone')) {
    let next = p.nextElementSibling;
    if (next?.matches('.p')) {
      const bu = next.querySelector(':scope > .bu');
      p.querySelector(':scope > .bu')?.remove();
      if (!next.textContent && next.lastChild?.nodeName === 'BR') next.lastChild.remove();
      if (p.lastChild?.nodeName === 'BR') p.lastChild.remove();
      bu ? bu.after(...p.childNodes) : next.prepend(...p.childNodes);
      p.remove();
      held.add(next);
    } else if (!p.textContent.trim() && !p.querySelector('.im, img') && p.previousElementSibling) p.remove();
  }
  for (const b of body.querySelectorAll('.bu[data-f]')) b.textContent = b.dataset.f;
  // 글이 다 지워진 문단도 한 줄을 차지한다.
  for (const p of held) if (body.contains(p) && !p.textContent && !p.querySelector('br, .im, img')) p.append(document.createElement('br'));
}
const settled = (html, cut) => { const t = document.createElement('div'); t.innerHTML = html; settle(t, cut); return t.innerHTML; };

// ───────── 인쇄 ─────────
/**
 * 구역마다 빈 종이를 쪽 수만큼 놓아 크기와 쪽 나눔을 정하고, 화면과 같은 배치를 통째로 그 위에 얹는다.
 * 통째로(contain: strict) 두지 않으면 브라우저가 인쇄할 때 단을 다시 나눠 여백과 쪽이 어긋난다.
 */
function printPages(v) {
  const root = document.createElement('div');
  root.className = 'topaper';
  document.body.append(root);
  layoutPages(root, v, { print: true });
  // 도형의 색 띠는 id로 찾는데, 같은 id를 가진 화면 쪽 도형은 인쇄할 때 숨어 있어 색이 비어 버린다.
  for (const e of root.querySelectorAll('svg *')) for (const a of e.attributes) {
    if (a.name === 'id') a.value = 'p-' + a.value;
    else if (/href$/.test(a.name)) a.value = a.value.replace(/^#/, '#p-');
    else if (a.value.includes('#')) a.value = a.value.replace(/url\((["']?)#/g, 'url($1#p-');
  }
  const css = [];
  [...root.children].forEach((box, i) => {
    const s = v.sections[i], w = Math.floor(s.w), h = Math.floor(s.h), set = document.createElement('div');
    css.push(`@page s${i}{size:${w}px ${h}px;margin:0}`);
    set.style.cssText = `position:relative;page:s${i};width:${w}px`;
    set.innerHTML = Array.from({ length: Math.round(parseFloat(box.style.height) / h) }, (_, n) => `<div style="height:${h}px;page:s${i}${n ? ';break-before:page' : ''}"></div>`).join('');
    box.replaceWith(set);
    set.append(box);
  });
  root.remove();
  return { css: css.join(''), node: root };
}

// ───────── 종이 색 ─────────
const COLORED = ':is([style*="color:"], [style*="background"], [style*="border"], [style*="text-decoration"], [data-ink]):not(.im *)';
/**
 * 종이 색에 맞춰 문서에 적힌 색을 옮긴다. 원래 스타일은 data-ink에 두었다가 되돌린다. 그림과 차트(.im)는 건드리지 않는다.
 * 색이 적힌 요소만 고치므로 흰 종이로 볼 때는 드는 일이 없다.
 */
function tint(root, tone, paper) {
  const map = tone === 'white' || !paper ? null : tones(tone, paper);
  for (const e of root.querySelectorAll(COLORED)) {
    const css = e.dataset.ink ?? e.getAttribute('style');
    if (!map) { if (e.dataset.ink != null) { e.setAttribute('style', css); delete e.dataset.ink; } continue; }
    e.dataset.ink = css;
    e.setAttribute('style', css.replace(/(^|;)(\s*)(color|background(?:-color)?|border[\w-]*|text-decoration(?:-color)?)(\s*:)([^;]*)/g, (all, a, b, p, c, val) => {
      const role = p === 'color' || p.startsWith('text') ? 'text' : p.startsWith('border') ? 'line' : 'fill';
      return a + b + p + c + val.replace(/#[\da-f]{3,8}\b|rgba?\([^)]*\)|\b[a-z]{3,}\b/gi, w => map(role, w));
    }));
  }
}
const pen = new OffscreenCanvas(1, 1).getContext('2d');
const hex = c => '#' + c.map(v => Math.round(clamp(v, 0, 255)).toString(16).padStart(2, '0')).join('');
/** 색 이름과 표기를 [r, g, b]로. 색이 아니거나 비치는 색이면 null */
function rgb(css) {
  pen.fillStyle = '#010203';
  pen.fillStyle = css;
  const s = pen.fillStyle;
  return s === '#010203' || s[0] !== '#' ? null : [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16));
}
const lin = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, gam = v => 255 * (v <= .0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - .055);
const luma = c => .2126 * lin(c[0]) + .7152 * lin(c[1]) + .0722 * lin(c[2]);
const contrast = (a, b) => { const [x, y] = [luma(a), luma(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
/** OKLab: 밝기만 바꾸고 색감은 남기려고 쓴다. */
function lab([r, g, b]) {
  [r, g, b] = [lin(r), lin(g), lin(b)];
  const l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b), m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b), s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b);
  return [.2104542553 * l + .793617785 * m - .0040720468 * s, 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, .0259040371 * l + .7827717662 * m - .808675766 * s];
}
function unlab(L, a, b) {
  const l = (L + .3963377774 * a + .2158037573 * b) ** 3, m = (L - .1055613458 * a - .0638541728 * b) ** 3, s = (L - .0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s];
}
/** 화면이 낼 수 있는 색이 될 때까지 채도를 낮춘다. */
function shade(L, a, b) {
  for (;; a *= .9, b *= .9) { const c = unlab(L, a, b); if (Math.abs(a) + Math.abs(b) < .004 || c.every(v => v > -.0005 && v < 1.0005)) return c.map(v => gam(clamp(v, 0, 1))); }
}
/** (역할, 색) → 종이 색에 맞는 색 */
function tones(tone, paper) {
  const back = rgb(paper), white = [255, 255, 255], seen = new Map();
  const base = lab(back)[0], span = .14, deep = shade(base + span, 0, 0);
  const move = {
    // 어두운 종이: 바탕은 모두 어두운 띠에, 글자는 모두 밝은 띠에 넣어 어느 바탕 위에서도 4.5:1을 지킨다.
    dark: {
      fill: c => { const [L, a, b] = lab(c); return shade(base + Math.min(span, (1 - L) * span + Math.hypot(a, b) * .5), a * .7, b * .7); },
      text: c => { const [L, a, b] = lab(c); let to = .82 + .1 * Math.abs(2 * L - 1), o = shade(to, a, b); while (contrast(o, deep) < 4.6 && to < 1) o = shade(to += .02, a, b); return o; },
      line: c => { const [L, a, b] = lab(c); return shade(.72 - L * .32, a * .7, b * .7); },
    },
    // 미색·회색: 비치는 종이처럼 바탕을 곱한다. 흰 종이에서 읽히던 글자가 흐려지면 그만큼 진하게 한다.
    light: {
      fill: c => c.map((v, i) => v * back[i] / 255),
      text: c => { const need = Math.min(4.5, contrast(c, white)); let o = c; while (contrast(o, back) < need && luma(o) < luma(back)) o = o.map(v => v * .95 - .5); return o; },
      line: c => c.map((v, i) => v * back[i] / 255),
    },
  }[tone === 'dark' ? 'dark' : 'light'];
  return (role, css) => {
    const key = role + css;
    if (!seen.has(key)) { const c = rgb(css); seen.set(key, c ? hex(move[role](c)) : css); }
    return seen.get(key);
  };
}

/** 강제 쪽 나누기 뒤의 내용을 새 단에서 시작하게 한다. */
function breaks(body) {
  for (const p of body.querySelectorAll('.cols .p.break')) turn(p);
  for (const br of body.querySelectorAll('br.pb, br.cb')) {
    let block = br.closest('.p');
    if (!block || block.closest('td')) { br.remove(); continue; }
    const r = document.createRange();
    r.setStartAfter(br);
    r.setEndAfter(block.lastChild);
    const rest = r.extractContents();
    br.remove();
    let next = block.nextElementSibling;
    if (rest.textContent.trim() || rest.querySelector?.('.im,img')) {
      next = block.cloneNode(false);
      next.removeAttribute('id');
      for (const a of ['data-h', 'role', 'aria-level']) next.removeAttribute(a);
      next.style.textIndent = 0;
      next.append(rest);
      next.k = block.k + .5;
      block.after(next);
    } else if (!next) {
      next = document.createElement('div');
      next.className = 'p';
      block.after(next);
    }
    if (!block.textContent && !block.querySelector('.im,img')) block.style.lineHeight = 0, block.style.margin = 0;
    next.classList.add('break');
    next.style.breakBefore = 'column';
    if (br.matches('.pb')) turn(next);
  }
}
/** 여러 단으로 된 글에서 쪽을 넘긴다. 안에서 단을 나누면 옆 단으로만 가므로 단 묶음을 끊고 새 쪽에서 다시 연다. */
function turn(p) {
  const cols = p.closest('td, .im, .cols');
  if (!cols?.matches('.cols')) return;
  const r = document.createRange();
  r.setStartBefore(p);
  r.setEndAfter(cols);
  const rest = r.extractContents();
  p.classList.remove('break');
  p.style.breakBefore = '';
  rest.firstChild.classList.add('break');
  cols.after(rest);
  // Word는 쪽을 넘기기 전의 단을 고르게 맞추지 않고 왼쪽부터 채운다.
  if (cols.querySelector('.p')) cols.style.columnFill = 'auto'; else cols.remove();
}

/** 탭 문자의 폭을 탭 위치에 맞춘다. 같은 순번끼리 한꺼번에 재서 레이아웃 계산을 줄인다. */
function tabStops(root) {
  const ps = [...root.querySelectorAll('[data-tabs]')].map(p => ({
    x0: p.getBoundingClientRect().left - parseFloat(p.dataset.left), wide: p.clientWidth + parseFloat(p.dataset.left), p, tabs: [...p.querySelectorAll('.ts')],
    stops: p.dataset.tabs ? p.dataset.tabs.split(';').map(s => { const [x, a, l] = s.split(','); return { x: +x, a, l }; }) : [],
  }));
  const most = Math.max(0, ...ps.map(p => p.tabs.length));
  for (let i = 0; i < most; i++) {
    const todo = [];
    for (const { p, x0, wide, tabs, stops } of ps) {
      const t = tabs[i];
      if (!t) continue;
      const x = t.getBoundingClientRect().left - x0;
      const stop = stops.find(s => s.x > x + 1) ?? { x: (Math.floor(x / 48 + .02) + 1) * 48, a: 'left' };
      // 여백 밖의 탭 위치는 줄을 넘기므로 오른쪽 끝으로 당긴다.
      let w = Math.min(stop.x, wide) - x;
      if (stop.a === 'right' || stop.a === 'center') {
        const r = document.createRange();
        r.setStartAfter(t);
        tabs[i + 1] ? r.setEndBefore(tabs[i + 1]) : r.setEndAfter(p.lastChild);
        w -= r.getBoundingClientRect().width / (stop.a === 'center' ? 2 : 1);
      }
      todo.push([t, w, stop.l]);
    }
    for (const [t, w, l] of todo) {
      t.style.width = Math.max(4, w - .5) + 'px';
      if (l) t.classList.add(l === 'dot' || l === 'middleDot' ? 'dot' : 'line');
    }
  }
}

/**
 * 한글이 나눈 쪽보다 조금 넘치는 곳은 그만큼 줄여 제 쪽에 넣는다. 글꼴이 없어 줄이 늘면 몇 줄만 든 쪽이 끼어들기 때문이다.
 * pages: 한글의 쪽 수, slot: 자리 → 몇 번째 쪽, part: 세로 자리 → 쪽의 얼마까지 왔는지
 */
function fit(body, pages, slot, part) {
  let segs = [{ at: 0, els: [], z: 1 }];
  for (const e of body.children) {
    if (e.dataset.at) segs.push({ at: +e.dataset.at, els: [], z: 1 });
    else segs.at(-1).els.push(e);
  }
  segs.forEach((s, i) => { s.want = (segs[i + 1]?.at ?? pages) - s.at; });
  segs = segs.filter(s => s.want > 0 && s.els.length && !s.els.some(e => e.matches('.cols, .notes')));
  for (let n = 0; n < 6; n++) {
    segs = segs.filter(s => {
      if (n && s.z === 1) return false;
      const a = s.els[0].getClientRects()[0], b = s.els.at(-1), z = [...b.getClientRects()].at(-1);
      if (!a || !z) return false;
      const last = { top: Math.max(z.top, z.bottom - 2), left: z.left }, over = slot(last) - slot({ top: a.top + 3, left: a.left });
      s.used = over + part(last.top);
      return over >= s.want;
    });
    if (!segs.length) return;
    for (const s of segs) {
      // 통째로 밀린 표나 그림이 있으면 넘친 양을 알 수 없어 조금씩 줄여 본다.
      s.z *= Math.max(.97, s.want / s.used * .995);
      if (n === 5 || s.z < .86 || s.used > s.want + 1) s.z = 1;
      for (const e of s.els) e.style.zoom = s.z === 1 ? '' : s.z;
    }
  }
}

/** 마지막 내용이 놓인 자리. 단이 넘쳐도 종이가 모자라지 않게 한다. */
const lastRect = body => [...body.lastElementChild?.getClientRects() ?? []].at(-1);

/** 글 앞·뒤에 떠 있는 그림을 종이 좌표로 옮긴다. */
function floats(box, sheets, body, slot, top, step, s, mt) {
  const front = new Map();
  for (const a of box.querySelectorAll('.flow .anc')) {
    const p = a.parentElement.closest('.p,td') ?? body;
    const pr = p.getClientRects()[0] ?? p.getBoundingClientRect();
    const i = slot(pr), row = Math.max(0, Math.floor((pr.top - top) / step));
    const { x, y, fx, fy, ax, ay } = a.dataset, w = parseFloat(a.style.width), h = parseFloat(a.style.height);
    const area = (from, page, a0, a1, own) => from === 'page' ? [0, page] : from === own ? null : [a0, page - a1];
    const [l, r] = area(fx, s.w, s.ml, s.mr) ?? [];
    const place = (al, lo, hi, size, off) => ({ left: lo, top: lo, center: (lo + hi - size) / 2, right: hi - size, bottom: hi - size })[al] ?? lo + +off;
    const vert = area(fy, s.h, mt, s.mb, 'paragraph') ?? (fy === 'line' ? null : null);
    const py = pr.top - top - row * step + mt;
    a.style.left = place(ax, l, r, w, x) + 'px';
    a.style.top = (vert && fy !== 'line' ? place(ay, ...vert, h, y) : py + +y) + 'px';
    if (a.style.zIndex > 0) {
      if (!front.has(i)) {
        const f = document.createElement('div');
        f.className = 'pg front';
        f.style.cssText = sheets[i].style.cssText;
        box.append(f);
        front.set(i, f);
      }
      front.get(i).append(a);
    } else {
      a.style.zIndex = 0;
      sheets[i].append(a);
    }
  }
}
