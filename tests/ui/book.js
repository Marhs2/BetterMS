// 시트 화면 시험
const at = p => p.locator('.fx button.at').innerText();
const facts = async p => (await p.locator('.facts').innerText()).replace(/\s*\n\s*/g, ' / ');
const go = async (p, ref) => { await p.keyboard.press('Control+g'); await p.keyboard.type(ref); await p.keyboard.press('Enter'); };
const run = (p, name) => p.evaluate(async name => (await import('/app.js')).commands().find(c => c.name === name).run(), name);
const clip = (p, type) => p.evaluate(async type => { const [i] = await navigator.clipboard.read(); return (await i.getType(type)).text(); }, type);
const allow = t => t.ctx.grantPermissions(['clipboard-read', 'clipboard-write']);
/** 화면에 보이는 행 번호들 */
const rows = p => p.evaluate(() => ['.cor', '.left'].flatMap(l => [...document.querySelectorAll(l + ' .hh')].map(h => +h.textContent).filter(Boolean)));
const sheetTo = async (p, name) => { const b = p.locator('.sheets').getByText(name, { exact: true }); await b.click(); while (await b.getAttribute('aria-selected') !== 'true') await p.waitForTimeout(20); await p.waitForFunction(() => !document.querySelector('.view.cur .cv').getAnimations().length); };
/** 엔진이 보내는 모양으로 지어낸 시트 하나를 연다. rows: 행마다 [[열, 스타일, 보이는 글자, 종류, 수, 원래 값]…] */
async function made(t, rows, { css = [''], fmts = css.map(() => 0), notes = [], ...more } = {}) {
  const head = { cols: [], heights: [], defW: 72, defH: 20, merges: [], freeze: [0, 0], links: {}, drawings: [], grid: true, maxR: rows.length - 1, maxC: Math.max(...rows.flat().map(k => k[0])), hidden: [], tables: [], page: {}, ...more };
  await t.ctx.route('**/api/open', async r => r.fulfill({ json: { ...await (await r.fetch()).json(), css, fmts, sheets: ['표'], hide: [0], tint: [null], active: 0, notes } }));
  await t.ctx.route('**/api/sheet', r => r.request().postDataJSON().nums ? r.continue() : r.fulfill({ body: JSON.stringify(head) + '\n' + JSON.stringify(rows.map((k, i) => [i, k])) }));
  return t.open(t.sample('매출.xlsx'));
}
const bar = p => p.locator('.fx .v').innerText();

module.exports = {
  async '정렬: 행 번호는 그대로 두고 순서만 바꾼다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await go(p, 'E5');
    await run(p, '내림차순 정렬');
    t.equal(await facts(p), '수량 내림차순 / 숨은 행 3개 / 숨은 열 1개');
    // 수량이 가장 큰 23은 17행에 처음 나온다. 제목과 머리글은 제자리에 있고, 고른 칸은 자기 행을 따라간다.
    t.deepEqual((await rows(p)).slice(0, 4), [1, 2, 3, 17]);
    t.equal(await at(p), 'E5');
    await p.locator('.facts button').first().click();
    t.deepEqual((await rows(p)).slice(0, 5), [1, 2, 3, 4, 5]);
  },
  async '정렬: 한 행 안의 사진은 행을 따라가고, 합친 칸이 있으면 까닭을 말한다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await sheetTo(p, '상품');
    const tops = () => p.evaluate(() => [...document.querySelectorAll('.dr')].map(d => Math.round(parseFloat(d.style.top))));
    const was = await tops();
    await go(p, 'C2');
    await run(p, '오름차순 정렬');
    const now = await tops();
    // 차트, 파랑 300, 초록 100, 주황 200. 차트는 자리를 지키고 사진은 초록, 주황, 파랑 순이 된다.
    t.deepEqual(now, [was[0], was[3], was[1], was[2]]);
    await sheetTo(p, '두 줄 머리글');
    await run(p, '오름차순 정렬');
    t.match(await p.locator('.toast').last().innerText(), /A3:A4 칸이 여러 행에 걸쳐 병합되어/);
  },
  async '필터: 값과 조건으로 거르고 개수를 보여 준다'(t) {
    await allow(t);
    const p = await t.open(t.sample('시트.xlsx'));
    await go(p, 'C4');
    await p.keyboard.press('Control+Shift+L');
    t.equal(await p.locator('.fa').count(), 8);
    await p.keyboard.press('Alt+ArrowDown');
    await p.keyboard.type('서');
    await p.keyboard.press('Enter');
    t.match(await facts(p), /^240개 중 48개 행/);
    await p.keyboard.press('Escape');
    t.equal(await p.evaluate(() => document.activeElement.className), 'sc');
    await go(p, 'F4');
    await p.keyboard.press('Alt+ArrowDown');
    await p.selectOption('.bpop select', 'in');
    await p.fill('.bpop .a', '200,000');
    await p.fill('.bpop .b', '300000');
    await t.until(p, () => /중 13개/.test(document.querySelector('.facts').innerText));
    await p.keyboard.press('Escape');
    // 통계와 복사는 보이는 행만 다룬다.
    await go(p, 'F9');
    await p.keyboard.press('Control+Shift+ArrowDown');
    await t.until(p, () => /개수 13/.test(document.querySelector('.stat').innerText));
    await p.keyboard.press('Control+c');
    await t.until(p, () => document.querySelector('.toast'));
    t.equal((await clip(p, 'text/plain')).split('\n').length, 13);
  },
  async '필터: 다시 읽어도 남고, 끄면 모두 돌아온다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await go(p, 'D4');
    await p.locator('.sc').click({ button: 'right', position: { x: 260, y: 104 } });
    await p.locator('#menu').getByText('이 값만 보기').click();
    t.match(await facts(p), /^240개 중 59개 행/);
    await p.keyboard.press('Control+r');
    await p.waitForTimeout(500);
    t.match(await facts(p), /^240개 중 59개 행/);
    await p.keyboard.press('Control+Shift+L');
    t.equal(await facts(p), '숨은 행 3개 / 숨은 열 1개');
  },
  async '파일에 저장된 필터와 숨은 것을 알리고 보여 준다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await sheetTo(p, '걸러진 표');
    t.equal(await facts(p), '숨은 행 16개');
    t.deepEqual((await rows(p)).slice(0, 5), [1, 2, 7, 12, 17]);
    await p.keyboard.press('Alt+ArrowDown');
    await p.locator('.bpop .off').click();
    t.equal(await facts(p), '');
    t.deepEqual((await rows(p)).slice(0, 5), [1, 2, 3, 4, 5]);
  },
  async '숨은 시트를 고르고 문서 안의 링크를 따라간다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    t.equal(await p.locator('.foot .hid').innerText(), '숨은 시트 2개');
    await p.locator('.foot .hid').click();
    await p.locator('.bpop').getByText('계산').click();
    await t.until(p, () => document.querySelector('.fx .v').textContent === '숨은 시트의 값');
    t.equal(await p.locator('.foot .hid').innerText(), '숨은 시트 1개');
    await sheetTo(p, '걸러진 표');
    await p.locator('.sc .lk').hover();
    await p.mouse.down();
    t.equal(await p.locator('.sheets [aria-selected=true]').innerText(), '걸러진 표');
    await p.mouse.up();
    await p.mouse.move(700, 500);
    await t.until(p, () => document.querySelector('.fx .at').textContent === 'C20');
  },
  async '열 너비를 끌고, 두 번 눌러 맞추고, 틀을 고정한다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    const col = n => p.locator('.hh', { hasText: new RegExp(`^${n}$`) }).last().boundingBox();
    const from = await col('H'), y = from.y + 10, x = from.x + from.width - 1;
    await p.mouse.move(x, y);
    await p.mouse.down();
    await p.mouse.move(x + 60, y, { steps: 3 });
    await p.mouse.up();
    t.equal(Math.round((await col('H')).width - from.width), 60);
    await p.mouse.dblclick(x + 60, y);
    t.ok((await col('H')).width > 250);
    t.equal(await p.evaluate(() => { const s = [...document.querySelectorAll('.c span')].find(s => s.textContent.startsWith('배송 전에')); return s.scrollWidth <= s.parentNode.clientWidth; }), true);
    await go(p, 'C6');
    await run(p, '여기서 틀 고정');
    await p.evaluate(() => { document.querySelector('.sc').scrollTop = 900; });
    await t.until(p, () => [...document.querySelectorAll('.ly.left .hh')].some(h => +h.textContent > 60));
    t.deepEqual((await rows(p)).filter(n => n < 7).sort(), [1, 2, 3, 4, 5]);
  },
  async '글꼴이 늦게 와도 그 글꼴로 글자 폭을 잰다'(t) {
    await t.ctx.route('**/pretendard.woff2', async r => { await new Promise(r => setTimeout(r, 900)); await r.continue(); });
    const p = await t.open(t.sample('시트.xlsx'));
    await p.locator('.c span', { hasText: '배송 전에' }).first().waitFor();
    const h = await p.locator('.hh', { hasText: /^H$/ }).last().boundingBox();
    await p.mouse.dblclick(h.x + h.width - 1, h.y + 10);
    const spare = await p.evaluate(() => { const s = [...document.querySelectorAll('.c span')].find(s => s.textContent.startsWith('배송 전에')); return s.parentNode.clientWidth - s.scrollWidth; });
    t.ok(spare >= 0 && spare < 16, `남는 폭 ${spare}`);
  },
  async '고르기: 머리글 끌기, 병합, 통계 형식, 자판으로 나가기'(t) {
    const p = await t.open(t.sample('매출.xlsx'));
    const col = n => p.locator('.hh', { hasText: new RegExp(`^${n}$`) }).last().boundingBox();
    const f = await col('F');
    await p.mouse.click(f.x + 20, f.y + 8);
    // 병합된 제목 때문에 옆 열까지 번지지 않고, 비율은 비율로 적는다.
    await t.until(p, () => /평균 [\d.]+%/.test(document.querySelector('.stat').innerText));
    t.match(await p.locator('.stat').innerText(), /개수 401/);
    const c = await col('C'), e = await col('E');
    await p.mouse.move(c.x + 9, c.y + 8);
    await p.mouse.down();
    await p.mouse.move(e.x + 9, e.y + 8, { steps: 3 });
    await p.mouse.up();
    t.deepEqual(await p.evaluate(() => [...document.querySelectorAll('.hh.on')].map(h => h.textContent).filter(x => /^[A-Z]$/.test(x)).filter((x, i, a) => a.indexOf(x) === i)), ['C', 'D', 'E']);
    await go(p, 'B3');
    await t.until(p, () => document.querySelector('#say').textContent === 'B3, 대전');
    // Esc는 시트 탭으로, F6은 그다음 자리로. 다시 표로 돌아온다.
    await p.keyboard.press('Escape');
    t.equal(await p.evaluate(() => document.activeElement.textContent), '매출');
    await p.keyboard.press('F6');
    await p.keyboard.press('F6');
    t.equal(await p.evaluate(() => document.activeElement.className), 'sc');
    // 첫 칸에서는 Shift+Tab으로도 나간다.
    await go(p, 'A3');
    await p.keyboard.press('Shift+Tab');
    t.notEqual(await p.evaluate(() => document.activeElement.className), 'sc');
  },
  async '복사: 0으로 시작하는 번호와 서식을 지킨다'(t) {
    await allow(t);
    const p = await t.open(t.sample('시트.xlsx'));
    await go(p, 'A4');
    await p.keyboard.press('Shift+ArrowDown');
    await p.keyboard.press('Shift+ArrowRight');
    await p.keyboard.press('Control+Shift+C');
    await t.until(p, () => document.querySelector('.toast'));
    t.equal(await clip(p, 'text/plain'), '주문번호\t고객\n00001\t고객1\n00002\t고객32');
    const html = await clip(p, 'text/html');
    t.match(html, /<td[^>]*background[^>]*>주문번호/);
    t.match(html, /00001/);
  },
  async '메모와 답글, 행을 목록으로 보기'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    t.equal(await p.locator('.nt').count(), 2);
    await go(p, 'E6');
    t.match(await p.locator('.bnote').innerText(), /최유진\s*2026-03-02 09:12\s*수량이 맞나요\?\s*정민호[^]*확인했습니다/);
    await run(p, '메모 목록');
    await p.locator('.bside li button').first().click();
    t.equal(await at(p), 'B4');
    await p.keyboard.press('Escape');
    await go(p, 'H9');
    await p.keyboard.press('Space');
    t.match(await p.locator('.bside').innerText(), /9행[^]*금액\s*₩253,500[^]*경비실에 맡기지 말 것/);
    await p.locator('.bside .down').click();
    t.match(await p.locator('.bside h2').innerText(), /^13행/);
    await p.keyboard.press('Escape');
    t.equal(await p.locator('.bside').isHidden(), true);
  },
  async 'CSV: 번호를 지키고, 읽는 방법을 바꾸고, 머리글을 고정한다'(t) {
    const p = await t.open(t.file('주문.csv', '번호;이름;금액\n00123;"가;나";1000\n1234567890123456789;다;-20\n'));
    t.equal(await p.locator('.foot .csv').innerText(), 'UTF-8, 세미콜론');
    t.ok(await p.locator('.c', { hasText: /^1234567890123456789$/ }).count());
    t.ok(await p.locator('.c', { hasText: /^00123$/ }).count());
    t.ok(await p.locator('.ly.top .c', { hasText: '번호' }).count());
    await p.locator('.foot .csv').click();
    await p.locator('#menu').getByText('쉼표').click();
    await t.until(p, () => /쉼표/.test(document.querySelector('.foot .csv').textContent));
    t.ok(await p.locator('.c', { hasText: '번호;이름;금액' }).count());
    // 고른 방법은 다시 읽어도 남는다.
    await p.keyboard.press('Control+r');
    await p.waitForTimeout(400);
    t.equal(await p.locator('.foot .csv').innerText(), 'UTF-8, 쉼표');
  },
  async '인쇄: 용지 방향, 되풀이되는 머리글, 거른 행만'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await go(p, 'C4');
    await run(p, '이 열 정렬과 필터');
    await p.locator('.bpop .q').fill('부산');
    await p.keyboard.press('Enter');
    const r = await p.evaluate(async () => {
      const job = await (await import('/app.js')).cur.view.print(), box = document.querySelector('#print');
      box.innerHTML = `<style>${job.css}</style>${job.html}`;
      const all = [...box.querySelectorAll('table')].at(-1);
      return { css: job.css, head: all.tHead.rows.length, first: all.tHead.innerText.split(/\s+/)[0], rows: all.tBodies[0].rows.length, text: box.textContent };
    });
    t.match(r.css, /@page\{size:297mm 210mm/);
    t.deepEqual([r.head, r.rows], [1, 47]);
    t.match(r.text, /주문 목록[^]*부산/);
    t.doesNotMatch(r.text, /담당|김하늘|서울/);
    const pdf = (await p.pdf({ preferCSSPageSize: true })).toString('latin1');
    t.equal((pdf.match(/\/Type \/Page\b/g) ?? []).length, 2);
  },
  async '인쇄: 길게 넘치는 글자가 쪽 전체를 줄이지 않고, 들여쓰기는 한 번만 한다'(t) {
    const p = await made(t, [[[0, 1, '길게 넘치는 글자 '.repeat(40), 0]]], { css: ['', 'justify-content:flex-start;padding-left:21px;'] });
    await p.emulateMedia({ media: 'print' });
    t.deepEqual(await p.evaluate(async () => {
      const job = await (await import('/app.js')).cur.view.print(), box = document.querySelector('#print');
      box.innerHTML = `<style>${job.css}</style>${job.html}`;
      return [box.scrollWidth - box.clientWidth, getComputedStyle(box.querySelector('td')).paddingLeft, getComputedStyle(box.querySelector('.c')).paddingLeft];
    }), [0, '0px', '21px']);
  },
  async '아주 작게 보면 셀 대신 그림으로 훑는다'(t) {
    const p = await t.open(t.sample('매출.xlsx'));
    await p.locator('.foot .z').click();
    await p.locator('#menu').getByText('10%', { exact: true }).click();
    await p.waitForTimeout(80);
    const r = await p.evaluate(() => {
      const cv = document.querySelector('.ly canvas'), sc = document.querySelector('.sc'), h = document.querySelector('.ly.cor .hh').getBoundingClientRect(), all = document.querySelector('.cv').getBoundingClientRect();
      return { cells: document.querySelectorAll('.c').length, ink: cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data.some(Boolean), head: Math.round(h.height), wide: all.width >= sc.clientWidth && all.height >= sc.clientHeight };
    });
    t.deepEqual(r, { cells: 0, ink: true, head: 24, wide: true });
  },
  async '긴 수: 줄어 보여도 입력 줄, 복사, 찾기는 모두 적은 값을 쓴다'(t) {
    await allow(t);
    const p = await made(t, [
      [[0, 0, '8.80123E+12', 1, 8801234567890, '8801234567890'], [1, 1, '8801234567890', 1, 8801234567890]],
      [[0, 0, '8.80123E+12', 1, 8801234567891, '=A1+1'], [1, 2, '12월 24일', 1, 46380.545138889, '2026-12-24 13:05:00']],
      [[0, 3, '1,234.50', 1, 1234.5, '1234.5'], [2, 0, '3.141592654', 1, 3.14159265358979, '3.14159265358979'], [3, 3, '1234567.89', 1, 1234567.89]],
    ], { css: ['', '', '', ''], fmts: [0, 1, -2, 3], cols: [[2, 3, 60, 0, null]] });
    // 좁은 칸의 소수는 일반 형식만 줄이고, 형식이 있는 수는 #으로 채운다.
    const shown = await p.evaluate(() => [...document.querySelectorAll('.c.k1')].map(e => e.textContent));
    t.ok(shown.some(x => /^3\.14\d*$/.test(x)), shown.join());
    t.ok(shown.some(x => /^#+$/.test(x)), shown.join());
    t.equal(await bar(p), '8801234567890');
    await go(p, 'B2');
    t.equal(await bar(p), '2026-12-24 13:05:00');
    await p.keyboard.press('Control+a');
    await p.keyboard.press('Control+c');
    await t.until(p, () => document.querySelector('.toast'));
    t.equal(await clip(p, 'text/plain'), '8801234567890\t8801234567890\t\t\n8801234567891\t12월 24일\t\t\n1,234.50\t\t3.14159265358979\t1234567.89');
    t.match(await clip(p, 'text/html'), />8801234567890<.*>8801234567891<.*>1,234\.50</);
    await p.keyboard.press('Control+f');
    for (const [q, n] of [['880123456789', '1 / 3'], ['2026-12-24', '1 / 1'], ['=A1', '없음']]) {
      await p.fill('#find input', q);
      await t.until(p, n => document.querySelector('#find output').textContent === n, n);
    }
  },
  async '통계: 아주 작은 수도 0으로 적지 않는다'(t) {
    const p = await made(t, [[[0, 0, '0.00001', 1, .00001]], [[0, 0, '0.00002', 1, .00002]], [[0, 0, '12345678901234', 1, 12345678901234]]]);
    await p.keyboard.press('Shift+ArrowDown');
    const stat = async () => (await p.locator('.stat').innerText()).replace(/\s+/g, ' ');
    t.match(await stat(), /^평균 0\.000015 개수 2 최소 0\.00001 최대 0\.00002 합계 0\.00003/);
    await go(p, 'A2');
    await p.keyboard.press('Shift+ArrowDown');
    t.match(await stat(), /최대 12,345,678,901,234/);
  },
  async '줄 바꿈: 높이가 적히지 않은 행도 첫 줄이 잘리지 않는다'(t) {
    const p = await made(t, ['Quarterly maintenance documentation requires authorization before deployment of infrastructure components', '담당자는 계약서 원본을 확인한 뒤 전자결재 시스템에 등록해야 합니다', 'https://example.com/very/long/path/without/any/space/in/it', '짧은 글'].map(x => [[0, 0, x, 0]]), { css: ['white-space:pre-wrap;overflow-wrap:anywhere;--wrap:1;'], cols: [[0, 0, 145, 0, null]] });
    const cells = await p.evaluate(() => [...document.querySelectorAll('.cells > .c')].map(c => [c.offsetHeight, c.firstElementChild.offsetHeight]));
    t.equal(cells.length, 4);
    for (const [box, text] of cells) t.ok(box >= text && box < text + 30, cells.join(' / '));
  },
  async '틀 고정: 화면을 다 덮을 만큼은 고정하지 않아 끝까지 볼 수 있다'(t) {
    const p = await made(t, Array.from({ length: 200 }, (_, i) => [[0, 0, `${i + 1}째`, 0], [1, 0, '값', 0]]), { freeze: [150, 1] });
    const held = () => p.evaluate(() => [document.querySelectorAll('.ly.cor .hh').length > 3, document.querySelector('.ly.left').offsetWidth > 60]);
    // 파일에 적힌 150행은 너무 많아 열만 고정한다.
    t.deepEqual(await held(), [false, true]);
    await go(p, 'B190');
    await t.until(p, () => [...document.querySelectorAll('.ly.left .hh')].some(h => h.textContent === '190'));
    await run(p, '여기서 틀 고정');
    t.match(await p.locator('.toast').last().innerText(), /고정하지 않았습니다/);
    await go(p, 'B11');
    await run(p, '여기서 틀 고정');
    t.deepEqual(await held(), [true, true]);
    // 창이 낮아져 고정한 곳이 다 덮게 되면 그동안만 풀린다.
    await p.setViewportSize({ width: 1280, height: 380 });
    await t.until(p, () => document.querySelectorAll('.ly.cor .hh').length < 4);
    await p.setViewportSize({ width: 1280, height: 820 });
    await t.until(p, () => document.querySelectorAll('.ly.cor .hh').length > 3);
  },
  async '합친 칸과 찾기: 걸러서 첫 행이 숨어도 이름을 복사하고 찾는다'(t) {
    await allow(t);
    const names = ['과일', '채소', '육류'], data = Array.from({ length: 12 }, (_, i) => [...(i % 4 ? [] : [[0, 0, names[i / 4], 0]]), [1, 0, `품목${i}`, 0], [2, 0, String(12 - i), 1, 12 - i]]);
    const p = await made(t, [[[0, 0, '분류', 0], [1, 0, '품목', 0], [2, 0, '수량', 0]], ...data], { merges: [[1, 0, 4, 0], [5, 0, 8, 0], [9, 0, 12, 0]] });
    await p.keyboard.press('Control+f');
    await p.keyboard.type('품목');
    await t.until(p, () => document.querySelector('#find output').textContent.endsWith('/ 13'));
    // 찾는 동안 거르면 보이는 것만 다시 센다.
    await go(p, 'C5');
    await run(p, '이 열 정렬과 필터');
    await p.selectOption('.bpop select', 'lt');
    await p.fill('.bpop .a', '7');
    await t.until(p, () => document.querySelector('#find output').textContent.endsWith('/ 7'));
    await p.keyboard.press('Escape');
    await p.locator('#find .next').click();
    t.match(await bar(p), /품목/);
    await p.fill('#find input', '채소');
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 1');
    t.deepEqual([await at(p), await bar(p), await p.locator('.c.hit').innerText()], ['A8', '채소', '채소']);
    await p.fill('#find input', '과일');
    await t.until(p, () => document.querySelector('#find output').textContent === '없음');
    await p.locator('.sc').focus();
    await p.keyboard.press('Control+a');
    await p.keyboard.press('Control+c');
    await t.until(p, () => /복사했습니다/.test(document.querySelector('#toasts').textContent));
    t.equal(await clip(p, 'text/plain'), '분류\t품목\t수량\n채소\t품목6\t6\n\t품목7\t5\n육류\t품목8\t4\n\t품목9\t3\n\t품목10\t2\n\t품목11\t1');
  },
  async '맞춘 글자: 빈 옆 칸으로 넘치고, 화면 밖 칸의 글자도 들어온다'(t) {
    const center = 'justify-content:center;text-align:center;', right = 'justify-content:flex-end;text-align:right;', long = '옆 칸까지 넘칠 만큼 긴 제목입니다';
    const p = await made(t, [[[3, 1, long, 0]], [[4, 2, long, 0]], [[1, 3, long, 0], [2, 3, '', 0], [3, 3, '', 0], [4, 3, '', 0]], [[2, 0, '막음', 0], [3, 1, long, 0]], [[25, 2, long.repeat(3), 0]], [[0, 4, long, 0]]],
      { css: ['', center, right, center + '--across:1;', 'justify-content:flex-start;--fill:1;'] });
    // 칸마다 [열, 글자의 왼쪽과 오른쪽, 보이는 곳의 왼쪽과 오른쪽] (첫 열에서 잰 px)
    const seen = await p.evaluate(() => {
      const from = document.querySelector('.ly .cells').getBoundingClientRect().left + document.querySelector('.cor .hh.all').offsetWidth;
      return [...document.querySelectorAll('.ly:first-child .c')].filter(c => c.textContent.length > 9).map(c => {
        const [, r = 0, , l = 0] = getComputedStyle(c).clipPath.match(/-?[\d.]+px|0/g)?.map(parseFloat) ?? [], a = c.getBoundingClientRect(), b = c.firstElementChild.getBoundingClientRect();
        return [b.left, b.right, a.left + l, a.right - r].map(x => Math.round(x - from));
      });
    });
    t.equal(seen.length, 6);
    const [mid, end, run, cut, far, fill] = seen;
    for (const [a, b, l, r] of [mid, end, run, far]) t.ok(b - a > 150 && a >= l && b <= r, seen.join(' / '));
    t.ok(Math.abs((mid[0] + mid[1]) / 2 - 3.5 * 72) < 2 && Math.abs(end[1] - 5 * 72) < 5 && Math.abs((run[0] + run[1]) / 2 - 3 * 72) < 2, seen.join(' / '));
    // 글자가 있는 왼쪽 칸은 덮지 않고, 채우기 맞춤은 제 칸에 머문다.
    t.ok(cut[2] >= 3 * 72 - 2 && cut[3] >= cut[1] && fill[3] <= 72, seen.join(' / '));
  },
  async '맞춘 글자: 어두운 종이에서는 채우기가 다른 옆 칸으로 넘치지 않는다'(t) {
    const center = 'justify-content:center;text-align:center;', long = '옆 칸까지 넘칠 만큼 긴 제목입니다';
    const p = await made(t, [[[2, 2, '', 0], [3, 1, long, 0], [4, 2, '', 0]], [[2, 2, '', 0], [3, 3, long, 0], [4, 2, '', 0]]], { css: ['', center, 'background:#ffff00;', center + 'background:#ffff00;'] });
    const spills = () => p.evaluate(() => [...document.querySelectorAll('.ly:first-child .c')].filter(c => c.textContent).map(c => c.classList.contains('sp1')));
    t.deepEqual(await spills(), [true, true]);
    await p.evaluate(async () => (await import('/base.js')).setPref('tone', 'dark'));
    await p.waitForTimeout(300);
    t.deepEqual(await spills(), [false, true]);
  },
  async '숫자: 줄 바꿈을 켠 칸에서도 나뉘지 않고, 일반 형식은 지수로 줄인다'(t) {
    const wrap = 'white-space:pre-wrap;overflow-wrap:anywhere;--wrap:1;';
    const p = await made(t, [[[0, 0, '12,345,678', 1, 12345678], [1, 1, '0.333333333', 1, 1 / 3]], [[1, 2, '8.80123E+12', 1, 8801234567890], [2, 2, '0.0000001', 1, 1e-7], [3, 2, '0.3', 1, .3]]],
      { css: [wrap, wrap, ''], fmts: [1, 0, 0], cols: [[0, 0, 56, 0, null], [1, 2, 66, 0, null], [3, 3, 16, 0, null]] });
    const shown = () => p.evaluate(() => [...document.querySelectorAll('.c.k1')].map(c => c.textContent));
    const [a, b, c, d, e] = await shown();
    t.match(a, /^#+$/); t.match(b, /^0\.33+$/); t.match(c, /^8\.8\d*E\+12$/); t.match(d, /^1E-07$|^0\.0000001$/); t.equal(e, '0');
    t.ok(await p.evaluate(() => document.querySelector('.ly.left .hh').offsetHeight) < 30);
    await run(p, '모든 열 너비 맞춤');
    t.equal((await shown())[0], '12,345,678');
  },
  async '들여쓰거나 세우거나 기울인 칸: 숫자의 뒤쪽 자리나 글자의 처음이 말없이 잘리지 않는다'(t) {
    const left = 'justify-content:flex-start;text-align:left;', deep = left + 'padding-left:39px;';
    const p = await made(t, [[[0, 1, '1,234,567', 1, 1234567], [2, 1, '들여쓴', 0]], [[1, 2, '2026', 1, 2026], [2, 3, '기울인 머리글', 0]]], { css: ['', deep, 'writing-mode:sideways-lr;', '--rot:-45deg;--pin:0% 0%;'], fmts: [0, 1, 0, 0], cols: [[1, 1, 20, 0, null]], heights: [[1, 100]] });
    const text = n => p.evaluate(n => document.querySelectorAll('.c')[n].textContent, n);
    t.match(await text(0), /^#+$/);
    t.equal(await text(2), '2026');
    // 들여쓴 글자는 옆 칸까지, 기울인 글자는 행 안에서 모두 보인다.
    t.ok(await p.evaluate(() => { const c = document.querySelectorAll('.c')[1]; return c.classList.contains('sp1') && c.firstElementChild.offsetWidth >= c.firstElementChild.scrollWidth; }));
    const [out, box] = await p.evaluate(() => { const c = document.querySelectorAll('.c')[3]; return [c.firstElementChild, c].map(e => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.bottom]; }); });
    t.ok(out[0] >= box[0] && out[1] >= box[1] && out[2] <= box[2], [out, box].join(' / '));
    await run(p, '모든 열 너비 맞춤');
    t.equal(await text(0), '1,234,567');
  },
  async '그림: 틀 고정 선에 걸쳐도 양쪽에 모두 보인다'(t) {
    const p = await made(t, Array.from({ length: 60 }, (_, i) => [[0, 0, `${i}`, 0]]), { freeze: [2, 1], drawings: [{ at: [1, 0, 3, 0], w: 200, h: 200, html: '<b>그림</b>' }, { at: [20, 0, 3, 0], w: 50, h: 50, html: '<b>아래</b>' }, { at: [2, 0, 3, 0], w: 90, h: 0, html: '<b>선</b>' }] });
    t.deepEqual(await p.evaluate(() => [...document.querySelectorAll('.ly')].map(l => l.querySelector('.draw').textContent)), ['그림아래선', '그림', '', '']);
  },
  async '숨은 열: 나머지 열을 모두 숨긴 시트도 열리고, 고른 칸은 보이는 열에 선다'(t) {
    const p = await made(t, [[[0, 0, '가', 0], [1, 0, '나', 0], [2, 0, '다', 0], [3, 0, '숨은 값', 0]], [[3, 0, '', 0]]], { cols: [[0, 0, 0, 0, 72], [3, 16383, 0, 0, 72]], merges: [[0, 3, 1, 3]] });
    await p.setViewportSize({ width: 1700, height: 820 });
    await t.until(p, () => document.querySelector('.sc').clientWidth > 1500 && document.querySelectorAll('.c').length >= 2);
    for (const [key, want] of [['End', 'C1'], ['Home', 'B1'], ['ArrowLeft', 'B1'], ['Control+ArrowRight', 'C1'], ['Control+End', 'C2'], ['ArrowUp', 'C1']]) {
      await p.keyboard.press(key);
      t.equal(await at(p), want, key);
    }
    await go(p, 'D1');
    await t.until(p, () => document.querySelector('.toast')?.textContent.includes('D열은 지금 숨어 있습니다'));
    t.equal(await at(p), 'C1');
    // 마지막으로 보이는 열에서 Tab은 표를 떠난다.
    await p.keyboard.press('Tab');
    t.notEqual(await p.evaluate(() => document.activeElement.className), 'sc');
  },
  async '열 숨기기는 파일을 다시 읽어도 남는다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    await p.locator('.sc').click({ button: 'right', position: { x: 260, y: 104 } });
    await p.locator('#menu').getByText('열 숨기기').click();
    t.equal(await facts(p), '숨은 행 3개 / 숨은 열 2개');
    await p.evaluate(() => { document.querySelector('.book').dataset.old = 1; });
    await p.keyboard.press('Control+r');
    await t.until(p, () => document.querySelector('.book:not([data-old]) .facts')?.textContent);
    t.equal(await facts(p), '숨은 행 3개 / 숨은 열 2개');
    await run(p, '숨은 열 모두 보이기');
    t.equal(await facts(p), '숨은 행 3개');
  },
  async '칸으로 이동: 표 밖이면 다른 칸으로 가지 않고 알린다'(t) {
    const p = await made(t, [[[0, 0, '가', 0]]], { notes: [[0, 299, 40, [['', '', '멀리 있는 메모']]]] });
    await go(p, 'B2');
    await go(p, 'ZZ5');
    await t.until(p, () => document.querySelector('.toast')?.textContent.includes("'ZZ5' 자리를 찾지 못했습니다"));
    t.equal(await at(p), 'B2');
    // 자료 밖에 붙은 메모에는 갈 수 있다.
    await go(p, 'AO300');
    t.equal(await at(p), 'AO300');
  },
  async 'CSV: 날짜와 비율은 값의 차례로 정렬하고 거른다'(t) {
    const p = await t.open(t.file('비율.csv', '날짜,비율,번호\n2026-1-12,30%,1234-57-01\n2026-1-3 10:00,5%,0009.5\n2026. 10. 2,2.25%,1234-56-78\n2026-1-3 9:30,-10%,0001.5\n'));
    const col = c => p.evaluate(c => { const x = [...document.querySelectorAll('.ly.top .hh')].find(h => h.textContent === c).style.left; return [...document.querySelectorAll('.ly:first-child .c')].filter(e => Math.abs(parseFloat(e.style.left) + 1 - parseFloat(x)) < 1).map(e => e.textContent); }, c);
    for (const [cell, c, want] of [['A2', 'A', ['2026-1-3 9:30', '2026-1-3 10:00', '2026-1-12', '2026. 10. 2']], ['B2', 'B', ['-10%', '2.25%', '5%', '30%']], ['C2', 'C', ['0001.5', '0009.5', '1234-56-78', '1234-57-01']]]) {
      await go(p, cell);
      await run(p, '오름차순 정렬');
      t.deepEqual(await col(c), want);
    }
    await go(p, 'B2');
    await run(p, '이 열 정렬과 필터');
    t.equal(await p.locator('.bpop .two button').first().innerText(), '작은 순');
    await p.selectOption('.bpop select', 'gt');
    await p.fill('.bpop .a', '4%');
    await t.until(p, () => /중 2개/.test(document.querySelector('.facts').innerText));
  },
  async '열 통계는 Esc로 닫히고 초점은 표에 남는다'(t) {
    const p = await t.open(t.sample('매출.xlsx'));
    await go(p, 'C5');
    await run(p, '열 통계');
    t.equal(await p.locator('.bpop').isVisible(), true);
    await p.keyboard.press('Escape');
    t.equal(await p.locator('.bpop').isVisible(), false);
    t.equal(await p.evaluate(() => document.activeElement.className), 'sc');
  },
  async '좁은 칸에서도 펼치기와 확대 단추가 잘리지 않는다'(t) {
    const p = await t.open(t.sample('시트.xlsx'));
    for (const width of [255, 272]) {
      await p.setViewportSize({ width, height: 700 });
      const right = await p.evaluate(() => ['.fx .more', '.foot .in'].map(q => document.querySelector(q).getBoundingClientRect().right));
      t.ok(right.every(x => x <= width), `${width}: ${right}`);
    }
  },
};
