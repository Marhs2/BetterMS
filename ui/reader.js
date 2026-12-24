// 쪽(Word)과 슬라이드(PowerPoint), 이미지를 보여주는 스크롤 화면.
import { $, esc, icon, glide, morph, calm, win } from '/app.js';

const GAP = 24;

/** 확대·쪽 표시·옆 목록을 공유하는 틀. `body(root)`가 내용을 채우고 {w, items}를 돌려준다. */
async function reader(el, { side, present, fit, body }) {
  el.innerHTML = `<div class="reader"><nav class="side" aria-label="목차"><div><span class="glide"></span></div></nav><div class="scroll" tabindex="0"><div class="zoomer"><div class="scaled"></div></div></div></div>
    <div class="dock"><button class="ib list" aria-label="목차" title="목차" aria-pressed="false">${icon('list')}</button><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="원래 크기 (Ctrl+0)"></button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button><button class="ib fit" aria-label="폭에 맞춤" title="폭에 맞춤">${icon('fit')}</button><span class="n" role="status"></span>${present ? `<button class="go" title="발표 시작 (F5)">${icon('play')}발표</button>` : ''}</div>`;
  const sc = $('.scroll', el), zm = $('.zoomer', el), root = $('.scaled', el), nav = $('.side', el), n = $('.dock .n', el);
  await document.fonts.ready;
  const c = await body(root);
  let z = 1, items = [], now = -1;
  const h = root.scrollHeight;

  const setZoom = (to, smooth = true) => {
    to = Math.min(4, Math.max(.2, to));
    const mid = sc.clientHeight / 2, y = Math.max(0, sc.scrollTop + mid - 28), k = to / z;
    z = to;
    zm.style.width = c.w * z + 'px';
    zm.style.height = h * z + 'px';
    root.style.transform = `scale(${z})`;
    sc.scrollTop = y * k - mid + 28;
    sc.scrollLeft = (sc.scrollWidth - sc.clientWidth) / 2;
    $('.z', el).textContent = Math.round(z * 100) + '%';
    if (smooth && k !== 1 && !calm.matches) {
      zm.style.transformOrigin = `50% ${y * k}px`;
      zm.animate([{ transform: `scale(${1 / k})` }, { transform: 'none' }], { duration: 260, easing: 'cubic-bezier(.2,.8,.2,1)' });
    }
  };
  const fitted = max => {
    const w = (sc.clientWidth - 80) / c.w;
    return fit === 'both' ? Math.min(w, (sc.clientHeight - 110) / c.h) : Math.min(max, w);
  };

  const track = () => {
    const y = (sc.scrollTop + sc.clientHeight * .4 - 28) / z;
    let i = c.tops.findLastIndex(t => t <= y);
    i = Math.max(0, i);
    if (i !== now) { now = i; n.textContent = `${i + 1} / ${c.tops.length}`; }
    if (!items.length) return;
    const at = side === 'thumbs' ? i : Math.max(0, items.findLastIndex(t => t.y <= y));
    const b = items[at].b;
    if (b.ariaCurrent) return;
    items.forEach(t => t.b.removeAttribute('aria-current'));
    b.ariaCurrent = 'true';
    glide($('.glide', nav), b);
    const box = nav.firstElementChild;
    if (nav.classList.contains('on') && (b.offsetTop < box.scrollTop || b.offsetTop + b.offsetHeight > box.scrollTop + box.clientHeight - 80)) box.scrollTo({ top: b.offsetTop - box.clientHeight / 3, behavior: calm.matches ? 'auto' : 'smooth' });
  };
  const go = y => sc.scrollTo({ top: y * z, behavior: calm.matches ? 'auto' : 'smooth' });

  items = c.side.map(s => {
    const b = document.createElement('button');
    b.className = s.cls;
    b.innerHTML = s.html;
    if (s.style) b.style = s.style;
    if (s.label) b.ariaLabel = s.label;
    b.onclick = () => go(s.y);
    nav.firstElementChild.append(b);
    return { b, y: s.y };
  });
  const list = $('.list', el);
  const setSide = on => { nav.classList.toggle('on', on); nav.inert = !on; list.ariaPressed = on; };
  list.disabled = !items.length;
  if (!items.length) list.title = '제목 스타일이 없어 목차를 만들 수 없습니다';
  setSide(side === 'thumbs' && el.clientWidth > 900);
  nav.addEventListener('transitionend', e => { if (e.target === nav && fit === 'both') setZoom(fitted(1.15)); });
  list.onclick = () => setSide(!nav.classList.contains('on'));
  $('.in', el).onclick = () => setZoom(z * 1.15);
  $('.out', el).onclick = () => setZoom(z / 1.15);
  $('.z', el).onclick = () => setZoom(1);
  $('.fit', el).onclick = () => setZoom(fitted(4));
  sc.onscroll = track;

  if (side === 'thumbs' && nav.classList.contains('on')) nav.style.transition = 'none', nav.offsetWidth, requestAnimationFrame(() => nav.style.transition = '');
  setZoom(fitted(1.15), false);
  sc.scrollTop = 0;
  track();
  let last = sc.clientWidth;
  return {
    zoom: d => setZoom(d ? z * (d > 0 ? 1.15 : 1 / 1.15) : 1),
    resize: () => { if (sc.clientWidth && Math.abs(sc.clientWidth - last) > 4) { last = sc.clientWidth; setZoom(fitted(1.15), false); track(); } },
    focus: () => sc.focus({ preventScroll: true }),
    page: () => now,
    go, sc,
  };
}

// ───────── Word ─────────
export function pagesView(el, v) {
  return reader(el, { side: 'outline', body: root => layoutPages(root, v) });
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
        d.querySelectorAll('.pn').forEach(e => e.textContent = no);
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

// ───────── PowerPoint ─────────
export async function deckView(el, v, d) {
  const slide = s => `<div class="slide" style="width:${v.w}px;height:${v.h}px">${s.html}</div>`;
  const k = 150 / v.w;
  const seen = new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.remove('lo'); seen.unobserve(e.target); } }));
  const view = await reader(el, {
    side: 'thumbs', present: true, fit: 'both',
    body: root => {
      root.classList.add('deck');
      root.innerHTML = v.slides.map(slide).join('');
      [...root.children].forEach((e, i) => {
        e.style.containIntrinsicSize = `${v.w}px ${v.h}px`;
        e.classList.toggle('hid', v.slides[i].hidden);
        e.role = 'group';
        e.ariaLabel = `슬라이드 ${i + 1}`;
        if (i) e.classList.add('lo'), seen.observe(e);
      });
      return {
        w: v.w, h: v.h, tops: v.slides.map((_, i) => i * (v.h + 28)),
        side: v.slides.map((s, i) => ({
          cls: 't', y: i * (v.h + 28), label: `슬라이드 ${i + 1} ${s.title}`,
          html: `<b>${i + 1}</b><span style="height:${v.h * k}px">${slide(s).replace('style="', `style="scale:${k};`)}</span>`,
        })),
      };
    },
  });

  const box = $('#show'), screen = $('.screen', box);
  let at = 0, off;
  const order = v.slides.map((s, i) => i).filter(i => !v.slides[i].hidden);
  const draw = () => {
    const z = Math.min(innerWidth / v.w, innerHeight / v.h);
    screen.style.cssText = `width:${v.w * z}px;height:${v.h * z}px;left:${(innerWidth - v.w * z) / 2}px;top:${(innerHeight - v.h * z) / 2}px`;
    screen.innerHTML = slide(v.slides[order[at]]).replace('style="', `style="transform:scale(${z});`);
    $('.prog i', box).style.transform = `scaleX(${(at + 1) / order.length})`;
    $('output', box).textContent = `${at + 1} / ${order.length}`;
  };
  const step = by => {
    const to = at + by;
    if (to < 0) return;
    if (to >= order.length) return end();
    at = to;
    morph(draw, [by > 0 ? 'next' : 'prev']);
  };
  const end = async () => {
    off.abort();
    win('full', { on: false });
    if (document.fullscreenElement) await document.exitFullscreen().catch(() => {});
    view.go(order[at] * (v.h + 28));
    morph(() => { box.hidden = true; screen.innerHTML = ''; view.focus(); });
  };
  view.present = async () => {
    if (!box.hidden || !order.length) return;
    at = Math.max(0, order.findIndex(i => i >= view.page()));
    off = new AbortController();
    const o = { signal: off.signal };
    let idle, wheel = 0;
    const wake = () => { box.classList.add('move'); clearTimeout(idle); idle = setTimeout(() => box.classList.remove('move'), 1600); };
    if (!await win('full', { on: true })) await document.documentElement.requestFullscreen?.().catch(() => {});
    const from = $('.deck', el).children[order[at]];
    from.style.viewTransitionName = 'slide';
    morph(() => { from.style.viewTransitionName = ''; box.hidden = false; draw(); box.focus(); });
    addEventListener('resize', draw, o);
    box.addEventListener('pointermove', wake, o);
    box.addEventListener('click', () => step(1), o);
    box.addEventListener('contextmenu', e => { e.preventDefault(); step(-1); }, o);
    box.addEventListener('wheel', e => { if (Date.now() - wheel > 350) { wheel = Date.now(); step(Math.sign(e.deltaY)); } }, o);
    addEventListener('keydown', e => {
      const by = { ArrowRight: 1, ArrowDown: 1, PageDown: 1, ' ': 1, Enter: 1, ArrowLeft: -1, ArrowUp: -1, PageUp: -1, Backspace: -1 }[e.key];
      if (by) step(by);
      else if (e.key === 'Escape' || e.key === 'F5') end();
      else return;
      e.preventDefault();
    }, o);
    document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && !box.hidden) end(); }, o);
  };
  $('.go', el).onclick = view.present;
  view.sc.addEventListener('keydown', e => {
    const by = { PageDown: 1, PageUp: -1, ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (by) { e.preventDefault(); view.go(Math.max(0, Math.min(v.slides.length - 1, view.page() + by)) * (v.h + 28)); }
  });
  return view;
}

// ───────── 이미지 ─────────
export async function imageView(el, v) {
  const img = new Image();
  img.className = 'pic';
  img.alt = v.name;
  img.src = `/m/${v.id}/file`;
  await img.decode().catch(() => { throw Error('이미지가 손상되어 표시할 수 없습니다.'); });
  const w = img.naturalWidth || 800, h = img.naturalHeight || 600;
  const view = await reader(el, {
    fit: 'both',
    body: root => {
      root.style.cssText += `;width:${w}px;height:${h}px`;
      root.append(img);
      return { w, h, tops: [0], side: [] };
    },
  });
  $('.list', el).hidden = true;
  $('.dock .n', el).textContent = `${w} × ${h}`;
  return view;
}
