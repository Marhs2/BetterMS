// 앱 위에 잠깐 뜨는 창(검색, 단축키, 설정, 문서 정보)과 옆에 붙는 파일 목록.
import { $, esc, icon, api, win, toast, prefs, setPref, load, save, sleep, clamp, combo, caps, kbd, copyText, mid, lit, size, dirOf } from '/base.js';
import { commands, docs, cur, used, recent, show, openPath, forget, native, version, focus, regain } from '/app.js';
import { drawStart } from '/start.js';
import { match } from '/match.js';
import { print } from '/print.js';

const box = $('#panel');
/** 가운데 뜨는 창. 바깥을 누르거나 Esc로 닫힌다. 같은 단축키를 또 누르면 닫는다. */
function open(cls, name, html) {
  if (box.open && box.className === cls) return void box.close();
  box.className = cls;
  box.innerHTML = `<header><h2 id="panel-name">${esc(name)}</h2><button class="ib end" aria-label="닫기" title="닫기 (Esc)">${icon('x')}</button></header>${html}`;
  $('.end', box).onclick = () => box.close();
  // autofocus는 창이 새로 뜰 때만 듣는다.
  if (!box.open) box.showModal(); else ($('[autofocus]', box) ?? box).focus();
  return box;
}
// 누른 자리로 초점이 옮겨 가지 않아야 문서로 돌아간다.
box.onmousedown = e => { if (e.target === box) { e.preventDefault(); box.close(); } };
// 창이 떠 있는 동안 문서가 다시 그려졌으면 초점이 돌아갈 곳이 없다.
box.onclose = () => { if (!box.open) regain(box); };
/** 창이 떠 있을 때의 단축키: 다른 창으로 바꾸는 것만 받고, 뒤의 문서와 브라우저 기본 동작은 막는다. */
export function keydown(e) {
  const k = combo(e);
  if (/^Ctrl\+[ACVXZ]$/.test(k) || !/^Ctrl|^Alt\+|F\d/.test(k)) return;
  e.preventDefault();
  if (k === 'Ctrl+P' && box.className === 'help') printKeys();
  const c = commands().find(c => c.key === k);
  if (c?.group === '도움') c.run();
}

// ───────── 검색 (Ctrl+K) ─────────
export function palette() {
  if (!open('palette', '검색', `<label class="ask">${icon('find')}<input type="text" placeholder="문서 이름, 기능, 쪽 번호" aria-label="검색" spellcheck="false" autocomplete="off" role="combobox" aria-expanded="true" aria-controls="hits" autofocus></label><div id="hits" role="listbox" aria-label="결과"></div>`)) return;
  const input = $('input', box), hits = $('#hits', box), ran = load('ran', []);
  const all = [
    ...[...docs].sort((a, b) => (a === cur) - (b === cur) || (used.indexOf(a) + 1 || 99) - (used.indexOf(b) + 1 || 99)).map(d => ({ group: '열린 문서', plus: 8, name: d.name, sub: dirOf(d.path), kind: d.kind, now: d === cur, run: () => show(d) })),
    ...recent().filter(r => !docs.some(d => d.path === r.path)).map((r, i) => ({ group: '최근 문서', plus: 4, more: i > 6, name: r.name, sub: dirOf(r.path), kind: r.kind, run: () => openPath(r.path) })),
    ...commands().filter(c => c.run && !c.off && c.key !== 'Ctrl+K').map(c => ({ group: c.group === '시트' ? '시트' : '기능', name: c.name, key: c.key, on: c.on, old: ran.indexOf(c.name), run: () => { save('ran', [c.name, ...ran.filter(n => n !== c.name)].slice(0, 6)); (commands().find(x => x.name === c.name) ?? c).run(); } }))
      .sort((a, b) => (a.old < 0 ? 99 : a.old) - (b.old < 0 ? 99 : b.old)),
  ];
  const unit = cur?.type === 'slides' ? '슬라이드' : '쪽', pages = cur?.view?.goPage && cur.view.count?.() || 0;
  /** "3", "3쪽", "쪽 3" → 3 */
  const pageOf = q => +(/^(?:쪽|페이지|슬라이드|p\.?)?\s*(\d{1,6})\s*(?:쪽|페이지|번|p)?$/i.exec(q)?.[1] ?? 0);
  let list = [], at = 0;
  const mark = () => {
    $('[aria-selected=true]', hits)?.setAttribute('aria-selected', 'false');
    const b = $(`#hit${at}`, hits);
    if (!b) return input.removeAttribute('aria-activedescendant');
    b.ariaSelected = 'true';
    if (at) b.scrollIntoView({ block: 'nearest' }); else hits.scrollTop = 0;
    input.setAttribute('aria-activedescendant', b.id);
  };
  const side = x => x.on != null ? `<small>${x.on ? '켜짐' : '꺼짐'}</small>` : x.now ? '<small>지금 보는 문서</small>' : '';
  const draw = () => {
    const q = input.value.trim(), page = pageOf(q);
    let found = q ? all.map(x => ({ ...x, m: match(q, x.name, x.sub) })).filter(x => x.m).sort((a, b) => b.m.s + (b.plus ?? 0) - a.m.s - (a.plus ?? 0)) : all.filter(x => !x.more);
    if (page && page <= pages) found.unshift({ group: '이동', name: `${page}${unit === '쪽' ? '쪽' : `번 ${unit}`}으로 이동`, m: { s: 200 }, run: () => { cur.view.goPage(page - 1); cur.view.focus?.(); } });
    // 가장 잘 맞는 것이 든 묶음부터 보인다.
    const groups = Object.entries(Object.groupBy(found.slice(0, 80), x => x.group));
    list = groups.flatMap(([, l]) => l);
    at = 0;
    let i = 0;
    hits.innerHTML = groups.map(([g, l]) => `<div role="group" aria-label="${esc(g)}"><h3 aria-hidden="true">${esc(g)}</h3>${l.map(x => `<div role="option" id="hit${i++}" aria-selected="false" data-kind="${x.kind ?? ''}">${x.kind ? icon(x.kind, 'fi') : `<i class="${x.on ? 'on' : ''}"></i>`}<span><b>${lit(x.name, x.m?.at)}</b>${x.sub ? `<small>${mid(x.sub, x.sub.length - Math.max(x.sub.lastIndexOf('\\'), x.sub.lastIndexOf('/')))}</small>` : ''}</span>${side(x)}${x.key ? `<span class="keys">${kbd(x.key)}</span>` : ''}</div>`).join('')}</div>`).join('')
      || `<p>${page && pages ? `이 문서는 ${pages}${unit === '쪽' ? '쪽' : '장'}까지 있습니다` : `'${esc(q)}'에 맞는 문서나 기능이 없습니다`}</p>`;
    mark();
  };
  const run = i => { if (!list[i]) return; box.close(); list[i].run(); };
  const idx = e => +(e.target.closest('[role=option]')?.id.slice(3) ?? -1);
  input.oninput = draw;
  input.onkeydown = e => {
    const by = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
    if (by && list.length) { at = Math.abs(by) > 1 ? clamp(at + by, 0, list.length - 1) : (at + by + list.length) % list.length; mark(); }
    else if (e.key === 'Enter' && !e.isComposing) run(at);
    else return;
    e.preventDefault();
  };
  hits.onpointermove = e => { const i = idx(e); if (i >= 0 && i !== at && (e.movementX || e.movementY)) { at = i; $('[aria-selected=true]', hits).ariaSelected = 'false'; $(`#hit${i}`, hits).ariaSelected = 'true'; } };
  hits.onclick = e => { const i = idx(e); if (i >= 0) run(i); };
  draw();
}

// ───────── 단축키 (F1) ─────────
const keyList = () => {
  const own = (cur?.view?.keys ?? []).map(([key, name]) => ({ group: '이 문서', key, name }));
  return Object.entries(Object.groupBy([...own, ...commands().filter(c => c.key)], c => c.group));
};
const keyHtml = (q = '') => keyList().map(([g, l]) => [g, q ? l.map(c => ({ ...c, m: match(q, c.name, `${g} ${c.key} ${caps(c.key).join(' ')}`) })).filter(c => c.m) : l]).filter(([, l]) => l.length)
  .map(([g, l]) => `<section><h3>${esc(g)}</h3><dl>${l.map(c => `<div><dt>${lit(c.name, c.m?.at)}</dt><dd>${[c.key, ...(c.also ?? []).filter(k => !k.endsWith('=')).slice(0, 1)].map(kbd).join('<span>또는</span>')}</dd></div>`).join('')}</dl></section>`).join('');
export function help() {
  if (!open('help', '단축키', `<label class="ask">${icon('find')}<input type="text" placeholder="기능이나 키로 찾기" aria-label="단축키 찾기" spellcheck="false" autocomplete="off" autofocus></label><div class="body" tabindex="0" aria-label="단축키 목록"></div><footer><span>기능 이름을 알면 Ctrl+K로도 바로 쓸 수 있습니다</span><button class="btn">인쇄</button></footer>`)) return;
  const input = $('input', box), body = $('.body', box);
  input.oninput = () => { const q = input.value.trim(), l = keyHtml(q); body.innerHTML = l ? `<div>${l}</div>` : `<p>'${esc(q)}'에 맞는 단축키가 없습니다</p>`; body.scrollTop = 0; };
  input.oninput();
  $('.btn', box).onclick = printKeys;
}
const printKeys = () => print({ name: 'BetterMS 단축키', view: { print: () => ({
  css: '@page{size:A4;margin:16mm} .keys-print{columns:2;column-gap:12mm;font:10pt/1.5 Pretendard,sans-serif} .keys-print h1{column-span:all;margin:0 0 6mm;font-size:15pt} .keys-print dd span{margin:0 1mm 0 2mm} .keys-print h3{margin:0 0 1mm;font-size:10pt} .keys-print section{break-inside:avoid;margin-bottom:6mm} .keys-print dl{margin:0} .keys-print dl>div{display:flex;justify-content:space-between;gap:4mm;padding:1mm 0;border-top:.2mm solid #bbb} .keys-print dd{margin:0;white-space:nowrap} .keys-print kbd{font:inherit;font-size:9pt;border:.2mm solid #888;border-radius:1mm;padding:0 1.4mm;margin-left:1mm;background:none;color:#000}',
  html: `<div class="keys-print"><h1>BetterMS 단축키</h1>${keyHtml()}</div>`,
}) } });

// ───────── 설정 (Ctrl+,) ─────────
const THEMES = [['system', '시스템 설정에 맞춤'], ['light', '밝게'], ['dark', '어둡게']];
const TONES = [['white', '흰색'], ['sepia', '미색'], ['grey', '회색'], ['dark', '어둡게']];
export function settings() {
  const pick = (name, all, cls = 'seg') => `<div class="${cls}" role="radiogroup" aria-labelledby="set-${name}">${all.map(([v, label, more = '']) => `<label${cls === 'tones' ? ` data-tone="${v}"` : ''}>${more}<input type="radio" name="${name}" value="${v}"${String(prefs[name]) === String(v) ? ' checked' : ''}><span>${label}</span></label>`).join('')}</div>`;
  const check = (name, label, sub) => `<label class="line"><span><b>${label}</b><small>${sub}</small></span><input type="checkbox" name="${name}"${prefs[name] ? ' checked' : ''}></label>`;
  if (!open('settings', '설정', `<form>
    <div class="line"><b id="set-theme">화면</b>${pick('theme', [['system', '시스템'], ...THEMES.slice(1)])}</div>
    <div class="line"><span><b id="set-tone">종이 색</b><small>문서의 바탕색만 바꿉니다. 파일은 그대로입니다.</small></span>${pick('tone', TONES.map(([v, l]) => [v, l, '<i aria-hidden="true"></i>']), 'tones')}</div>
    <div class="line"><span><b id="set-ui">화면 크기</b><small>탭과 단추, 글자를 함께 키웁니다</small></span>${pick('ui', [.9, 1, 1.15, 1.3, 1.5].map(v => [v, `${Math.round(v * 100)}%`]))}</div>
    ${check('restore', '시작할 때 지난번 문서 자동으로 열기', '파일을 골라 시작하면 그 파일만 엽니다')}
    ${check('reload', '바뀐 파일 자동으로 다시 불러오기', '끄면 바뀌었다고 알리기만 합니다')}
    <div class="line"><span><b>기억 지우기</b><small role="status">최근 문서와 문서마다 보던 자리를 지웁니다. 파일은 그대로 있습니다.</small></span><button type="button" class="btn">지우기</button></div>
  </form><footer>BetterMS${version ? ' ' + esc(version) : ''}<span>보기 전용. 문서를 고치거나 밖으로 보내지 않습니다.</span></footer>`)) return;
  $(':checked', box).focus();
  $('form', box).onchange = e => { const t = e.target; setPref(t.name, t.type === 'checkbox' ? t.checked : t.name === 'ui' ? +t.value : t.value); };
  const b = $('.btn', box), note = $('small[role=status]', box), was = note.textContent;
  let back;
  b.onclick = () => {
    if (back) { back(); back = null; } else back = forget();
    note.textContent = back ? '지웠습니다. 이 창을 닫기 전에는 되돌릴 수 있습니다.' : was;
    b.textContent = back ? '되돌리기' : '지우기';
    if (!cur) drawStart();
    b.focus();
  };
}

export const lookMenu = () => [
  { head: '화면' },
  ...THEMES.map(([k, name]) => ({ name, on: prefs.theme === k, run: () => setPref('theme', k) })),
  { head: '종이 색' },
  ...TONES.map(([k, name]) => ({ name, on: prefs.tone === k, run: () => setPref('tone', k) })),
  null,
  { name: '설정', key: 'Ctrl+,', run: settings },
];

// ───────── 문서 정보 (Ctrl+I) ─────────
const FORMATS = { docx: 'Word 문서', xlsx: 'Excel 통합 문서', pptx: 'PowerPoint 프레젠테이션', hwp: '한글 문서', pdf: 'PDF 문서', image: '이미지', text: '텍스트' };
const time = t => new Intl.DateTimeFormat('ko', { dateStyle: 'long', timeStyle: 'short' }).format(t);
/** 문서에 적힌 시각(2026-12-24T03:00:00Z)은 이 PC의 시각으로 바꿔 보인다. */
const human = v => /^\d{4}-\d\d-\d\dT/.test(v) && !isNaN(Date.parse(v)) ? time(Date.parse(v)) : v;
export function info(d) {
  const ext = /\.([^.]+)$/.exec(d.name)?.[1].toLowerCase() ?? '', facts = d.view?.facts?.() ?? [];
  const file = [
    ['형식', `${/^[ct]sv$/.test(ext) ? '표 데이터' : FORMATS[d.kind]}${ext ? ` (.${ext})` : ''}`],
    ...(d.stamp ? [['크기', size(d.stamp[1])], ['저장한 때', time(d.stamp[0])]] : []),
    ['위치', dirOf(d.path)],
  ];
  const rows = l => `<dl>${l.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd${k === '위치' ? ' class="path"' : ''}>${esc(human(String(v)))}</dd></div>`).join('')}</dl>`;
  const part = (name, l) => l.length ? `<section><h3>${name}</h3>${rows(l)}</section>` : '';
  if (!open('info', '문서 정보', `<div class="body"><div class="top" data-kind="${esc(d.kind)}">${icon(d.kind, 'fi')}<b>${esc(d.name)}</b></div>
    ${facts.some(f => f[2]) ? `<div class="warn" role="note">${rows(facts.filter(f => f[2]))}</div>` : ''}
    ${part('파일', file)}${part('내용', facts.filter(f => !f[2]))}${part('문서에 적힌 정보', d.info ?? [])}
    </div><footer><button class="btn path">경로 복사</button>${native ? '<button class="btn reveal">폴더에서 보기</button><button class="btn launch">다른 앱으로 열기</button>' : ''}</footer>`)) return;
  box.focus();
  const on = (c, f) => { const b = $(c, box); if (b) b.onclick = () => { box.close(); f(); }; };
  on('.path', () => copyText(d.path, '경로를 복사했습니다'));
  on('.reveal', () => win('reveal', { path: d.path }));
  on('.launch', () => win('launch', { path: d.path }));
}

// ───────── 같은 폴더의 파일 (Ctrl+Shift+E) ─────────
const side = $('#folder'), names = new Intl.Collator('ko', { numeric: true }).compare;
let dir = '', files = [], turn = 0;
async function read(path) {
  const l = (await api('folder', { path })).files.map(f => ({ ...f, name: f.name.normalize('NFC') }));
  return l.sort(prefs.order === 't' ? (a, b) => b.t - a.t : (a, b) => names(a.name, b.name));
}
/** 목록을 켜고 끈다. 켠 채로 두면 다음에도 켜져 있다. */
export function folder() {
  setPref('folder', !prefs.folder);
  dir = '';
  follow(cur, true);
  if (!prefs.folder) focus();
}
/** 보는 문서를 따라 목록을 바꾸고 표시한다. app.js가 화면을 바꿀 때마다 부른다. */
export async function follow(d, enter) {
  side.hidden = !d || !prefs.folder;
  // 감춘 사이에 바뀔 수 있으므로 다시 보일 때 새로 읽는다.
  if (side.hidden) return void (dir = '');
  const at = dirOf(d.path), me = ++turn;
  if (at !== dir) {
    dir = at;
    let l;
    try { l = await read(d.path); } catch (e) { l = []; toast(e.message); }
    if (me !== turn && at !== dir) return;
    files = l;
    enter ||= side.contains(document.activeElement);
    frame();
  }
  mark(cur, enter);
}
/** 보이는 폴더를 다시 읽은 목록이 달라졌으면 바꿔 그린다. */
function fresh(l) {
  if (side.hidden || !$('ul', side) || JSON.stringify(l) === JSON.stringify(files)) return;
  files = l;
  list();
}
// 다른 프로그램에서 파일을 만들거나 지우고 돌아왔을 때
addEventListener('focus', async () => {
  const at = dir, l = !side.hidden && await read(cur.path).catch(() => null);
  if (l && at === dir) fresh(l);
});
function frame() {
  side.innerHTML = `<header><h2 title="${esc(dir)}">${esc(dir.split(/[\\/]/).pop() || dir)}</h2><button class="ib" aria-label="파일 목록 닫기" title="닫기 (Ctrl+Shift+E)">${icon('x')}</button></header>
    <div class="tools"><input type="text" placeholder="이름으로 찾기" aria-label="이 폴더에서 찾기" spellcheck="false" autocomplete="off"><div class="seg" role="radiogroup" aria-label="차례">${[['name', '이름'], ['t', '날짜']].map(([v, l]) => `<label><input type="radio" name="order" value="${v}"${(prefs.order ?? 'name') === v ? ' checked' : ''}><span>${l}</span></label>`).join('')}</div></div>
    <ul></ul>`;
  $('header .ib', side).onclick = folder;
  $('.tools input', side).oninput = list;
  $('.seg', side).onchange = async e => { setPref('order', e.target.value); files = await read(cur.path).catch(() => files); list(); };
  list();
}
const short = new Intl.DateTimeFormat('ko', { year: '2-digit', month: 'numeric', day: 'numeric' });
function list() {
  const q = $('.tools input', side).value.trim(), ul = $('ul', side), on = ul.contains(document.activeElement);
  ul.innerHTML = files.map((f, i) => ({ f, i, m: q ? match(q, f.name) : {} })).filter(x => x.m).map(({ f, i, m }) => `<li><button data-i="${i}" data-kind="${esc(f.kind)}" title="${esc(f.name)}" tabindex="-1">${icon(f.kind, 'fi')}<span>${mid(f.name, undefined, m.at)}<small>${short.format(f.t)}<span>${size(f.size)}</span></small></span></button></li>`).join('')
    || `<li class="none">${q ? '맞는 파일이 없습니다' : '열 수 있는 파일이 없습니다'}</li>`;
  mark(cur, on);
}
function mark(d, enter) {
  $('[aria-current]', side)?.removeAttribute('aria-current');
  const all = side.querySelectorAll('ul button'), b = d && dirOf(d.path) === dir && [...all].find(b => files[b.dataset.i].name === d.name);
  if (b) { b.ariaCurrent = 'true'; b.scrollIntoView({ block: 'nearest' }); }
  if (!$('ul button[tabindex="0"]', side)?.contains(document.activeElement)) roving(b || all[0]);
  if (enter) (b || $('.tools input', side))?.focus();
}
function roving(b) {
  side.querySelectorAll('ul [tabindex="0"]').forEach(x => { x.tabIndex = -1; });
  if (b) b.tabIndex = 0;
}
const peek = b => openPath(files[b.dataset.i].path, null, { peek: true, back: files.findIndex(f => f.name === cur?.name) > b.dataset.i });
/** 미리 보기가 아니라 보통 탭으로 열고 문서로 간다. */
const settled = b => { document.activeElement.blur(); openPath(files[b.dataset.i].path); };
let later;
side.onclick = e => { const b = e.target.closest('ul button'); if (b) { roving(b); peek(b); } };
side.ondblclick = e => { const b = e.target.closest('ul button'); if (b) settled(b); };
side.onkeydown = e => {
  if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
  const all = [...side.querySelectorAll('ul button')], i = all.indexOf(document.activeElement), find = $('.tools input', side);
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, ...(i >= 0 && { Home: 0, End: all.length - 1, PageDown: Math.min(i + 10, all.length - 1), PageUp: Math.max(i - 10, 0) }) }[e.key];
  if (to != null && !e.target.matches('[type=radio]')) {
    const b = all[to];
    if (!b) return void (to < 0 && i >= 0 && find.focus());
    roving(b);
    b.focus();
    // 빠르게 지나가는 파일은 읽지 않는다. 그사이 목록을 떠났어도 읽지 않는다.
    clearTimeout(later);
    later = setTimeout(() => { if (b === document.activeElement) peek(b); }, 160);
  }
  else if (e.key === 'Enter' && i >= 0) { clearTimeout(later); settled(all[i]); }
  else if (e.key === 'Enter' && e.target === find && all[0]) settled(all[0]);
  else if (e.key === 'Escape') { if (find.value) { find.value = ''; list(); } else focus(); }
  else return;
  e.preventDefault();
};

/** 같은 폴더의 앞뒤 파일로. 키를 누르고 있으면 밀린 만큼 한 번에 건너뛴다. */
let want = 0, going = false;
export async function neighbor(by) {
  want += by;
  if (going) return;
  going = true;
  try {
    while (want && cur) {
      const n = want, at = dir, l = await read(cur.path), i = l.findIndex(f => f.name === cur.name), to = l[clamp(i + n, 0, l.length - 1)];
      want -= n;
      if (at === dir) fresh(l);
      if (!to || to.name === cur.name) { toast(n > 0 ? '폴더의 마지막 파일입니다' : '폴더의 첫 파일입니다', { key: 'neighbor' }); want = 0; }
      else { await openPath(to.path, null, { peek: true, back: n < 0 }); if (side.contains(document.activeElement)) mark(cur, true); await sleep(90); }
    }
  } catch (e) { toast(e.message); }
  want = 0;
  going = false;
}
