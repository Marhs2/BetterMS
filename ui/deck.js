// PowerPoint: 슬라이드 목록, 노트, 인쇄. 발표 화면은 show.js에 있다.
import { $, esc, icon, glide, clamp, prefs, setPref, toast, win } from '/base.js';
import { frame } from '/frame.js';
import { domFind } from '/find.js';
import { print } from '/print.js';
import { paper, lazy, tune, forget, aim, present, showing, swap, KEYS } from '/show.js';

const GAP = 28;
const when = t => { const d = new Date(t); return isNaN(d) ? '' : d.toLocaleString('ko', { dateStyle: 'medium', timeStyle: 'short' }); };

export async function deckView(el, v, d) {
  const all = v.slides;
  const seen = new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.remove('lo'); seen.unobserve(e.target); } }));
  const label = (s, i) => `슬라이드 ${i + 1} ${s.title}${s.hidden ? ' (숨김)' : ''}${s.comments ? `, 메모 ${s.comments.length}개` : ''}`;
  const view = await frame(el, {
    side: 'thumbs', fit: 'page', unit: '슬라이드',
    tools: `<button class="go" title="처음부터 발표 (F5)">${icon('play')}발표</button>`,
    body: root => {
      root.classList.add('deck');
      root.innerHTML = all.map((_, i) => paper(v, i, `d${v.id}s${i}-`)).join('');
      [...root.children].forEach((e, i) => {
        e.style.containIntrinsicSize = `${v.w}px ${v.h}px`;
        e.classList.toggle('hid', !!all[i].hidden);
        e.role = 'group';
        e.ariaLabel = label(all[i], i);
        tune(e, v);
        if (i) e.classList.add('lo'), seen.observe(e);
      });
      return {
        w: v.w, h: v.h, tops: all.map((_, i) => i * (v.h + GAP)),
        side: all.map((s, i) => ({ cls: s.hidden ? 't hid' : 't', i, y: i * (v.h + GAP), label: label(s, i), html: `<b>${i + 1}</b><span></span><small>${[s.hidden && '숨김', s.comments && `메모 ${s.comments.length}`].filter(Boolean).join(' · ')}</small>` })),
      };
    },
  });
  const { root } = view, nav = $('.side', el), thumbs = [...nav.querySelectorAll('.t')];
  lazy(thumbs.map(b => b.children[1]), v, `t${v.id}`, nav.firstElementChild);
  v.sections?.forEach(s => thumbs[s.at]?.insertAdjacentHTML('beforebegin', `<h3 class="sec">${esc(s.name)}</h3>`));
  // 구역 이름과 목록 폭에 따라 작은 그림의 자리가 달라지므로 표시 막대를 다시 맞춘다.
  new ResizeObserver(() => glide($('.glide', nav), thumbs[view.page()])).observe(nav.firstElementChild);
  view.find = domFind(view, () => root.querySelectorAll('.slide'), node => `슬라이드 ${[...root.children].indexOf(node.closest('.slide')) + 1}`);

  // ───────── 노트 ─────────
  const pane = document.createElement('section');
  pane.className = 'speak';
  pane.ariaLabel = '슬라이드 노트';
  pane.innerHTML = `<i class="rz" role="separator" aria-orientation="horizontal" aria-label="노트 높이" tabindex="0"></i><header><h2></h2><button class="ib less" title="글자 작게" aria-label="노트 글자 작게">가−</button><button class="ib more" title="글자 크게" aria-label="노트 글자 크게">가+</button><button class="ib end" title="노트 닫기" aria-label="노트 닫기">${icon('x')}</button></header><div class="text" tabindex="0"></div>`;
  const setNotes = on => { if (on) $('.reader', el).append(pane), write(view.page()); else pane.remove(); view.resize(); };
  const write = i => {
    const s = all[i], c = s.comments ?? [];
    $('h2', pane).textContent = `슬라이드 ${i + 1} 노트`;
    $('.text', pane).innerHTML = (s.notes ? `<p class="body">${esc(s.notes)}</p>` : c.length ? '' : '<p class="none">이 슬라이드에는 노트가 없습니다</p>')
      + (c.length ? `<ul class="says" aria-label="메모 ${c.length}개">${c.map(c => `<li${c.re ? ' class="re"' : ''}><b>${esc(c.who)}</b><time>${when(c.when)}</time><p>${esc(c.text)}</p></li>`).join('')}</ul>` : '');
    $('.text', pane).scrollTop = 0;
  };
  const tall = h => { h = clamp(h, 90, Math.max(90, el.clientHeight * .7)); el.style.setProperty('--np', h + 'px'); setPref('np', h); };
  const font = by => { const f = clamp((prefs.npFont ?? 15) + by, 12, 40); el.style.setProperty('--fs', f + 'px'); if (by) setPref('npFont', f); };
  el.style.setProperty('--np', (prefs.np ?? 170) + 'px');
  font(0);
  $('.less', pane).onclick = () => font(-2);
  $('.more', pane).onclick = () => font(2);
  $('.end', pane).onclick = () => { setNotes(false); view.focus(); };
  const rz = $('.rz', pane);
  rz.onpointerdown = e => {
    rz.setPointerCapture(e.pointerId);
    rz.onpointermove = e => { tall(el.getBoundingClientRect().bottom - e.clientY); view.resize(); };
    rz.onpointerup = rz.onpointercancel = () => { rz.onpointermove = null; };
  };
  rz.onkeydown = e => { const by = { ArrowUp: 20, ArrowDown: -20 }[e.key]; if (by) { e.preventDefault(); tall(pane.offsetHeight + by); view.resize(); } };
  const { state, restore, destroy } = view;
  view.destroy = () => { forget(v); destroy?.(); };
  view.state = () => ({ ...state(), notes: pane.isConnected });
  view.restore = s => { if (s.notes) setNotes(true); restore(s); };

  // ───────── 자리 옮기기 ─────────
  // 목록에서는 지금 슬라이드만 Tab으로 닿고, 그다음은 화살표로 옮긴다.
  view.onpage = i => {
    thumbs.forEach((b, j) => { b.tabIndex = i === j ? 0 : -1; });
    if (nav.contains(document.activeElement) && document.activeElement.matches('.t')) thumbs[i].focus({ preventScroll: true });
    if (pane.isConnected) write(i);
  };
  view.onpage(view.page());
  const move = (e, by) => {
    const to = { ArrowDown: 1, ArrowRight: 1, PageDown: 1, ' ': e.shiftKey ? -1 : 1, ArrowUp: -1, ArrowLeft: -1, PageUp: -1 }[e.key];
    const i = to && by(e.key) ? view.page() + to : { Home: 0, End: all.length - 1 }[e.key];
    if (i == null || e.ctrlKey || e.altKey) return;
    e.preventDefault();
    view.goPage(i);
  };
  nav.addEventListener('keydown', e => { if (e.target.matches('.t')) move(e, k => k !== ' '); });
  view.sc.addEventListener('keydown', e => {
    if (e.target.closest('video, audio, a, button') && e.key === ' ') return;
    // 슬라이드가 통째로 보이는 크기에서는 화살표와 스페이스도 한 장씩 넘긴다.
    const whole = v.h * view.scale() <= view.sc.clientHeight;
    move(e, k => whole || /^(Page|ArrowL|ArrowR)/.test(k));
  });
  root.addEventListener('click', e => {
    const a = e.target.closest('a[data-go]');
    if (!a) return;
    e.preventDefault();
    const to = aim(v, a.dataset.go, [...root.children].indexOf(a.closest('.slide')));
    if (to == null) toast('발표를 끝내는 단추입니다. 발표 화면에서만 움직입니다.', { key: 'go' });
    else if (to < 0) toast('이 링크가 가리키는 슬라이드가 없습니다', { key: 'go' });
    else view.goPage(to);
  });
  root.addEventListener('play', e => { for (const m of root.querySelectorAll('video, audio')) if (m !== e.target) m.pause(); }, true);
  const launch = async () => { if (!await win('launch', { path: d.path })) toast('탐색기에서 파일을 오른쪽 클릭해 다른 앱으로 열어 주세요'); };
  const offer = () => { for (const n of root.querySelectorAll('.nomedia:not(:has(button), .hot > *)')) n.append(Object.assign(document.createElement('button'), { textContent: '다른 앱으로 열기', onclick: launch })); };
  root.addEventListener('nomedia', offer, true);
  offer();

  // ───────── 명령 ─────────
  view.present = (first, aside) => present(d, v, view, { first, aside });
  $('.go', el).onclick = () => view.present(true);
  const notes = { name: '슬라이드 노트', key: 'Ctrl+Shift+N', run: () => { setNotes(!pane.isConnected); view.focus(); } };
  const paperwork = (name, make) => ({ group: '파일', name, run: () => print({ ...d, view: { ...view, print: make } }) });
  view.commands = () => [
    { group: '발표', name: '발표자 보기로 발표', key: 'Alt+F5', run: () => view.present(true, true) },
    { group: '보기', ...notes, on: pane.isConnected },
    paperwork('유인물로 인쇄 (한 쪽에 3장)', () => handout(v, 3)),
    paperwork('유인물로 인쇄 (한 쪽에 6장)', () => handout(v, 6)),
    paperwork('노트와 함께 인쇄', () => handout(v, 1)),
  ];
  view.menu = e => {
    const i = [...root.children].indexOf(e.target.closest('.deck > .slide')), t = thumbs.indexOf(e.target.closest('.t')), at = i < 0 ? t : i;
    return [
      at >= 0 && { name: '이 슬라이드부터 발표', run: () => { view.goPage(at, false); view.present(false); } },
      { ...notes, name: pane.isConnected ? '노트 닫기' : '노트 보기' },
    ].filter(Boolean);
  };
  view.keys = KEYS.map(([k, t]) => [k, `발표 중: ${t}`]);
  view.print = () => sheets(v, `size: ${v.w >= v.h ? 'A4 landscape' : 'A4 portrait'}; margin: 0`, all.map((_, i) => {
    const [pw, ph] = v.w >= v.h ? [1122, 793] : [793, 1122];
    return `<section class="paper-one" style="height:${ph - 1}px">${shrunk(v, i, Math.min((pw - 60) / v.w, (ph - 60) / v.h))}</section>`;
  }));
  if (showing(d)) swap(v, view);
  return view;
}

// ───────── 인쇄 ─────────
const shrunk = (v, i, k) => `<div class="paper-box" style="width:${v.w * k}px;height:${v.h * k}px">${paper(v, i, `p${i}-`, { style: `transform:scale(${k});transform-origin:0 0;`, still: true })}</div>`;
/** 그림을 모두 받은 뒤에 인쇄 창이 뜨도록, 쪽을 미리 문서에 붙여 기다린다. */
async function sheets(v, page, list) {
  const node = document.createElement('div');
  node.innerHTML = list.join('');
  $('#print').append(node);
  await Promise.all([...node.querySelectorAll('image')].map(i => Promise.race([new Promise(r => { i.onload = i.onerror = r; }), new Promise(r => setTimeout(r, 4000))])));
  return {
    node,
    // 이름 앞에 paper-를 붙여 화면용 스타일(.pic 등)이 종이에 걸리지 않게 한다.
    css: `@page { ${page} }
      #print section { break-after: page; } #print section:last-child { break-after: auto; }
      #print .paper-one { display: grid; place-items: center; }
      #print .paper-box { position: relative; contain: strict; } #print .paper-box::after { content: ""; position: absolute; inset: 0; border: 1px solid #bbb; }
      #print .slide { position: absolute; inset: 0 auto auto 0; }
      #print .paper-hand { display: grid; gap: 26px; height: 1000px; align-content: start; font-size: 12px; }
      #print .paper-hand figure { margin: 0; } #print .paper-hand figcaption { margin-top: 5px; color: #333; }
      #print .paper-hand.x3 figure { display: grid; grid-template-columns: auto 1fr; gap: 5px 26px; }
      #print .paper-hand.x3 i { display: grid; } #print .paper-hand.x3 b { border-bottom: 1px solid #aaa; }
      #print .paper-hand.x6 { grid-template-columns: 1fr 1fr; }
      #print .paper-talk p { margin: 22px 0 0; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 14px; line-height: 1.6; }`,
  };
}
/** 한 쪽에 3장(옆에 적을 줄), 6장, 또는 1장과 노트 */
function handout(v, n) {
  const w = { 1: 660, 3: 400, 6: 317 }[n], k = Math.min(w / v.w, { 1: 460, 3: 290, 6: 290 }[n] / v.h);
  const name = i => `${i + 1}${v.slides[i].hidden ? ' (숨긴 슬라이드)' : ''}`;
  const at = v.slides.map((_, i) => i);
  return sheets(v, 'size: A4 portrait; margin: 14mm 17mm', n === 1
    ? at.map(i => `<section class="paper-talk">${shrunk(v, i, k)}<p>${esc(`${name(i)}\n${v.slides[i].notes ?? ''}`)}</p></section>`)
    : at.filter(i => i % n === 0).map(i => `<section class="paper-hand x${n}">${at.slice(i, i + n).map(j => `<figure>${shrunk(v, j, k)}${n === 3 ? `<i>${'<b></b>'.repeat(7)}</i>` : ''}<figcaption>${name(j)}</figcaption></figure>`).join('')}</section>`));
}
