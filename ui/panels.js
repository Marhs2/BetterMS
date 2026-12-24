// 앱 위에 잠깐 뜨는 창들: 검색(Ctrl+K), 단축키(F1), 설정, 문서 정보, 폴더.
import { $, esc, api, toast, prefs, setPref } from '/base.js';
import { commands, cur, docs, recent, show, openPath } from '/app.js';

const box = $('#panel');
/** 가운데 뜨는 창. 바깥을 누르거나 Esc로 닫힌다. */
function open(cls, label, html) {
  box.className = cls;
  box.ariaLabel = label;
  box.innerHTML = html;
  if (!box.open) box.showModal();
  return box;
}
box.onclick = e => { if (e.target === box) box.close(); };

export function palette() {
  open('palette', '검색', `<input type="text" placeholder="열린 문서, 최근 문서, 기능 검색" aria-label="검색" spellcheck="false" role="combobox" aria-expanded="true" aria-controls="hits"><ul id="hits" role="listbox"></ul>`);
  const input = $('input', box), ul = $('ul', box);
  const all = [
    ...docs.map(d => ({ name: d.name, sub: '열린 문서', run: () => show(d) })),
    ...recent().filter(r => !docs.some(d => d.path === r.path)).map(r => ({ name: r.name, sub: '최근 문서', run: () => openPath(r.path) })),
    ...commands().filter(c => c.run && !c.off && c.key !== 'Ctrl+K').map(c => ({ name: c.name, sub: c.key ?? c.group, run: c.run })),
  ];
  let list = [], at = 0;
  const mark = () => [...ul.children].forEach((li, i) => { li.ariaSelected = i === at; if (i === at) { li.scrollIntoView({ block: 'nearest' }); input.setAttribute('aria-activedescendant', li.id); } });
  const draw = () => {
    const q = input.value.trim().toLowerCase();
    list = all.filter(x => x.name.toLowerCase().includes(q)).slice(0, 60);
    at = 0;
    ul.innerHTML = list.map((x, i) => `<li role="option" id="hit${i}"><span>${esc(x.name)}</span><small>${esc(x.sub)}</small></li>`).join('') || '<li class="none">맞는 것이 없습니다</li>';
    mark();
  };
  const run = i => { box.close(); list[i]?.run(); };
  input.oninput = draw;
  input.onkeydown = e => {
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (by) { at = (at + by + list.length) % list.length; mark(); }
    else if (e.key === 'Enter' && !e.isComposing) run(at);
    else return;
    e.preventDefault();
  };
  ul.onclick = e => { const li = e.target.closest('[role=option]'); if (li) run([...ul.children].indexOf(li)); };
  draw();
}

export function help() {
  const by = Object.groupBy([...commands().filter(c => c.key), ...(cur?.view?.keys ?? []).map(([key, name]) => ({ group: '이 문서', key, name }))], c => c.group);
  open('help', '단축키', `<h2>단축키</h2><div>${Object.entries(by).map(([g, l]) => `<section><h3>${esc(g)}</h3><dl>${l.map(c => `<div><dt>${esc(c.name)}</dt><dd><kbd>${esc(c.key)}</kbd></dd></div>`).join('')}</dl></section>`).join('')}</div>`);
}

export function settings() {
  toast('설정은 오른쪽 위 보기 단추에 있습니다');
}

export function info(d) {
  open('info', '문서 정보', `<h2>${esc(d.name)}</h2><dl>${[['경로', d.path], ...(d.info ?? [])].map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join('')}</dl>`);
}

const files = async d => (await api('folder', { path: d.path })).files.sort((a, b) => a.name.localeCompare(b.name, 'ko', { numeric: true }));
export async function folder(d) {
  const list = await files(d).catch(e => toast(e.message));
  if (!list) return;
  open('folder', '같은 폴더의 파일', `<h2>같은 폴더의 파일</h2><ul>${list.map(f => `<li><button${f.path === d.path ? ' aria-current="true"' : ''}>${esc(f.name)}</button></li>`).join('')}</ul>`);
  box.querySelectorAll('ul button').forEach((b, i) => { b.onclick = () => { box.close(); openPath(list[i].path); }; });
}
export async function neighbor(d, by) {
  const list = await files(d).catch(e => toast(e.message));
  const to = list?.[list.findIndex(f => f.path === d.path) + by];
  if (to) openPath(to.path); else if (list) toast(by > 0 ? '폴더의 마지막 파일입니다' : '폴더의 첫 파일입니다', { key: 'neighbor' });
}

export const lookMenu = () => [
  { head: '화면' },
  ...[['system', '시스템 설정에 맞춤'], ['light', '밝게'], ['dark', '어둡게']].map(([k, name]) => ({ name, on: prefs.theme === k, run: () => setPref('theme', k) })),
  { head: '종이 색' },
  ...[['white', '흰색'], ['sepia', '미색'], ['grey', '회색'], ['dark', '어둡게']].map(([k, name]) => ({ name, on: prefs.tone === k, run: () => setPref('tone', k) })),
];
