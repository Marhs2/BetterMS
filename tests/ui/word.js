const open = (t, f = '검토.docx') => t.open(t.sample(f));
const text = p => p.evaluate(() => document.querySelector('.view.cur .flow').textContent);
const top = p => p.evaluate(() => document.querySelector('.view.cur .scroll').scrollTop);
/** 움직임이 끝날 때까지. 느린 기계에서도 맞도록 시간이 아니라 그린 장면을 센다. */
const still = async p => { await p.evaluate(() => { window.same = 0; }); await p.waitForFunction(() => { const y = document.querySelector('.view.cur .scroll').scrollTop; window.same = window.lastY === y ? window.same + 1 : 0; window.lastY = y; return window.same > 14; }); };
/** 화면 맨 위에 걸친 문단 */
const first = p => p.evaluate(() => { const y = document.querySelector('.view.cur .scroll').getBoundingClientRect().top + 30; return [...document.querySelectorAll('.view.cur .flow .p')].find(e => e.getBoundingClientRect().bottom > y).textContent.slice(0, 40); });
/** 엔진의 답을 바꿔 넣어 작은 문서를 연다. */
const made = async (t, sections, review) => {
  const paper = { w: 794, h: 1123, mt: 96, mb: 96, ml: 96, mr: 96, hd: 48, ft: 48, hf: {} };
  await t.ctx.route('**/api/open', r => r.fulfill({ json: { id: 99, type: 'pages', kind: 'docx', name: 'a.docx', path: 'a.docx', info: [], sections: sections.map(s => ({ ...paper, ...s })), review } }));
  return t.open('a.docx');
};
const tone = (p, x) => p.evaluate(x => { document.documentElement.dataset.tone = x; }, x);

module.exports = {
  async '바뀐 곳을 모두 반영한 글로 연다'(t) {
    const p = await open(t), s = await text(p);
    t.match(await p.locator('.wbar').innerText(), /바뀐 곳 13개, 서식만 바뀐 곳 1개, 메모 3개/);
    t.match(s, /갑은 을에게 예약 시스템 개발을 맡기고/);
    t.doesNotMatch(s, /홈페이지|둘째, 서버 이전|중도금/);
    t.match(s, /앞 문단의 끝을 지웠다\. 그래서 두 문단이 이어진다/, '끝을 지운 문단은 다음 문단과 잇는다');
    t.match(s, /2\.\t셋째, 시험 운영/, '번호를 다시 매긴다');
    t.equal(await p.locator('.flow del, .memos').count(), 0);
    t.match(await p.locator('.hd').first().innerText(), /용역 계약서 검토본$/);
  },
  async '바뀐 곳을 표시하고 하나씩 옮겨 다닌다'(t) {
    const p = await open(t);
    await p.evaluate(() => { document.querySelector('.scroll').scrollTop = 1100; });
    const was = await first(p);
    await p.keyboard.press('Control+Shift+M');
    t.equal(await first(p), was, '보던 글이 그대로다');
    t.match(await text(p), /홈페이지예약 시스템/);
    t.match(await text(p), /3\.\t셋째, 시험 운영/);
    await p.keyboard.press('Control+Home');
    await still(p);
    for (let i = 0; i < 3; i++) await p.keyboard.press('F8');
    t.match(await p.locator('.wbar').innerText(), /3 \/ 14 · 김민수 · 지움 · 2026/);
    t.equal(await p.locator('.rv.now').innerText(), '홈페이지');
    await p.keyboard.press('Shift+F8');
    t.match(await p.locator('.wbar').innerText(), /2 \/ 14/);
    await p.keyboard.press('Control+Shift+M');
    t.equal(await p.locator('.rv.now, .memos').count(), 0);
  },
  async '메모 목록과 본문이 서로 가리킨다'(t) {
    const p = await open(t);
    await p.click('.wbar .act');
    t.deepEqual(await p.locator('.card > div > .by b').allInnerTexts(), ['이서연', '김민수', '이서연']);
    t.match(await p.locator('.card').first().innerText(), /견적을 다시[\s\S]*김민수[\s\S]*대금에 반영/);
    t.match(await p.locator('.card.done').innerText(), /해결됨/);
    await p.locator('.card').nth(2).click();
    await still(p);
    t.ok(await p.evaluate(() => { const r = [...CSS.highlights.get('memo-at')]; return r.length === 1 && r[0].toString() === '이 쪽은 가로 방향이다.' && r[0].getBoundingClientRect().top < innerHeight; }));
    await p.keyboard.press('Alt+ArrowLeft');
    await still(p);
    t.ok(await top(p) < 30, '떠난 자리로 돌아온다');
    await p.getByText('개발을 맡기고').click();
    t.match(await p.locator('.card[aria-current]').innerText(), /견적을 다시/);
    await p.locator('.memos h2 button').click();
    t.equal(await p.locator('.memos').count(), 0);
  },
  async '각주를 말풍선으로 보이고 눌러서 오간다'(t) {
    const p = await open(t), a = p.locator('.flow sup a').first();
    await a.hover();
    await t.until(p, () => document.querySelector('.wtip:popover-open'));
    t.equal(await p.locator('.wtip').innerText(), '예약 시스템은 전화 예약을 옮겨 적는 화면까지 포함한다.');
    await p.keyboard.press('Escape');
    t.equal(await p.locator('.wtip:popover-open').count(), 0);
    await a.click();
    await still(p);
    t.ok(await top(p) > 1500, '눌러서 각주로 간다');
    t.ok(await p.locator('.bk').isVisible());
    await p.click('.bk');
    await still(p);
    t.ok(await top(p) < 30);
    await p.keyboard.press('Alt+ArrowRight');
    await still(p);
    t.ok(await top(p) > 1500, '돌아오기 전 자리로 다시 간다');
  },
  async '차례와 링크가 문서 안의 자리로 간다'(t) {
    const p = await open(t);
    const near = s => p.evaluate(s => { const e = [...document.querySelectorAll('.flow [data-h]')].find(e => e.textContent === s), r = e.getBoundingClientRect(); return r.top > 40 && r.top < innerHeight - 60; }, s);
    await p.locator('.flow a', { hasText: '대금과 지급' }).click();
    await still(p);
    t.ok(await near('대금과 지급'));
    await p.keyboard.press('Control+g');
    await p.keyboard.type('4');
    await p.keyboard.press('Enter');
    await still(p);
    t.equal(await p.locator('.dock .n').innerText(), '4 / 4');
    await p.keyboard.press('Control+b');
    await p.locator('.side .h', { hasText: '계약의 범위' }).click();
    await still(p);
    t.ok(await near('계약의 범위'));
    t.equal(await p.locator('.side [aria-current] span').innerText(), '계약의 범위');
    t.equal(await p.evaluate(() => document.activeElement.className), 'scroll', '누른 다음 바로 자판으로 읽는다');
    // 이어서 옮긴 것은 처음 떠난 자리 하나로 센다.
    await p.keyboard.press('Alt+ArrowLeft');
    await still(p);
    t.ok(await near('대금과 지급') || await top(p) < 30);
  },
  async '두 쪽씩, 읽기 화면에서도 보던 글이 그대로다'(t) {
    const p = await open(t);
    await p.keyboard.press('Control+g');
    await p.keyboard.type('2');
    await p.keyboard.press('Enter');
    await still(p);
    await p.evaluate(() => { document.querySelector('.scroll').scrollTop += 330; });
    const was = await first(p), y = await top(p);
    await p.keyboard.press('Alt+2');
    t.equal(await p.locator('.dock .n').innerText(), '1–2 / 4');
    const [a, b] = await p.evaluate(() => [...document.querySelectorAll('.pg')].slice(0, 2).map(e => e.getBoundingClientRect()).map(r => [r.left, r.right, r.top]));
    t.ok(a[1] < b[0] && a[2] === b[2], '두 쪽이 나란하다');
    await p.keyboard.press('Alt+2');
    t.ok(Math.abs(await top(p) - y) < 2);
    await p.keyboard.press('F9');
    t.equal(await first(p), was);
    t.equal(await p.locator('.pg').count(), 0);
    t.match(await p.locator('.wbar').innerText(), /머리글과 바닥글 없이/);
    await p.keyboard.press('Control+=');
    t.equal(await first(p), was, '글자를 키워도 그대로다');
    await p.keyboard.press('F9');
    t.ok(Math.abs(await top(p) - y) < 60);
    t.equal(await p.locator('.pg').count(), 4);
  },
  async '보기 방식을 탭을 다시 열 때까지 기억한다'(t) {
    const p = await open(t);
    await p.keyboard.press('Control+Shift+M');
    await p.keyboard.press('Alt+2');
    await p.waitForTimeout(500);
    await p.keyboard.press('Control+w');
    await p.keyboard.press('Control+Shift+t');
    await t.until(p, () => document.querySelector('.view.cur .pg'));
    t.equal(await p.locator('.scaled.marked').count(), 1);
    t.match(await p.locator('.dock .n').innerText(), /^1–2/);
  },
  async '종이 색을 바꿔도 글자가 또렷하고 되돌리면 처음과 같다'(t) {
    const p = await open(t), look = () => p.evaluate(() => [...document.querySelectorAll('.flow [style]')].map(e => e.getAttribute('style')).join('\n')), was = await look();
    // 글자마다 실제 바탕을 찾아 대비를 잰다. 원래 흐린 글자는 흰 종이에서의 대비를 지키면 된다.
    const worst = () => p.evaluate(() => {
      const lin = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, rgb = c => c.match(/[\d.]+/g).map(Number), lum = c => .2126 * lin(c[0]) + .7152 * lin(c[1]) + .0722 * lin(c[2]);
      const paper = rgb(getComputedStyle(document.querySelector('.pg')).backgroundColor);
      return Object.fromEntries([...document.querySelectorAll('.flow span')].filter(e => !e.children.length && e.textContent.trim()).map(e => {
        let b = paper;
        for (let x = e; !x.matches('.flow'); x = x.parentElement) { const c = rgb(getComputedStyle(x).backgroundColor); if (c.length === 3 || c[3] === 1) { b = c; break; } }
        const [h, l] = [lum(rgb(getComputedStyle(e).color)), lum(b)].sort((x, y) => y - x);
        return [e.textContent.slice(0, 12), (h + .05) / (l + .05)];
      }));
    });
    const white = await worst();
    for (const x of ['sepia', 'grey', 'dark']) {
      await tone(p, x);
      for (const [k, v] of Object.entries(await worst())) t.ok(v >= Math.min(4.5, x === 'dark' ? 4.5 : white[k]) - .01, `${x} ${k} ${v.toFixed(2)}`);
    }
    await tone(p, 'white');
    t.equal(await look(), was);
  },
  async '인쇄할 때는 쪽마다 제 크기이고 표시가 없다'(t) {
    const p = await open(t);
    await tone(p, 'dark');
    await p.keyboard.press('Control+Shift+M');
    await p.evaluate(() => { window.print = () => { window.printed = true; }; });
    await p.keyboard.press('Control+p');
    await t.until(p, () => window.printed);
    t.match(await p.locator('.toast').innerText(), /빼고 인쇄합니다/);
    t.equal(await p.locator('#print del').count(), 0);
    t.equal(await p.evaluate(() => getComputedStyle(document.querySelector('#print .pg')).backgroundColor), 'rgb(255, 255, 255)');
    const pdf = (await p.pdf({ preferCSSPageSize: true, printBackground: true })).toString('latin1');
    const sizes = [...pdf.matchAll(/\/MediaBox\s*\[0 0 ([\d.]+) ([\d.]+)\]/g)].map(m => +m[1] < +m[2] ? '세로' : '가로');
    t.deepEqual(sizes, ['세로', '세로', '세로', '가로']);
  },
  async '복사한 글에 머리글이 끼지 않는다'(t) {
    const p = await open(t);
    await tone(p, 'dark');
    await p.locator('.scroll').focus();
    await p.keyboard.press('Control+a');
    const [s, html] = await p.evaluate(() => { const d = new DataTransfer(); document.activeElement.dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true })); return [d.getData('text/plain'), d.getData('text/html')]; });
    t.match(html, /color:#1f3864/i, '어두운 종이에서도 문서에 적힌 색을 넘긴다');
    t.match(s, /착수금\t3월\t1,000만 원/);
    t.match(s, /1\.\t첫째, 화면 설계\n/);
    t.doesNotMatch(s, /검토본|메모 \d/);
    t.doesNotMatch(html, /<ins|<del/, '표시를 끈 채 복사하면 밑줄이 따라가지 않는다');
  },
  async '여백까지 끌어도 그 줄까지만 고르고, 머리글에서 끌면 머리글만 고른다'(t) {
    const text = '가나다라마바사 '.repeat(40), p = await made(t, [{ hf: { 'header-default': '<div class="p">머리글 글자</div>' }, html: `<div class="p">${text}</div>` + '<div class="p">다음 문단</div>'.repeat(9) }]);
    const box = s => p.evaluate(s => { const r = document.createRange(); r.selectNodeContents(document.querySelector(s)); const b = r.getBoundingClientRect(), g = document.querySelector('.pg').getBoundingClientRect(); return { x: b.left, y: b.top, r: b.right, b: b.bottom, end: g.right }; }, s);
    const drag = async (x, y, x2, y2) => { await p.mouse.move(x, y); await p.mouse.down(); await p.mouse.move(x2, y2, { steps: 4 }); await p.mouse.up(); return p.evaluate(() => getSelection().toString().trim()); };
    const a = await box('.flow .p'), h = await box('.hd .p');
    for (const x of [a.r - 5, a.end - 20, a.end + 20]) t.equal(await drag(a.x + 1, a.y + 5, x, a.b - 5), text.trim());
    t.equal(await drag(h.x + 1, h.y + 5, h.r + 5, h.y + 6), '머리글 글자');
    t.equal(await drag(h.x + 1, h.y + 5, a.x + 200, a.b - 5), '머리글 글자');
    await p.keyboard.press('Control+a');
    t.doesNotMatch(await p.evaluate(() => getSelection().toString()), /머리글/, '머리글을 고른 뒤에도 모두 고르기는 본문이다');
  },
  async '읽기 화면에서도 글상자 안의 줄 간격은 그대로다'(t) {
    const box = '<span class="im" style="width:200px;height:60px"><div class="p" style="line-height:1.2">상자</div></span>';
    const p = await made(t, [{ html: `<div class="p" style="line-height:1.2">본문${box}</div>` }]);
    await p.keyboard.press('F9');
    await t.until(p, () => document.querySelector('.scaled.read, .read .flow'));
    t.deepEqual(await p.$$eval('.flow .p', l => l.map(e => parseFloat(getComputedStyle(e).lineHeight) / parseFloat(getComputedStyle(e).fontSize)).map(v => +v.toFixed(1))), [1.8, 1.2]);
  },
  async '쪽 번호를 구역이 정한 모양으로 적고 본문과 글상자의 번호도 채운다'(t) {
    const pn = '<span class="pn"></span>', hf = { 'footer-default': `<div class="p">${pn}</div>` };
    const box = `<span class="im anc" style="width:90px;height:20px;z-index:1" data-x="300" data-y="0" data-fx="column" data-fy="paragraph" data-ax="" data-ay=""><div class="p">상자 ${pn}</div></span>`;
    const p = await made(t, [
      { nums: ['i', 'ii', 'iii'], hf, html: `<div class="p">첫 ${pn}쪽</div><div class="p break">둘 ${pn}쪽, <span class="pn" data-list="I II"></span>, <span class="np"></span>쪽 가운데${box}</div>` },
      { start: 1, hf, html: `<div class="p">셋 ${pn}쪽</div>` },
    ]);
    const all = s => p.$$eval(s, l => l.map(e => e.textContent));
    t.deepEqual(await all('.ft'), ['i', 'ii', '1']);
    t.deepEqual(await all('.flow .p'), ['첫 i쪽', '둘 ii쪽, II, 3쪽 가운데', '셋 1쪽']);
    t.deepEqual(await all('.pg > .anc'), ['상자 ii']);
  },
  async '구역의 쪽 수와, 더하고 뺀 쪽 수를 채운다'(t) {
    const hf = { 'footer-default': '<div class="p"><span class="pn" data-add="-1"></span> / <span class="np" data-add="-1"></span>, 구역 <span class="sn"></span></div>' };
    const p = await made(t, [{ hf, html: '<div class="p">표지</div>' }, { hf, html: '<div class="p">본문</div><div class="p break">둘째 쪽</div>' }]);
    t.deepEqual(await p.$$eval('.ft', l => l.map(e => e.textContent)), ['0 / 2, 구역 1', '1 / 2, 구역 2', '2 / 2, 구역 2']);
  },
  async '여러 단에서 쪽을 넘기면 다음 쪽의 첫 단에서 이어진다'(t) {
    const para = (...l) => l.map(s => `<div class="p">${s}</div>`).join(''), cols = s => `<div class="cols" style="columns:2;column-gap:40px">${s}</div>`;
    const p = await made(t, [{ html: cols(para('가1', '가2', '가3<br class="pb">', '나1', '나2<br class="cb">', '나3') + '<div class="p break">다1</div>' + para('다2<br class="pb">')) + para('라1') }]);
    const spots = () => p.evaluate(() => { const pg = [...document.querySelectorAll('.pg')].map(e => e.getBoundingClientRect()); return [...document.querySelectorAll('.flow .p')].filter(e => e.textContent).map(e => { const r = e.getBoundingClientRect(), i = pg.findIndex(b => r.top >= b.top && r.top < b.bottom && r.left >= b.left && r.left < b.right); return `${e.textContent} ${i + 1}${r.left - pg[i].left > pg[i].width / 2 ? '오른쪽' : ''}`; }); });
    const want = ['가1 1', '가2 1', '가3 1', '나1 2', '나2 2', '나3 2오른쪽', '다1 3', '다2 3', '라1 4'];
    t.deepEqual(await spots(), want);
    await p.keyboard.press('Alt+2');
    t.deepEqual(await spots(), want);
  },
  async '두 쪽씩 볼 때도 바뀐 곳을 글 순서대로 옮겨 다닌다'(t) {
    const html = [0, 1, 2, 3].map(i => `<div class="p${i % 2 ? '' : ' break'}" style="margin-top:${i % 2 ? 300 : 0}px"><ins class="rv ins w0 " data-r="${i}">${i + 1}번</ins></div>`).join('');
    const p = await made(t, [{ html }], { people: ['가'], changes: Array(4).fill(['ins', 0, '']), memos: [] });
    await p.keyboard.press('Control+Shift+M');
    await p.keyboard.press('Alt+2');
    const seen = [];
    for (let i = 0; i < 4; i++) { await p.keyboard.press('F8'); seen.push(await p.locator('.rv.now').innerText()); }
    t.deepEqual(seen, ['1번', '2번', '3번', '4번']);
  },
  async '짧은 글도 창의 위쪽부터 그린다'(t) {
    const p = await t.open(t.file('짧은.txt', '한 줄\n두 줄'));
    t.ok(await p.evaluate(() => { const y = s => document.querySelector(s).getBoundingClientRect(), v = y('.view.cur'), s = y('.view.cur .scroll'); return s.top === v.top && s.bottom === v.bottom; }));
  },
  async '제목이 많으면 거를 수 있고 제목 스타일이 없으면 굵은 줄로 만든다'(t) {
    const p = await open(t);
    const made = await p.evaluate(async () => {
      const { pagesView } = await import('/word.js'), el = document.createElement('div');
      el.className = 'view cur';
      document.body.append(el);
      const para = (s, css) => `<div class="p"><span style="font-size:14px;font-weight:${css}">${s}</span></div>`;
      const html = Array.from({ length: 15 }, (_, i) => para(`제${i + 1}조 (항목)`, 700) + para('본문이 길게 이어진다. '.repeat(20), 400).repeat(4)).join('');
      const v = await pagesView(el, { id: 99, sections: [{ w: 794, h: 1123, mt: 96, mb: 96, ml: 96, mr: 96, hd: 48, ft: 48, hf: {}, html }] });
      v.side();
      const q = el.querySelector('.q'), left = () => [...el.querySelectorAll('.side .h:not([hidden]) span')].map(e => e.textContent), all = left().length;
      q.value = '제12조';
      q.dispatchEvent(new Event('input'));
      const some = left();
      v.destroy();
      el.remove();
      return [all, some];
    });
    t.deepEqual(made, [15, ['제12조 (항목)']]);
  },
  async '좁아지면 옆 목록이 접히고 넓어지면 돌아온다'(t) {
    const p = await t.open(t.sample('발표.pptx')), on = x => t.until(p, x => document.querySelector('.view.cur .side').classList.contains('on') === x, x);
    await on(true);
    await p.setViewportSize({ width: 640, height: 700 });
    await on(false);
    await p.setViewportSize({ width: 1280, height: 820 });
    await on(true);
  },
  async '단추 줄은 읽어 내려갈 때 비키고 포인터를 움직이면 돌아온다'(t) {
    const p = await t.open(t.sample('보고서.docx')), off = x => t.until(p, x => document.querySelector('.dock').classList.contains('off') === x, x);
    await p.mouse.move(600, 400);
    await p.mouse.wheel(0, 500);
    await off(true);
    await p.mouse.move(620, 410);
    await off(false);
  },
  async '긴 문서의 맨 끝과 맨 앞으로 바로 간다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    await p.locator('.scroll').focus();
    for (const [key, end] of [['End', true], ['Home', false]]) {
      const ms = await p.evaluate(([key, end]) => new Promise(done => {
        const s = document.querySelector('.scroll'), t0 = performance.now(), there = () => end ? s.scrollTop + s.clientHeight > s.scrollHeight - 2 : s.scrollTop < 2;
        s.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
        const look = () => there() ? done(performance.now() - t0) : requestAnimationFrame(look);
        look();
      }), [key, end]);
      t.ok(ms < 600, `${key} ${ms}ms`);
    }
  },
  async '확대한 그림을 끌어서 옮기고 두 번 눌러 크기를 바꾼다'(t) {
    const src = await open(t), f = require('path').join(t.dir, '그림.png');
    await src.screenshot({ path: f });
    const p = await t.open(f), z = () => p.locator('.dock .z').innerText(), fit = await z();
    await p.mouse.dblclick(500, 400);
    t.equal(await z(), '100%');
    await p.waitForTimeout(250);
    const y = await top(p);
    await p.mouse.move(600, 500);
    await p.mouse.down();
    await p.mouse.move(600, 470, { steps: 3 });
    await p.mouse.up();
    t.equal(await top(p), Math.min(y + 30, await p.evaluate(() => { const s = document.querySelector('.scroll'); return s.scrollHeight - s.clientHeight; })));
    await p.mouse.dblclick(500, 400);
    t.equal(await z(), fit);
  },
};
