// 시트 화면. 보이는 셀만 그리고, 틀 고정은 네 겹의 레이어로 처리한다.
import { $, esc, icon, glide, sheet, link, toast, calm, clamp, zoomStop, perFrame, copyText } from '/base.js';

const HH = 24;
const colName = c => { let s = ''; for (c++; c; c = Math.floor((c - 1) / 26)) s = String.fromCharCode(65 + (c - 1) % 26) + s; return s; };
const fmt = new Intl.NumberFormat('ko', { maximumFractionDigits: 4 });
const ctx = document.createElement('canvas').getContext('2d');

export async function bookView(el, v, d) {
  const cls = `b${v.id}`;
  el.innerHTML = `<style>${v.css.map((c, i) => c && `.${cls} .s${i}{${c}}`).join('')}</style><div class="book ${cls}">
    <div class="fx"><span class="at"></span><span class="v"></span></div>
    <div class="sc" tabindex="0" role="grid" aria-label="셀"></div>
    <div class="foot"><div class="sheets" role="tablist" aria-label="시트"><span class="glide"></span>${v.sheets.map(s => `<button role="tab">${esc(s)}</button>`).join('')}</div><div class="stat" role="status"></div><button class="ib out" aria-label="축소">${icon('minus')}</button><button class="z" title="원래 크기 (Ctrl+0)"></button><button class="ib in" aria-label="확대">${icon('plus')}</button></div></div>`;
  const sc = $('.sc', el), tabs = [...el.querySelectorAll('.sheets button')];
  const fonts = v.css.map(c => {
    const g = (re, d) => c.match(re)?.[1] ?? d;
    return `${g(/font-weight:(\d+)/, 400)} ${g(/font-size:([\d.]+)px/, 14.67)}px ${g(/font-family:([^;]+)/, "'Malgun Gothic',Pretendard,sans-serif")}`;
  });
  const wraps = v.css.map(c => c.includes('--wrap')), aligned = v.css.map(c => c.includes('justify-content:'));
  /** 시트별 상태: 데이터, 선택, 스크롤 위치 */
  const cache = [];
  let S, at = -1, want, z = 1;

  const load = async i => cache[i] ??= prepare(i === v.active && v.first || await sheet(v.id, i));
  const stat = $('.stat', el);

  function prepare(s) {
    const nr = Math.min(1048576, Math.max(s.maxR + 40, 100)), nc = Math.min(16384, Math.max(s.maxC + 8, 26));
    const w = new Float64Array(nc).fill(s.defW), h = new Float64Array(nr).fill(s.defH);
    const colS = [];
    for (const [a, b, px, st] of s.cols) for (let c = a; c <= Math.min(b, nc - 1); c++) { w[c] = px; if (st) colS[c] = st; }
    for (const [r, px] of s.heights) if (r < nr) h[r] = px;
    const sum = a => { const o = new Float64Array(a.length + 1); a.forEach((x, i) => o[i + 1] = o[i] + x); return o; };
    const over = new Map();
    for (const m of s.merges) if ((m[2] - m[0]) * (m[3] - m[1]) < 1e5) for (let r = m[0]; r <= m[2]; r++) for (let c = m[1]; c <= m[3]; c++) over.set(r * 16384 + c, m);
    return { ...s, nr, nc, xs: sum(w), ys: sum(h), over, colS, sel: [0, 0, 0, 0], hw: Math.max(38, String(nr).length * 8 + 14), top: 0, left: 0 };
  }

  /** 행의 셀은 열 순서로 놓여 있다. c열 이상인 첫 자리. */
  const from = (row, c) => { if (row[c]?.[0] === c) return c; let lo = 0, hi = row.length; while (lo < hi) { const m = (lo + hi) >> 1; row[m][0] < c ? lo = m + 1 : hi = m; } return lo; };
  const pickCell = (row, c) => { const k = row?.[from(row, c)]; return k?.[0] === c ? k : undefined; };
  const cell = (r, c) => pickCell(S.rows.get(r), c);
  const find = (a, v) => { let lo = 0, hi = a.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; a[m] <= v ? lo = m : hi = m - 1; } return Math.min(lo, a.length - 2); };

  // ───────── 그리기 ─────────
  let layers = [];
  function build() {
    const [fr, fc] = S.freeze, { xs, ys, hw } = S;
    const W = xs[S.nc] + hw, H = ys[S.nr] + HH, fw = xs[fc] + hw, fh = ys[fr] + HH;
    sc.innerHTML = `<div class="cv" style="width:${W}px;height:${H}px;zoom:${z}">
      <div class="ly" style="width:${W}px;height:${H}px"></div>
      <div class="ly top ${fr ? 'fb' : ''}" style="width:${W}px;height:${fh}px"></div>
      <div class="ly left ${fc ? 'fr' : ''}" style="width:${fw}px;height:${H}px"></div>
      <div class="ly cor ${fr ? 'fb' : ''} ${fc ? 'fr' : ''}" style="width:${fw}px;height:${fh}px"></div></div>`;
    layers = [...sc.querySelectorAll('.ly')].map((el, i) => {
      el.innerHTML = '<div class="cells"></div><div class="draw"></div><div class="sel"></div><div class="heads"></div>';
      return { cells: el.children[0], sel: el.children[2], heads: el.children[3], draw: el.children[1], top: i & 1, left: i >> 1, key: '' };
    });
    for (const g of S.drawings) {
      const l = layers[(g.y < ys[fr] ? 1 : 0) + (g.x < xs[fc] ? 2 : 0)];
      l.draw.insertAdjacentHTML('beforeend', `<div class="dr" style="left:${g.x + hw}px;top:${g.y + HH}px;width:${g.w}px;height:${g.h}px">${g.html}</div>`);
    }
    sc.scrollTo(S.left, S.top);
    paint();
    select(false);
  }

  function paint() {
    if (!S || !layers.length || !sc.clientWidth) return;
    const [fr, fc] = S.freeze, x = sc.scrollLeft / z, y = sc.scrollTop / z, w = sc.clientWidth / z, h = sc.clientHeight / z;
    // 여유분을 두고 그려서 짧은 스크롤에는 다시 그리지 않는다.
    const r0 = Math.max(fr, find(S.ys, y + S.ys[fr])), r1 = find(S.ys, y + h), c0 = Math.max(fc, find(S.xs, x + S.xs[fc])), c1 = find(S.xs, x + w);
    // 한 번에 멀리 가는 동안에는 여유분을 그리지 않는다.
    const far = Math.abs(y - S.lastY) > h / 3 || Math.abs(x - S.lastX) > w / 3, pr = far ? 0 : 14, pc = far ? 0 : 5;
    S.lastY = y; S.lastX = x;
    for (const l of layers) {
      const need = [l.top ? 0 : r0, l.top ? fr - 1 : r1, l.left ? 0 : c0, l.left ? fc - 1 : c1];
      const g = l.got;
      if (g && need[0] >= g[0] && need[1] <= g[1] && need[2] >= g[2] && need[3] <= g[3]) continue;
      l.got = [l.top ? 0 : Math.max(fr, r0 - pr), l.top ? fr - 1 : Math.min(S.nr - 1, r1 + pr), l.left ? 0 : Math.max(fc, c0 - pc), l.left ? fc - 1 : Math.min(S.nc - 1, c1 + pc)];
      l.cells.innerHTML = cells(...l.got);
      heads(l);
    }
  }

  function cells(r0, r1, c0, c1) {
    if (r1 < r0 || c1 < c0) return '';
    const { xs, ys, hw } = S, o = [], y0 = ys[r0] + HH, y1 = ys[r1 + 1] + HH, x0 = xs[c0] + hw, x1 = xs[c1 + 1] + hw;
    for (let c = c0; c <= c1; c++) if (S.colS[c]) o.push(`<i class="c s${S.colS[c]}" style="left:${xs[c] + hw}px;top:${y0}px;width:${xs[c + 1] - xs[c]}px;height:${y1 - y0}px"></i>`);
    if (S.grid) {
      for (let c = c0; c <= c1; c++) if (xs[c + 1] > xs[c]) o.push(`<i class="gl" style="left:${xs[c + 1] + hw - 1}px;top:${y0}px;width:1px;height:${y1 - y0}px"></i>`);
      for (let r = r0; r <= r1; r++) if (ys[r + 1] > ys[r]) o.push(`<i class="gl" style="top:${ys[r + 1] + HH - 1}px;left:${x0}px;height:1px;width:${x1 - x0}px"></i>`);
    }
    const merged = new Set();
    for (const m of S.merges) if (m[0] <= r1 && m[2] >= r0 && m[1] <= c1 && m[3] >= c0) { merged.add(m); o.push(one(m[0], m[1], cell(m[0], m[1]) ?? [m[1], 0, '', 0], m)); }
    for (let r = r0; r <= r1; r++) {
      const row = S.rows.get(r);
      if (!row || ys[r + 1] === ys[r]) continue;
      // 왼쪽 화면 밖에서 넘쳐 들어오는 글자를 위해 조금 앞에서부터 본다.
      for (let i = from(row, Math.max(0, c0 - 12)), k; (k = row[i]) && k[0] <= c1; i++) if (xs[k[0] + 1] > xs[k[0]]) {
        const c = k[0];
        const m = S.over.size && S.over.get(r * 16384 + c);
        if (m) { if (r !== m[0] || c !== m[1]) o.push(`<i class="c s${k[1]} ov" style="${box(r, c, r, c)}"></i>`); }
        else o.push(one(r, c, k));
      }
    }
    return o.join('');
  }

  // 셀 상자는 왼쪽·위 눈금선을 1px 덮어서 이웃과 테두리를 나눠 쓴다.
  const box = (r, c, r2, c2) => `left:${S.xs[c] + S.hw - 1}px;top:${S.ys[r] + HH - 1}px;width:${S.xs[c2 + 1] - S.xs[c] + 1}px;height:${S.ys[r2 + 1] - S.ys[r] + 1}px`;

  function one(r, c, k, m) {
    const [, s, text, kind, , , css, html] = k, w = S.xs[(m ? m[3] : c) + 1] - S.xs[c];
    let t = text, spill = '';
    if (t && !wraps[s]) {
      if (kind === 1) t = fitNumber(k, w);
      else if (!m && !aligned[s] || css?.includes('spill')) {
        // 오른쪽 칸이 비어 있으면 엑셀처럼 글자가 넘쳐 보인다.
        let e = c + 1;
        const row = S.rows.get(r);
        while (e < S.nc && e < c + 40 && !pickCell(row, e)?.[2] && !(S.over.size && S.over.get(r * 16384 + e))) e++;
        if (e > c + 1) spill = ` style="max-width:${S.xs[e] - S.xs[c] - 4}px"`;
      }
    }
    const l = S.links[`${r},${c}`];
    return `<div class="c s${s} k${kind}${spill ? ' sp1' : ''}${m ? ' mm' : ''}${l ? ' lk' : ''}${marks?.has(r * 16384 + c) ? ' hit' : ''}" style="${box(r, c, m ? m[2] : r, m ? m[3] : c)};${m && !css?.includes('background') && !v.css[s]?.includes('background') ? 'background:#fff;' : ''}${css ? esc(css) : ''}">${t ? `<span${spill}>${html ?? esc(t)}</span>` : ''}</div>`;
  }

  /** 칸보다 긴 숫자: 일반 형식은 소수를 줄이고, 그래도 넘치면 ###. */
  const widths = new Map();
  let last;
  function fitNumber([, s, text, , n, raw], w) {
    if (last !== s) { ctx.font = fonts[s] ?? fonts[0]; last = s; }
    const fits = t => { const k = s + t.replace(/\d/g, '0'); let x = widths.get(k); if (x == null) widths.set(k, x = ctx.measureText(t).width); return x <= w - 4; };
    if (fits(text)) return text;
    if (raw == null || raw.startsWith('=')) for (let p = Math.min(9, text.split('.')[1]?.length ?? 0) - 1; p >= 0; p--) {
      const t = String(+n.toFixed(p));
      if (/^-?[\d.]+$/.test(text) && fits(t)) return t;
    }
    return '#'.repeat(Math.max(1, Math.floor((w - 4) / ctx.measureText('#').width)));
  }

  function heads(l) {
    const { xs, ys, hw } = S, [r0, r1, c0, c1] = l.got, [a, b, c, d] = norm(S.sel), o = [];
    if (l.top) for (let i = c0; i <= c1; i++) if (xs[i + 1] > xs[i]) o.push(`<div class="hh ${i >= b && i <= d ? 'on' : ''}" style="left:${xs[i] + hw}px;top:0;width:${xs[i + 1] - xs[i]}px;height:${HH}px" data-c="${i}">${colName(i)}</div>`);
    if (l.left) for (let i = r0; i <= r1; i++) if (ys[i + 1] > ys[i]) o.push(`<div class="hh ${i >= a && i <= c ? 'on' : ''}" style="top:${ys[i] + HH}px;left:0;height:${ys[i + 1] - ys[i]}px;width:${hw}px" data-r="${i}">${i + 1}</div>`);
    if (l.top && l.left) o.push(`<div class="hh" style="left:0;top:0;width:${hw}px;height:${HH}px"></div>`);
    l.heads.innerHTML = o.join('');
  }

  // ───────── 선택 ─────────
  const norm = ([r, c, r2, c2]) => [Math.min(r, r2), Math.min(c, c2), Math.max(r, r2), Math.max(c, c2)];
  function grown() {
    let g = norm(S.sel);
    // 행·열 머리글로 고른 범위는 병합된 제목 때문에 옆 줄까지 번지지 않는다.
    if (g[2] - g[0] === S.nr - 1 || g[3] - g[1] === S.nc - 1) return g;
    const m = S.over.get(S.sel[0] * 16384 + S.sel[1]);
    if (m) g = [Math.min(g[0], m[0]), Math.min(g[1], m[1]), Math.max(g[2], m[2]), Math.max(g[3], m[3])];
    return g;
  }
  function select(scroll = true) {
    const [a, b, c, d] = grown(), { xs, ys, hw } = S;
    const one = !!S.over.get(S.sel[0] * 16384 + S.sel[1]) || (a === c && b === d);
    for (const l of layers) {
      Object.assign(l.sel.style, { transform: `translate(${xs[b] + hw - 2}px,${ys[a] + HH - 2}px)`, width: xs[d + 1] - xs[b] + 3 + 'px', height: ys[c + 1] - ys[a] + 3 + 'px' });
      l.sel.classList.toggle('one', one);
      if (l.got) heads(l);
    }
    const k = cell(S.sel[0], S.sel[1]);
    $('.fx .at', el).textContent = colName(S.sel[1]) + (S.sel[0] + 1);
    $('.fx .v', el).textContent = k?.[5] ?? k?.[2] ?? '';
    stats(a, b, c, d);
    if (scroll) reveal(S.sel[2], S.sel[3]);
  }
  function reveal(r, c) {
    const { xs, ys, hw } = S, [fr, fc] = S.freeze;
    let x = sc.scrollLeft, y = sc.scrollTop;
    if (r >= fr) y = Math.min((ys[r] - ys[fr]) * z, Math.max(y, (ys[r + 1] + HH) * z - sc.clientHeight + 2));
    if (c >= fc) x = Math.min((xs[c] - xs[fc]) * z, Math.max(x, (xs[c + 1] + hw) * z - sc.clientWidth + 2));
    if (x !== sc.scrollLeft || y !== sc.scrollTop) sc.scrollTo({ left: x, top: y });
  }
  function stats(a, b, c, d) {
    let n = 0, all = 0, sum = 0, lo = Infinity, hi = -Infinity;
    if (a !== c || b !== d) for (const r of c - a > S.rows.size ? S.rows.keys() : range(a, c)) {
      const row = r >= a && r <= c && S.rows.get(r);
      if (row) for (let i = from(row, b), k; (k = row[i]) && k[0] <= d; i++) if (k[2] !== '') { all++; const x = k[4]; if (x != null) { n++; sum += x; if (x < lo) lo = x; if (x > hi) hi = x; } }
    }
    const it = [['평균', n && sum / n], ['개수', all], ['최소', n && lo], ['최대', n && hi], ['합계', n && sum]];
    stat.innerHTML = all > 1 ? it.filter(([k]) => n || k === '개수').map(([k, x]) => `<span>${k} <b>${fmt.format(x)}</b></span>`).join('') : '';
  }
  function* range(a, b) { for (; a <= b; a++) yield a; }

  function hit(e) {
    const r = sc.getBoundingClientRect(), [fr, fc] = S.freeze;
    let x = (e.clientX - r.left) / z - S.hw, y = (e.clientY - r.top) / z - HH;
    if (x > S.xs[fc]) x += sc.scrollLeft / z;
    if (y > S.ys[fr]) y += sc.scrollTop / z;
    return [find(S.ys, Math.max(0, y)), find(S.xs, Math.max(0, x))];
  }
  sc.onpointerdown = e => {
    if (e.button || e.offsetX > sc.clientWidth && e.target === sc) return;
    const hh = e.target.closest('.hh');
    let [r, c] = hit(e);
    if (hh?.dataset.c) S.sel = [0, +hh.dataset.c, S.nr - 1, +hh.dataset.c];
    else if (hh?.dataset.r) S.sel = [+hh.dataset.r, 0, +hh.dataset.r, S.nc - 1];
    else if (hh) S.sel = [0, 0, S.maxR, S.maxC];
    else {
      const m = S.over.get(r * 16384 + c);
      if (m) [r, c] = m;
      S.sel = e.shiftKey ? [S.sel[0], S.sel[1], r, c] : [r, c, r, c];
      const l = S.links[`${r},${c}`];
      if (l && e.target.closest('.lk')) link(l);
      sc.setPointerCapture(e.pointerId);
      sc.onpointermove = e => {
        const [r2, c2] = hit(e);
        if (r2 === S.sel[2] && c2 === S.sel[3]) return;
        sc.classList.add('drag-sel');
        S.sel = [S.sel[0], S.sel[1], r2, c2];
        select();
      };
      sc.onpointerup = sc.onpointercancel = () => { sc.onpointermove = null; sc.classList.remove('drag-sel'); };
    }
    select(!hh);
  };

  sc.onkeydown = e => {
    const c = e.ctrlKey || e.metaKey, k = e.key;
    if (e.altKey || c && k === 'Tab') return;
    if (c && k.toLowerCase() === 'c') { copy(); return e.preventDefault(); }
    if (c && k.toLowerCase() === 'a') { S.sel = [0, 0, S.maxR, S.maxC]; select(false); return e.preventDefault(); }
    if (c && (k === 'PageDown' || k === 'PageUp')) { open(at + (k === 'PageDown' ? 1 : -1)); return e.preventDefault(); }
    const page = Math.max(1, Math.floor(sc.clientHeight / z / S.defH) - 2);
    const mv = { ArrowDown: [1, 0], ArrowUp: [-1, 0], ArrowRight: [0, 1], ArrowLeft: [0, -1], Enter: [e.shiftKey ? -1 : 1, 0], Tab: [0, e.shiftKey ? -1 : 1], PageDown: [page, 0], PageUp: [-page, 0] }[k];
    let [r, cc] = [S.sel[2], S.sel[3]];
    if (k === 'Home') [r, cc] = [c ? 0 : r, 0];
    else if (k === 'End') [r, cc] = [c ? S.maxR : r, S.maxC];
    else if (!mv || k === 'Tab' && !e.shiftKey && cc >= S.nc - 1) return;
    else {
      const m = !e.shiftKey && S.over.get(r * 16384 + cc);
      if (m) { if (mv[0] > 0) r = m[2]; if (mv[1] > 0) cc = m[3]; }
      const go = () => { r += mv[0]; cc += mv[1]; };
      const ok = () => r >= 0 && cc >= 0 && r < S.nr && cc < S.nc;
      const full = () => !!cell(r, cc)?.[2];
      if (c && k.startsWith('Arrow')) {
        // Ctrl+방향키: 데이터 덩어리의 끝으로
        const was = full();
        go();
        const run = was && full();
        while (ok() && full() === run && r <= S.maxR && cc <= S.maxC) go();
        if (run || !ok() || r > S.maxR || cc > S.maxC) { r -= mv[0]; cc -= mv[1]; }
      } else do go(); while (ok() && (S.ys[r + 1] === S.ys[r] || S.xs[cc + 1] === S.xs[cc]));
      r = Math.max(0, Math.min(S.nr - 1, r));
      cc = Math.max(0, Math.min(S.nc - 1, cc));
      const m2 = S.over.get(r * 16384 + cc);
      if (m2 && !e.shiftKey) [r, cc] = m2;
    }
    S.sel = e.shiftKey && !['Tab', 'Enter'].includes(k) ? [S.sel[0], S.sel[1], r, cc] : [r, cc, r, cc];
    select();
    e.preventDefault();
  };

  function copy() {
    const [a, b, c, d] = grown(), out = [];
    for (let r = a; r <= Math.min(c, S.maxR); r++) out.push(Array.from({ length: Math.min(d, S.maxC) - b + 1 }, (_, i) => cell(r, b + i)?.[2] ?? '').join('\t'));
    copyText(out.join('\n'));
  }

  // ───────── 찾기 ─────────
  /** 모든 시트에서 찾는다. 이미 읽은 시트의 글자는 그대로 쓰고, 안 읽은 시트는 이때 읽는다. */
  let hits = [];
  const finder = {
    async search(q, { exact }) {
      const s = exact ? q : q.toLowerCase(), out = [];
      const order = [at, ...tabs.keys().filter(i => i !== at)];
      for (const i of order) {
        const S = await load(i).catch(() => null);
        for (const [r, row] of S?.rows ?? []) for (const k of row) {
          const p = (exact ? k[2] : k[2].toLowerCase()).indexOf(s);
          if (p >= 0) out.push({ i, r, c: k[0], where: `${v.sheets[i]}!${colName(k[0])}${r + 1}`, text: k[2], at: p, len: q.length });
        }
      }
      hits = out;
      marks = new Set(hits.filter(h => h.i === at).map(h => h.r * 16384 + h.c));
      repaint();
      return hits;
    },
    near: () => Math.max(0, hits.findIndex(h => h.i === at && (h.r > S.sel[0] || h.r === S.sel[0] && h.c >= S.sel[1]))),
    async show(i) {
      const { i: s, r, c } = hits[i];
      if (s !== at) await open(s);
      S.sel = [r, c, r, c];
      select();
    },
    clear() { if (!marks) return; marks = null; hits = []; repaint(); },
  };
  let marks = null;
  const repaint = () => { for (const l of layers) l.got = null; paint(); };

  // ───────── 시트 전환·확대 ─────────
  async function open(i) {
    if (i < 0 || i >= tabs.length || i === at) return;
    want = i;
    if (!cache[i]) stat.textContent = '시트 여는 중';
    let next;
    try { next = await load(i); } catch (e) { stat.textContent = ''; return toast(e.message); }
    if (want !== i) return;
    if (S) { S.top = sc.scrollTop; S.left = sc.scrollLeft; }
    const dir = at < 0 ? '' : i > at ? 'slide-n' : 'slide-p';
    S = next;
    at = i;
    if (marks) marks = new Set(hits.filter(h => h.i === at).map(h => h.r * 16384 + h.c));
    tabs.forEach((t, j) => { t.ariaSelected = i === j; t.tabIndex = i === j ? 0 : -1; });
    tabs[i].scrollIntoView({ block: 'nearest', inline: 'nearest' });
    glide($('.sheets .glide', el), tabs[i]);
    build();
    if (dir && !calm.matches) { const cv = $('.cv', sc); cv.classList.add(dir); cv.onanimationend = () => cv.classList.remove(dir); }
  }
  /** x, y: 그대로 있어야 할 자리 (격자 안의 좌표) */
  function setZoom(to, x = 0, y = 0) {
    to = clamp(to, .1, 4);
    S.top = (sc.scrollTop + y) * to / z - y;
    S.left = (sc.scrollLeft + x) * to / z - x;
    z = to;
    $('.foot .z', el).textContent = Math.round(z * 100) + '%';
    build();
  }
  tabs.forEach((t, i) => {
    t.onclick = () => { open(i); };
    t.onkeydown = e => { const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (by && tabs[i + by]) { open(i + by); tabs[i + by].focus(); } };
  });
  $('.in', el).onclick = () => setZoom(zoomStop(z, 1));
  $('.out', el).onclick = () => setZoom(zoomStop(z, -1));
  $('.foot .z', el).onclick = () => setZoom(1);
  $('.foot .z', el).textContent = '100%';
  sc.onscroll = perFrame(paint);
  const wheel = { k: 1, x: 0, y: 0 }, turn = perFrame(() => { setZoom(z * wheel.k, wheel.x, wheel.y); wheel.k = 1; });
  await open(v.active);
  return {
    sc,
    zoom: d => setZoom(d ? zoomStop(z, d) : 1),
    zoomBy: (k, x, y) => { const r = sc.getBoundingClientRect(); wheel.k *= k; wheel.x = x - r.left; wheel.y = y - r.top; turn(); },
    resize: paint, shown: paint,
    focus: () => sc.focus({ preventScroll: true }),
    find: finder,
    state: () => ({ at, z, sel: S.sel, top: sc.scrollTop, left: sc.scrollLeft }),
    restore: s => {
      z = s.z;
      $('.foot .z', el).textContent = Math.round(z * 100) + '%';
      S.sel = s.sel.map((n, i) => clamp(n, 0, (i % 2 ? S.nc : S.nr) - 1));
      S.top = s.top; S.left = s.left;
      build();
    },
    away: () => sc.scrollTop > sc.clientHeight,
    top: () => { S.sel = [0, 0, 0, 0]; select(); sc.scrollTo(0, 0); },
    keys: [['방향키', '칸 이동'], ['Ctrl+방향키', '데이터 끝으로'], ['Shift+방향키', '범위 고르기'], ['Ctrl+A', '모두 고르기'], ['Ctrl+C', '복사'], ['Ctrl+PageDown / PageUp', '다음 / 이전 시트']],
  };
}
