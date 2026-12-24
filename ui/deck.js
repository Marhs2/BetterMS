// PowerPoint: 슬라이드 목록과 발표 화면.
import { $, icon, morph, calm, win } from '/base.js';
import { frame } from '/frame.js';
import { domFind } from '/find.js';

/** 같은 슬라이드를 여러 곳에 그릴 때 그러데이션·자르기의 id가 겹치지 않게 앞말을 붙인다. */
const own = (html, tag) => html.replace(/(\bid="|url\(#|href="#)/g, `$1${tag}`);
const GAP = 28;

export async function deckView(el, v, d) {
  const slide = (s, tag, style = '') => `<div class="slide" style="${style}width:${v.w}px;height:${v.h}px">${own(s.html, tag)}</div>`;
  const k = 150 / v.w;
  const seen = new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.remove('lo'); seen.unobserve(e.target); } }));
  const view = await frame(el, {
    side: 'thumbs', fit: 'page', unit: '슬라이드',
    tools: `<button class="go" title="처음부터 발표 (F5)">${icon('play')}발표</button>`,
    body: root => {
      root.classList.add('deck');
      root.innerHTML = v.slides.map((s, i) => slide(s, `d${v.id}s${i}-`)).join('');
      [...root.children].forEach((e, i) => {
        e.style.containIntrinsicSize = `${v.w}px ${v.h}px`;
        e.classList.toggle('hid', v.slides[i].hidden);
        e.role = 'group';
        e.ariaLabel = `슬라이드 ${i + 1}`;
        if (i) e.classList.add('lo'), seen.observe(e);
      });
      return {
        w: v.w, h: v.h, tops: v.slides.map((_, i) => i * (v.h + GAP)),
        side: v.slides.map((s, i) => ({ cls: 't', i, y: i * (v.h + GAP), label: `슬라이드 ${i + 1} ${s.title}`, html: `<b>${i + 1}</b><span style="height:${v.h * k}px"></span>` })),
      };
    },
  });
  // 옆 목록의 작은 그림은 보일 때 채운다.
  const thumbs = [...el.querySelectorAll('.side .t > span')];
  const paint = new IntersectionObserver(es => es.forEach(e => {
    if (!e.isIntersecting) return;
    const i = thumbs.indexOf(e.target);
    e.target.innerHTML = slide(v.slides[i], `t${v.id}s${i}-`, `scale:${k};`);
    paint.unobserve(e.target);
  }), { rootMargin: '300px' });
  thumbs.forEach(t => paint.observe(t));
  view.find = domFind(view, () => view.root.querySelectorAll('.slide'), node => `슬라이드 ${[...view.root.children].indexOf(node.closest('.slide')) + 1}`);

  const box = $('#show'), screen = $('.screen', box);
  let at = 0, off;
  const order = v.slides.map((s, i) => i).filter(i => !v.slides[i].hidden);
  const draw = () => {
    const z = Math.min(innerWidth / v.w, innerHeight / v.h);
    screen.style.cssText = `width:${v.w * z}px;height:${v.h * z}px;left:${(innerWidth - v.w * z) / 2}px;top:${(innerHeight - v.h * z) / 2}px`;
    screen.innerHTML = slide(v.slides[order[at]], 'show-', `transform:scale(${z});`);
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
    view.goPage(order[at]);
    morph(() => { box.hidden = true; screen.innerHTML = ''; view.focus(); });
  };
  view.present = async fromStart => {
    if (!box.hidden || !order.length) return;
    at = fromStart ? 0 : Math.max(0, order.findIndex(i => i >= view.page()));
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
  $('.go', el).onclick = () => view.present(true);
  view.sc.addEventListener('keydown', e => {
    const by = { PageDown: 1, PageUp: -1, ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (by) { e.preventDefault(); view.goPage(view.page() + by); }
  });
  return view;
}
