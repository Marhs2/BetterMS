// 쪽이 있는 문서(Word, 한글, PowerPoint, 이미지)가 함께 쓰는 틀: 확대, 쪽 표시, 옆 목록, 자리 기억.
import { $, esc, icon, glide, calm, clamp, menu, zoomStop, prefs, setPref } from '/base.js';

const PAD = 28;

/**
 * body(root)는 내용을 채우고 배치를 돌려준다: { w, h?, tops, side }
 *   tops: 쪽마다의 위치(px, 확대 전), side: [{ cls, html, label, style, y, i }] 옆 목록
 * side: 'outline' | 'thumbs', fit: 'width' | 'page'(처음 확대 방식), unit: 쪽을 부르는 말, tools: 단추 줄 끝에 더할 HTML, range: 확대할 수 있는 범위
 */
export async function frame(el, { side, fit = 'width', unit = '쪽', tools = '', range = [.1, 4], body }) {
  el.innerHTML = `<div class="reader"><nav class="side" aria-label="${side === 'thumbs' ? '슬라이드' : '목차'}"><div><span class="glide"></span></div><i class="rz" role="separator" aria-orientation="vertical" aria-label="목록 폭" tabindex="0"></i></nav><div class="scroll" tabindex="0"><div class="zoomer"><div class="scaled"></div></div></div></div>
    <div class="dock"><button class="ib list" aria-label="목록" title="옆 목록 (Ctrl+B)" aria-pressed="false">${icon('list')}</button><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="확대 방식" aria-haspopup="menu"></button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button><button class="n" title="${unit}으로 이동 (Ctrl+G)"></button>${tools}</div>`;
  const sc = $('.scroll', el), zm = $('.zoomer', el), root = $('.scaled', el), nav = $('.side', el), box = nav.firstElementChild, n = $('.dock .n', el), list = $('.list', el);
  await document.fonts.ready;
  let c = await body(root), h = root.scrollHeight;
  // mode: 'width' | 'page' | null(직접 고른 배율). 직접 고른 배율은 창 크기가 바뀌어도 그대로 둔다.
  let z = 1, mode = fit, first = true, items = [], now = -1, goal = null;

  const fitted = (m = mode) => {
    const w = (sc.clientWidth - 80) / c.w;
    return m === 'page' ? Math.min(w, (sc.clientHeight - 110) / (c.h ?? c.w)) : first ? Math.min(1.15, w) : w;
  };
  /** x, y: 그대로 있어야 할 자리 (스크롤 상자 안의 좌표) */
  const setZoom = (to, { x = sc.clientWidth / 2, y = sc.clientHeight / 2, smooth = true } = {}) => {
    to = clamp(to, ...range);
    const px = (sc.scrollLeft + x - zm.offsetLeft) / z, py = (sc.scrollTop + y - PAD) / z, k = to / z;
    z = to;
    zm.style.width = c.w * z + 'px';
    zm.style.height = h * z + 'px';
    root.style.transform = `scale(${z})`;
    sc.scrollLeft = px * z - x + zm.offsetLeft;
    sc.scrollTop = Math.max(0, py * z - y + PAD);
    $('.z', el).textContent = Math.round(z * 100) + '%';
    // 아주 긴 문서는 확대 움직임을 그리는 데만 수백 ms가 들어 바로 바꾼다.
    if (smooth && k !== 1 && !calm.matches && h * z < 60000) {
      zm.style.transformOrigin = `${px * z}px ${py * z}px`;
      zm.animate([{ transform: `scale(${1 / k})` }, { transform: 'none' }], { duration: 220, easing: 'cubic-bezier(.2,.8,.2,1)' });
    }
    track();
  };
  const refit = o => { if (mode) setZoom(fitted(), o); };
  const setMode = m => { mode = m; first = false; refit(); };

  /** 가장 넓게 보이는 쪽 */
  const seen = () => {
    if (sc.scrollTop <= 2) return 0;
    const y0 = (sc.scrollTop - PAD) / z, y1 = y0 + sc.clientHeight / z;
    let best = 0, most = -1;
    for (let i = Math.max(0, c.tops.findLastIndex(t => t <= y0)); i < c.tops.length && c.tops[i] < y1; i++) {
      const v = Math.min(y1, c.tops[i + 1] ?? h) - Math.max(y0, c.tops[i]);
      if (v > most + 1) [best, most] = [i, v];
    }
    return best;
  };
  const track = () => {
    const i = goal ?? seen();
    if (i !== now) { now = i; n.textContent = c.tops.length > 1 || side ? `${i + 1} / ${c.tops.length}` : ''; view.onpage?.(i); }
    if (!items.length) return;
    const y = (sc.scrollTop + sc.clientHeight * .3 - PAD) / z;
    const b = items[side === 'thumbs' ? i : Math.max(0, items.findLastIndex(t => t.y <= y))]?.b;
    if (!b || b.ariaCurrent) return;
    items.forEach(t => t.b.removeAttribute('aria-current'));
    b.ariaCurrent = 'true';
    glide($('.glide', nav), b);
    if (nav.classList.contains('on') && (b.offsetTop < box.scrollTop || b.offsetTop + b.offsetHeight > box.scrollTop + box.clientHeight - 80)) box.scrollTo({ top: b.offsetTop - box.clientHeight / 3, behavior: calm.matches ? 'auto' : 'smooth' });
  };
  const scrollTo = (y, smooth = true) => sc.scrollTo({ top: y * z, behavior: smooth && !calm.matches ? 'smooth' : 'auto' });
  /** 쪽으로 간다. 움직이는 동안 또 눌러도 건너뛰지 않도록 목표를 기억한다. */
  const goPage = (i, smooth) => { goal = clamp(i, 0, c.tops.length - 1); scrollTo(c.tops[goal], smooth); track(); };
  for (const t of ['wheel', 'pointerdown', 'touchmove']) sc.addEventListener(t, () => { goal = null; }, { passive: true });
  sc.addEventListener('keydown', e => { if (!e.defaultPrevented) goal = null; });
  sc.addEventListener('scroll', track, { passive: true });

  function fillSide() {
    items.forEach(t => t.b.remove());
    items = (c.side ?? []).map(s => {
      const b = document.createElement('button');
      b.className = s.cls;
      b.innerHTML = s.html;
      if (s.style) b.style = s.style;
      if (s.label) b.ariaLabel = s.label;
      b.onclick = () => { if (s.i != null) goPage(s.i); else { goal = null; scrollTo(s.y); } };
      box.append(b);
      return { b, y: s.y };
    });
    list.disabled = !items.length;
    list.title = items.length ? '옆 목록 (Ctrl+B)' : '제목 스타일이 없어 목차를 만들 수 없습니다';
  }
  const setSide = on => { nav.classList.toggle('on', on); nav.inert = !on; list.ariaPressed = on; };
  list.onclick = () => setSide(!nav.classList.contains('on'));
  nav.addEventListener('transitionend', e => { if (e.target === nav) refit(); });
  nav.style.setProperty('--w', (prefs.side ?? 212) + 'px');
  const rz = $('.rz', nav), widen = w => { w = clamp(w, 150, Math.min(520, el.clientWidth / 2)); nav.style.setProperty('--w', w + 'px'); setPref('side', w); };
  rz.onpointerdown = e => {
    rz.setPointerCapture(e.pointerId);
    nav.classList.add('sizing');
    rz.onpointermove = e => widen(e.clientX - nav.getBoundingClientRect().left);
    rz.onpointerup = rz.onpointercancel = () => { rz.onpointermove = null; nav.classList.remove('sizing'); refit({ smooth: false }); };
  };
  rz.onkeydown = e => { const by = { ArrowLeft: -20, ArrowRight: 20 }[e.key]; if (by) widen(nav.offsetWidth + by); };

  const view = {
    sc, root, el,
    zoom: d => { mode = null; setZoom(d ? zoomStop(z, d) : 1); },
    zoomBy: (k, x, y) => { const r = sc.getBoundingClientRect(); mode = null; setZoom(z * k, { x: x - r.left, y: y - r.top, smooth: false }); },
    resize: () => { if (sc.clientWidth) refit({ smooth: false }); },
    focus: () => sc.focus({ preventScroll: true }),
    state: () => ({ z: mode ? undefined : z, mode, first, y: sc.scrollTop / z, x: sc.scrollLeft / z, side: nav.classList.contains('on') }),
    restore: s => {
      if (s.side != null && items.length) { nav.style.transition = 'none'; setSide(s.side); nav.offsetWidth; nav.style.transition = ''; }
      [mode, first] = [s.mode ?? null, s.first ?? false];
      setZoom(mode ? fitted() : s.z ?? 1, { smooth: false });
      sc.scrollTo(s.x * z, s.y * z);
      track();
    },
    /** 첫 화면을 벗어나 있는가 */
    away: () => sc.scrollTop > sc.clientHeight,
    top: () => goPage(0),
    /** 지금 쪽, 쪽 수, 배율 */
    page: () => now, count: () => c.tops.length, scale: () => z,
    pageAt: y => Math.max(0, c.tops.findLastIndex(t => t <= y)),
    goPage, scrollTo,
    side: side && (() => { if (!list.disabled) list.click(); }),
    goto: () => {
      // 쪽 번호 자리에서 바로 고친다.
      if (c.tops.length < 2) return;
      const i = Object.assign(document.createElement('input'), { className: 'n', inputMode: 'numeric', value: now + 1, ariaLabel: `이동할 ${unit} 번호` });
      let done = false;
      const end = ok => { if (done) return; done = true; const to = parseInt(i.value); i.replaceWith(n); if (ok && to) goPage(to - 1); view.focus(); };
      n.replaceWith(i);
      i.select();
      i.onkeydown = e => { if (e.key === 'Enter') end(true); else if (e.key === 'Escape') end(false); else return; e.preventDefault(); e.stopPropagation(); };
      i.onblur = () => end(false);
    },
    /** 배치를 다시 만든 뒤 (두 쪽 보기, 변경 내용 표시 등) 부른다. */
    update: next => { const keep = now; c = next; h = root.scrollHeight; fillSide(); now = -1; mode ? setZoom(fitted(), { smooth: false }) : setZoom(z, { smooth: false }); goPage(keep, false); },
  };
  $('.in', el).onclick = () => view.zoom(1);
  $('.out', el).onclick = () => view.zoom(-1);
  n.onclick = view.goto;
  $('.z', el).onclick = e => menu([
    { name: '폭에 맞춤', on: mode === 'width', run: () => setMode('width') },
    { name: `${unit} 전체 보기`, on: mode === 'page', run: () => setMode('page') },
    null,
    ...[.5, .75, 1, 1.25, 1.5, 2].map(s => ({ name: s * 100 + '%', on: !mode && Math.abs(z - s) < .005, run: () => { mode = null; setZoom(s); } })),
  ], e);

  fillSide();
  setSide(side === 'thumbs' && el.clientWidth > 900);
  if (nav.classList.contains('on')) { nav.style.transition = 'none'; nav.offsetWidth; requestAnimationFrame(() => { nav.style.transition = ''; }); }
  if (!side) list.hidden = true;
  setZoom(fitted(), { smooth: false });
  sc.scrollTop = 0;
  track();
  return view;
}
