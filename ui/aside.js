// 발표자 창. 발표 창(show.js)이 BroadcastChannel로 보내는 슬라이드와 위치를 그리고, 누른 키를 돌려보낸다. 문서를 직접 열지 않는다.
import { $, clamp, combo, load, save, say } from '/base.js';
import { paper, pose, plan, floor, overview, pic } from '/show.js';

let ch, v = null, now = null, all = null, watch;
const ask = m => ch.postMessage(m), key = k => ask({ key: k });

function connect() {
  ch = new BroadcastChannel('bms-show');
  ch.onmessage = ({ data: m }) => {
    if (m.op === 'start') { ask({ op: 'hello' }); guard(); }
    else if (m.op === 'deck') { v = m.v; now = null; document.title = `발표자 보기 - ${m.name}`; wait(''); for (const f of document.querySelectorAll('.frame')) f.style.cssText = `--sw:${v.w}px;--sh:${v.h}px`; }
    else if (m.op === 'at' && v) draw(m);
    else if (m.op === 'bye') over('발표가 끝났습니다');
  };
  ask({ op: 'hello' });
  guard();
}
/** 발표 창이 쥔 잠금을 기다린다. 받았다면 발표 창이 끝났거나 갑자기 닫힌 것이다. */
function guard() {
  watch?.abort();
  watch = new AbortController();
  // 발표 창이 막 잠금을 쥐는 때를 피해 조금 뒤에 줄을 선다.
  setTimeout(() => navigator.locks?.request('bms-show', { signal: watch.signal }, () => { if (v) over('발표 창이 닫혔습니다'); }).catch(() => {}), 1000);
}
const wait = text => { $('#wait').hidden = !text; $('#wait p').textContent = text; };
function over(text) { v = null; shut(); wait(`${text}. 이 창은 닫아도 됩니다.`); window.close(); }

const VEIL = { black: '검은 화면을 보이는 중', white: '흰 화면을 보이는 중', over: '마지막 슬라이드가 끝났습니다' };
function draw(m) {
  const was = now, s = v.slides[m.at], list = plan(s, m.stepped);
  now = m;
  const here = $('#here .frame'), next = $('#next .frame');
  if (was?.at !== m.at) {
    here.innerHTML = paper(v, m.at, 'h', { still: true });
    const t = $('#notes .text');
    t.textContent = s.notes ?? '이 슬라이드에는 노트가 없습니다';
    t.classList.toggle('none', !s.notes);
    t.scrollTop = 0;
    say(`슬라이드 ${m.at + 1}`);
  }
  pose(here.firstChild, v, s, m.stepped ? m.n : null);
  here.dataset.veil = m.veil;
  here.dataset.say = VEIL[m.veil] ?? '';
  // 다음에 누르면 보일 것: 이 슬라이드의 다음 단계, 없으면 다음 슬라이드
  const more = m.n < list.length, to = more ? m.at : v.slides.findIndex((s, i) => i > m.at && !s.hidden);
  $('#next h2').textContent = to < 0 ? '다음' : more ? `다음 단계 (${m.n + 1}/${list.length})` : `다음 슬라이드 (${to + 1})`;
  next.innerHTML = to < 0 ? '<p class="none">마지막 슬라이드입니다</p>' : paper(v, to, 'n', { still: true });
  if (to >= 0) pose(next.firstChild, v, v.slides[to], !m.stepped ? null : more ? m.n + 1 : floor(v.slides[to], true));
  $('#no').textContent = `슬라이드 ${m.at + 1} / ${v.slides.length}${s.hidden ? ' · 숨긴 슬라이드' : ''}`;
  for (const b of document.querySelectorAll('footer [data-k]')) if (b.dataset.k === 'B') b.ariaPressed = m.veil === 'black';
  tick();
}

// ───────── 시계 ─────────
// 첫 장을 넘길 때부터 센다. 멈춘 만큼(held)과 되돌린 때(from)를 뺀다.
let from = null, held = 0, stop = null;
function tick() {
  const t0 = from ?? now?.since, s = t0 ? Math.max(0, Math.floor(((stop ?? Date.now()) - t0 - held) / 1000)) : 0;
  const mm = Math.floor(s / 60) % 60, h = Math.floor(s / 3600);
  $('#spent').textContent = `${h ? `${h}:${String(mm).padStart(2, '0')}` : mm}:${String(s % 60).padStart(2, '0')}`;
  $('#clock').textContent = new Date().toLocaleTimeString('ko', { hour: 'numeric', minute: '2-digit' });
}
setInterval(tick, 500);
$('#hold').onclick = () => {
  if (stop) { held += Date.now() - stop; stop = null; } else stop = Date.now();
  $('#hold').textContent = stop ? '계속' : '멈춤';
  $('#spent').classList.toggle('held', !!stop);
  tick();
};
$('#zero').onclick = () => { from = Date.now(); held = 0; if (stop) stop = from; tick(); };

// ───────── 조작 ─────────
const font = by => { const f = clamp(load('asideFont', 26) + by, 14, 72); document.body.style.setProperty('--fs', f + 'px'); if (by) save('asideFont', f); };
font(0);
$('.less').onclick = () => font(-3);
$('.more').onclick = () => font(3);
function shut() { all?.remove(); all = null; }
/** 청중에게 보이지 않게 이 창에서만 고른다. */
function pick() {
  if (all || !v) return shut();
  all = overview(v, now.at, i => { shut(); ask({ go: i }); }, shut);
  document.body.append(all);
}
const b = (n, k, name, text = '') => `<button data-k="${k}" title="${name}" aria-label="${name}"${k === 'B' ? ' aria-pressed="false"' : ''}>${pic(n)}${text}</button>`;
$('footer').innerHTML = `<div class="bar" role="toolbar" aria-label="발표 조작">${b('prev', 'PageUp', '이전')}${b('next', 'PageDown', '다음', '다음')}<i></i>${b('all', 'G', '슬라이드 고르기 (G)')}${b('dark', 'B', '검은 화면 (B)')}<i></i>${b('end', 'end', '발표 끝내기 (Esc)', '끝내기')}</div>`;
const press = k => k === 'G' ? pick() : key(k);
$('footer').onclick = e => { const b = e.target.closest('button'); if (b) press(b.dataset.k); };
// 마우스로 누른 단추에 초점이 남으면 다음 스페이스가 그 단추를 다시 누른다.
addEventListener('click', e => { if (e.detail) e.target.closest('button')?.blur(); });
$('#here .frame').onclick = () => key('PageDown');
addEventListener('keydown', e => {
  const k = combo(e);
  if (k === 'Ctrl+=' || k === 'Ctrl+Shift+=' || k === 'Ctrl+-') font(k === 'Ctrl+-' ? -3 : 3);
  else if (k === 'Tab' || k === 'Shift+Tab' || /^(Control|Shift|Alt|Meta)/.test(e.key) || k === 'Ctrl+C') return;
  // 단축키 안내는 청중 화면에 뜨므로 이 창에서는 부르지 않는다.
  else if (k === 'F1' || k === 'Shift+/') return e.preventDefault();
  else if ((k === 'Enter' || k === ' ') && document.activeElement.closest('button')) return;
  else press(k);
  e.preventDefault();
});
addEventListener('contextmenu', e => e.preventDefault());
connect();
