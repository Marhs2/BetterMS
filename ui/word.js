// 쪽이 있는 글 문서(Word, 한글). 종이에 나눠 싣는 일은 브라우저의 다단 배치에 맡긴다.
import { esc } from '/base.js';
import { frame } from '/frame.js';
import { domFind } from '/find.js';

const GAP = 24;

export async function pagesView(el, v) {
  await document.fonts.load('1em hwp');
  const view = await frame(el, { side: 'outline', body: root => layoutPages(root, v) });
  const at = e => (e.getBoundingClientRect().top - view.root.getBoundingClientRect().top) / view.scale();
  view.find = domFind(view, () => view.root.querySelectorAll('.flow, .pg > .anc'), node => `${view.pageAt(at(node)) + 1}쪽`);
  // 문서 안 책갈피와 각주
  view.root.addEventListener('click', e => {
    const h = e.target.closest?.('a[href^="#"]')?.getAttribute('href');
    if (!h) return;
    e.preventDefault();
    const to = document.getElementById(h.slice(1));
    if (to) view.scrollTo(Math.max(0, at(to) - 80));
  });
  return view;
}

function layoutPages(root, v) {
  const pages = [];
  let no = 0;
  for (const s of v.sections) {
    const box = document.createElement('div');
    box.className = 'pages';
    box.style.width = s.w + 'px';
    root.append(box);
    // 머리글이 여백보다 크면 본문이 그만큼 밀린다.
    const tall = kind => Math.max(0, ...Object.entries(s.hf).filter(([k]) => k.startsWith(kind)).map(([, html]) => {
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
    const cw = s.w - s.ml - s.mr, ch = Math.floor(s.h - mt - mb), step = s.h + GAP;
    const flow = document.createElement('div');
    flow.className = 'flow';
    flow.style.cssText = `margin:0 ${s.mr}px 0 ${s.ml}px;padding-top:${mt}px;width:${cw}px`;
    // 한 단이 한 쪽이다. 단 사이 간격이 아래 여백 + 종이 사이 + 위 여백이 된다.
    const body = document.createElement('div');
    body.style.cssText = `column-width:${cw}px;column-height:${ch}px;row-gap:${step - ch}px;column-wrap:wrap;column-gap:0;column-fill:auto`;
    body.innerHTML = s.html;
    flow.append(body);
    box.append(flow);
    breaks(body);
    tabStops(body);

    const top = body.getBoundingClientRect().top;
    const count = Math.max(1, Math.ceil((body.offsetHeight - 1) / step), ...lastPage(body, top, step));
    box.style.height = count * step - GAP + 'px';
    const sheets = [];
    for (let i = 0; i < count; i++) {
      if (s.start != null && i === 0) no = s.start - 1;
      no++;
      const pg = document.createElement('div');
      pg.className = 'pg';
      pg.style.cssText = `top:${i * step}px;height:${s.h}px`;
      for (const kind of ['header', 'footer']) {
        const html = (i === 0 && s.titlePg) ? s.hf[kind + '-first'] : (no % 2 === 0 && s.hf[kind + '-even']) || s.hf[kind + '-default'];
        if (!html) continue;
        const d = document.createElement('div');
        d.className = kind === 'header' ? 'hd' : 'ft';
        d.style.cssText = `left:${s.ml}px;right:${s.mr}px;${kind === 'header' ? 'top:' + s.hd : 'bottom:' + s.ft}px`;
        d.innerHTML = html;
        d.querySelectorAll('.pn').forEach(e => e.textContent = e.dataset.list?.split(' ')[no - 1] ?? no);
        pg.append(d);
      }
      box.append(pg);
      sheets.push(pg);
      pages.push(pg);
    }
    root.querySelectorAll('.pg .hd [data-tabs], .pg .ft [data-tabs]').length && sheets.forEach(tabStops);
    floats(box, sheets, body, top, step, s, mt);
  }
  root.querySelectorAll('.np').forEach(e => e.textContent = pages.length);
  root.querySelectorAll('.flow .pn').forEach(e => e.textContent = '');
  const y0 = root.getBoundingClientRect().top;
  const yOf = e => e.getBoundingClientRect().top - y0;
  return {
    w: Math.max(...v.sections.map(s => s.w)),
    tops: pages.map(yOf),
    side: [...root.querySelectorAll('.flow [data-h]')].filter(h => h.textContent.trim()).map(h => ({ cls: 'h', html: esc(h.textContent.trim()), style: `--l:${h.dataset.h}`, y: yOf(h) - 20 })),
  };
}

/** 강제 쪽 나누기 뒤의 내용을 새 단에서 시작하게 한다. */
function breaks(body) {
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
      block.after(next);
    } else if (!next) {
      next = document.createElement('div');
      next.className = 'p';
      body.append(next);
    }
    if (!block.textContent && !block.querySelector('.im,img')) block.style.lineHeight = 0, block.style.margin = 0;
    next.classList.add('break');
    next.style.breakBefore = 'column';
  }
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

/** 마지막 내용이 놓인 쪽 번호. 단이 넘쳐도 종이가 모자라지 않게 한다. */
function lastPage(body, top, step) {
  const e = body.lastElementChild;
  if (!e) return [];
  const r = [...e.getClientRects()].at(-1);
  return r ? [Math.floor((r.bottom - 2 - top) / step) + 1] : [];
}

/** 글 앞·뒤에 떠 있는 그림을 종이 좌표로 옮긴다. */
function floats(box, sheets, body, top, step, s, mt) {
  const front = new Map();
  for (const a of box.querySelectorAll('.flow .anc')) {
    const p = a.parentElement.closest('.p,td') ?? body;
    const pr = p.getClientRects()[0] ?? p.getBoundingClientRect();
    const i = Math.min(sheets.length - 1, Math.max(0, Math.floor((pr.top - top) / step)));
    const { x, y, fx, fy, ax, ay } = a.dataset, w = parseFloat(a.style.width), h = parseFloat(a.style.height);
    const area = (from, page, a0, a1, own) => from === 'page' ? [0, page] : from === own ? null : [a0, page - a1];
    const [l, r] = area(fx, s.w, s.ml, s.mr) ?? [];
    const place = (al, lo, hi, size, off) => ({ left: lo, top: lo, center: (lo + hi - size) / 2, right: hi - size, bottom: hi - size })[al] ?? lo + +off;
    const vert = area(fy, s.h, mt, s.mb, 'paragraph') ?? (fy === 'line' ? null : null);
    const py = pr.top - top - i * step + mt;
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
