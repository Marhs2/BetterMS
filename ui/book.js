// 시트 화면. 보이는 셀만 그리고, 틀 고정은 네 겹의 레이어로 처리한다.
// 행은 두 가지로 센다. r은 파일 안의 행, i는 지금 화면에서 몇 번째 줄인가이다.
// 정렬·필터·숨은 행은 i → r 대응(S.order)만 바꾸므로 셀과 수식은 언제나 파일에 적힌 그대로다.
import { open as openFind, ticks, moved } from '/find.js';
import { $, esc, icon, glide, sheet, link, toast, say, menu, combo, calm, clamp, zoomStop, perFrame, copyText, api, sleep, prefs, setPref } from '/base.js';

const ROWS = 1048576, COLS = 16384;
const colName = c => { let s = ''; for (c++; c; c = Math.floor((c - 1) / 26)) s = String.fromCharCode(65 + (c - 1) % 26) + s; return s; };
const colNo = s => [...s.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt() - 64, 0) - 1;
const ref = (r, c) => colName(c) + (r + 1);
const fmt = new Intl.NumberFormat('ko', { maximumFractionDigits: 4, maximumSignificantDigits: 10, roundingPriority: 'morePrecision' }), count = n => n.toLocaleString('ko');
const ctx = document.createElement('canvas').getContext('2d');
const sum = a => { const o = new Float64Array(a.length + 1); for (let i = 0; i < a.length; i++) o[i + 1] = o[i] + a[i]; return o; };
const COND = { has: '포함', eq: '같음', gt: '보다 큼', lt: '보다 작음', in: '사이' };
const ENC = { 'UTF-8': 'UTF-8', 'EUC-KR': 'CP949 (한국어)', 'UTF-16LE': 'UTF-16', 'windows-1252': 'Windows-1252 (서유럽)', Shift_JIS: 'Shift-JIS (일본어)', GBK: 'GBK (중국어 간체)', Big5: 'Big5 (중국어 번체)' };
const SEP = { ',': '쉼표', ';': '세미콜론', '\t': '탭', '|': '세로줄' };
/** 용지 번호 → 크기(mm). 모르는 번호는 A4로 본다. */
const PAPER = { 1: [216, 279], 5: [216, 356], 8: [297, 420], 9: [210, 297], 11: [148, 210], 12: [257, 364], 13: [182, 257] };
/** 이보다 작게 보면 셀 대신 색과 글자 자리만 그린다. */
const TINY = .3;
const FUNNEL = '<svg viewBox="0 0 12 12" aria-hidden="true"><path d="M1.5 2h9L7 6.2V10L5 9V6.2z"/></svg>';
// 글자색은 어두운 종이에서 밝게 바꿀 수 있도록 변수로 옮긴다. 검은 테두리도 마찬가지다.
const tune = css => css.replace(/(^|;)color:/g, '$1--fc:').replace(/(border-\w+:[^;]*?)#0{6}\b/g, '$1var(--bl)');

export async function bookView(el, v, d) {
  const cls = `b${v.id}`;
  el.innerHTML = `<style>${v.css.map((c, i) => c && `.${cls} .s${i}{${tune(c)}}`).join('')}</style><div class="book ${cls}">
    <div class="fx"><button class="at" title="칸으로 이동 (Ctrl+G)"></button><div class="v"></div><div class="facts"></div><button class="ib more" aria-expanded="false" aria-label="셀 내용 펼치기" title="셀 내용 펼치기 (Ctrl+Shift+U)">${icon('down')}</button></div>
    <div class="sc" tabindex="0" role="application" aria-roledescription="스프레드시트" aria-label="방향키로 칸을 옮기고 Esc로 나갑니다"></div>
    <aside class="bside" hidden></aside><div class="bnote" role="note" hidden></div>
    <div class="foot"><button class="ib all" aria-label="시트 목록" title="시트 목록">${icon('list')}</button><div class="sheets" role="tablist" aria-label="시트"><span class="glide"></span>${v.sheets.map((s, i) => `<button role="tab"${v.tint?.[i] ? ` style="--tc:${v.tint[i]}" class="tint"` : ''}>${esc(s)}</button>`).join('')}</div>
    <button class="fact hid"></button><button class="fact csv" aria-haspopup="menu"></button><span class="fact cut" role="note"></span><div class="stat" role="status"></div><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="확대 방식" aria-haspopup="menu"></button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button></div><div class="bpop" popover></div></div>`;
  const book = $('.book', el), sc = $('.sc', el), tabs = [...el.querySelectorAll('.sheets button')], side = $('.bside', el), card = $('.bnote', el), drop = $('.bpop', el), foot = $('.foot', el), stat = $('.stat', el);
  const get = (c, re, d) => c.match(re)?.[1] ?? d;
  const sizes = v.css.map(c => +get(c, /font-size:([\d.]+)px/, 14.67));
  const fonts = v.css.map((c, i) => `${get(c, /font-weight:(\d+)/, 400)} ${sizes[i]}px ${get(c, /font-family:([^;]+)/, "'Malgun Gothic',Pretendard,sans-serif")}`);
  const wraps = v.css.map(c => c.includes('--wrap')), aligned = v.css.map(c => c.includes('--fill') ? 'fill' : c.match(/justify-content:([\w-]+)/)?.[1]), across = v.css.map(c => c.includes('--across')), filled = v.css.map(c => c.includes('background'));
  // 들여쓴 폭, 글자를 세로로 세운 칸
  const pads = v.css.map(c => get(c, /padding-\w+:([\d.]+)px/, 3) - 3), upright = v.css.map(c => c.includes('writing-mode'));
  /** 시트별 상태: 데이터, 줄 순서, 선택, 스크롤 위치 */
  let cache = [], S, at = -1, want, z = 1, HH = 24, HW = 40;
  // 파일마다 기억하는 것: 열 너비·틀 고정(mine), CSV를 읽는 방법(read). 정렬과 필터(hold)는 탭을 닫으면 잊는다.
  const mine = structuredClone(d.state?.sheets ?? {}), hold = d.hold ?? {}, opened = new Set();
  let read = v.csv ? d.state?.read : null, cross = prefs.cross, marks = null;
  // 글꼴이 오기 전에 글자 폭을 재면 다른 글꼴의 폭이 남아 열 너비와 행 높이가 어긋난다.
  await document.fonts.load('1em Pretendard');
  if (read) v.first = await sheet(v.id, 0, read);

  const load = async i => cache[i] ??= prepare(i === v.active && v.first || await sheet(v.id, i, read ?? {}), i);
  const seen = i => !v.hide?.[i] || opened.has(i);

  function prepare(s, i) {
    const L = Math.min(ROWS, Math.max(s.maxR + 40, 100)), w = new Float64Array(COLS).fill(s.defW), h = new Float64Array(L).fill(s.defH);
    const colS = [], hidC = new Map(), hidR = new Map(), fixed = new Uint8Array(L), own = new Map(), notes = new Map();
    for (const [a, b, px, st, real] of s.cols) for (let c = a; c <= Math.min(b, COLS - 1); c++) { w[c] = px; if (real) hidC.set(c, real); if (st) colS[c] = st; }
    for (const [r, px] of s.heights) if (r < L && px) { h[r] = px; fixed[r] = 1; }
    for (const [r, px] of s.hidden) if (r < L) { h[r] = px; fixed[r] = 1; hidR.set(r, 1); }
    for (const m of s.merges) if ((m[2] - m[0]) * (m[3] - m[1]) < 1e5) for (let r = m[0]; r <= m[2]; r++) for (let c = m[1]; c <= m[3]; c++) own.set(r * COLS + c, m);
    for (const [k, r, c, list] of v.notes ?? []) if (k === i) notes.set(r * COLS + c, list);
    const my = mine[i] ??= {}, was = hold[i];
    for (const c in my.w ?? {}) w[c] = my.w[c];
    for (const r in my.h ?? {}) if (r < L) { h[r] = my.h[r]; fixed[r] = 1; }
    const o = { ...s, L, w, h, colS, hidC, hidR, own, notes, i, tb: s.tables.map(t => ({ ...t, at: t.at.with(2, Math.max(t.at[0], Math.min(t.at[2], s.maxR))), f: new Map(), sort: null })), sel: [0, 0, 0, 0], whole: null, bare: was?.bare, top: 0, left: 0 };
    if (s.csv && s.maxR > 0 && titled(o)) { o.freeze = [1, 0]; for (const k of s.rows.get(0)) k[1] = 1; }
    if (my.fz) o.freeze = my.fz;
    // 높이가 적히지 않은 행은 Excel처럼 글자 크기와 줄 수에 맞춘다.
    const tall = sizes.map((x, i) => wraps[i] || x * 1.35 > s.defH + 1);
    if (tall.some(Boolean)) for (const [r, row] of s.rows) if (!fixed[r]) for (const k of row) if (tall[k[1]] && k[2] && !own.has(r * COLS + k[0])) {
      const line = sizes[k[1]] * 1.3, room = Math.max(8, w[k[0]] - 6 - pads[k[1]]);
      const n = wraps[k[1]] && (k[3] !== 1 || k[2].includes('\n')) ? k[2].split('\n').reduce((n, t) => n + lines(k[1], t, room), 0) : 1;
      h[r] = Math.min(546, Math.max(h[r], Math.ceil(n * line + 2)));
    }
    if (was) {
      if (was.shown) hidR.clear();
      if (was.bare) { for (const [c, px] of hidC) w[c] = px; hidC.clear(); }
      for (const c of was.hid ?? []) if (w[c]) { hidC.set(c, w[c]); w[c] = 0; }
      o.mineC = was.hid;
      for (const t of was.tb) {
        const f = o.tb.find(x => x.at[0] === t.at[0] && x.at[1] === t.at[1]);
        if (!f) o.tb.push({ ...t, at: [t.at[0], t.at[1], Math.max(t.at[0], Math.min(s.maxR, t.full ? s.maxR : t.at[2])), t.at[3]] });
        else { if (!t.on.length) unhide(o, f); f.f = t.f; f.sort = t.sort; }
      }
    }
    return o;
  }
  /** CSV의 첫 줄이 머리글처럼 생겼는가: 모두 채워져 있고, 서로 다르고, 숫자나 날짜가 아니다. */
  function titled(s) {
    const row = s.rows.get(0) ?? [], all = row.map(k => k[2].trim());
    return row.length > 1 && row.length === s.maxC + 1 && new Set(all).size === all.length && row.every(k => k[3] === 0 && k[2].length < 60 && !/^[\d\s().:/+-]+$/.test(k[2]));
  }

  // ───────── 줄과 셀 ─────────
  /** 화면의 i번째 줄 → 파일의 행, 그 반대(숨었으면 -1) */
  const R = i => !S.order ? i : i < S.order.length ? S.order[i] : i - S.order.length + S.L;
  const I = r => !S.order ? r : r < S.L ? S.inv[r] : r - S.L + S.order.length;
  /** 행의 셀은 열 순서로 놓여 있다. c열 이상인 첫 자리. */
  const from = (row, c) => { if (row[c]?.[0] === c) return c; let lo = 0, hi = row.length; while (lo < hi) { const m = (lo + hi) >> 1; row[m][0] < c ? lo = m + 1 : hi = m; } return lo; };
  const pickCell = (row, c) => { const k = row?.[from(row, c)]; return k?.[0] === c ? k : undefined; };
  const cell = (r, c) => pickCell(S.rows.get(r), c);
  /** 병합으로 가려진 칸은 병합된 셀의 값으로 본다. */
  const val = (r, c) => { const k = cell(r, c); if (k?.[2] || !S.own.size) return k; const m = S.own.get(r * COLS + c); return m ? cell(m[0], m[1]) : k; };
  const general = s => v.fmts?.[s] === 0;
  /** 줄이거나 반올림하지 않은 값. 수식의 결과는 따로 오지 않으므로 숫자에서 되살린다. */
  const rawOf = k => k[5]?.[0] !== '=' ? k[5] ?? k[2] : k[4] != null && general(k[1]) ? String(+k[4].toPrecision(15)) : k[2];
  const find = (a, v) => { let lo = 0, hi = a.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; a[m] <= v ? lo = m : hi = m - 1; } return Math.min(lo, a.length - 2); };
  /** 화면의 a~b번째 줄 가운데 셀이 있는 줄만 차례로: f(셀들, i, r) */
  function each(a, b, f) {
    b = Math.min(b, S.order ? S.order.length - 1 : S.maxR);
    if (!S.order && b - a > S.rows.size) { for (const [r, row] of S.rows) if (r >= a && r <= b) f(row, r, r); }
    else for (let i = a; i <= b; i++) { const r = R(i), row = S.rows.get(r); if (row) f(row, i, r); }
  }
  /** r행보다 위에 보이는 줄의 수 (정렬 전 차례) */
  const rank = r => { if (!S.order) return r; let n = 0; for (let k = Math.min(r, S.L) - 1; k >= 0; k--) n += !S.gone[k]; return n + Math.max(0, r - S.L); };

  /** 글자 폭. 글자마다 한 번만 재서 더하므로 수백만 칸도 금방 잰다. */
  const rulers = new Map(), ruler = fonts.map(f => rulers.get(f) ?? rulers.set(f, new Map()).get(f));
  function wide(s, text) {
    const m = ruler[s] ?? ruler[0];
    let x = 0;
    for (let i = 0; i < text.length; i++) {
      let ch = text.charCodeAt(i);
      if (ch >= 0xac00 && ch <= 0xd7a3) ch = 0xac00;
      let w = m.get(ch);
      if (w == null) { ctx.font = fonts[s] ?? fonts[0]; last = null; m.set(ch, w = ctx.measureText(String.fromCharCode(ch)).width); }
      x += w;
    }
    return x;
  }
  /** 폭이 room인 칸에서 차지하는 줄 수. 줄은 낱말 사이와 한글·한자의 글자 사이에서 바뀌고, 칸보다 긴 낱말만 중간에서 잘린다. */
  function lines(s, text, room) {
    if (wide(s, text) <= room) return 1;
    let n = 1, x = 0;
    for (const t of text.match(/[^\s\u1100-\uffdc]+\s*|[\u1100-\uffdc]\s*|\s+/g)) {
      const w = wide(s, t.trimEnd());
      if (x && x + w > room) { n++; x = 0; }
      if (w > room) n += Math.ceil(w / room) - 1;
      x += w > room ? w % room : wide(s, t);
    }
    return n;
  }

  // ───────── 정렬·필터 ─────────
  /** 정렬·필터·숨은 행에 맞춰 화면의 줄 순서를 다시 만든다. 고른 칸은 같은 행을 따라간다. */
  function arrange(first) {
    const { L, tb } = S, gone = new Uint8Array(L), rows = first ? null : [R(S.sel[0]), R(S.sel[2])];
    let some = S.hidR.size > 0;
    for (const r of S.hidR.keys()) gone[r] = 1;
    for (const t of tb) if (t.f.size) { some = true; for (let r = t.at[0] + 1; r <= t.at[2]; r++) if (!gone[r] && !passes(t, r)) gone[r] = 1; }
    const sorts = tb.filter(t => t.sort);
    S.gone = gone;
    if (!some && !sorts.length) S.order = S.inv = null;
    else {
      const order = new Int32Array(L), inv = new Int32Array(L).fill(-1);
      let n = 0;
      for (let r = 0; r < L; r++) {
        const t = sorts.find(t => t.at[0] + 1 === r);
        if (t) { for (const k of sorted(t, gone)) order[n++] = k; r = t.at[2]; }
        else if (!gone[r]) order[n++] = r;
      }
      S.order = order.subarray(0, n);
      for (let i = 0; i < n; i++) inv[order[i]] = i;
      S.inv = inv;
    }
    // 병합은 보이는 줄만큼만 차지한다. 위쪽 줄이 숨어도 값은 남는다.
    if (!S.order) { S.over = S.own; S.ms = S.merges; }
    else {
      S.over = new Map();
      S.ms = [];
      for (const m of S.merges) {
        let a = -1, b = -1;
        for (let r = m[0]; r <= Math.min(m[2], L - 1); r++) if (S.inv[r] >= 0) { if (a < 0) a = S.inv[r]; b = S.inv[r]; }
        if (a < 0) continue;
        const o = [a, m[1], b, m[3], m[0]];
        S.ms.push(o);
        if ((b - a) * (m[3] - m[1]) < 1e5) for (let i = a; i <= b; i++) for (let c = m[1]; c <= m[3]; c++) S.over.set(i * COLS + c, o);
      }
    }
    if (rows) { const near = r => { for (let k = r; k < L; k++) if (I(k) >= 0) return I(k); return 0; }; S.sel[0] = near(rows[0]); S.sel[2] = near(rows[1]); }
    measure();
  }
  /** 칸의 자리를 다시 잰다. 작게 볼 때도 빈 칸이 창을 채운다. */
  function measure() {
    const W = sc.clientWidth / z, H = sc.clientHeight / z, { L, h, w, order, defH } = S, had = order ? order.length : L, most = ROWS - L + had;
    let n = had, y = 0, nc = Math.max(S.maxC + 8, 26);
    for (const g of S.drawings) { n = Math.max(n, g.at[0] + Math.ceil(g.h / defH) + 3); nc = Math.max(nc, g.at[2] + Math.ceil(g.w / S.defW) + 2); }
    for (const k of S.notes.keys()) { const c = k % COLS; n = Math.max(n, I((k - c) / COLS) + 2); nc = Math.max(nc, c + 2); }
    for (let i = 0; i < had; i++) y += h[order ? order[i] : i];
    S.most = most;
    S.n = Math.min(most, Math.max(n, had + Math.ceil(Math.max(0, H - y) / defH) + (had < n ? 0 : 1)));
    const ys = S.ys = new Float64Array(S.n + 1);
    for (let i = 0; i < S.n; i++) ys[i + 1] = ys[i] + (i < had ? h[order ? order[i] : i] : defH);
    nc = Math.min(COLS, nc);
    let x = 0;
    for (let c = 0; c < nc; c++) x += w[c];
    while (x < W && nc < COLS) x += w[nc++];
    S.nc = nc;
    S.xs = sum(w.subarray(0, nc));
    S.sel = S.sel.map((k, j) => clamp(k, 0, (j % 2 ? S.nc : S.n) - 1));
  }

  function passes(t, r, but) {
    for (const [c, f] of t.f) if (c !== but && !fits(f, val(r, c))) return false;
    return true;
  }
  function fits(f, k) {
    const text = k?.[2] ?? '';
    if (f.set && f.set.has(text) === f.not) return false;
    if (!f.op) return true;
    const n = numOf(k);
    // 숫자로 적은 조건은 숫자끼리, 글자로 적은 조건은 글자끼리 견준다.
    const low = text.toLowerCase(), less = a => a.n != null ? n != null && n < a.n : text !== '' && low < a.t, more = a => a.n != null ? n != null && n > a.n : text !== '' && low > a.t;
    if (f.op === 'has') return low.includes(f.a.t);
    if (f.op === 'eq') return low === f.a.t || n != null && n === f.a.n;
    if (f.op !== 'in') return f.op === 'gt' ? more(f.a) : less(f.a);
    return text !== '' && (f.a.n == null || n != null) && !less(f.a) && !more(f.b);
  }
  /** 조건에 적은 값: 견줄 글자와 숫자. 날짜 열에서는 날짜도 숫자로 바꾼다. */
  function term(s, date) {
    const t = s.trim().toLowerCase(), x = t.replace(/[,₩$\s원]/g, ''), day = date && t.match(/^(\d{4})[-./] ?(0?[1-9]|1[0-2])[-./] ?([0-2]?\d|3[01])\.?(?:\s+(\d{1,2}):(\d\d)(?::(\d\d))?)?$/);
    const n = day ? Date.UTC(day[1], day[2] - 1, day[3], day[4] ?? 0, day[5] ?? 0, day[6] ?? 0) / 864e5 + 25569 - (v.d1904 ? 1462 : 0) : /^[-+]?[\d.]+%$/.test(x) ? +(parseFloat(x) / 100).toPrecision(12) : x ? +x : NaN;
    return { t, n: Number.isFinite(n) ? n : null };
  }

  /** 견줄 때 쓰는 수. CSV의 날짜와 비율은 글자로 오므로 여기서 읽는다. */
  const numOf = k => k?.[4] ?? (v.csv && /%$|^\d{4}[-./] ?\d{1,2}[-./]/.test(k?.[2]) ? term(k[2], true).n : null);

  const collate = new Intl.Collator('ko').compare;
  const byText = list => list.sort(list.length < 30000 ? collate : undefined);
  /** 표의 자료 행을 엑셀과 같은 차례로: 숫자, 글자, 논리값, 빈 칸은 언제나 끝 */
  function sorted(t, gone) {
    const { c, dir } = t.sort, rows = [];
    for (let r = t.at[0] + 1; r <= t.at[2]; r++) if (!gone[r]) rows.push(r);
    const kind = new Uint8Array(rows.length), key = new Float64Array(rows.length), words = new Map();
    rows.forEach((r, i) => {
      const k = val(r, c), n = numOf(k);
      kind[i] = !k?.[2] ? 3 : n != null ? 0 : k[3] === 2 ? 2 : 1;
      if (!kind[i]) key[i] = n;
      else if (kind[i] < 3) { let w = words.get(k[2]); if (w == null) words.set(k[2], w = words.size); key[i] = w; }
    });
    const place = new Float64Array(words.size);
    byText([...words.keys()]).forEach((w, i) => { place[words.get(w)] = i; });
    for (let i = 0; i < rows.length; i++) if (kind[i] % 3) key[i] = place[key[i]];
    const order = Uint32Array.from(rows.keys()).sort((a, b) => (kind[a] === 3 || kind[b] === 3 ? kind[a] - kind[b] : dir * (kind[a] - kind[b] || key[a] - key[b])) || a - b);
    return Array.from(order, i => rows[i]);
  }

  const inside = (g, r, c) => r >= g[0] && r <= g[2] && c >= g[1] && c <= g[3];
  const tableAt = (r = R(S.sel[0]), c = S.sel[1]) => S.tb.find(t => inside(t.at, r, c));
  /** 엑셀처럼 빈 행과 빈 열로 둘러싸인 덩어리를 찾는다. 돌려주는 첫 행은 머리글이고, 그 위의 제목 줄은 뺀다. */
  function region(r, c) {
    if (S.reg && inside(S.reg, r, c)) return S.reg;
    let [a, b, e, f] = [r, c, r, c];
    const row = r => { const o = S.rows.get(r); if (o) for (let i = from(o, Math.max(0, b - 1)), k; (k = o[i]) && k[0] <= f + 1; i++) if (k[2]) return true; return false; };
    const col = c => { for (let r = a; r <= e; r++) if (val(r, c)?.[2]) return true; return false; };
    if (S.csv) [a, b, e, f] = [0, 0, S.maxR, S.maxC];
    else {
      if (!val(r, c)?.[2] && !row(r)) return null;
      for (let more = true; more;) {
        more = false;
        while (b > 0 && col(b - 1)) { b--; more = true; }
        while (f < S.maxC && col(f + 1)) { f++; more = true; }
        while (a > 0 && row(a - 1)) { a--; more = true; }
        while (e < S.maxR && row(e + 1)) { e++; more = true; }
      }
      const many = r => { let n = 0; for (let c = b; c <= f; c++) n += !!cell(r, c)?.[2]; return n; };
      const full = Math.max(...Array.from({ length: Math.min(10, e - a + 1) }, (_, i) => many(a + i)));
      if (f > b) while (a < e && many(a) < Math.max(2, full * .6)) a++;
      // 바로 아래 붙은 합계 줄은 자료와 섞지 않는다.
      if (e > a + 1 && /^(합\s*계|총\s*계|계|total)$/i.test(S.rows.get(e)?.find(k => k[2])?.[2].trim())) e--;
      // 두 줄 머리글은 아래 줄을 쓴다. 세로로 합친 칸의 이름은 val()이 찾아 준다.
      const first = a;
      for (const m of S.merges) if (m[0] === first && m[2] - m[0] < 4 && m[2] < e && m[1] >= b && m[3] <= f) a = Math.max(a, m[2]);
    }
    return S.reg = [a, b, e, f];
  }
  /** 고른 자리의 표. 없으면 둘레를 살펴 새로 만든다. */
  function table() {
    const r = R(S.sel[0]), c = S.sel[1], had = tableAt(r, c), [i0, c0, i1, c1] = norm();
    if (had) return had;
    // 제목이나 빈 칸을 고르고 있으면 시트의 첫 표를 쓴다.
    let at = region(r, c)?.slice();
    if (!at || at[2] <= at[0]) {
      let n = 0;
      for (const [r, row] of S.rows) { const k = row.find(k => k[2]), g = k && region(r, k[0]); if (g?.[2] > g?.[0] && g[3] > g[1]) { at = g.slice(); break; } if (++n > 200) break; }
    }
    // 한 줄만 골랐으면 그 줄이 머리글이다.
    if (at && i0 === i1 && (S.whole === 'row' || c1 > c0) && r < at[2]) at[0] = r;
    if (!at || at[2] <= at[0]) return void toast('정렬하거나 거를 표가 없습니다. 표 안의 칸을 고른 뒤 다시 해 주세요.', { key: 'filter' });
    const same = S.tb.find(t => t.at[0] <= at[2] && t.at[2] >= at[0] && t.at[1] <= at[3] && t.at[3] >= at[1]);
    if (same) return same;
    const t = { at, on: [], f: new Map(), sort: null, full: at[2] === S.maxR };
    S.tb.push(t);
    return t;
  }
  const nameOf = (t, c) => val(t.at[0], c)?.[2].replace(/\s+/g, ' ').trim() || colName(c) + '열';
  function toggleFilter() {
    const n = S.tb.length, t = table();
    if (!t) return;
    if (S.tb.length === n) { wipe(t); S.tb = S.tb.filter(x => x !== t); say('필터를 껐습니다'); } else say('필터를 켰습니다');
    refresh();
  }
  /** 표의 필터와 정렬을 푼다. 파일에 저장된 필터가 숨긴 행도 나온다. */
  function wipe(t) {
    t.f.clear();
    t.sort = null;
    unhide(S, t);
  }
  function unhide(s, t) {
    if (t.on.length) for (const r of [...s.hidR.keys()]) if (r > t.at[0] && r <= t.at[2]) s.hidR.delete(r);
    t.on = [];
  }
  const wipeAll = () => { S.tb.forEach(wipe); refresh(); };
  function sortBy(t, c, dir) {
    if (!t) return;
    const [a, , e] = t.at, m = S.merges.find(m => m[2] > m[0] && m[0] <= e && m[2] > a);
    if (m) return toast(`${ref(m[0], m[1])}:${ref(m[2], m[3])} 칸이 여러 행에 걸쳐 병합되어 있어 정렬할 수 없습니다`, { key: 'filter', ms: 5000 });
    // 행을 통째로 옮기므로 같은 행을 쓰는 다른 표의 정렬은 푼다.
    for (const x of S.tb) if (x !== t && x.at[0] < e && x.at[2] > a) x.sort = null;
    t.sort = t.sort?.c === c && t.sort.dir === dir ? null : { c, dir };
    busy(() => { refresh(); say(t.sort ? `${nameOf(t, c)} ${dir > 0 ? '오름차순' : '내림차순'}으로 정렬했습니다` : '정렬을 풀었습니다'); });
  }
  /** 큰 표를 다룰 때는 먼저 알리고 한 박자 뒤에 시작한다. */
  async function busy(f) {
    if (S.rows.size > 200000) { stat.textContent = '정렬하는 중'; await sleep(30); }
    f();
  }
  /** 줄 순서가 바뀐 뒤 화면을 다시 그린다. */
  function refresh() {
    arrange();
    S.top = sc.scrollTop; S.left = sc.scrollLeft;
    build();
    facts();
    recount();
  }
  /** 보이는 칸이 달라지면 열어 둔 찾기도 다시 센다. 상자를 떼고 부르면 find.js가 보던 자리를 지키며 새로 찾는다. */
  function recount() {
    const box = $('#find', d.el), on = document.activeElement;
    if (!box) return;
    box.remove();
    moved();
    for (const a of box.getAnimations()) a.finish();
    if (box.contains(on)) on.focus();
  }

  /** 필터 단추를 눌렀을 때의 상자. 고르는 즉시 표에 나타난다. */
  function openFilter(t, c, box) {
    if (!t) return;
    const f = t.f.get(c) ?? {}, all = new Map();
    let date = false, n = 0, word = 0;
    for (let r = t.at[0] + 1; r <= t.at[2]; r++) {
      if (S.hidR.has(r) || !passes(t, r, c)) continue;
      const k = val(r, c), x = k?.[2] ?? '', had = all.get(x), num = numOf(k);
      if (had) had.n++; else all.set(x, { n: 1, v: num });
      if (num != null) { n++; date ||= v.fmts?.[k[1]] < 0 || k[4] == null && !x.endsWith('%'); } else if (x) word++;
    }
    const nums = [], words = [];
    for (const [x, o] of all) if (x) o.v != null ? nums.push([o.v, x]) : words.push(x);
    const list = [...nums.sort((a, b) => a[0] - b[0]).map(p => p[1]), ...byText(words), ...(all.has('') ? [''] : [])];
    const up = n > word ? date ? ['오래된 순', '최근 순'] : ['작은 순', '큰 순'] : ['가나다순', '가나다 역순'];
    pop('sift', `${nameOf(t, c)} 정렬과 필터`, `<div class="two">${[1, -1].map((k, i) => `<button class="btn" aria-pressed="${t.sort?.c === c && t.sort.dir === k}" data-dir="${k}">${up[i]}</button>`).join('')}</div>
      ${t.on.includes(c) ? '<p>파일에 저장된 필터가 걸려 있습니다. 아래에서 지울 수 있습니다.</p>' : ''}
      <div class="cond"><select aria-label="조건"><option value="">조건 없음</option>${Object.entries(COND).map(([k, x]) => `<option value="${k}"${f.op === k ? ' selected' : ''}>${x}</option>`).join('')}</select><input type="text" class="a" aria-label="조건 값" spellcheck="false"><span>~</span><input type="text" class="b" aria-label="조건의 끝 값" spellcheck="false"></div>
      <input type="text" class="q" placeholder="값 찾기" aria-label="값 찾기" spellcheck="false">
      <label class="every"><input type="checkbox"><span></span></label><div class="vals" role="group" aria-label="값"></div><p class="tell" role="status"></p>
      <button class="btn off">이 열의 필터 지우기</button>`, box);
    const op = $('select', drop), a = $('.a', drop), b = $('.b', drop), q = $('.q', drop), vals = $('.vals', drop), every = $('.every', drop), note = $('.tell', drop);
    const example = list.find(Boolean) ?? '';
    a.value = f.a?.s ?? ''; b.value = f.b?.s ?? '';
    a.placeholder = b.placeholder = example.slice(0, 20);
    let shown = list;
    const has = x => !f.set || f.set.has(x) !== f.not;
    const apply = () => {
      if (f.op || f.set) t.f.set(c, f); else t.f.delete(c);
      refresh();
      $('.off', drop).disabled = !t.f.has(c) && !t.on.length;
      const left = shown.filter(has).length, i = $('input', every);
      i.checked = left === shown.length;
      i.indeterminate = left > 0 && left < shown.length;
    };
    // 새로 생긴 값이 뜻밖에 섞이거나 빠지지 않도록 고른 쪽과 뺀 쪽 가운데 적은 쪽을 적어 둔다.
    const choose = on => {
      const yes = list.filter(on);
      if (yes.length === list.length) f.set = null;
      else { f.not = yes.length > list.length / 2; f.set = new Set(f.not ? list.filter(x => !on(x)) : yes); }
      draw();
      apply();
    };
    const draw = () => {
      const s = q.value.trim().toLowerCase(), top = vals.scrollTop;
      shown = s ? list.filter(x => x.toLowerCase().includes(s)) : list;
      vals.innerHTML = shown.slice(0, 500).map((x, i) => `<div><label><input type="checkbox" data-i="${i}" tabindex="${i ? -1 : 0}"${has(x) ? ' checked' : ''}><span>${x ? esc(x.length > 200 ? x.slice(0, 200) + '…' : x) : '<i>빈 칸</i>'}</span><small>${count(all.get(x).n)}</small></label><button tabindex="-1" data-only="${i}" title="이 값만 보기 (Enter)">이것만</button></div>`).join('');
      vals.scrollTop = top;
      $('span', every).textContent = s ? `찾은 값 ${count(shown.length)}개 모두` : `모두 선택 (${count(list.length)}개)`;
      note.textContent = shown.length > 500 ? `앞의 500개만 보여 줍니다. 찾으면 나머지 ${count(shown.length - 500)}개도 나옵니다.` : s && shown.length ? 'Enter를 누르면 찾은 값만 남깁니다.' : shown.length ? '' : '맞는 값이 없습니다.';
    };
    const cond = () => {
      const x = op.value;
      for (const e of [a, b]) e.hidden = !x;
      b.hidden = $('.cond span', drop).hidden = x !== 'in';
      const on = x && a.value.trim() && (x !== 'in' || b.value.trim());
      Object.assign(f, on ? { op: x, a: { ...term(a.value, date), s: a.value }, b: { ...term(b.value, date), s: b.value } } : { op: null });
      apply();
    };
    let wait;
    op.onchange = () => { cond(); if (op.value) a.focus(); };
    a.oninput = b.oninput = () => { clearTimeout(wait); wait = setTimeout(cond, 120); };
    q.oninput = draw;
    q.onkeydown = e => { if (e.key === 'Enter' && !e.isComposing && shown.length) { const set = new Set(shown); choose(x => set.has(x)); } };
    $('input', every).onchange = e => { const set = new Set(shown), on = e.target.checked; choose(x => set.has(x) ? on : has(x)); };
    vals.onchange = e => { const x = shown[e.target.dataset.i], on = e.target.checked, i = e.target.dataset.i; choose(y => y === x ? on : has(y)); $(`[data-i="${i}"]`, vals)?.focus(); };
    vals.onclick = e => { const i = e.target.dataset.only; if (i) choose(y => y === shown[i]); };
    vals.onkeydown = e => {
      const i = +e.target.dataset.i, by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (by) $(`[data-i="${i + by}"]`, vals)?.focus();
      else if (e.key === 'Enter') choose(y => y === shown[i]);
      else return;
      e.preventDefault();
    };
    drop.querySelectorAll('[data-dir]').forEach(b => { b.onclick = () => { drop.hidePopover(); sortBy(t, c, +b.dataset.dir); }; });
    $('.off', drop).onclick = () => { t.f.delete(c); unhide(S, t); drop.hidePopover(); refresh(); };
    draw();
    for (const e of [a, b]) e.hidden = !op.value;
    b.hidden = $('.cond span', drop).hidden = op.value !== 'in';
    $('input', every).checked = shown.every(has);
    $('input', every).indeterminate = !shown.every(has) && shown.some(has);
    $('.off', drop).disabled = !t.f.has(c) && !t.on.length;
    settle(box);
    q.focus();
  }
  /** 지금 열의 필터 상자. 필터가 꺼져 있으면 켠다. */
  function filterHere() {
    const t = table();
    if (!t) return;
    refresh();
    const c = clamp(S.sel[1], t.at[1], t.at[3]);
    reveal(S.sel[2], c);
    openFilter(t, c, spot(I(t.at[0]), c));
  }

  /** 걸러지거나 숨은 것이 있으면 언제나 보이게 적는다. */
  function facts() {
    const out = [], cols = [...S.hidC.keys()].filter(c => c <= S.maxC).length, rows = [...S.hidR.keys()].filter(r => r <= S.maxR).length;
    const on = S.tb.filter(t => t.f.size);
    for (const t of on) {
      let shown = 0;
      for (let r = t.at[0] + 1; r <= t.at[2]; r++) shown += !S.gone[r];
      out.push([`${count(t.at[2] - t.at[0])}개 중 ${count(shown)}개 행`, '필터 지우기', () => { t.f.clear(); refresh(); }, [...t.f.keys()].map(c => nameOf(t, c)).join(', ') + ' 열로 걸렀습니다']);
    }
    for (const t of S.tb) if (t.sort) out.push([`${nameOf(t, t.sort.c)} ${t.sort.dir > 0 ? '오름차순' : '내림차순'}`, '정렬 풀기', () => { t.sort = null; refresh(); }, '화면에서만 정렬했습니다. 행 번호는 파일의 번호 그대로입니다.']);
    if (rows) out.push([`숨은 행 ${count(rows)}개`, null, showRows, S.tb.some(t => t.on.length) ? '파일에 저장된 필터가 숨긴 행이 있습니다. 누르면 모두 보입니다.' : '누르면 모두 보입니다.']);
    if (cols) out.push([`숨은 열 ${count(cols)}개`, null, showCols, '누르면 모두 보입니다.']);
    const box = $('.facts', el);
    box.innerHTML = out.map(([text, x, , why], i) => x ? `<span class="fact" title="${esc(why)}">${esc(text)}<button data-i="${i}" aria-label="${x}" title="${x}">${icon('x')}</button></span>` : `<button class="fact" data-i="${i}" title="${esc(why)}">${esc(text)}</button>`).join('');
    box.onclick = e => { const b = e.target.closest('button'); if (b) { out[b.dataset.i][2](); sc.focus(); } };
    const c = S.csv, b = $('.csv', foot), cut = $('.cut', foot);
    b.hidden = !c;
    if (c) { b.textContent = `${(ENC[c.enc] ?? c.enc).replace(/ \(.*/, '')}, ${SEP[c.sep] ?? c.sep}`; b.title = '파일을 읽는 방법. 글자가 깨지거나 칸이 어긋나면 바꿔 보세요.'; }
    const over = c && (c.rows > ROWS || c.cols > COLS);
    cut.hidden = !over;
    if (over) cut.textContent = c.rows > ROWS ? `${count(c.rows)}행 중 ${count(ROWS)}행까지만 표시` : `${count(c.cols)}열 중 ${count(COLS)}열까지만 표시`;
    const hid = v.sheets.map((_, i) => i).filter(i => !seen(i)), h = $('.hid', foot);
    h.hidden = !hid.length;
    h.textContent = `숨은 시트 ${hid.length}개`;
    h.title = '눌러서 볼 시트를 고릅니다';
  }
  function showRows() { S.hidR.clear(); S.shown = true; for (const t of S.tb) t.on = []; refresh(); }
  function showCols() { S.bare = true; for (const [c, w] of S.hidC) S.w[c] = w; S.hidC.clear(); S.mineC = null; refresh(); }
  const showAll = () => { for (const t of S.tb) t.f.clear(); showRows(); showCols(); };
  function hideCols() {
    const [, b, , d] = grown();
    for (let c = b; c <= d; c++) if (S.w[c]) { S.hidC.set(c, S.w[c]); S.w[c] = 0; (S.mineC ??= new Set()).add(c); }
    S.sel = [S.sel[0], b, S.sel[0], b];
    S.whole = null;
    refresh();
  }

  // ───────── 그리기 ─────────
  let layers = [];
  /** 지금 창에서 고정할 수 있는 [줄 수, 열 수]. 고정한 곳이 창을 다 덮으면 나머지를 볼 수 없으므로 그쪽은 고정하지 않는다. */
  function held([r, c] = S.freeze) {
    const i = rank(r);
    if (!sc.clientWidth) return [i, c];
    return [(S.ys[i] + HH + 3 * S.defH) * z <= sc.clientHeight ? i : 0, (S.xs[c] + HW + S.defW) * z <= sc.clientWidth ? c : 0];
  }
  /** 배율과 창에 맞춰 머리글의 크기와 고정할 만큼(S.fr, S.fc)을 정한다. S.freeze는 파일이나 사용자가 정한 그대로다. */
  function pin() {
    // 머리글은 작게 볼 때 더 작아지지 않는다.
    const u = Math.max(1, 1 / z);
    HH = 24 * u;
    HW = Math.max(38, String(S.L).length * 8 + 14) * u;
    [S.fr, S.fc] = held();
    return u;
  }
  /** 창을 채우려면 칸이 더 있어야 하는가. 남은 열이 모두 숨어 있으면 더 채울 것이 없다. */
  const short = () => S.nc < COLS && S.xs[S.nc] < sc.clientWidth / z || S.n < S.most && S.ys[S.n] < sc.clientHeight / z;
  function build() {
    if (short()) measure();
    const u = pin(), { fr, fc, xs, ys } = S;
    const W = xs[S.nc] + HW, H = ys[S.n] + HH, fw = xs[fc] + HW, fh = ys[fr] + HH;
    sc.innerHTML = `<div class="cv" style="width:${W}px;height:${H}px;zoom:${z};--z:${z};--u:${u}">
      <div class="ly" style="width:${W}px;height:${H}px"></div>
      <div class="ly top ${fr ? 'fb' : ''}" style="width:${W}px;height:${fh}px"></div>
      <div class="ly left ${fc ? 'fr' : ''}" style="width:${fw}px;height:${H}px"></div>
      <div class="ly cor ${fr ? 'fb' : ''} ${fc ? 'fr' : ''}" style="width:${fw}px;height:${fh}px"></div></div>`;
    layers = [...sc.querySelectorAll('.ly')].map((el, i) => {
      el.innerHTML = '<div class="cells"></div><div class="draw"></div><div class="cross"></div><div class="cross"></div><div class="sel"></div><div class="heads"></div>';
      const [cells, draw, cr, cc, sel, heads] = el.children;
      return { cells, draw, cr, cc, sel, heads, top: i & 1, left: i >> 1 };
    });
    for (const g of S.drawings) {
      const p = place(g);
      // 틀 고정 선에 걸친 그림은 걸친 쪽마다 넣고, 저마다 제 몫만 보인다.
      if (p) for (const l of layers) if ((l.top ? p.y < ys[fr] : p.y + Math.max(1, g.h) > ys[fr]) && (l.left ? p.x < xs[fc] : p.x + Math.max(1, g.w) > xs[fc])) l.draw.insertAdjacentHTML('beforeend', `<div class="dr" style="left:${p.x + HW}px;top:${p.y + HH}px;width:${g.w}px;height:${g.h}px">${g.html}</div>`);
    }
    sc.scrollTo(S.left, S.top);
    paint();
    select(false);
  }
  /** 그림의 자리. 한 행 안에 든 그림(상품 사진 등)은 정렬하거나 거를 때 그 행을 따라간다. */
  function place(g) {
    const [r, dy, c, dx] = g.at, row = r < S.L && dy + g.h <= S.h[r] + 3, i = row ? I(r) : rank(r);
    if (i < 0) return null;
    const over = (a, k, n, d) => k <= n ? a[k] : a[n] + (k - n) * d;
    return { i, c, x: over(S.xs, c, S.nc, S.defW) + dx, y: over(S.ys, i, S.n, S.defH) + dy };
  }

  function paint() {
    if (!S || !layers.length || !sc.clientWidth) return;
    const { fr, fc } = S;
    if (short() || String(held()) !== String([fr, fc])) { S.top = sc.scrollTop; S.left = sc.scrollLeft; return build(); }
    const x = sc.scrollLeft / z, y = sc.scrollTop / z, w = sc.clientWidth / z, h = sc.clientHeight / z;
    // 여유분을 두고 그려서 짧은 스크롤에는 다시 그리지 않는다.
    const r0 = Math.max(fr, find(S.ys, y + S.ys[fr])), r1 = find(S.ys, y + h), c0 = Math.max(fc, find(S.xs, x + S.xs[fc])), c1 = find(S.xs, x + w);
    // 한 번에 멀리 가는 동안에는 여유분을 그리지 않는다.
    const far = Math.abs(y - S.lastY) > h / 3 || Math.abs(x - S.lastX) > w / 3, pr = far ? 0 : 14, pc = far ? 0 : 5;
    S.lastY = y; S.lastX = x;
    for (const l of layers) {
      const need = [l.top ? 0 : r0, l.top ? fr - 1 : r1, l.left ? 0 : c0, l.left ? fc - 1 : c1];
      const g = l.got;
      if (g && need[0] >= g[0] && need[1] <= g[1] && need[2] >= g[2] && need[3] <= g[3]) continue;
      l.got = [l.top ? 0 : Math.max(fr, r0 - pr), l.top ? fr - 1 : Math.min(S.n - 1, r1 + pr), l.left ? 0 : Math.max(fc, c0 - pc), l.left ? fc - 1 : Math.min(S.nc - 1, c1 + pc)];
      if (z < TINY) l.cells.replaceChildren(...sketch(...l.got)); else l.cells.innerHTML = cells(...l.got);
      heads(l);
    }
  }

  function cells(r0, r1, c0, c1) {
    if (r1 < r0 || c1 < c0) return '';
    const { xs, ys } = S, o = [], y0 = ys[r0] + HH, y1 = ys[r1 + 1] + HH, x0 = xs[c0] + HW, x1 = xs[c1 + 1] + HW;
    for (let c = c0; c <= c1; c++) if (S.colS[c] && xs[c + 1] > xs[c]) o.push(`<i class="c s${S.colS[c]}" style="left:${xs[c] + HW}px;top:${y0}px;width:${xs[c + 1] - xs[c]}px;height:${y1 - y0}px"></i>`);
    if (S.grid) {
      for (let c = c0; c <= c1; c++) if (xs[c + 1] > xs[c]) o.push(`<i class="gl" style="left:${xs[c + 1] + HW - 1}px;top:${y0}px;width:1px;height:${y1 - y0}px"></i>`);
      for (let i = r0; i <= r1; i++) o.push(`<i class="gl" style="top:${ys[i + 1] + HH - 1}px;left:${x0}px;height:1px;width:${x1 - x0}px"></i>`);
    }
    for (const m of S.ms) if (m[0] <= r1 && m[2] >= r0 && m[1] <= c1 && m[3] >= c0) { const r = m[4] ?? m[0]; o.push(one(m[0], r, m[1], cell(r, m[1]) ?? [m[1], 0, '', 0], m)); }
    for (let i = r0; i <= r1; i++) {
      const r = R(i), row = S.rows.get(r);
      if (!row) continue;
      // 화면 밖에서 넘쳐 들어오는 글자를 위해 양옆을 조금 더 본다. "선택 영역의 가운데로"는 글자가 든 첫 칸까지 거슬러 간다.
      let j = from(row, Math.max(0, c0 - 12)), k;
      while (j && across[row[j]?.[1]] && !row[j][2]) j--;
      for (; (k = row[j]) && k[0] <= c1 + 12; j++) if (xs[k[0] + 1] > xs[k[0]]) {
        const c = k[0], out = c < c0 ? 'r' : c > c1 && 'l';
        const m = S.over.size && S.over.get(i * COLS + c);
        if (out && (m || !shape(i, r, c, k, xs[c + 1] - xs[c])[out])) continue;
        if (m) { if (i !== m[0] || c !== m[1]) o.push(`<i class="c s${k[1]} ov" style="${box(i, c, i, c)}"></i>`); }
        else o.push(one(i, r, c, k));
      }
    }
    for (const t of S.tb) {
      const i = I(t.at[0]);
      if (i >= r0 && i <= r1) for (let c = Math.max(c0, t.at[1]); c <= Math.min(c1, t.at[3]); c++) if (xs[c + 1] - xs[c] > 20) {
        const on = t.f.has(c) || t.on.includes(c), dir = t.sort?.c === c && t.sort.dir, name = nameOf(t, c);
        o.push(`<button class="fa${on || dir ? ' on' : ''}" tabindex="-1" data-t="${S.tb.indexOf(t)}" data-c="${c}" aria-label="${esc(name)} 정렬과 필터" title="정렬과 필터 (Alt+↓)" style="left:${xs[c + 1] + HW - 19}px;top:${ys[i + 1] + HH - 19}px">${dir ? icon(dir > 0 ? 'up' : 'down') : ''}${on ? FUNNEL : dir ? '' : icon('down')}</button>`);
      }
    }
    for (const [key] of S.notes) {
      const c = key % COLS, i = I((key - c) / COLS), m = i >= 0 && S.over.get(i * COLS + c);
      if (i >= r0 && i <= r1 && c >= c0 && c <= c1 && xs[c + 1] > xs[c]) o.push(`<i class="nt" style="left:${xs[(m ? m[3] : c) + 1] + HW - 8}px;top:${ys[i] + HH}px"></i>`);
    }
    return o.join('');
  }

  // 셀 상자는 왼쪽·위 눈금선을 1px 덮어서 이웃과 테두리를 나눠 쓴다.
  const box = (r, c, r2, c2) => `left:${S.xs[c] + HW - 1}px;top:${S.ys[r] + HH - 1}px;width:${S.xs[c2 + 1] - S.xs[c] + 1}px;height:${S.ys[r2 + 1] - S.ys[r] + 1}px`;
  const dark = () => prefs.tone === 'dark';

  function one(i, r, c, k, m) {
    const [, s, text, kind, , , css, html] = k, w = S.xs[(m ? m[3] : c) + 1] - S.xs[c];
    const g = shape(i, r, c, k, w, m), t = g.t, spill = spread(g);
    const l = S.links[`${r},${c}`], bar = css?.includes('background-image'), fill = filled[s] || css?.includes('background:');
    let own = css ? tune(css) : '';
    // 데이터 막대는 종이 위에 얹혀 있어 어두운 종이에서는 막대도 어두워야 글자가 읽힌다.
    if (bar && dark()) own = own.replace(/(gradient\()(#\w+)/, '$1color-mix(in oklab, $2 45%, var(--paper))');
    return `<div class="c s${s} k${kind}${fill ? ' fl' : ''}${spill ? ' sp1' : ''}${m ? S.grid && !bar ? ' mm gr' : ' mm' : ''}${l ? ' lk' : ''}${marks?.has(r * COLS + c) ? ' hit' : ''}" style="${box(i, c, m ? m[2] : i, m ? m[3] : c)};${esc(own)}${spill}">${t ? `<span${shifted(g)}>${html ? (wraps[s] ? html : html.replace(/\n/g, ' ')).replace(/style="[^"]*"/g, x => x.replace(/(["; ])color:/g, '$1--fc:')) : esc(t)}</span>` : ''}</div>`;
  }
  /** 칸에 들어갈 글자와, 엑셀처럼 빈 옆 칸으로 넘쳐 보일 폭(왼쪽 l, 오른쪽 r). more는 "선택 영역의 가운데로" 맞춘 글자가 더 쓰는 오른쪽 칸들의 폭이다. */
  function shape(i, r, c, k, w, m, ink = dark()) {
    const [, s, , kind] = k;
    let text = k[2];
    // 숫자는 줄 바꿈을 켜도 나누지 않는다. 나누면 뒤쪽 자리만 보여 다른 수로 읽힌다.
    if (!text || wraps[s] && (kind !== 1 || text.includes('\n'))) return { t: text };
    w -= pads[s];
    // 줄 바꿈을 켜지 않은 칸은 엑셀처럼 한 줄로 보인다.
    text = text.replace(/\s*\n\s*/g, ' ');
    if (m || upright[s]) return { t: kind === 1 && !upright[s] ? fitNumber(k, w) : text };
    const row = S.rows.get(r), free = e => e >= 0 && e < S.nc && !pickCell(row, e)?.[2] && !(S.over.size && S.over.get(i * COLS + e));
    // 어두운 종이에서는 채우기가 달라지는 칸에서 멈춘다. 글자색이 제 칸에 맞춰져 있어 그 너머에서는 읽히지 않는다.
    const lit = (k, c) => !!(filled[k ? k[1] : S.colS[c]] || k?.[6]?.includes('background:')), on = e => free(e) && (!ink || lit(pickCell(row, e), e) === lit(k, c));
    let a = c, e = c + 1;
    if (across[s]) while (across[pickCell(row, e)?.[1]] && free(e)) e++;
    const more = e > c + 1 ? S.xs[e] - S.xs[c + 1] : 0;
    if (kind === 1) return { t: fitNumber(k, w + more), r: more, more };
    // 넉넉히 들어가는 글자는 옆 칸을 살피지 않는다. 채우기 맞춤은 넘치지 않는다.
    if (aligned[s] === 'fill' || !k[7] && wide(s, text) * 1.2 + 8 < w + more) return { t: text, r: more, more };
    const to = aligned[s] ?? (kind === 2 ? 'center' : 'flex-start');
    if (to !== 'flex-end') while (e < c + 40 && on(e)) e++;
    if (to !== 'flex-start') while (a > c - 40 && on(a - 1)) a--;
    return { t: text, l: S.xs[c] - S.xs[a], r: S.xs[e] - S.xs[c + 1], more };
  }
  // 글자는 제자리에 두고 보이는 테두리만 넓힌다. 글자가 있는 옆 칸에는 닿지 않게 2px을 남긴다.
  const spread = ({ l = 0, r = 0 }) => l > 2 || r > 2 ? `;clip-path:inset(0 ${Math.min(0, 2 - r)}px 0 ${Math.min(0, 2 - l)}px)` : '';
  const shifted = ({ more }) => more ? ` style="margin-left:${more}px"` : '';

  /** 칸보다 긴 숫자: 일반 형식은 소수를 줄이고 지수로 적어 보고, 그래도 넘치면 ###. */
  const widths = new Map();
  let last;
  function fitNumber([, s, text, , n], w) {
    if (last !== s) { ctx.font = fonts[s] ?? fonts[0]; last = s; }
    const fits = t => { const k = s + t.replace(/\d/g, '0'); let x = widths.get(k); if (x == null) widths.set(k, x = ctx.measureText(t).width); return x <= w - 4; };
    if (fits(text)) return text;
    // 소수는 일반 형식만 줄인다. CSV는 형식이 없어 파일에 적힌 그대로 둔다.
    if (general(s)) {
      for (let p = Math.min(9, text.split('.')[1]?.length ?? 0) - 1; p >= 0; p--) {
        const t = String(+n.toFixed(p));
        if (/^-?[\d.]+$/.test(text) && +t && fits(t)) return t;
      }
      for (let p = 5; p >= 0; p--) {
        const t = n.toExponential(p).replace(/\.?0*e(.)(\d+)/, (_, a, b) => 'E' + a + b.padStart(2, '0'));
        if (fits(t)) return t;
      }
      if (Math.abs(n) < .5 && fits('0')) return '0';
    }
    return '#'.repeat(Math.max(1, Math.floor((w - 4) / ctx.measureText('#').width)));
  }

  /** 아주 작게 볼 때의 그림: 채우기 색과 글자 자리만 남겨 표의 생김새를 보여 준다. */
  function sketch(r0, r1, c0, c1) {
    if (r1 < r0 || c1 < c0) return [];
    const { xs, ys } = S, q = z * devicePixelRatio, x0 = xs[c0], y0 = ys[r0], w = xs[c1 + 1] - x0, h = ys[r1 + 1] - y0;
    const cv = Object.assign(document.createElement('canvas'), { width: Math.ceil(w * q), height: Math.ceil(h * q) }), g = cv.getContext('2d'), ink = dark() ? '#dfe3ea' : '#1a1f28';
    cv.style.cssText = `position:absolute;left:${x0 + HW}px;top:${y0 + HH}px;width:${w}px;height:${h}px`;
    g.scale(q, q);
    g.translate(-x0, -y0);
    const look = css => [css.match(/background:[^;#r]*(#\w+|rgba?\([^)]*\))/)?.[1], css.match(/(?:^|;)color:([^;]+)/)?.[1]], styles = v.css.map(look);
    const draw = (i, r, c, k, m) => {
      const [, s, text, kind, , , css] = k, own = css ? look(css) : [], x = xs[c], cw = xs[(m ? m[3] : c) + 1] - x, y = ys[i], ch = ys[(m ? m[2] : i) + 1] - y, bg = own[0] ?? styles[s]?.[0];
      if (bg) { g.fillStyle = bg; g.fillRect(x, y, cw, ch); }
      const bar = css?.match(/gradient\((#\w+) 0 0\);background-size:([\d.]+)%/);
      if (bar) { g.fillStyle = bar[1]; g.fillRect(x, y, cw * bar[2] / 100, ch); }
      if (!text) return;
      const tw = Math.min(cw - 6, wide(s, text)), size = sizes[s] ?? 14, mid = v.css[s]?.includes('justify-content:center') || kind === 2, end = v.css[s]?.includes('justify-content:flex-end') || kind === 1 && !aligned[s];
      g.fillStyle = marks?.has(r * COLS + c) ? '#ff9a2e' : own[1] ?? styles[s]?.[1] ?? ink;
      g.globalAlpha = .62;
      if (!bg && dark()) g.fillStyle = ink;
      g.fillRect(x + (mid ? (cw - tw) / 2 : end ? cw - tw - 3 : 3), y + ch - size * .95, tw, size * .5);
      g.globalAlpha = 1;
    };
    for (let i = r0; i <= r1; i++) {
      const r = R(i), row = S.rows.get(r);
      if (row) for (let j = from(row, c0), k; (k = row[j]) && k[0] <= c1; j++) if (xs[k[0] + 1] > xs[k[0]] && !(S.over.size && S.over.has(i * COLS + k[0]))) draw(i, r, k[0], k);
    }
    for (const m of S.ms) if (m[0] <= r1 && m[2] >= r0 && m[1] <= c1 && m[3] >= c0) { const r = m[4] ?? m[0], k = cell(r, m[1]); if (k) draw(m[0], r, m[1], k, m); }
    return [cv];
  }

  function heads(l) {
    const { xs, ys } = S, [r0, r1, c0, c1] = l.got, [a, b, c, d] = grown(), o = [];
    // 칸이 좁아 글자가 겹칠 만큼 작아지면 몇 칸에 하나씩만 적는다.
    const each = (px, min) => [1, 2, 5, 10, 20, 50, 100].find(k => k * px * z >= min) ?? 200;
    if (l.top) {
      const k = each(S.defW, 22);
      for (let i = c0 - c0 % k; i <= c1; i += k) {
        const e = Math.min(S.nc, i + k), w = xs[e] - xs[i];
        if (w > 0) o.push(`<div class="hh ${e > b && i <= d ? 'on' : ''}${S.hidC.size && i && !S.w[i - 1] ? ' gapx' : ''}" style="left:${xs[i] + HW}px;top:0;width:${w}px;height:${HH}px">${colName(i)}${k === 1 ? `<i class="ez" data-c="${i}"></i>` : ''}</div>`);
      }
    }
    if (l.left) {
      const k = each(S.defH, 13), cut = S.tb.filter(t => t.f.size || t.on.length), sort = S.tb.some(t => t.sort);
      for (let i = r0 - r0 % k; i <= r1; i += k) {
        const e = Math.min(S.n, i + k), r = R(i), kept = cut.some(t => r > t.at[0] && r <= t.at[2] + 1), gap = k === 1 && S.order && !sort && !kept && r !== (i ? R(i - 1) + 1 : 0);
        o.push(`<div class="hh ${e > a && i <= c ? 'on' : ''}${gap ? ' gap' : ''}${kept ? ' kept' : ''}" style="top:${ys[i] + HH}px;left:0;height:${ys[e] - ys[i]}px;width:${HW}px">${r + 1}${k === 1 ? `<i class="ey" data-r="${i}"></i>` : ''}</div>`);
      }
    }
    if (l.top && l.left) o.push(`<div class="hh all" style="left:0;top:0;width:${HW}px;height:${HH}px"></div>`);
    l.heads.innerHTML = o.join('');
  }

  // ───────── 선택 ─────────
  /** 고른 범위 [위, 왼쪽, 아래, 오른쪽]. whole은 머리글로 고른 열('col')이나 행('row') */
  const norm = ([r, c, r2, c2] = S.sel) => [S.whole === 'col' ? 0 : Math.min(r, r2), S.whole === 'row' ? 0 : Math.min(c, c2), S.whole === 'col' ? S.n - 1 : Math.max(r, r2), S.whole === 'row' ? S.nc - 1 : Math.max(c, c2)];
  function grown() {
    let g = norm();
    // 행·열 머리글로 고른 범위는 병합된 제목 때문에 옆 줄까지 번지지 않는다.
    if (S.whole || !S.ms.length) return g;
    // 어느 쪽 가장자리든 걸친 병합은 통째로 들어온다.
    for (let more = true; more;) {
      more = false;
      for (const m of S.ms) if (m[0] <= g[2] && m[2] >= g[0] && m[1] <= g[3] && m[3] >= g[1] && (m[0] < g[0] || m[2] > g[2] || m[1] < g[1] || m[3] > g[3])) {
        g = [Math.min(g[0], m[0]), Math.min(g[1], m[1]), Math.max(g[2], m[2]), Math.max(g[3], m[3])];
        more = true;
      }
    }
    return g;
  }
  function select(scroll = true, speak) {
    const [a, b, c, d] = grown(), { xs, ys } = S, r = R(S.sel[0]), k = val(r, S.sel[1]);
    const one = a === c && b === d || !!S.over.get(S.sel[0] * COLS + S.sel[1]) && S.sel[0] === S.sel[2] && S.sel[1] === S.sel[3], e = 1 + 1 / z;
    for (const l of layers) {
      Object.assign(l.sel.style, { transform: `translate(${xs[b] + HW - e}px,${ys[a] + HH - e}px)`, width: xs[d + 1] - xs[b] + e + 1 / z + 'px', height: ys[c + 1] - ys[a] + e + 1 / z + 'px' });
      l.sel.classList.toggle('one', one);
      l.cr.hidden = l.cc.hidden = !cross && !S.found;
      const i = S.sel[2], j = S.sel[3];
      Object.assign(l.cr.style, { left: HW + 'px', top: ys[i] + HH + 'px', width: xs[S.nc] + 'px', height: ys[i + 1] - ys[i] + 'px' });
      Object.assign(l.cc.style, { top: HH + 'px', left: xs[j] + HW + 'px', height: ys[S.n] + 'px', width: xs[j + 1] - xs[j] + 'px' });
      if (l.got) heads(l);
    }
    const bar = $('.fx .v', el);
    $('.fx .at', el).textContent = ref(r, S.sel[1]);
    bar.textContent = k?.[5] ?? k?.[2] ?? '';
    bar.scrollTop = 0;
    book.classList.toggle('cutoff', !book.classList.contains('tall') && (bar.scrollWidth > bar.clientWidth + 1 || bar.textContent.includes('\n')));
    stats(a, b, c, d);
    showNote();
    if (!side.hidden && side.dataset.kind === 'row') rowList();
    if (scroll) reveal(S.sel[2], S.sel[3], S.found);
    if (speak) say(one ? `${ref(r, S.sel[1])}, ${k?.[2] || '빈 칸'}${S.notes.has(r * COLS + S.sel[1]) ? ', 메모 있음' : ''}` : S.whole === 'col' ? `${colName(b)}${d > b ? ':' + colName(d) : ''}열` : S.whole === 'row' ? `${R(a) + 1}${c > a ? ':' + (R(c) + 1) : ''}행` : `${ref(R(a), b)}:${ref(R(c), d)}`);
  }
  function reveal(i, c, middle) {
    const { xs, ys, fr, fc } = S;
    let x = sc.scrollLeft, y = sc.scrollTop;
    const y0 = (ys[i] - ys[fr]) * z, y1 = (ys[i + 1] + HH) * z - sc.clientHeight + 2, x0 = (xs[c] - xs[fc]) * z, x1 = (xs[c + 1] + HW) * z - sc.clientWidth + 2;
    if (i >= fr && S.whole !== 'col') y = middle && (y > y0 || y < y1) ? (y0 + y1) / 2 : Math.min(y0, Math.max(y, y1));
    if (c >= fc && S.whole !== 'row') x = middle && (x > x0 || x < x1) ? (x0 + x1) / 2 : Math.min(x0, Math.max(x, x1));
    if (x !== sc.scrollLeft || y !== sc.scrollTop) sc.scrollTo({ left: x, top: y });
  }
  /** 열이 모두 숨어 보이지 않는 칸인가 */
  const thin = (i, c, m = S.over.get(i * COLS + c)) => S.xs[(m ? m[3] : c) + 1] === S.xs[m ? m[1] : c];
  /** 칸이 창에서 차지하는 자리 */
  function spot(i, c, m = S.over.get(i * COLS + c)) {
    const r = sc.getBoundingClientRect(), { xs, ys } = S, dx = c < S.fc ? 0 : sc.scrollLeft, dy = i < S.fr ? 0 : sc.scrollTop;
    const left = r.left + (xs[c] + HW) * z - dx, top = r.top + (ys[i] + HH) * z - dy;
    return { left, top, right: r.left + (xs[(m ? m[3] : c) + 1] + HW) * z - dx, bottom: r.top + (ys[(m ? m[2] : i) + 1] + HH) * z - dy };
  }

  let turnS = 0;
  /** 고른 칸들의 통계. 표시 형식이 하나면 그 형식으로 적는다. */
  async function stats(a, b, c, d) {
    const me = ++turnS;
    let n = 0, all = 0, sum = 0, lo = Infinity, hi = -Infinity, s, same = true;
    if (a !== c || b !== d) each(a, c, row => {
      for (let i = from(row, b), k; (k = row[i]) && k[0] <= d; i++) if (k[2] !== '' && S.w[k[0]]) {
        all++;
        const x = k[4];
        if (x == null) continue;
        n++; sum += x;
        if (x < lo) lo = x;
        if (x > hi) hi = x;
        if (s == null) s = k[1]; else if (same && k[1] !== s && v.fmts?.[k[1]] !== v.fmts?.[s]) same = false;
      }
    });
    let nums = n ? [['평균', sum / n], ['최소', lo], ['최대', hi], ['합계', sum]] : [];
    const kind = n && same ? v.fmts?.[s] ?? 0 : 0;
    // 날짜는 더해도 뜻이 없다.
    if (kind < 0) nums.pop();
    let text = nums.map(([, x]) => fmt.format(x));
    if (kind && all > 1) text = await api('sheet', { id: v.id, sheet: at, style: s, nums: nums.map(x => x[1]) }).catch(() => text);
    if (me !== turnS) return;
    const out = all < 2 ? [] : nums.map(([k], i) => [k, text[i], nums[i][1]]);
    if (all > 1) out.splice(n ? 1 : 0, 0, ['개수', count(all), all]);
    stat.innerHTML = out.map(([k, x, raw], i) => `<button data-i="${i}" class="${k === '합계' || !n || kind < 0 && k === '개수' ? 'key' : ''}" title="눌러서 복사${typeof raw === 'number' && k !== '개수' ? ' · 정확한 값 ' + esc(String(raw)) : ''}">${k} <b>${esc(x)}</b></button>`).join('') + (out.length > 1 ? `<button class="ib rest" aria-label="통계 모두 보기" title="통계 모두 보기">${icon('up')}</button>` : '');
    stat.onclick = e => {
      const b = e.target.closest('button');
      if (b?.dataset.i) copyText(out[b.dataset.i][1], `${out[b.dataset.i][0]}을 복사했습니다`.replace('개수을', '개수를').replace('최소을', '최솟값을').replace('최대을', '최댓값을').replace('합계을', '합계를'));
      else if (b) menu(out.map(([k, x]) => ({ name: `${k}  ${x}`, run: () => copyText(x) })), { type: 'click', currentTarget: b, detail: e.detail });
    };
  }

  function hit(e) {
    const r = sc.getBoundingClientRect(), { fr, fc } = S;
    let x = (e.clientX - r.left) / z - HW, y = (e.clientY - r.top) / z - HH;
    if (x > S.xs[fc]) x += sc.scrollLeft / z;
    if (y > S.ys[fr]) y += sc.scrollTop / z;
    return [find(S.ys, Math.max(0, y)), find(S.xs, Math.max(0, x))];
  }
  /** 머리글을 눌렀는가: 'col' | 'row' | 'all' | null */
  function zone(e) {
    const r = sc.getBoundingClientRect(), top = (e.clientY - r.top) / z < HH, left = (e.clientX - r.left) / z < HW;
    return top && left ? 'all' : top ? 'col' : left ? 'row' : null;
  }
  const drag = (e, move, done) => {
    // 처음 움직일 때 잡아야 두 번 누르기가 원래 요소에 전해진다.
    sc.onpointermove = x => { if (!sc.hasPointerCapture(e.pointerId)) sc.setPointerCapture(e.pointerId); move(x); };
    sc.onpointerup = sc.onpointercancel = x => { sc.onpointermove = hover; sc.onpointerup = sc.onpointercancel = null; sc.classList.remove('drag-sel'); done?.(x); };
  };
  sc.onpointerdown = e => {
    const r = sc.getBoundingClientRect();
    if (e.button || e.clientX - r.left > sc.clientWidth || e.clientY - r.top > sc.clientHeight || e.target.closest('.fa')) return;
    const edge = e.target.closest('.ez, .ey');
    if (edge) return resize(e, edge);
    const kind = zone(e);
    let [i, c] = hit(e);
    S.found = false;
    if (kind === 'all') { S.whole = null; S.sel = [0, 0, lastRow(), S.maxC]; return select(false); }
    if (!kind) { const m = S.over.get(i * COLS + c); if (m) [i, c] = m; }
    S.sel = e.shiftKey && (S.whole ?? null) === kind ? [S.sel[0], S.sel[1], i, c] : [i, c, i, c];
    S.whole = kind;
    const l = !kind && !e.shiftKey && e.target.closest('.lk') && S.links[`${R(i)},${c}`];
    let moved = false;
    drag(e, e => {
      const [r2, c2] = hit(e);
      if (r2 === S.sel[2] && c2 === S.sel[3] || kind === 'col' && c2 === S.sel[3] || kind === 'row' && r2 === S.sel[2]) return;
      moved = true;
      sc.classList.add('drag-sel');
      S.sel = [S.sel[0], S.sel[1], r2, c2];
      select();
      // 누를 때 따라가면 새 시트에서 끌기가 이어진다.
    }, x => { if (l && !moved && x.type === 'pointerup') follow(l); });
    select(!kind);
  };
  const lastRow = () => Math.max(0, S.order ? rank(S.maxR + 1) - 1 : S.maxR);
  /** 문서 안의 자리로 가는 링크는 여기서, 바깥 주소는 브라우저로 연다. */
  const follow = l => l[0] === '#' ? jump(l.slice(1)) : link(l);
  async function jump(text) {
    const m = text.trim().match(/^(?:(?:'((?:[^']|'')+)'|([^'!]+))!)?\$?([a-z]{1,3})\$?(\d{1,7})(?::.*)?$/i), name = (m?.[1]?.replace(/''/g, "'") ?? m?.[2])?.toLowerCase();
    const i = name ? v.sheets.findIndex(s => s.toLowerCase() === name) : at, c = m ? colNo(m[3]) : 0, r = m ? m[4] - 1 : 0;
    if (!m || i < 0 || c >= COLS || r < 0 || r >= ROWS) return toast(`'${text}' 자리를 찾지 못했습니다`, { key: 'jump' });
    if (i !== at) await open(i);
    if (c >= S.nc || I(r) >= S.n) return toast(`'${text}' 자리를 찾지 못했습니다`, { key: 'jump' });
    const lost = I(r) < 0 ? `${r + 1}행` : thin(I(r), c) && `${colName(c)}열`;
    if (lost) return toast(`${lost}은 지금 숨어 있습니다`, { key: 'jump', act: ['모두 보이기', () => { showAll(); jump(ref(r, c)); }] });
    S.sel = [I(r), c, I(r), c];
    S.whole = null;
    select(true, true);
  }
  /** 이름 상자에서 바로 고친다. */
  function goTo() {
    const b = $('.fx .at', el), i = Object.assign(document.createElement('input'), { className: 'at', value: b.textContent, ariaLabel: '이동할 칸 주소' });
    let done = false;
    const end = ok => { if (done) return; done = true; const to = i.value; i.replaceWith(b); sc.focus(); if (ok && to.trim()) jump(to); };
    b.replaceWith(i);
    i.select();
    i.onkeydown = e => { if (e.key === 'Enter') end(true); else if (e.key === 'Escape') end(false); else return; e.preventDefault(); e.stopPropagation(); };
    i.onblur = () => end(false);
  }

  const all = () => { S.whole = null; S.sel = [0, 0, lastRow(), S.maxC]; select(false, true); };
  const wholeOf = kind => { const [a, b, c, d] = grown(); S.whole = S.whole && S.whole !== kind ? null : kind; S.sel = S.whole ? [a, b, c, d] : [0, 0, lastRow(), S.maxC]; select(false, true); };
  const leave = () => {
    if (drop.matches(':popover-open')) drop.hidePopover();
    else if (!side.hidden) closeSide();
    else if (!card.hidden) card.hidden = true;
    else tabs[at].focus();
  };
  const OWN = {
    'Ctrl+C': () => copy(), 'Ctrl+A': all, 'Ctrl+PageDown': () => turnSheet(1), 'Ctrl+PageUp': () => turnSheet(-1), Escape: leave,
    ' ': () => side.hidden || side.dataset.kind !== 'row' ? rowList() : closeSide(), 'Ctrl+ ': () => wholeOf('col'), 'Shift+ ': () => wholeOf('row'),
  };
  sc.onkeydown = e => {
    if (e.target !== sc) return;
    const c = e.ctrlKey || e.metaKey, k = e.key, own = OWN[combo(e)];
    if (own) { own(); return e.preventDefault(); }
    if (e.altKey || c && k === 'Tab') return;
    const page = Math.max(1, Math.floor(sc.clientHeight / z / S.defH) - 2 - S.fr);
    const mv = { ArrowDown: [1, 0], ArrowUp: [-1, 0], ArrowRight: [0, 1], ArrowLeft: [0, -1], Enter: [e.shiftKey ? -1 : 1, 0], Tab: [0, e.shiftKey ? -1 : 1], PageDown: [page, 0], PageUp: [-page, 0] }[k];
    const grow = e.shiftKey && k !== 'Tab' && k !== 'Enter', maxR = lastRow();
    let [r, cc] = grow ? [S.sel[2], S.sel[3]] : [S.sel[0], S.sel[1]];
    if (k === 'Home') { [r, cc] = grow ? [c ? 0 : r, 0] : [c ? S.fr : r, c ? S.fc : 0]; if (c) sc.scrollTo(0, 0); }
    else if (k === 'End') [r, cc] = [c ? maxR : r, S.maxC];
    else if (!mv || k === 'Tab' && (e.shiftKey ? !S.xs[cc] : S.xs[(S.over.get(r * COLS + cc)?.[3] ?? cc) + 1] === S.xs[S.nc])) return;
    else {
      const m = !grow && S.over.get(r * COLS + cc);
      if (m) { if (mv[0] > 0) r = m[2]; if (mv[1] > 0) cc = m[3]; }
      const go = () => { r += mv[0]; cc += mv[1]; };
      const ok = () => r >= 0 && cc >= 0 && r < S.n && cc < S.nc;
      const full = () => !!cell(R(r), cc)?.[2];
      const was = String(grown()), stuck = () => grow && String((S.sel = [S.sel[0], S.sel[1], r, cc], grown())) === was;
      if (c && k.startsWith('Arrow')) {
        // Ctrl+방향키: 데이터 덩어리의 끝으로
        const first = full();
        go();
        const run = first && full();
        while (ok() && full() === run && r <= maxR && cc <= S.maxC) go();
        if (run || !ok() || r > maxR || cc > S.maxC) { r -= mv[0]; cc -= mv[1]; }
      } else do go(); while (ok() && (S.xs[cc + 1] === S.xs[cc] || S.over.size && stuck()));
      r = clamp(r, 0, S.n - 1);
      cc = clamp(cc, 0, S.nc - 1);
    }
    // 숨은 열에 서면 고른 칸이 보이지 않으므로 가까운 보이는 열로 옮긴다.
    while (cc > 0 && thin(r, cc)) cc--;
    while (cc < S.nc - 1 && thin(r, cc)) cc++;
    const m2 = S.over.get(r * COLS + cc);
    if (m2 && !grow) [r, cc] = m2;
    if (!grow) S.whole = null;
    S.found = false;
    S.sel = grow ? [S.sel[0], S.sel[1], r, cc] : [r, cc, r, cc];
    select(true, true);
    e.preventDefault();
  };

  // ───────── 열 너비·행 높이·틀 고정 ─────────
  const keep = (k, n) => { (mine[S.i][k] ??= {})[n] = Math.round(S[k][n]); };
  function resize(e, edge) {
    const col = edge.className === 'ez', at0 = col ? +edge.dataset.c : R(+edge.dataset.r), a = col ? S.w : S.h, from = a[at0], p0 = col ? e.clientX : e.clientY;
    let to = from;
    const live = perFrame(() => { a[at0] = to; measure(); S.top = sc.scrollTop; S.left = sc.scrollLeft; build(); });
    book.classList.add(col ? 'sizing-x' : 'sizing-y');
    drag(e, e => { to = Math.max(col ? 12 : 8, from + ((col ? e.clientX : e.clientY) - p0) / z); live(); }, () => {
      book.classList.remove('sizing-x', 'sizing-y');
      if (to === from) return;
      if (!col) return keep('h', at0);
      // 여러 열을 고르고 그 가운데 하나를 끌면 모두 같은 너비가 된다.
      const [, b, , d] = norm();
      for (const c of S.whole === 'col' && at0 >= b && at0 <= d ? range(b, d) : [at0]) if (S.w[c]) { S.w[c] = to; keep('w', c); }
      measure();
      build();
    });
  }
  const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
  /** 머리글과 값이 모두 보이는 너비. 아주 긴 글 때문에 화면을 다 차지하지는 않게 한다. */
  function fit(list) {
    const most = new Map(list.filter(c => S.w[c]).map(c => [c, 0])), heads = new Set(S.tb.map(t => t.at[0])), b = list[0], d = list.at(-1);
    each(0, S.n, (row, i, r) => {
      for (let j = from(row, b), k; (k = row[j]) && k[0] <= d; j++) {
        const [c, s, text] = k, was = most.get(c);
        // 가장 넓은 글자로만 채워도 지금 너비를 넘지 못하는 칸은 재지 않는다.
        if (was == null || !text || (text.length * (sizes[s] ?? 15) * 1.1 + 20 + pads[s]) <= was || S.own.size && S.own.has(r * COLS + c)) continue;
        let w = Math.max(...(wraps[s] && text.includes('\n') ? text.split('\n') : [text]).map(t => wide(s, t))) + pads[s] + (heads.has(r) ? 18 : 0);
        if (wraps[s] && k[3] !== 1) w = Math.min(w, S.w[c] - 9);
        if (w > was) most.set(c, w);
      }
    });
    for (const [c, w] of most) if (w) { S.w[c] = clamp(Math.ceil(w) + 9, 24, 480); keep('w', c); }
    S.top = sc.scrollTop; S.left = sc.scrollLeft;
    measure();
    build();
  }
  sc.ondblclick = e => { const x = e.target.closest('.ez'); if (x) { const [, b, , d] = norm(), c = +x.dataset.c; fit(S.whole === 'col' && c >= b && c <= d ? range(b, d) : [c]); } };
  function freeze(r, c) {
    if (String(held([r, c])) !== String([rank(r), c])) return toast('고정할 부분이 화면을 다 차지해 고정하지 않았습니다. 위나 왼쪽에 더 가까운 칸을 고르거나 축소한 뒤 다시 해 주세요', { key: 'freeze', ms: 5000 });
    S.freeze = mine[S.i].fz = [r, c];
    S.top = sc.scrollTop; S.left = sc.scrollLeft;
    build();
    toast(r || c ? `${[r && `위 ${count(S.fr)}행`, c && `왼쪽 ${c}열`].filter(Boolean).join('과 ')}을 고정했습니다` : '틀 고정을 풀었습니다', { key: 'freeze', ms: 1800 });
  }
  function freezeHere() {
    const [i, c] = [S.sel[0], S.whole === 'row' ? 0 : S.sel[1]], top = S.whole === 'col' ? 0 : i;
    // 정렬했더라도 화면에서 위에 있는 줄 수만큼 고정한다.
    let r = 0;
    for (let n = 0; n < top; r++) if (!S.order || r >= S.L || !S.gone[r]) n++;
    if (!r && !c) return toast('고정할 행의 아래 칸이나 열의 오른쪽 칸을 고른 뒤 다시 해 주세요', { key: 'freeze' });
    freeze(r, c);
    reveal(S.sel[0], S.sel[1]);
  }

  // ───────── 복사 ─────────
  const paste = css => css.replace(/align-items:flex-start;/, 'vertical-align:top;').replace(/align-items:center;/, 'vertical-align:middle;').replace(/(justify-content|--\w+|writing-mode|text-orientation|overflow-wrap):[^;]*;/g, '');
  /** 보이는 칸만 글자(TSV)와 서식이 있는 표(HTML)로 함께 넣는다. head면 머리글 행을 앞에 더한다. */
  function copy(head) {
    const [a, b, c, d] = grown(), end = Math.min(c, Math.max(a, lastRow())), cols = range(b, Math.min(d, Math.max(b, S.maxC))).filter(x => S.w[x]), rows = range(a, end);
    const t = head && (tableAt(R(a), b)?.at ?? region(R(a), b)), top = t ? I(t[0]) : -1;
    if (head && top < 0) toast('머리글을 찾지 못해 값만 복사합니다', { key: 'head' });
    else if (head && top < a) rows.unshift(top);
    // 한 칸이면 글자 그대로, 여러 칸이면 엑셀처럼 따옴표로 감싼다.
    const quote = t => rows.length * cols.length > 1 && /[\t\n"]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t;
    const under = (i, x) => i !== top && S.over.get(i * COLS + x);
    /** 그 자리에 넣을 칸. 합친 칸은 보이는 첫 자리에 한 번만 넣고 나머지 자리는 null이다. */
    const put = (i, x) => {
      const r = R(i), m = under(i, x);
      if (!m) return i === top ? val(r, x) : cell(r, x);
      return i === Math.max(m[0], a) && x === cols.find(c => c >= m[1]) ? cell(m[4] ?? m[0], m[1]) : null;
    };
    // 일반 형식의 긴 수는 8.80123E+12처럼 줄어 보이므로 모두 적은 값을 넣는다.
    const said = k => !k ? '' : k[3] === 1 && general(k[1]) ? rawOf(k) : k[2];
    const text = rows.map(i => cols.map(x => quote(said(put(i, x)))).join('\t')).join('\n');
    const msg = rows.length * cols.length > 1 ? `${count(rows.length)}행 ${count(cols.length)}열을 복사했습니다` : '복사했습니다';
    // shortcut: 2만 칸이 넘으면 글자만 넣는다. 그보다 큰 서식 있는 표가 필요해지면 엔진에서 만든다.
    if (rows.length * cols.length > 20000) return copyText(text, msg);
    const html = rows.map(i => `<tr>${cols.map(x => {
      const m = under(i, x), k = put(i, x);
      if (k === null) return '';
      const span = m ? ` rowspan="${Math.min(m[2], end) - i + 1}" colspan="${cols.filter(c => c >= m[1] && c <= m[3]).length}"` : '';
      // 0으로 시작하는 번호가 Excel에 붙일 때 숫자로 바뀌지 않게 한다.
      const css = (k?.[3] === 1 ? 'text-align:right;' : k?.[3] === 2 ? 'text-align:center;' : /^[\d.,-]+$/.test(k?.[2] ?? '') ? "mso-number-format:'\\@';" : '') + paste(v.css[k?.[1]] ?? '') + paste(k?.[6] ?? '');
      return `<td${span}${css ? ` style="${esc(css)}"` : ''}>${k?.[7] ?? esc(said(k)).replace(/\n/g, '<br>')}</td>`;
    }).join('')}</tr>`).join('');
    const blob = (type, x) => new Blob([x], { type });
    navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob('text/plain', text), 'text/html': blob('text/html', `<meta charset="utf-8"><table style="border-collapse:collapse">${html}</table>`) })])
      .then(() => toast(msg, { key: 'copy', ms: 1800 }), () => copyText(text, msg));
  }

  // ───────── 옆 상자: 행을 목록으로, 메모 목록 ─────────
  const closeSide = () => { side.hidden = true; paint(); sc.focus(); };
  function openSide(kind, title, tools, html) {
    const fresh = side.hidden || side.dataset.kind !== kind;
    side.dataset.kind = kind;
    side.ariaLabel = title;
    side.innerHTML = `<header><h2>${esc(title)}</h2>${tools}<button class="ib end" aria-label="닫기" title="닫기 (Esc)">${icon('x')}</button></header>${html}`;
    side.hidden = false;
    $('.end', side).onclick = closeSide;
    side.onkeydown = e => { if (e.key === 'Escape') { closeSide(); e.preventDefault(); } };
    if (fresh) { paint(); if (!calm.matches) side.animate([{ opacity: 0, transform: 'translateX(24px)' }, {}], { duration: 220, easing: 'cubic-bezier(.2,.8,.2,1)' }); }
  }
  /** 지금 행을 머리글: 값 목록으로 */
  function rowList() {
    const r = R(S.sel[0]), t = tableAt()?.at ?? region(r, S.sel[1]), full = [], blank = [];
    for (const c of t && inside(t, r, S.sel[1]) ? range(t[1], t[3]) : (S.rows.get(r) ?? []).map(k => k[0])) if (S.w[c]) {
      const text = val(r, c)?.[2], name = t && t[0] !== r ? nameOf({ at: t }, c) : colName(c) + '열';
      if (text) full.push(`<div${c === S.sel[1] ? ' aria-current="true"' : ''}><dt><button data-c="${c}" title="${ref(r, c)}로 이동">${esc(name)}</button></dt><dd>${esc(text)}</dd></div>`); else blank.push(name);
    }
    openSide('row', `${count(r + 1)}행`, `<button class="ib up" aria-label="이전 행" title="이전 행 (↑)">${icon('up')}</button><button class="ib down" aria-label="다음 행" title="다음 행 (↓)">${icon('down')}</button>`,
      `<dl>${full.join('') || '<p>빈 행입니다.</p>'}</dl>${blank.length && full.length ? `<p>빈 칸 ${blank.length}개: ${esc(blank.slice(0, 30).join(', '))}${blank.length > 30 ? ' 등' : ''}</p>` : ''}`);
    const step = by => { const i = clamp(S.sel[0] + by, 0, S.n - 1); S.sel = [i, S.sel[1], i, S.sel[1]]; S.whole = null; select(true, true); $(by < 0 ? '.up' : '.down', side).focus(); };
    $('.up', side).onclick = () => step(-1);
    $('.down', side).onclick = () => step(1);
    $('dl', side).onclick = e => { const b = e.target.closest('button'); if (b) { S.sel = [S.sel[0], +b.dataset.c, S.sel[0], +b.dataset.c]; S.whole = null; select(); } };
    $('[aria-current]', side)?.scrollIntoView({ block: 'nearest' });
  }
  const thread = list => list.map(([who, when, text]) => `<div><b>${esc(who || '이름 없음')}</b>${when ? `<time>${esc(when)}</time>` : ''}<p>${esc(text)}</p></div>`).join('');
  function noteList() {
    openSide('notes', `메모 ${v.notes.length}개`, '', `<ol>${v.notes.map(([i, r, c, list], k) => `<li><button data-k="${k}"><small>${esc(v.sheets.length > 1 ? v.sheets[i] + ' ' : '')}${ref(r, c)}</small>${thread(list)}</button></li>`).join('')}</ol>`);
    $('ol', side).onclick = async e => {
      const b = e.target.closest('button');
      if (!b) return;
      const [i, r, c] = v.notes[b.dataset.k];
      if (i !== at) await open(i);
      jump(ref(r, c));
      b.focus();
    };
  }
  /** 고르거나 가리킨 칸의 메모. 칸을 가리지 않게 옆에 띄운다. */
  let hoverKey = null;
  function showNote() {
    const own = R(S.sel[0]) * COLS + S.sel[1], key = hoverKey != null && S.notes.has(hoverKey) ? hoverKey : own, list = S.notes.get(key);
    card.hidden = !list || z < TINY;
    if (card.hidden) return;
    const c = key % COLS, i = I((key - c) / COLS), b = book.getBoundingClientRect(), g = sc.getBoundingClientRect(), s = spot(i, c);
    if (i < 0 || s.bottom < g.top || s.top > g.bottom || s.right < g.left || s.left > g.right) return void (card.hidden = true);
    card.innerHTML = thread(list);
    const right = s.right + 12 + card.offsetWidth < g.right;
    card.style.left = Math.max(6, (right ? s.right + 10 : s.left - card.offsetWidth - 10) - b.left) + 'px';
    card.style.top = clamp(s.top - b.top, g.top - b.top + 4, Math.max(g.top - b.top + 4, g.bottom - b.top - card.offsetHeight - 14)) + 'px';
  }
  const hover = e => {
    const over = zone(e) ? null : hit(e), key = over && R(over[0]) * COLS + over[1];
    if (key !== hoverKey) { const was = S.notes.has(hoverKey), is = S.notes.has(key); hoverKey = key; if (was || is) showNote(); }
    // 잘려 보이는 칸은 잠시 멈추면 전체 글을 보여 준다.
    const k = e.target.closest?.('.c');
    if (k && k.title === '' && !k.dataset.seen) {
      k.dataset.seen = 1;
      // 옆 칸으로 넘쳐 나온 글자 위일 수 있어 가리킨 자리가 아니라 그려진 자리에서 칸을 찾는다.
      const t = k.firstElementChild, full = over && val(R(over[0]), find(S.xs, parseFloat(k.style.left) - HW + 1.5))?.[2];
      if (t && full && (t.scrollWidth > k.clientWidth - 2 || t.offsetHeight > k.clientHeight + 4 || t.scrollWidth > t.clientWidth + 1 || /^#+$/.test(t.textContent))) k.title = full.slice(0, 1500);
    }
  };
  sc.onpointermove = hover;
  sc.onpointerleave = () => { if (S.notes.has(hoverKey)) { hoverKey = null; showNote(); } hoverKey = null; };

  // ───────── 뜨는 상자 ─────────
  function pop(cls, label, html, box) {
    drop.className = 'bpop ' + cls;
    drop.role = 'dialog';
    drop.ariaLabel = label;
    drop.innerHTML = html;
    drop.showPopover();
    settle(box);
  }
  function settle(r) {
    Object.assign(drop.style, { left: 0, top: 0, bottom: 'auto' });
    const w = drop.offsetWidth, h = drop.offsetHeight, up = r.bottom + h + 6 > innerHeight, high = r.top - h - 4 > 0;
    drop.style.left = clamp(r.left, 6, innerWidth - w - 6) + 'px';
    // 위로 열 때는 아래를 맞춰 두어 목록이 줄어도 단추에 붙어 있다.
    if (up) Object.assign(drop.style, { top: 'auto', bottom: (high ? innerHeight - r.top + 4 : 6) + 'px' }); else drop.style.top = r.bottom + 4 + 'px';
  }
  drop.ontoggle = e => { if (e.newState === 'closed' && (document.activeElement === document.body || drop.contains(document.activeElement))) sc.focus(); };
  // 조건 상자를 여는 Alt+↓가 필터 단축키로 새지 않게 한다.
  drop.addEventListener('keydown', e => { if (e.altKey) e.stopPropagation(); });
  function sheetList(hiddenOnly) {
    const box = $(hiddenOnly ? '.hid' : '.all', foot).getBoundingClientRect(), idx = v.sheets.map((_, i) => i).filter(i => !hiddenOnly || !seen(i));
    pop('names', '시트 목록', `${idx.length > 8 ? '<input type="text" placeholder="시트 찾기" aria-label="시트 찾기" spellcheck="false">' : ''}<ul>${idx.map(i => `<li><button data-i="${i}"${i === at ? ' aria-current="true"' : ''}${v.tint?.[i] ? ` style="--tc:${v.tint[i]}"` : ''}><i></i><span>${esc(v.sheets[i])}</span>${seen(i) ? '' : `<small>${v.hide[i] === 2 ? 'Excel 메뉴에도 없는 숨은 시트' : '숨은 시트'}</small>`}</button></li>`).join('')}</ul>${v.hide?.some((_, i) => !seen(i)) ? '<button class="btn show">숨은 시트 모두 보이기</button>' : ''}`, box);
    const input = $('input', drop), ul = $('ul', drop), live = () => [...ul.querySelectorAll('li:not([hidden]) button')];
    const go = i => { drop.hidePopover(); opened.add(i); dress(); open(i); sc.focus(); };
    ul.onclick = e => { const b = e.target.closest('button'); if (b) go(+b.dataset.i); };
    if ($('.show', drop)) $('.show', drop).onclick = () => { drop.hidePopover(); v.sheets.forEach((_, i) => opened.add(i)); dress(); };
    if (input) input.oninput = () => { const q = input.value.trim().toLowerCase(); for (const li of ul.children) li.hidden = !li.textContent.toLowerCase().includes(q); };
    drop.onkeydown = e => {
      const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (!ul.isConnected) return;
      if (by) { const l = live(), i = l.indexOf(document.activeElement); l.at(clamp(i + by, 0, l.length - 1))?.focus(); }
      else if (e.key === 'Enter' && e.target === input && live()[0]) live()[0].click();
      else return;
      e.preventDefault();
    };
    (input ?? $('[aria-current]', ul) ?? live()[0])?.focus();
  }
  /** 숨은 시트를 뺀 탭들 */
  function dress() {
    tabs.forEach((t, i) => { t.hidden = !seen(i); t.classList.toggle('was', !!v.hide?.[i]); });
    if (at >= 0) glide($('.sheets .glide', el), tabs[at]);
    if (S) facts();
  }
  /** 열 하나를 요약한다. 머리글은 빼고, 걸러진 표에서는 보이는 행만 센다. */
  function summary() {
    const c = S.sel[1], r = R(S.sel[0]), t = tableAt(r, c)?.at ?? (S.whole ? S.tb.find(t => inside(t.at, t.at[0], c))?.at ?? region(R(S.fr), c) : region(r, c));
    if (!t) return toast('자료가 있는 열을 골라 주세요', { key: 'summary' });
    const all = new Map(), nums = [];
    let blank = 0, n = 0;
    for (let r = t[0] + 1; r <= t[2]; r++) if (!S.gone[r]) {
      const k = val(r, c), x = k?.[2];
      if (!x) { blank++; continue; }
      n++;
      all.set(x, (all.get(x) ?? 0) + 1);
      if (k[4] != null) nums.push(k[4]);
    }
    const sorted = Float64Array.from(nums).sort(), half = nums.length >> 1, mid = nums.length ? nums.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2 : null;
    const top = []; for (const x of all) if (x[1] > (top[4]?.[1] ?? 0)) { top.push(x); top.sort((a, b) => b[1] - a[1]).splice(5); }
    const pct = x => (x / (n || 1) * 100).toFixed(1).replace('.0', '') + '%';
    pop('tally', '열 통계', `<h2>${esc(nameOf({ at: t }, c))}</h2><dl>${[['값이 있는 칸', count(n)], ['빈 칸', count(blank)], ['서로 다른 값', count(all.size)], ...(nums.length && !(v.fmts?.[val(t[0] + 1, c)?.[1]] < 0) ? [['중앙값', fmt.format(mid)]] : [])].map(([k, x]) => `<div><dt>${k}</dt><dd>${x}</dd></div>`).join('')}</dl>${top.length && top[0][1] > 1 ? `<h3>많이 나온 값</h3><dl>${top.map(([x, k]) => `<div><dt>${esc(x.slice(0, 60))}</dt><dd>${count(k)}개 (${pct(k)})</dd></div>`).join('')}</dl>` : ''}`, spot(Math.max(S.fr - 1, 0), c));
  }

  // ───────── 찾기 ─────────
  /** 모든 시트에서 찾는다. 이미 읽은 시트의 글자는 그대로 쓰고, 안 읽은 시트는 이때 읽는다. */
  let hits = [];
  /** 찾은 칸이 보이는 줄. 합친 칸은 첫 행이 숨어도 남은 행에 보인다. */
  const lineOf = ({ r, c }) => { const m = S.own.get(r * COLS + c); while (m && r < m[2] && I(r) < 0) r++; return I(r); };
  const finder = {
    word: true,
    async search(q, { exact, word }) {
      const s = exact ? q : q.toLowerCase(), out = [], alone = word && new RegExp(`(?<![\\p{L}\\p{N}_])${s.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&')}(?![\\p{L}\\p{N}_])`, 'u');
      const look = t => { if (!exact) t = t.toLowerCase(); return alone ? t.search(alone) : t.indexOf(s); };
      let lost = 0;
      for (const i of [at, ...tabs.keys().filter(i => i !== at && seen(i))]) {
        const X = await load(i).catch(() => null);
        if (!X) continue;
        const off = r => X.gone ? X.gone[r] : X.hidR.has(r), order = i === at && S.tb.some(t => t.sort);
        const from = out.length;
        for (const [r, row] of X.rows) for (const k of row) {
          const c = k[0], raw = rawOf(k);
          let text = k[2], p = look(text);
          // 줄어 보이는 수는 모두 적은 값으로도 찾는다.
          if (p < 0 && raw !== text) p = look(text = raw);
          if (p < 0) continue;
          // 숨거나 걸러진 자리는 결과에서 빼고 따로 센다. 합친 칸은 한 자리라도 보이면 보이는 것이다.
          const m = X.own.get(r * COLS + c);
          if (m?.[0] === r && m[1] === c ? range(r, m[2]).every(off) || range(c, m[3]).every(c => !X.w[c]) : off(r) || !X.w[c]) { lost++; continue; }
          out.push({ i, r, c, where: v.sheets[i], spot: ref(r, c), text, at: p, len: q.length });
        }
        if (order) out.push(...out.splice(from).sort((a, b) => lineOf(a) - lineOf(b) || a.c - b.c));
      }
      hits = out;
      marks = new Set(hits.filter(h => h.i === at).map(h => h.r * COLS + h.c));
      repaint();
      if (lost && !out.length) toast(`숨거나 걸러진 칸에만 ${count(lost)}개 있습니다`, { key: 'lost', act: ['모두 보이고 찾기', () => { showAll(); openFind(d, q); }] });
      return hits;
    },
    near: () => Math.max(0, hits.findIndex(h => h.i === at && (lineOf(h) > S.sel[0] || lineOf(h) === S.sel[0] && h.c >= S.sel[1]))),
    async show(i) {
      const { i: s, r, c } = hits[i];
      if (s !== at) await open(s);
      const k = lineOf(hits[i]);
      if (k < 0) return jump(ref(r, c));
      S.sel = [k, c, k, c];
      S.whole = null;
      S.found = true;
      select();
    },
    rect(i) { const { left, top, right, bottom } = spot(lineOf(hits[i]), hits[i].c); return new DOMRect(left, top, right - left, bottom - top); },
    y: i => (S.ys[lineOf(hits[i])] - S.ys[S.fr]) / (S.ys[S.n] - S.ys[S.fr]),
    span: () => { const a = hits.findIndex(h => h.i === at); return a < 0 ? [0, 0] : [a, hits.findLastIndex(h => h.i === at) + 1]; },
    clear() { if (!marks) return; marks = null; hits = []; S.found = false; repaint(); select(false); },
  };
  const repaint = () => { for (const l of layers) l.got = null; paint(); };

  // ───────── 시트 전환·확대 ─────────
  const turnSheet = by => { for (let i = at + by; i >= 0 && i < tabs.length; i += by) if (seen(i)) return open(i); };
  async function open(i) {
    if (i < 0 || i >= tabs.length || i === at) return;
    want = i;
    if (!cache[i]) stat.textContent = '시트 여는 중';
    let next;
    try { next = await load(i); } catch (e) { stat.textContent = ''; return toast(e.message); }
    if (want !== i) return;
    if (S) { S.top = sc.scrollTop; S.left = sc.scrollLeft; }
    const dir = at < 0 ? '' : i > at ? 'slide-n' : 'slide-p';
    if (v.hide?.[i]) opened.add(i);
    S = next;
    at = i;
    hoverKey = null;
    if (!S.ys) arrange(true); else measure();
    if (marks) marks = new Set(hits.filter(h => h.i === at).map(h => h.r * COLS + h.c));
    tabs.forEach((t, j) => { t.ariaSelected = i === j; t.tabIndex = i === j ? 0 : -1; });
    dress();
    tabs[i].scrollIntoView({ block: 'nearest', inline: 'nearest' });
    build();
    if (marks) ticks();
    if (dir && !calm.matches) { const cv = $('.cv', sc); cv.classList.add(dir); cv.onanimationend = () => cv.classList.remove(dir); }
  }
  const showZoom = () => {
    $('.z', foot).textContent = Math.round(z * 100) + '%';
    $('.in', foot).disabled = z >= 4;
    $('.out', foot).disabled = z <= .1;
  };
  /** x, y: 그대로 있어야 할 자리 (격자 안의 좌표) */
  function setZoom(to, x = 0, y = 0) {
    // shortcut: 브라우저는 3,300만 px까지만 스크롤한다. 행이 백만 개인 파일을 더 크게 보려면 스크롤 자리를 줄여서 대응해야 한다.
    to = clamp(to, .1, Math.min(4, 33e6 / (S.ys[S.n] + 100)));
    S.top = (sc.scrollTop + y) * to / z - y;
    S.left = (sc.scrollLeft + x) * to / z - x;
    z = to;
    showZoom();
    build();
  }
  const fitAll = () => setZoom((sc.clientWidth - 20) / (S.xs[Math.min(S.nc, S.maxC + 1)] + HW));
  tabs.forEach((t, i) => {
    t.onclick = () => { open(i); };
    t.onkeydown = e => {
      const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (by) turnSheet(by)?.then(() => tabs[at].focus()); else if (e.key === 'Escape') sc.focus(); else return;
      e.preventDefault();
    };
  });
  $('.sheets', el).onwheel = e => { if (!e.ctrlKey) $('.sheets', el).scrollLeft += e.deltaY || e.deltaX; };
  foot.oncontextmenu = e => { e.preventDefault(); if (e.target.closest('.sheets')) sheetList(); };
  $('.all', foot).onclick = () => sheetList();
  $('.all', foot).hidden = v.sheets.length < 2;
  $('.hid', foot).onclick = () => sheetList(true);
  $('.csv', foot).onclick = e => menu([
    { head: '칸을 나누는 글자' }, ...Object.entries(SEP).map(([k, name]) => ({ name, on: S.csv.sep === k, run: () => reread({ sep: k }) })),
    { head: '글자 인코딩' }, ...Object.entries(ENC).map(([k, name]) => ({ name, on: S.csv.enc === k, run: () => reread({ enc: k }) })),
    ...(read ? [null, { name: '자동으로 알아내기', run: () => reread(null) }] : []),
  ], e);
  /** CSV를 다른 방법으로 다시 읽는다. 고른 방법은 파일마다 기억한다. */
  async function reread(more) {
    read = more && { ...read, ...more };
    stat.textContent = '다시 읽는 중';
    try { v.first = await sheet(v.id, 0, read ?? {}); } catch (e) { return toast(e.message); }
    for (const o of [mine, hold]) delete o[0];
    cache = []; S = null; at = -1; marks = null;
    await open(0);
    recount();
    sc.focus();
  }
  $('.in', foot).onclick = () => setZoom(zoomStop(z, 1));
  $('.out', foot).onclick = () => setZoom(zoomStop(z, -1));
  $('.z', foot).onclick = e => menu([{ name: '모든 열이 보이게', run: fitAll }, null, ...[.1, .25, .5, .75, 1, 1.25, 1.5, 2].map(s => ({ name: s * 100 + '%', key: s === 1 ? 'Ctrl+0' : '', on: Math.abs(z - s) < .005, run: () => setZoom(s) }))], e);
  $('.fx .at', el).onclick = goTo;
  const tall = () => { const on = book.classList.toggle('tall'), b = $('.fx .more', el); b.ariaExpanded = on; b.title = b.ariaLabel = on ? '셀 내용 접기' : '셀 내용 펼치기'; b.title += ' (Ctrl+Shift+U)'; paint(); select(false); };
  $('.fx .more', el).onclick = tall;
  sc.onclick = e => { const b = e.target.closest('.fa'); if (b) openFilter(S.tb[b.dataset.t], +b.dataset.c, b.getBoundingClientRect()); };
  sc.onscroll = perFrame(() => { paint(); if (!card.hidden) showNote(); });
  const wheel = { k: 1, x: 0, y: 0 }, turn = perFrame(() => { setZoom(z * wheel.k, wheel.x, wheel.y); wheel.k = 1; });
  const tone = e => { if (e.detail === 'tone') repaint(); };
  addEventListener('prefs', tone);
  showZoom();
  await open(v.active);

  // ───────── 인쇄 ─────────
  function print() {
    const pg = S.page, paper = PAPER[pg.paper] ?? PAPER[9], [mt, mr, mb, ml] = pg.margin ?? [.5, .4, .5, .4];
    // 글자나 테두리, 채우기가 있는 곳까지만 찍는다.
    let ur = -1, uc = -1;
    each(0, S.n, (row, i, r) => { for (const k of row) if (k[2] || /background|border/.test(v.css[k[1]] + (k[6] ?? ''))) { if (r > ur) ur = r; if (k[0] > uc) uc = k[0]; } });
    const places = S.drawings.map(g => ({ g, p: place(g) })).filter(x => x.p);
    for (const { g, p } of places) { ur = Math.max(ur, R(find(S.ys, p.y + g.h))); uc = Math.max(uc, find(S.xs, p.x + g.w)); }
    if (ur < 0) throw Error('인쇄할 내용이 없습니다.');
    const areas = pg.area?.length ? pg.area.map(a => [a[0], a[1], Math.min(a[2], Math.max(ur, a[0])), Math.min(a[3], Math.max(uc, a[1]))]) : [[0, 0, ur, uc]];
    const t = S.tb[0]?.at, head = pg.titles ?? (S.fr ? [0, S.freeze[0] - 1] : t ? [t[0], t[0]] : null);
    const total = a => range(a[1], a[3]).reduce((n, c) => n + S.w[c], 0), most = Math.max(...areas.map(total)), px = mm => mm * 96 / 25.4;
    // 방향이 적혀 있지 않으면 넓은 표는 가로로 찍는다.
    const land = pg.wide || !pg.wide && S.csv && most > px(paper[0]) * 1.25, [pw, ph] = land ? [paper[1], paper[0]] : paper;
    const room = px(pw) - (ml + mr) * 96 - 2, high = px(ph) - (mt + mb) * 96, limit = clamp(Math.floor(6e4 / Math.max(...areas.map(a => a[3] - a[1] + 1))), 200, 5000), pics = Map.groupBy(places, x => x.p.i);
    let cut = 0, small = 1;
    const html = areas.map((a, n) => {
      const cols = range(a[1], a[3]).filter(c => S.w[c]), k = Math.min(1, room / total(a)), top = [], pre = [], body = [];
      small = Math.min(small, k);
      if (head) for (let r = head[0]; r <= head[1]; r++) if (I(r) >= 0) top.push(I(r));
      for (let i = 0; i < S.n; i++) { const r = R(i); if (r < a[0] || r > a[2] || head && r >= head[0] && r <= head[1]) continue; if (head && r < head[0]) pre.push(i); else if (body.length < limit) body.push(i); else cut++; }
      const line = rows => {
        const done = new Set(), lastI = rows.at(-1);
        return i => {
          // 그림은 그 행의 첫 칸에 매달아, 합친 칸이나 숨은 열에 놓인 것도 빠지지 않게 한다.
          let own = (pics.get(i) ?? []).filter(x => x.p.c >= a[1] && x.p.c <= a[3]);
          return `<tr style="height:${S.ys[i + 1] - S.ys[i]}px"${turnAt.has(i) ? ' class="next"' : ''}>${cols.map(c => {
            const r = R(i), m = S.over.get(i * COLS + c);
            if (m && done.has(m)) return '';
            if (m) done.add(m);
            const r0 = m ? m[4] ?? m[0] : r, k = cell(r0, m ? m[1] : c) ?? [c, S.colS[c] ?? 0, '', 0], w = m ? cols.filter(x => x >= c && x <= m[3]) : [c], hgt = S.ys[(m ? Math.min(m[2], lastI) : i) + 1] - S.ys[i];
            const g = shape(i, r, c, k, w.reduce((n, c) => n + S.w[c], 0), m, false), { t } = g, spill = spread(g), css = k[6] ? esc(k[6]) : '';
            const hung = own.map(x => `<div class="dr" style="left:${x.p.x - S.xs[c]}px;top:${x.p.y - S.ys[i]}px;width:${x.g.w}px;height:${x.g.h}px">${x.g.html}</div>`).join('');
            own = [];
            return `<td class="s${k[1]}" style="${css}"${m ? ` colspan="${w.length}" rowspan="${Math.min(m[2], lastI) - i + 1}"` : ''}><div class="c s${k[1]} k${k[3]}${spill ? ' sp1' : ''}" style="${css}height:${hgt}px${spill}">${t ? `<span${shifted(g)}>${k[7] ?? esc(t)}</span>` : ''}</div>${hung}</td>`;
          }).join('')}</tr>`;
        };
      };
      // 차트가 쪽 끝에서 잘릴 것 같으면 그 행부터 다음 쪽에 찍는다.
      const turnAt = new Set(), page = high / k, headH = top.reduce((n, i) => n + S.ys[i + 1] - S.ys[i], 0);
      let y = headH;
      for (const i of [...pre, ...body]) {
        const h = S.ys[i + 1] - S.ys[i], need = Math.max(h, ...(pics.get(i) ?? []).map(x => x.p.y - S.ys[i] + x.g.h));
        if (y > headH && y + need > page && (need > h ? need < page - headH : true)) { if (need > h) turnAt.add(i); y = headH; }
        y += h;
      }
      const set = `<colgroup>${cols.map(c => `<col style="width:${S.w[c]}px">`).join('')}</colgroup>`, style = `width:${total(a)}px;zoom:${k}`, grid = pg.grid ? ' grid' : '';
      const made = [pre.length && `<table class="${grid}" style="${style}">${set}<tbody>${pre.map(line(pre)).join('')}</tbody></table>`, `<table class="${grid}" style="${style}">${set}${top.length ? `<thead>${top.map(line(top)).join('')}</thead>` : ''}<tbody>${body.map(line(body)).join('')}</tbody></table>`].filter(Boolean).join('');
      return `<section${n ? ' class="next"' : ''}>${made}</section>`;
    }).join('');
    const note = cut ? `행이 많아 처음 ${count(limit)}행만 인쇄했습니다. 나머지 ${count(cut)}행은 필터로 나누어 인쇄하세요.` : '';
    if (note) toast(note, { ms: 7000 });
    else if (small < .45) toast(`열이 많아 ${Math.round(small * 100)}% 크기로 줄여 인쇄합니다`, { ms: 6000 });
    else if (dirty()) toast('화면에서 거르고 정렬한 그대로 인쇄합니다');
    return {
      css: `@page{size:${pw}mm ${ph}mm;margin:${mt}in ${mr}in ${mb}in ${ml}in}`,
      html: `<div class="prt ${cls}">${note ? `<p>${note}</p>` : ''}${html}</div>`,
    };
  }

  // ───────── 앱과 만나는 곳 ─────────
  const dirty = () => S.tb.some(t => t.f.size || t.sort || t.on.length);
  const sortHere = dir => { const t = table(); if (t) sortBy(t, clamp(S.sel[1], t.at[1], t.at[3]), dir); };
  const only = () => { const t = table(), c = S.sel[1], r = R(S.sel[0]); if (!t) return; if (!inside(t.at, r, c) || r === t.at[0]) return toast('머리글 아래의 값을 고른 뒤 다시 해 주세요', { key: 'filter' }); t.f.set(c, { not: false, set: new Set([val(r, c)?.[2] ?? '']) }); refresh(); };
  const fitCols = () => { const [, b, , d] = grown(); fit(range(b, d)); };
  const freezes = () => [
    { name: '여기서 틀 고정', run: freezeHere },
    { name: '첫 행 고정', off: S.freeze[0] === 1 && !S.freeze[1], run: () => freeze(1, 0) },
    { name: '틀 고정 해제', off: !S.freeze[0] && !S.freeze[1], run: () => freeze(0, 0) },
  ];
  return {
    sc,
    zoom: d => setZoom(d ? zoomStop(z, d) : 1),
    zoomBy: (k, x, y) => { const r = sc.getBoundingClientRect(); wheel.k *= k; wheel.x = x - r.left; wheel.y = y - r.top; turn(); },
    resize: paint, shown: paint,
    focus: () => sc.focus({ preventScroll: true }),
    destroy: () => { removeEventListener('prefs', tone); d.hold = { ...hold }; cache.forEach((s, i) => { d.hold[i] = { tb: s.tb, shown: s.shown, bare: s.bare, hid: s.mineC }; }); },
    find: finder, print, goto: goTo,
    state: () => { const i = find(S.ys, sc.scrollTop / z + S.ys[S.fr]); return { at, z, sel: S.sel.map((k, j) => j % 2 ? k : R(k)), whole: S.whole, y: [R(i), sc.scrollTop / z + S.ys[S.fr] - S.ys[i]], x: sc.scrollLeft / z, sheets: mine, read }; },
    restore: s => {
      z = clamp(s.z ?? 1, .1, 4);
      showZoom();
      measure();
      pin();
      const row = r => Math.max(0, I(Math.min(r, ROWS - 1)));
      S.sel = s.sel.map((n, i) => clamp(i % 2 ? n : row(n), 0, (i % 2 ? S.nc : S.n) - 1));
      S.whole = s.whole ?? null;
      if (s.y) { const i = Math.min(row(s.y[0]), S.n - 1); S.top = (S.ys[i] - S.ys[S.fr] + s.y[1]) * z; S.left = s.x * z; }
      build();
    },
    away: () => sc.scrollTop > sc.clientHeight,
    top: () => { S.sel = [0, 0, 0, 0]; S.whole = null; select(false); sc.scrollTo(0, 0); },
    commands: () => [
      { name: '머리글에 필터 단추', key: 'Ctrl+Shift+L', on: !!tableAt(), run: toggleFilter },
      { name: '이 열 정렬과 필터', key: 'Alt+ArrowDown', run: filterHere },
      { name: '오름차순 정렬', run: () => sortHere(1) },
      { name: '내림차순 정렬', run: () => sortHere(-1) },
      { name: '필터와 정렬 모두 지우기', off: !dirty(), run: wipeAll },
      { name: '머리글과 함께 복사', key: 'Ctrl+Shift+C', run: () => copy(true) },
      { name: '셀 내용 펼치기', key: 'Ctrl+Shift+U', on: book.classList.contains('tall'), run: tall },
      { name: '행을 목록으로 보기', run: () => rowList() },
      { name: '열 통계', run: summary },
      { name: '모든 열 너비 맞춤', run: () => fit(range(0, S.maxC)) },
      { name: '모든 열이 보이게', run: fitAll },
      ...freezes(),
      { name: '고른 칸의 행과 열 강조', on: cross, run: () => { cross = !cross; setPref('cross', cross); select(false); } },
      { name: '메모 목록', off: !v.notes?.length, run: noteList },
      { name: '시트 목록', off: v.sheets.length < 2, run: () => sheetList() },
      { name: '숨은 행 모두 보이기', off: !S.hidR.size, run: showRows },
      { name: '숨은 열 모두 보이기', off: !S.hidC.size, run: showCols },
      ...(v.csv ? [{ name: 'CSV 구분자와 인코딩 바꾸기', run: () => $('.csv', foot).click() }] : []),
    ],
    menu: e => {
      if (!sc.contains(e.target)) return [];
      const kind = zone(e), [i, c] = hit(e), [a, b, r2, d2] = grown();
      // 메뉴 키로 열면 고른 칸을 그대로 둔다.
      if (e.pointerType && kind !== 'all' && !(i >= a && i <= r2 && c >= b && c <= d2 && (!kind || kind === S.whole))) { S.sel = [i, c, i, c]; S.whole = kind; select(false); }
      const l = S.links[`${R(S.sel[0])},${S.sel[1]}`];
      return [
        ...(l ? [{ name: '링크 열기', run: () => follow(l) }] : []),
        { name: '복사', key: 'Ctrl+C', run: () => copy() },
        { name: '머리글과 함께 복사', key: 'Ctrl+Shift+C', run: () => copy(true) },
        null,
        { name: '오름차순 정렬', run: () => sortHere(1) },
        { name: '내림차순 정렬', run: () => sortHere(-1) },
        { name: '필터', key: 'Alt+↓', run: filterHere },
        ...(S.whole ? [] : [{ name: '이 값만 보기', run: only }]),
        ...(dirty() ? [{ name: '필터와 정렬 모두 지우기', run: wipeAll }] : []),
        null,
        ...(S.whole === 'row' ? [] : [{ name: '열 너비 맞춤', run: fitCols }, { name: '열 숨기기', run: hideCols }, { name: '열 통계', run: summary }]),
        { name: '행을 목록으로 보기', key: 'Space', run: () => rowList() },
        null,
        ...freezes(),
      ];
    },
    keys: [
      ['방향키, Tab, Enter', '칸 이동'], ['Ctrl+방향키', '데이터 끝으로'], ['Ctrl+Home / End', '처음 / 마지막 칸'], ['Shift+이동', '범위 고르기'], ['Ctrl+Space / Shift+Space', '열 / 행 전체 고르기'],
      ['Ctrl+A', '모두 고르기'], ['Ctrl+C', '복사'], ['Space', '행을 목록으로 보기'], ['Ctrl+PageDown / PageUp', '다음 / 이전 시트'], ['Esc', '표에서 나가기'],
    ],
  };
}
