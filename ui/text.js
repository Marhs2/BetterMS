// 텍스트와 코드: 줄 번호, 줄 바꿈, 인코딩, JSON 정리, 뒤에 덧붙는 로그. Markdown은 읽기 모양(md.js)으로도 보여준다.
import { $, esc, icon, clamp, zoomStop, perFrame, api, menu, link, prefs, setPref, toast, combo } from '/base.js';
import { reload, openPath } from '/app.js';
import { domFind, searcher, around, lower, ticks, grown } from '/find.js';
import { markdown } from '/md.js';
import { print } from '/print.js';

/** 한 덩어리에 싣는 줄 수와 글자 수. 화면 밖의 덩어리는 브라우저가 배치하지 않는다. */
const ROWS = 200, LONG = 10000;
/** 사람이 읽으려고 쓴 글인가. 나머지(코드, 로그, 설정, JSON)는 고정폭 글꼴과 줄 번호로 시작한다. */
const PROSE = /\.(txt|text|md|markdown|srt|smi)$|^[^.]+$/i;
const ENCODINGS = [['UTF-8', '유니코드 (UTF-8)'], ['EUC-KR', '한국어 (CP949, EUC-KR)'], ['UTF-16LE', '유니코드 (UTF-16 LE)'], ['UTF-16BE', '유니코드 (UTF-16 BE)'], ['Shift_JIS', '일본어 (Shift_JIS)'], ['EUC-JP', '일본어 (EUC-JP)'], ['gb18030', '중국어 간체 (GB18030)'], ['Big5', '중국어 번체 (Big5)'], ['windows-1252', '서유럽 (Windows-1252)']];
const num = n => n.toLocaleString();
export const size = n => n < 1024 ? `${n}바이트` : n < 2 ** 20 ? `${(n / 1024).toFixed(1)}KB` : n < 2 ** 30 ? `${(n / 2 ** 20).toFixed(n < 1e8 ? 1 : 0)}MB` : `${(n / 2 ** 30).toFixed(1)}GB`;

export function textView(el, v, d) {
  const md = /\.(md|markdown)$/i.test(d.name) && !v.cut && v.text.length < 1e6;
  return md && !d.more?.raw ? readView(el, v, d) : sourceView(el, v, d, md);
}

/** 종이와 확대 단추. 원문 보기와 읽기 모양이 함께 쓴다. keep(): 배치가 바뀌어도 보던 줄을 지키는 함수를 돌려준다. */
function paper(el, v, html, { keep, commands }) {
  el.innerHTML = `<div class="scroll" tabindex="0" role="region" aria-label="${esc(v.name)}">${html}</div><div class="dock"><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="원래 크기 (Ctrl+0)">100%</button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button></div>`;
  const sc = $('.scroll', el), root = $('.txt', el);
  const view = {
    sc, root, el, z: 1,
    setZoom: to => {
      const back = keep();
      // 브라우저가 한 요소에 허락하는 높이를 넘으면 문서의 끝을 볼 수 없으므로 그 전에 멈춘다. 줄이 바뀌면 높이는 배율의 제곱만큼 는다.
      view.z = clamp(to, .5, clamp(view.z * Math.sqrt(3.2e7 / root.offsetHeight), 1, 4));
      root.style.setProperty('--z', view.z);
      $('.z', el).textContent = Math.round(view.z * 100) + '%';
      back();
    },
    zoom: d => view.setZoom(d ? zoomStop(view.z, d) : 1),
    zoomBy: k => view.setZoom(view.z * k),
    focus: () => sc.focus({ preventScroll: true }),
    away: () => sc.scrollTop > sc.clientHeight,
    top: () => { sc.scrollTop = 0; },
    commands,
    menu: () => [...(view.goto ? [{ name: '줄로 이동', key: 'Ctrl+G', run: view.goto }] : []), ...commands()],
  };
  $('.in', el).onclick = () => view.zoom(1);
  $('.out', el).onclick = () => view.zoom(-1);
  $('.z', el).onclick = () => view.zoom(0);
  return view;
}

// ───────── 원문 ─────────
function sourceView(el, v, d, md) {
  const kind = PROSE.test(d.name) ? 'prose' : 'code', tail = v.cut?.[0] > 0;
  const look = () => ({ ...(kind === 'prose' ? { wrap: true, nums: false, mono: false } : { wrap: true, nums: true, mono: true }), ...prefs[kind] });
  let text = v.text;
  /** 줄마다 시작하는 자리 */
  const starts = [];
  /** 덩어리: { at, end, rows, tall, el, nums, full } */
  const parts = [], seen = new Set();
  const view = paper(el, v, '<pre class="txt"></pre>', {
    keep: () => { const p = topAt(); return () => { if (p) reveal(p.i, p.dy); }; },
    commands: () => [
      { name: '줄 바꿈', key: 'Alt+Z', on: look().wrap, run: () => set('wrap') },
      { name: '줄 번호', on: look().nums && !tail, off: tail, run: () => set('nums') },
      { name: '고정폭 글꼴', on: look().mono, run: () => set('mono') },
      ...(json ? [{ name: d.more?.pretty ? 'JSON 원래 모양으로 보기' : 'JSON 정리해서 보기', key: 'Ctrl+U', run: tidy }] : []),
      ...(md ? [{ name: '읽기 모양으로 보기', key: 'Ctrl+U', run: () => reload(d, { raw: false }) }] : []),
      { name: `글자가 깨져 보일 때: 인코딩 바꾸기 (지금 ${v.encoding})`, run: encodings },
    ],
  });
  const { sc, root: pre } = view;

  // ───────── 싣기 ─────────
  const lineAt = i => lower(starts.length, k => starts[k] > i);
  const partAt = i => parts[clamp(lower(parts.length, k => parts[k].at > i) - 1, 0, parts.length - 1)];
  /** 글의 [a, b)를 덩어리 끝에 붙인다. 줄 번호가 있으면 줄마다 요소를 만든다. */
  const fill = (p, a, b) => {
    if (!p.nums) return p.el.append(text.slice(a, b));
    for (const s of text.slice(a, b).split(/(?<=\n)/)) {
      const fresh = !a || text[a - 1] === '\n';
      if (!fresh && a > p.at) p.el.lastChild.append(s);
      else {
        const e = document.createElement('span');
        e.textContent = s;
        if (fresh) e.dataset.n = lineAt(a);
        p.el.append(e);
      }
      a += s.length;
    }
  };
  /** 아직 싣지 않은 글을 덩어리로 나눠 싣는다. */
  const lay = () => {
    const box = document.createDocumentFragment();
    let p = parts.at(-1), a = p?.end ?? 0, nl = -1;
    while (a < text.length) {
      if (!p || p.full) {
        p = { at: a, end: a, rows: 0, tall: 0, el: document.createElement('div') };
        p.el.chunk = p;
        parts.push(p);
        box.append(p.el);
      }
      const from = a;
      while (!p.full && a < text.length) {
        if (nl < a) nl = (text.indexOf('\n', a) + 1 || text.length) - 1;
        let e = nl + 1;
        if (e - p.at > LONG) {
          p.full = true;
          if (a > p.at) break;
          // 아주 긴 한 줄은 잘라 싣는다. 짝을 이루는 글자의 중간은 피한다.
          e = a + LONG;
          while (/[\udc00-\udfff\u0300-\u036f\u1160-\u11ff\u200d\ufe0f]/.test(text[e]) && e > a + LONG - 50) e--;
        }
        if (!a || text[a - 1] === '\n') starts.push(a);
        p.rows++;
        p.tall += Math.ceil((e - a) / 100);
        if (p.rows >= ROWS) p.full = true;
        a = e;
      }
      p.end = a;
      fill(p, from, a);
      p.el.style.setProperty('--n', p.rows);
      p.el.style.setProperty('--r', p.tall);
    }
    pre.append(box);
    pre.style.setProperty('--g', String(starts.length).length + 'ch');
  };
  /** 줄 번호는 보이는 덩어리에만 만든다. */
  const count = p => {
    if (!look().nums || tail || p.nums) return;
    // 모두 고른 뒤 스크롤해도 고른 끝이 풀리지 않게 한다.
    const s = getSelection(), [a, b] = ['anchor', 'focus'].map(k => p.el.contains(s[k + 'Node']) ? offset(s[k + 'Node'], s[k + 'Offset']) : null);
    p.nums = true;
    p.el.textContent = '';
    fill(p, p.at, p.end);
    if (a != null || b != null) s.setBaseAndExtent(...(a != null ? spot(a, a === p.end) : [s.anchorNode, s.anchorOffset]), ...(b != null ? spot(b, b === p.end) : [s.focusNode, s.focusOffset]));
  };
  const show = p => { seen.add(p); count(p); };
  pre.addEventListener('contentvisibilityautostatechange', e => {
    const p = e.target.chunk;
    if (!p) return;
    if (e.skipped) seen.delete(p); else show(p);
    if (hits) paint();
    if (all) tint();
  });

  // ───────── 자리 ─────────
  /** 글의 자리 → [글자 요소, 그 안의 자리]. end면 앞 요소의 끝을 고른다. */
  const spot = (i, end) => {
    const p = partAt(end ? Math.max(0, i - 1) : i);
    let k = i - p.at, t;
    for (const w = document.createTreeWalker(p.el, NodeFilter.SHOW_TEXT); w.nextNode(); k -= t.length) {
      t = w.currentNode;
      if (end ? k <= t.length : k < t.length) return [t, k];
    }
    return [t, t.length];
  };
  const range = (a, b) => { const r = document.createRange(); r.setStart(...spot(a)); r.setEnd(...spot(b, true)); return r; };
  /** 화면의 자리 → 글의 자리 */
  const offset = (n, o) => {
    if (n === pre) return parts[o]?.at ?? text.length;
    if (!pre.contains(n)) return null;
    let b = n;
    while (b.parentNode !== pre) b = b.parentNode;
    const r = document.createRange();
    r.setStart(b, 0);
    r.setEnd(n, o);
    return b.chunk.at + r.toString().length;
  };
  let held = null;
  /** 화면 밖이라 배치하지 않은 덩어리를 배치하게 한다. */
  const hold = p => {
    if (held === p || seen.has(p)) return;
    if (held) held.el.style.contentVisibility = '';
    held = p;
    p.el.style.contentVisibility = 'visible';
    show(p);
  };
  /** 글의 i번째 자리를 화면 위에서 y만큼 아래에 둔다. */
  const reveal = (i, y) => {
    if (!parts.length) return;
    i = clamp(i, 0, text.length - 1);
    const move = () => { hold(partAt(i)); const r = range(i, i + 1).getClientRects()[0]; if (r) sc.scrollTop += r.top - sc.getBoundingClientRect().top - y; };
    move();
    // 둘레의 덩어리가 짐작한 높이와 달랐으면 한 번 더 맞춘다.
    const top = sc.scrollTop;
    requestAnimationFrame(() => { if (Math.abs(sc.scrollTop - top) < sc.clientHeight / 2) move(); });
  };
  /** 화면 맨 윗줄: { i: 글의 자리, dy: 화면 위에서 떨어진 거리 } */
  const topAt = () => {
    const s = sc.getBoundingClientRect(), b = pre.getBoundingClientRect();
    if (!s.height || b.top > s.top || !parts.length) return null;
    const x = Math.max(b.left, s.left) + parseFloat(getComputedStyle(parts[0].el).paddingLeft) + 60;
    let i = null;
    // 좁은 칸에서는 찾기 상자가 맨 윗줄을 덮을 수 있어 그 아래도 본다.
    for (const y of [2, 70, 530]) { const c = i == null && document.caretPositionFromPoint(x, s.top + y); if (c) i = offset(c.offsetNode, c.offset); }
    if (i == null) return null;
    const r = range(Math.min(i, text.length - 1), Math.min(i, text.length - 1) + 1).getClientRects()[0];
    return r && { i, dy: r.top - s.top };
  };
  const ended = () => sc.scrollHeight > sc.clientHeight && sc.scrollHeight - sc.scrollTop - sc.clientHeight < 4;
  const bottom = () => {
    if (parts.length) hold(parts.at(-1));
    sc.scrollTop = sc.scrollHeight;
    requestAnimationFrame(() => { sc.scrollTop = sc.scrollHeight; });
  };

  // ───────── 보기 ─────────
  const dress = () => {
    const l = look();
    pre.className = `txt ${kind}${l.wrap ? '' : ' run'}${l.mono ? ' mono' : ''}${l.nums && !tail ? ' nums' : ''}`;
    seen.forEach(count);
  };
  const set = k => {
    const p = topAt();
    setPref(kind, { ...prefs[kind], [k]: !look()[k] });
    dress();
    if (p) reveal(p.i, p.dy);
    ticks();
  };
  /** 누른 단추 아래나, 단추가 없으면 문서 위쪽 가운데에 띄운다. */
  const encodings = e => {
    const r = sc.getBoundingClientRect();
    menu([
      { head: '글자가 깨져 보일 때 고르세요' },
      { name: '자동으로 알아내기', on: !d.more?.encoding, run: () => reload(d, { encoding: null }) },
      ...ENCODINGS.map(([k, name]) => ({ name, on: d.more?.encoding === k, run: () => reload(d, { encoding: k }) })),
    ], e?.currentTarget ? e : { clientX: r.left + r.width / 2 - 120, clientY: r.top + 60 });
  };
  const tidy = async () => {
    // 줄이 모두 달라지므로 처음부터 보여준다.
    if (await reload(d, { pretty: !d.more?.pretty })) d.view.top();
  };

  dress();
  lay();
  const json = /^\s*[[{]/.test(text) && /[\]}]\s*$/.test(text.slice(-99)) && (/\.json$/i.test(d.name) || starts.length < 4);
  const tells = [
    !text && ['빈 파일입니다.'],
    v.cut && [d.more?.pretty ? `정리한 글이 길어 ${tail ? '끝' : '앞'}부분만 보입니다.` : `파일이 커서 ${tail ? '끝' : '앞'}부분만 보입니다 (전체 ${size(v.size)} 가운데 ${size(v.cut[1] - v.cut[0])}).`, tail ? '앞부분 보기' : '끝부분 보기', async () => { if (await reload(d, { part: tail ? null : 'tail' })) tail ? d.view.top() : d.view.end(); }],
    v.bad && ['읽을 수 없는 글자가 있습니다. 글자가 깨져 보이면 인코딩을 바꿔 보세요.', '인코딩 바꾸기', encodings],
    json && !d.more?.pretty && starts.length < 4 && text.length > 400 && ['한 줄로 이어 쓴 JSON입니다.', '정리해서 보기', tidy],
    d.more?.pretty && ['읽기 좋게 줄을 나눈 모습입니다. 파일은 그대로입니다.', '원래 모양으로', tidy],
  ].filter(Boolean);
  for (const [say, name, run] of tells.reverse()) {
    const t = document.createElement('div');
    t.className = 'tell';
    t.innerHTML = `<span>${esc(say)}</span>${name ? `<button>${esc(name)}</button>` : ''}`;
    if (run) $('button', t).onclick = run;
    sc.prepend(t);
  }

  // ───────── 줄로 이동 ─────────
  const n = Object.assign(document.createElement('button'), { className: 'n', title: '줄로 이동 (Ctrl+G)' });
  const track = perFrame(() => {
    const p = topAt();
    n.textContent = tail ? '끝부분' : `${num(p ? lineAt(p.i) : 1)} / ${num(starts.length)}${v.cut ? '+' : ''}줄`;
  });
  if (parts.length) $('.dock', el).append(n);
  sc.addEventListener('scroll', track, { passive: true });
  track();
  if (!tail && parts.length) view.goto = () => {
    if (!n.isConnected) return;
    const i = Object.assign(document.createElement('input'), { className: 'n', inputMode: 'numeric', value: p0(), ariaLabel: `이동할 줄 번호 (1~${starts.length})` });
    let done = false;
    const end = ok => { if (done) return; done = true; const to = parseInt(i.value.replaceAll(',', '')); i.replaceWith(n); if (ok && to) goLine(to); view.focus(); };
    n.replaceWith(i);
    i.select();
    i.onkeydown = e => { if (e.key === 'Enter') end(true); else if (e.key === 'Escape') end(false); else return; e.preventDefault(); e.stopPropagation(); };
    i.onblur = () => end(false);
  };
  const p0 = () => { const p = topAt(); return p ? lineAt(p.i) : 1; };
  const goLine = to => {
    if (to > starts.length) toast(`마지막 줄은 ${num(starts.length)}줄입니다`, { key: 'line' });
    to = clamp(to, 1, starts.length);
    const a = starts[to - 1], b = Math.min((starts[to] ?? text.length + 1) - 1, a + LONG);
    reveal(a, sc.clientHeight * .3);
    // 찾아간 줄을 잠깐 칠해 둔다.
    if (b > a) { CSS.highlights?.set('line', new Highlight(range(a, b))); clearTimeout(lit); lit = setTimeout(() => CSS.highlights?.delete('line'), 1600); }
  };
  let lit;
  n.onclick = () => view.goto?.();

  // 고른 글은 원문 그대로 복사한다. 화면이 나눠 실은 자리가 줄바꿈으로 섞이지 않는다.
  // 큰 글을 정말로 모두 고르면 브라우저가 고른 곳을 전부 배치하느라 멈춘다. 보이는 곳만 칠해 두고, 복사는 글에서 바로 한다.
  let all = false;
  const every = on => { all = on; getSelection().empty(); tint(); };
  const tint = () => { if (all) CSS.highlights?.set('all', new Highlight(...[...seen].map(p => range(p.at, p.end)))); else CSS.highlights?.delete('all'); };
  sc.addEventListener('keydown', e => {
    if (combo(e) === 'Ctrl+A' && parts.length > 50) { every(true); e.preventDefault(); }
    else if (e.key === 'Escape' && all) every(false);
  });
  sc.addEventListener('pointerdown', e => { if (all && !e.button) every(false); });
  sc.addEventListener('copy', e => {
    const s = getSelection();
    if (all) { e.clipboardData.setData('text/plain', text); e.preventDefault(); return; }
    if (s.isCollapsed || !s.rangeCount) return;
    const r = s.getRangeAt(0);
    if (!r.intersectsNode(pre)) return;
    const a = offset(r.startContainer, r.startOffset) ?? 0, b = offset(r.endContainer, r.endOffset) ?? text.length;
    e.clipboardData.setData('text/plain', text.slice(a, b));
    e.preventDefault();
  });

  // ───────── 찾기 ─────────
  // 26MB 로그도 화면에 실은 글자를 훑지 않고 글에서 바로 찾고, 보이는 덩어리만 칠한다.
  let hits = null, find = null, asked;
  const paint = () => {
    const h = new Highlight();
    for (const p of seen) for (let i = lower(hits.length, i => hits.at(i)[1] > p.at); i < hits.length && hits.at(i)[0] < p.end; i++) h.add(range(...hits.at(i)));
    CSS.highlights?.set('find', h);
  };
  view.find = {
    word: true,
    search(q, o) {
      asked = [q, o];
      hits = (find ??= searcher(text))(q, o);
      paint();
      // 글이 늘면 결과도 는다.
      return { get length() { return hits?.length ?? 0; }, at: i => { const [a, b] = hits.at(i); return { where: '', spot: tail ? undefined : `${num(lineAt(a))}줄`, ...around(text, a, b) }; } };
    },
    near: () => { const t = topAt()?.i ?? 0; return lower(hits.length, i => hits.at(i)[0] >= t) % hits.length; },
    show(i, still) {
      const [a, b] = hits.at(i), s = sc.getBoundingClientRect();
      hold(partAt(a));
      paint();
      const r = range(a, b), at = new Highlight(r);
      let k = r.getBoundingClientRect();
      if (k.top < s.top + 70 || k.bottom > s.bottom - 90) { reveal(a, s.height * .35); k = r.getBoundingClientRect(); }
      if (!still && (k.left < s.left + 20 || k.right > s.right - 20)) sc.scrollLeft += k.left - s.left - s.width / 2;
      at.priority = 1;
      CSS.highlights?.set('find-at', at);
    },
    rect: i => range(...hits.at(i)).getBoundingClientRect(),
    y(i) {
      const a = hits.at(i)[0], p = partAt(a), r = p.el.getBoundingClientRect();
      return (r.top - sc.getBoundingClientRect().top + sc.scrollTop + r.height * (a - p.at) / (p.end - p.at)) / sc.scrollHeight;
    },
    clear() { hits = null; CSS.highlights?.delete('find'); CSS.highlights?.delete('find-at'); },
  };

  return Object.assign(view, {
    /** 뒤에 덧붙은 글만 더 읽어 싣는다. 이어지지 않으면 false: 처음부터 다시 읽어야 한다. */
    grow: d.more?.pretty || v.cut && !tail ? null : async () => {
      // 빈 파일에 첫 글이 생기면 안내와 줄 번호가, 못 읽는 글자가 붙으면 인코딩이 달라진다. 쉬지 않고 쓰이는 기록일 수 있어 여기서 바로 다시 읽는다.
      if (!parts.length) return reload(d);
      const add = await api('more', { id: v.id }).catch(() => null);
      if (add == null || pre.offsetHeight > 3e7) return false;
      if (add.includes('\ufffd') && !text.includes('\ufffd')) return reload(d);
      const end = ended();
      text += add;
      find = null;
      lay();
      if (hits) { hits = (find = searcher(text))(...asked); paint(); grown(d); }
      if (end) bottom();
      track();
      return true;
    },
    end: bottom,
    state: () => { const p = topAt(); return { z: view.z, y: sc.scrollTop, x: sc.scrollLeft, at: p?.i, dy: p?.dy, end: ended(), form: form() }; },
    restore: s => {
      view.setZoom(s.z);
      if (s.form !== undefined && s.form !== form()) return;
      if (s.end) bottom();
      else if (s.at != null && parts.length) reveal(s.at, s.dy);
      else sc.scrollTop = s.y;
      sc.scrollLeft = s.x ?? 0;
    },
    print: sure => {
      if (starts.length > 30000 && sure !== true) return void toast(`${v.cut ? '보이는 부분만 인쇄합니다. ' : ''}${num(starts.length)}줄이라 종이로 ${num(Math.round(starts.length / 50))}쪽이 넘습니다`, { key: 'print', act: ['그래도 인쇄', () => print(d, true)] });
      const l = look(), cls = `txt ${kind}${l.mono ? ' mono' : ''}${l.nums && !tail ? ' nums' : ''}`;
      const html = l.nums && !tail ? starts.map((a, i) => `<span data-n="${i + 1}">${esc(text.slice(a, starts[i + 1] ?? text.length))}</span>`).join('') : esc(text);
      return { css: '@page{size:A4;margin:18mm}', html: `<pre class="${cls}" style="--g:${String(starts.length).length}ch"><div>${html}</div></pre>` };
    },
  });
  /** 같은 파일이라도 정리해서 본 모양이나 다른 쪽 끝에서는 자리가 맞지 않는다. */
  function form() { return `${d.more?.pretty ? 'p' : ''}${tail ? 't' : ''}`; }
}

// ───────── Markdown 읽기 모양 ─────────
function readView(el, v, d) {
  const dir = d.path.replace(/[^\\/]*$/, '');
  const local = u => { try { return decodeURI(u); } catch { return u; } };
  const plain = u => local(u.replace(/[?#].*$/s, ''));
  // 문서가 있는 폴더 안의 그림만 보여준다. 인터넷 그림은 불러오지 않는다 (읽었다는 사실이 밖으로 나간다).
  const pic = u => /^([a-z][a-z\d+.-]*:|[/\\#])/i.test(u) || u.includes('..') || u.includes('\\') ? null : `/m/${v.id}/${plain(u).split('/').map(encodeURIComponent).join('/')}`;
  const view = paper(el, v, `<article class="txt md">${markdown(v.text, pic) || '<p>빈 파일입니다.</p>'}</article>`, {
    keep: () => { const at = view.sc.scrollTop / Math.max(1, view.sc.scrollHeight); return () => { view.sc.scrollTop = at * view.sc.scrollHeight; }; },
    commands: () => [{ name: '원문 그대로 보기', key: 'Ctrl+U', run: () => reload(d, { raw: true }) }],
  });
  const { sc, root } = view, heads = [...root.querySelectorAll('[data-id]')];
  root.addEventListener('error', e => { if (e.target.nodeName === 'IMG') e.target.replaceWith(`[그림을 찾을 수 없습니다: ${e.target.alt || plain(e.target.getAttribute('src').split('/').pop())}]`); }, true);
  // 가운데 단추는 새 창에서 열려고 하므로 막는다.
  root.addEventListener('auxclick', e => { if (e.target.closest('a')) e.preventDefault(); });
  root.addEventListener('click', e => {
    const h = e.target.closest('a[href]')?.getAttribute('href');
    if (!h) return;
    e.preventDefault();
    if (/^(https?|mailto):/i.test(h)) return link(h);
    const to = local(h.split('#')[1] ?? '').toLowerCase();
    if (h[0] !== '#') return openPath(dir + plain(h));
    const at = heads.find(x => x.dataset.id === to);
    if (at) sc.scrollTo({ top: sc.scrollTop + at.getBoundingClientRect().top - sc.getBoundingClientRect().top - 20, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    else toast('문서 안에서 그 자리를 찾지 못했습니다');
  });
  // 브라우저가 복사하면 종이의 글자색까지 따라가, 어두운 종이에서 고른 글이 흰 바탕에서 보이지 않는다.
  root.addEventListener('copy', e => {
    const s = getSelection();
    if (s.isCollapsed) return;
    const r = s.getRangeAt(0), n = r.commonAncestorContainer, box = document.createElement('div');
    box.append(r.cloneContents());
    // 코드, 표, 목록의 일부만 골랐으면 껍데기를 다시 씌워야 줄과 칸과 번호가 남는다.
    const wrap = (n.closest ? n : n.parentElement).closest('pre, table, ol, ul')?.cloneNode(), part = wrap?.nodeName === 'PRE' || /^(T(R|D|H|HEAD|BODY)|LI)$/.test(box.firstElementChild?.nodeName);
    if (part) wrap.append(...box.childNodes);
    e.clipboardData.setData('text/html', part ? wrap.outerHTML : box.innerHTML);
    e.clipboardData.setData('text/plain', String(s));
    e.preventDefault();
  });
  view.find = domFind(view, () => [root], node => heads.findLast(h => h.contains(node) || h.compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING)?.textContent ?? '처음');
  return Object.assign(view, {
    state: () => ({ z: view.z, y: sc.scrollTop, form: 'md' }),
    restore: s => { view.setZoom(s.z); if (s.form === 'md') sc.scrollTop = s.y; },
    print: () => ({ css: '@page{size:A4;margin:18mm}', html: `<article class="txt md">${root.innerHTML}</article>` }),
  });
}
