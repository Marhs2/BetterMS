// 쪽이 있는 문서(Word, 한글, PowerPoint, 이미지)가 함께 쓰는 틀: 확대, 쪽 표시, 옆 목록, 자리 기억, 돌아가기.
import { $, esc, icon, glide, calm, clamp, menu, zoomStop, prefs, setPref, typing, toast } from '/base.js';

const PAD = 28;

/**
 * body(root)는 내용을 채우고 배치를 돌려준다: { w, h?, tops, side }
 *   tops: 쪽마다의 위치(px, 확대 전). 나란히 놓인 쪽은 같은 값
 *   side: [{ cls, html, label, style, y, i }] 옆 목록
 *   keep(y) → 표, spot(표) → y   배치를 바꿔도 같은 글로 돌아오는 자리 표시 (없으면 쪽과 쪽 안의 위치)
 *   flow(z)   배율이 바뀔 때마다 폭을 다시 정해 줄을 새로 나눈다 (읽기 화면). w와 tops, side의 y를 고친다
 * side: 'outline' | 'thumbs' | 없음(그림. 끌어서 옮긴다), fit: 'width' | 'page'(처음 확대 방식), unit: 쪽을 부르는 말, tools: 단추 줄 끝에 더할 HTML, range: 확대할 수 있는 범위
 */
export async function frame(el, { side, fit = 'width', unit = '쪽', tools = '', range = [.1, 4], body }) {
  el.innerHTML = `<div class="reader"><nav class="side" aria-label="${side === 'thumbs' ? '슬라이드' : '목차'}"><div><span class="glide"></span></div><i class="rz" role="separator" aria-orientation="vertical" aria-label="목록 폭" tabindex="0"></i></nav><div class="desk"><div class="scroll" tabindex="0" role="region" aria-label="${esc(el.ariaLabel)}"><div class="zoomer"><div class="scaled"></div></div></div>
    <div class="dock"><button class="ib list" aria-label="목록" title="옆 목록 (Ctrl+B)" aria-pressed="false">${icon('list')}</button><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="확대 방식" aria-haspopup="menu"></button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button><button class="n" title="${unit}으로 이동 (Ctrl+G)"></button><button class="bk" title="보던 자리로 돌아가기 (Alt+←)" hidden>${icon('up')}돌아가기</button>${tools}</div></div></div>`;
  const sc = $('.scroll', el), zm = $('.zoomer', el), root = $('.scaled', el), nav = $('.side', el), box = nav.firstElementChild, dock = $('.dock', el), n = $('.dock .n', el), list = $('.list', el), bk = $('.bk', el);
  await document.fonts.ready;
  let c = await body(root), h = root.scrollHeight;
  // mode: 'width' | 'page' | null(직접 고른 배율). 직접 고른 배율은 창 크기가 바뀌어도 그대로 둔다.
  // goal: 가고 있는 쪽, aim: 부드럽게 옮겨 가는 중인 위치
  let z = 1, mode = fit, first = true, items = [], now = -1, goal = null, aim = null;

  const fitted = (m = mode) => {
    if (c.flow) return 1.25;
    const w = (sc.clientWidth - 80) / c.w;
    return m === 'page' ? Math.min(w, (sc.clientHeight - 110) / (c.h ?? c.w)) : first ? Math.min(1.15, w) : w;
  };
  const size = () => {
    zm.style.width = c.w * z + 'px';
    zm.style.height = h * z + 'px';
    root.style.width = c.w + 'px';
    root.style.transform = `scale(${z})`;
    $('.z', el).textContent = Math.round(z * 100) + '%';
    $('.in', el).disabled = z >= range[1];
    $('.out', el).disabled = z <= range[0];
    sc.classList.toggle('free', !side && over());
    high = sc.clientHeight;
  };
  /** x, y: 그대로 있어야 할 자리 (스크롤 상자 안의 좌표), go: 그 대신 자리를 직접 정하는 함수 */
  const setZoom = (to, { x = sc.clientWidth / 2, y = sc.clientHeight / 2, go, smooth = true } = {}) => {
    to = clamp(to, ...range);
    if (c.flow) {
      const at = mark();
      z = to;
      reflow();
      place(at);
      return track();
    }
    const px = (sc.scrollLeft + x - zm.offsetLeft) / z, py = (sc.scrollTop + y - PAD) / z, k = to / z, from = sc.scrollTop;
    z = to;
    size();
    sc.scrollLeft = px * z - x + zm.offsetLeft;
    // 옮겨 가는 중에 크기가 바뀌면 움직임이 끊기므로 가려던 곳에 바로 놓는다.
    if (go && aim == null) go(); else sc.scrollTop = aim != null ? aim * z : Math.max(0, py * z - y + PAD);
    // 아주 긴 문서는 확대 움직임을 그리는 데만 수백 ms가 들어 바로 바꾼다.
    if (smooth && k !== 1 && !calm.matches && h * z < 60000) {
      zm.style.transformOrigin = `${px * z}px ${(sc.scrollTop - from) * k / (k - 1)}px`;
      zm.animate([{ transform: `scale(${1 / k})` }, { transform: 'none' }], { duration: 220, easing: 'cubic-bezier(.2,.8,.2,1)' });
    }
    track();
  };
  const reflow = () => { root.style.transform = ''; c.flow(z); h = root.scrollHeight; size(); };
  // 저절로 맞출 때는 보던 첫 줄을 지킨다. 가운데를 지키면 줄었다 커지는 사이에 맨 위에 있던 문서도 밀려 내려간다.
  const refit = o => {
    if (!mode && !c.flow) { seenY = sc.scrollTop; high = sc.clientHeight; return; }
    // 창이 커지면 브라우저가 끝에 있던 문서를 먼저 끌어 올린다. 그 전에 보던 자리를, 옮겨 가는 중이면 갈 자리를 기억한다.
    const top = aim != null ? Math.min(aim * z, sc.scrollHeight - sc.clientHeight) : Math.max(seenY, sc.scrollTop), m = mark(top);
    // 슬라이드는 글보다 장이 먼저다. 커지면서 앞 장이 더 넓게 보이면 보던 장으로 간다. 줄여 놓은 동안 움직이지 않았으면 줄이기 전의 장이다.
    const i = goal ?? (put?.y === top ? put.i : null) ?? now;
    setZoom(mode ? fitted() : z, { ...o, go: () => { place(m); if (!c.keep && seen() !== i) goPage(i, false); } });
    put = { m, i, y: seenY = sc.scrollTop };
  };
  const setMode = m => { mode = m; first = false; refit(); };

  // ───────── 자리 ─────────
  const pageAt = y => Math.max(0, c.tops.findLastIndex(t => t <= y));
  // put: place로 옮긴 뒤 움직이지 않았으면 그 표를 다시 쓴다. 자리를 다 나타내지 못하는 배치를 거쳐도 어긋나지 않는다.
  // seenY, high: 마지막으로 본 자리와 그때 창의 높이
  let put = null, seenY = 0, high = 0;
  /** 지금 자리. 배율과 배치가 달라져도 place로 되돌아올 수 있다. */
  const mark = (top = sc.scrollTop) => {
    if (put?.y === top) return put.m;
    const y = top / z, i = pageAt(y);
    return { x: sc.scrollLeft / z, at: c.keep ? c.keep(y) : [i, y - c.tops[i]] };
  };
  const spot = m => Math.max(0, c.spot ? c.spot(m.at) : (c.tops[Math.min(m.at[0], c.tops.length - 1)] ?? 0) + m.at[1]);
  const place = m => { goal = null; sc.scrollTo(m.x * z, spot(m) * z); seenY = sc.scrollTop; put = { m, y: seenY }; };
  /** 나란히 놓인 쪽은 앞쪽 번호로 센다. */
  const lead = i => c.tops.indexOf(c.tops[i]);

  /** 가장 넓게 보이는 쪽 */
  const seen = () => {
    if (sc.scrollTop <= 2) return 0;
    const y0 = (sc.scrollTop - PAD) / z, y1 = y0 + sc.clientHeight / z;
    let best = 0, most = -1;
    for (let i = Math.max(0, c.tops.findLastIndex(t => t <= y0)); i < c.tops.length && c.tops[i] < y1; i++) {
      const v = Math.min(y1, c.tops[i + 1] ?? h) - Math.max(y0, c.tops[i]);
      if (v > most + 1) [best, most] = [i, v];
    }
    return lead(best);
  };
  const track = () => {
    const i = lead(goal ?? seen());
    if (i !== now) {
      now = i;
      const z = c.tops.lastIndexOf(c.tops[i]);
      n.textContent = c.tops.length > 1 || side ? `${i + 1}${z > i ? '–' + (z + 1) : ''} / ${c.tops.length}` : '';
      view.onpage?.(i);
    }
    if (!items.length) return;
    const y = (sc.scrollTop + sc.clientHeight * .3 - PAD) / z;
    const b = items[side === 'thumbs' ? i : Math.max(0, items.findLastIndex(t => t.s.y <= y))]?.b;
    if (!b || b.ariaCurrent) return;
    items.forEach(t => t.b.removeAttribute('aria-current'));
    b.ariaCurrent = 'true';
    glide($('.glide', nav), b.hidden ? null : b);
    if (nav.classList.contains('on') && (b.offsetTop < box.scrollTop + 50 || b.offsetTop + b.offsetHeight > box.scrollTop + box.clientHeight - 80)) box.scrollTo({ top: b.offsetTop - box.clientHeight / 3, behavior: calm.matches ? 'auto' : 'smooth' });
  };
  const scrollTo = (y, smooth = true) => {
    const top = clamp(y * z, 0, sc.scrollHeight - sc.clientHeight);
    aim = smooth && !calm.matches && Math.abs(top - sc.scrollTop) > 1 ? y : null;
    // 먼 곳은 바로 앞까지 건너뛰고 마지막만 미끄러진다. 끝까지 미끄러지면 긴 문서에서 1초 넘게 걸린다.
    const far = top - sc.scrollTop;
    if (aim != null && Math.abs(far) > sc.clientHeight * 1.5) sc.scrollTop = top - Math.sign(far) * 240;
    sc.scrollTo({ top, behavior: aim != null ? 'smooth' : 'auto' });
    return top;
  };
  /** 쪽으로 간다. 움직이는 동안 또 눌러도 건너뛰지 않도록 목표를 기억한다. */
  const goPage = (i, smooth) => { put = null; goal = clamp(i, 0, c.tops.length - 1); const top = scrollTo(c.tops[goal], smooth); track(); return top; };

  // ───────── 돌아가기 ─────────
  // hopped: 옮긴 자리에서 아직 읽지 않았다. 그대로 또 옮기면 처음 떠난 자리만 남긴다.
  const past = [], ahead = [];
  let hopped = false, bkT, wheeled = 0;
  const offer = on => { clearTimeout(bkT); bk.hidden = !on; if (on) { dock.classList.remove('off'); bkT = setTimeout(() => offer(false), 12000); } };
  /** 떠나는 자리를 적어 두고 옮긴다. go()는 갈 스크롤 위치를 돌려주거나 바로 옮긴다. chain: 찾기나 목차처럼 이어서 옮기는 일 */
  const hop = (go, chain) => {
    const from = mark(), y = sc.scrollTop, to = go() ?? sc.scrollTop;
    if (Math.abs(to - y) < sc.clientHeight / 2 && !(chain && hopped)) return;
    if (!(chain && hopped)) { past.push(from); if (past.length > 50) past.shift(); ahead.length = 0; }
    hopped = true;
    offer(true);
  };
  const travel = (from, to) => {
    if (!from.length) return toast(from === past ? '돌아갈 자리가 없습니다' : '앞으로 갈 자리가 없습니다', { key: 'back', ms: 1800 });
    to.push(mark());
    goal = null;
    hopped = false;
    const m = from.pop();
    sc.scrollLeft = m.x * z;
    scrollTo(spot(m));
    offer(from === past && past.length);
    view.focus();
  };
  bk.onclick = () => travel(past, ahead);

  for (const t of ['wheel', 'pointerdown', 'touchmove']) sc.addEventListener(t, () => { goal = aim = null; hopped = false; wheeled = performance.now(); }, { passive: true });
  sc.addEventListener('scroll', () => {
    // 휠로 읽어 내려가는 동안에는 단추 줄이 글을 가리지 않게 비킨다. 포인터를 움직이거나 올라가면 돌아온다.
    const by = sc.scrollTop - seenY, low = sc.scrollTop + sc.clientHeight > sc.scrollHeight - 4;
    // 창이 커지면서 브라우저가 끌어 올린 것은 읽던 자리가 아니다. 곧 refit이 맞춘다.
    if (low && sc.clientHeight > high) return track();
    seenY = sc.scrollTop;
    high = sc.clientHeight;
    if (by < 0 || low) dock.classList.remove('off');
    else if (by > 0 && bk.hidden && performance.now() - wheeled < 400) dock.classList.add('off');
    track();
  }, { passive: true });
  sc.addEventListener('scrollend', () => {
    aim = null;
    // 찾기나 메모가 다른 곳으로 옮겼으면 아까 가려던 쪽은 잊는다.
    if (goal != null && Math.abs(sc.scrollTop - clamp(c.tops[goal] * z, 0, sc.scrollHeight - sc.clientHeight)) > 2) { goal = null; track(); }
  });
  el.addEventListener('pointermove', e => { if (e.movementX || e.movementY) dock.classList.remove('off'); });

  // ───────── 자판과 손으로 옮기기 ─────────
  const page = by => sc.scrollBy({ top: by * sc.clientHeight * .88, behavior: calm.matches ? 'auto' : 'smooth' });
  let held = false, moved = false;
  const wide = () => c.w * z > sc.clientWidth - 80 + 1, over = () => wide() || h * z > sc.clientHeight;
  sc.addEventListener('keydown', e => {
    if (e.defaultPrevented) return;
    const plain = !e.altKey && !e.shiftKey, k = e.key;
    // 옮겨 가는 중에 Shift+F5를 누르려고 Shift부터 누른 것은 다른 곳으로 가는 일이 아니다.
    if (!/^(Shift|Control|Alt)$/.test(k)) goal = null;
    if (typing(e)) return;
    if (plain && k === 'Home') hop(() => scrollTo(0), true);
    else if (plain && k === 'End') hop(() => scrollTo(h + PAD), true);
    else if (e.ctrlKey && k.toLowerCase() === 'a') { root.classList.remove('pick-hf'); getSelection().selectAllChildren(root); }
    // 옆으로 넘치게 확대했을 때만 스페이스가 손이 된다. 끌지 않고 떼면 평소처럼 한 화면 넘어간다.
    else if (k === ' ' && wide() && !e.target.closest('a, button')) { if (!e.repeat) { held = true; moved = false; sc.classList.add('hand'); } }
    else { if (/^(Arrow|Page| )/.test(k)) hopped = false; return; }
    e.preventDefault();
  });
  const letGo = () => { held = false; sc.classList.remove('hand'); };
  sc.addEventListener('keyup', e => { if (e.key === ' ' && held) { letGo(); if (!moved) page(e.shiftKey ? -1 : 1); } });
  sc.addEventListener('blur', letGo);
  sc.addEventListener('pointerdown', e => {
    if (e.button !== 1 && !(e.button === 0 && (held || !side && over())) || e.target === sc && e.offsetX > sc.clientWidth) return;
    e.preventDefault();
    sc.focus({ preventScroll: true });
    sc.setPointerCapture(e.pointerId);
    sc.classList.add('grab');
    const x = e.clientX + sc.scrollLeft, y = e.clientY + sc.scrollTop;
    const move = e => { moved = true; sc.scrollTo(x - e.clientX, y - e.clientY); };
    sc.addEventListener('pointermove', move);
    const end = () => { sc.classList.remove('grab'); sc.removeEventListener('pointermove', move); };
    sc.addEventListener('lostpointercapture', end, { once: true });
  });
  // 가운데 단추의 자동 스크롤, 빈 책상을 두 번 눌렀을 때 옆 글자가 골라지는 일을 막는다.
  sc.addEventListener('mousedown', e => { if (e.button === 1 || held || e.detail > 1 && !root.contains(e.target)) e.preventDefault(); });
  // 단추를 누른 뒤에도 자판으로 문서를 넘길 수 있다.
  el.addEventListener('keydown', e => {
    const by = { PageDown: 1, PageUp: -1, Home: 0, End: 0 }[e.key];
    if (by == null || e.defaultPrevented || typing(e) || !dock.contains(e.target)) return;
    e.preventDefault();
    view.focus();
    if (sc.dispatchEvent(new KeyboardEvent('keydown', { key: e.key, ctrlKey: e.ctrlKey, cancelable: true })) && by) page(by);
  });

  // ───────── 옆 목록 ─────────
  // 제목이 많을 때만 거르는 칸을 둔다.
  const q = Object.assign(document.createElement('input'), { type: 'text', className: 'q', placeholder: '제목 거르기', ariaLabel: '제목 거르기', spellcheck: false });
  const filter = () => {
    const t = q.value.trim().toLowerCase();
    for (const { b, s } of items) b.hidden = !!t && !(s.title ?? s.label ?? b.textContent).toLowerCase().includes(t);
    const on = items.find(t => t.b.ariaCurrent)?.b;
    glide($('.glide', nav), on && !on.hidden ? on : null);
    box.classList.toggle('none', !!t && items.every(t => t.b.hidden));
  };
  q.oninput = filter;
  q.onkeydown = e => { if (e.key === 'Escape' && q.value) { q.value = ''; filter(); e.stopPropagation(); } else if (e.key === 'Enter') items.find(t => !t.b.hidden)?.b.click(); };
  function fillSide() {
    const held = box.contains(document.activeElement);
    items.forEach(t => t.b.remove());
    items = (c.side ?? []).map(s => {
      const b = document.createElement('button');
      b.className = s.cls;
      b.innerHTML = s.html;
      if (s.style) b.style = s.style;
      if (s.label) b.ariaLabel = s.label;
      if (s.title) b.title = s.title;
      b.onclick = e => {
        hop(() => { if (s.i != null) return goPage(s.i); goal = null; return scrollTo(s.y); }, true);
        // 마우스로 눌렀으면 바로 이어서 자판으로 읽을 수 있게 문서로 돌아간다.
        if (e.detail) view.focus();
      };
      box.append(b);
      return { b, s };
    });
    if (side === 'outline' && items.length > 12) { box.prepend(q); filter(); } else q.remove();
    list.disabled = !items.length;
    list.title = items.length ? '옆 목록 (Ctrl+B)' : '제목 스타일이 없어 목차를 만들 수 없습니다';
    if (held) view.focus();
  }
  const setSide = on => { nav.classList.toggle('on', on); nav.inert = !on; list.ariaPressed = on; };
  // 좁아지면 저절로 열려 있던 목록은 접고, 넓어지면 되돌린다. 직접 연 목록은 그대로 둔다.
  let own = false, folded = false;
  const roomy = () => {
    const narrow = el.clientWidth < 700, on = nav.classList.contains('on');
    el.classList.toggle('slim', narrow);
    if (narrow && on && !own) { setSide(false); folded = true; }
    else if (!narrow && folded) { folded = false; setSide(true); }
  };
  list.onclick = () => { const on = !nav.classList.contains('on'); own = on; folded = false; setSide(on); };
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
    fit: setMode, mode: () => mode,
    resize: () => { roomy(); if (sc.clientWidth) refit({ smooth: false }); },
    focus: () => sc.focus({ preventScroll: true }),
    state: () => ({ z: mode ? undefined : z, mode, first, y: sc.scrollTop / z, x: sc.scrollLeft / z, side: folded || nav.classList.contains('on') }),
    restore: s => {
      if (s.side != null && items.length) { nav.style.transition = 'none'; setSide(s.side); nav.offsetWidth; nav.style.transition = ''; roomy(); }
      [mode, first] = [s.mode ?? null, s.first ?? false];
      setZoom(mode ? fitted() : s.z ?? 1, { smooth: false });
      sc.scrollTo(s.x * z, s.y * z);
      seenY = sc.scrollTop;
      track();
    },
    /** 첫 화면을 벗어나 있는가 */
    away: () => sc.scrollTop > sc.clientHeight,
    top: () => goPage(0),
    /** 지금 쪽, 쪽 수, 배율 */
    page: () => now, count: () => c.tops.length, scale: () => z,
    pageAt,
    goPage, scrollTo, hop, mark, place,
    back: () => travel(past, ahead), forward: () => travel(ahead, past),
    side: side && (() => { if (!list.disabled) list.click(); }),
    goto: () => {
      // 쪽 번호 자리에서 바로 고친다.
      if (c.tops.length < 2) return;
      const i = Object.assign(document.createElement('input'), { className: 'n', inputMode: 'numeric', value: now + 1, ariaLabel: `이동할 ${unit} 번호 (1부터 ${c.tops.length}까지)` });
      let done = false;
      const end = ok => { if (done) return; done = true; const to = parseInt(i.value); i.replaceWith(n); if (ok && to) hop(() => goPage(to - 1), true); view.focus(); };
      n.replaceWith(i);
      i.focus();
      i.select();
      i.onkeydown = e => { if (e.key === 'Enter') end(true); else if (e.key === 'Escape') end(false); else return; e.preventDefault(); e.stopPropagation(); };
      i.onblur = () => end(false);
    },
    /**
     * 배치를 다시 만든다 (두 쪽 보기, 변경 내용 표시 등). next: 새 배치, 또는 지금 자리를 잰 다음 부를 root => 배치.
     * to: { z, mode } 새 배치에서 쓸 배율, at: 미리 재 둔 자리. 없으면 지금 것을 이어 쓴다.
     */
    update: (next, to) => {
      const at = typeof next === 'function' ? to?.at ?? mark() : null, keep = now;
      root.style.transform = '';
      root.style.width = '';
      c = at ? next(root) : next;
      if (to && ('mode' in to || to.z)) [mode, z] = [to.mode ?? null, to.z ?? z];
      z = mode ? fitted() : z;
      if (c.flow) reflow(); else { h = root.scrollHeight; size(); }
      fillSide();
      now = -1;
      at ? place(at) : goPage(keep, false);
      track();
    },
  };
  $('.in', el).onclick = () => view.zoom(1);
  $('.out', el).onclick = () => view.zoom(-1);
  n.onclick = view.goto;
  // view.looks: 화면마다 확대 메뉴 끝에 더할 항목
  $('.z', el).onclick = e => menu([
    ...(c.flow ? [{ head: '글자 크기' }] : [
      { name: '폭에 맞춤', on: mode === 'width', run: () => setMode('width') },
      { name: `${unit} 전체 보기`, on: mode === 'page', run: () => setMode('page') },
      null]),
    ...[.5, .75, 1, 1.25, 1.5, 2].map(s => ({ name: s * 100 + '%', on: !mode && Math.abs(z - s) < .005, run: () => { mode = null; setZoom(s); } })),
    null,
    ...(view.looks?.() ?? []),
  ], e);

  fillSide();
  setSide(side === 'thumbs' && el.clientWidth > 900);
  roomy();
  if (nav.classList.contains('on')) { nav.style.transition = 'none'; nav.offsetWidth; requestAnimationFrame(() => { nav.style.transition = ''; }); }
  if (!side) list.hidden = true;
  if (c.flow) { z = fitted(); reflow(); } else setZoom(fitted(), { smooth: false });
  // 폭이 정해지기 전에 가운데를 재서 옆으로 밀려 있을 수 있다.
  sc.scrollTop = sc.scrollLeft = 0;
  track();
  return view;
}
