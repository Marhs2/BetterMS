const fs = require('fs');
const name = p => p.evaluate(() => document.title.replace(' - BetterMS', ''));
const lines = (n, what = '줄') => Array.from({ length: n }, (_, i) => `${i}번째 ${what}`).join('\n');
/** 열린 문서 i를 다시 읽는다. 1.5초마다 살피는 것을 기다리지 않는다. */
const reload = (p, i = 0) => p.evaluate(async i => { const a = await import('/app.js'); await a.reload(a.docs[i]); }, i);
const run = (p, what) => p.evaluate(async what => (await import('/app.js')).commands().find(c => c.name === what).run(), what);
/** 초점이 어디에 있나: 자판으로 움직일 수 있는 지금 문서, 찾기 칸, 그 밖의 이름 */
const at = p => p.evaluate(() => { const a = document.activeElement; return a.closest('#find') ? '찾기' : a.closest('.view.cur > *') ? '문서' : a.id || a.nodeName; });
/** 클립보드에 넣는 것을 window.got에 받아 둔다. 클립보드는 컴퓨터에 하나라 나란히 도는 시험끼리 섞인다. */
const clips = t => t.ctx.addInitScript(() => {
  addEventListener('copy', e => {
    if (!e.isTrusted) return;
    window.got = Object.fromEntries(e.clipboardData.types.map(k => [k, e.clipboardData.getData(k)]));
    e.clipboardData.clearData();
  });
  navigator.clipboard.writeText = async s => { window.got = { 'text/plain': s }; };
  navigator.clipboard.write = async ([i]) => { window.got = { 'text/plain': await (await i.getType('text/plain')).text() }; };
});
/** 열린 메뉴의 복사를 눌러 클립보드에 넣은 것 */
async function copied(p, type = 'text/plain') {
  await p.evaluate(() => { window.got = null; document.querySelector('#toasts').replaceChildren(); });
  await p.click('#menu button:has-text("Ctrl+C")');
  await p.waitForSelector('.toast >> text=복사했습니다');
  return p.evaluate(type => window.got[type], type);
}
/** 바뀐 파일을 열다섯 배 자주 살피게 한다. 앞으로 n번 살필 때까지 기다리는 함수를 준다. */
async function often(t) {
  let asked = 0;
  await t.ctx.addInitScript(() => { const every = setInterval; window.setInterval = (f, ms) => every(f, ms / 15); });
  t.ctx.on('request', r => { asked += r.url().endsWith('/api/stat'); });
  return async (p, n) => { for (const was = asked; asked < was + n;) await p.waitForTimeout(20); };
}

module.exports = {
  // 스타일 파일이 여럿이라 짧은 클래스 이름이 겹치면 엉뚱한 화면에 스타일이 걸린다.
  async '다른 화면의 스타일이 걸리지 않는다'(t) {
    for (const [f, ...own] of [['검토.docx', 'doc'], ['보고서.docx', 'doc'], ['공문.hwpx', 'doc'], ['시트.xlsx', 'book'], ['발표연습.pptx', 'doc', 'show']]) {
      const p = await t.open(t.sample(f));
      t.deepEqual(await p.evaluate(own => {
        const out = [], walk = (rs, n) => { for (const r of rs) if (r.selectorText) { if (document.querySelector(`.view :is(${r.selectorText})`)) out.push(`${n} ${r.selectorText}`); } else if (r.cssRules) walk(r.cssRules, n); };
        for (const s of document.styleSheets) { const n = s.href?.match(/(\w+)\.css/)?.[1]; if (n && n !== 'app' && !own.includes(n)) walk(s.cssRules, n); }
        return out;
      }, own), [], f);
      await p.close();
    }
  },
  async '탭을 오가도 스크롤이 그대로다'(t) {
    const p = await t.open(t.sample('보고서.docx'), t.sample('매출.xlsx'));
    await p.evaluate(() => { document.querySelector('.view.cur .scroll').scrollTop = 1500; });
    await p.keyboard.press('Control+Tab');
    await t.until(p, () => document.querySelector('.view.cur .cv'));
    await p.evaluate(() => { document.querySelector('.view.cur .sc').scrollTop = 900; });
    await p.keyboard.press('Control+Tab');
    t.equal(await p.evaluate(() => Math.round(document.querySelector('.view.cur .scroll').scrollTop)), 1500);
    await p.keyboard.press('Control+2');
    t.equal(await p.evaluate(() => document.querySelector('.view.cur .sc').scrollTop), 900);
    t.ok(await p.locator('.view.cur .c').count() > 50);
  },
  async '화면 자판처럼 자판의 자리가 빈 글쇠도 알아듣는다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    const press = (key, keyCode) => p.evaluate(k => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { ...k, ctrlKey: true, bubbles: true, cancelable: true })), { key, keyCode });
    await press('f', 70);
    t.equal(await p.locator('#find input').count(), 1);
    await p.keyboard.press('Escape');
    // 한글 입력 상태
    await press('ㅏ', 75);
    await t.until(p, () => document.querySelector('#panel').open);
  },
  async '닫은 탭을 다시 열면 보던 자리로 간다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    await p.evaluate(() => { document.querySelector('.scroll').scrollTop = 2000; });
    await p.keyboard.press('Control+w');
    t.equal(await name(p), 'BetterMS');
    await p.keyboard.press('Control+Shift+t');
    await t.until(p, () => document.querySelector('.view.cur .pg'));
    t.equal(await p.evaluate(() => Math.round(document.querySelector('.scroll').scrollTop)), 2000);
    t.match(await p.locator('.toast').innerText(), /보던 곳/);
    await p.click('.toast .act');
    await t.until(p, () => document.querySelector('.scroll').scrollTop < 30);
  },
  async '밖에서 고친 파일을 자리를 지키며 다시 읽는다'(t) {
    const text = n => Array.from({ length: 400 }, (_, i) => `${i}번째 줄 ${n}`).join('\n'), f = t.file('메모.txt', text('처음'));
    const p = await t.open(f);
    await p.evaluate(() => { document.querySelector('.scroll').scrollTop = 1200; });
    fs.writeFileSync(f, text('나중'));
    await t.until(p, () => document.querySelector('.txt').textContent.includes('나중'));
    t.equal(await p.evaluate(() => document.querySelector('.scroll').scrollTop), 1200);
  },
  async '없는 파일은 탭 안에서 알리고 다시 시도할 수 있다'(t) {
    const f = t.dir + '/나중에 생김.txt', p = await t.open(f);
    t.match(await p.locator('.fail').innerText(), /찾을 수 없습니다/);
    fs.writeFileSync(f, '생겼다');
    await p.click('.fail .again');
    await t.until(p, () => document.querySelector('.txt')?.textContent === '생겼다');
  },
  async '찾기: 모두 표시하고 순서대로 오간다'(t) {
    const p = await t.open(t.file('a.txt', '사과 배 사과\n포도 사과'));
    await p.keyboard.press('Control+f');
    await p.keyboard.type('사과');
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 3');
    await p.keyboard.press('Shift+Enter');
    t.equal(await p.locator('#find output').innerText(), '3 / 3');
    t.equal(await p.evaluate(() => CSS.highlights.get('find').size), 3);
    await p.keyboard.press('Escape');
    t.equal(await p.locator('#find').count(), 0);
    await p.keyboard.press('F3');
    await t.until(p, () => document.querySelector('#find output')?.textContent.endsWith('/ 3'));
  },
  async '나란히 보기: 자리와 고른 배율을 지킨다'(t) {
    const p = await t.open(t.sample('보고서.docx'), t.sample('발표.pptx'));
    await p.keyboard.press('Control+='); await p.keyboard.press('Control+=');
    const z = await p.locator('.view.cur .z').innerText();
    await p.keyboard.press('Control+Backslash');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .dock').length === 2);
    t.equal(await p.locator('.view.cur .z').innerText(), z);
    await p.keyboard.press('Control+Backslash');
    t.equal(await p.locator('.view:not([hidden])').count(), 1);
  },
  async '검색 상자에서 문서와 기능을 찾는다'(t) {
    const p = await t.open(t.sample('보고서.docx'), t.sample('발표.pptx'));
    await p.keyboard.press('Control+k');
    await p.keyboard.type('발표.p');
    await p.keyboard.press('Enter');
    t.equal(await name(p), '발표.pptx');
  },
  async '모든 단축키가 서로 겹치지 않는다'(t) {
    const p = await t.open(t.sample('매출.xlsx'));
    for (const f of ['보고서.docx', '발표.pptx', '매출.xlsx']) {
      if (await name(p) !== f) await p.evaluate(async f => { const a = await import('/app.js'); a.openPath(f); }, t.sample(f));
      await t.until(p, f => document.title.startsWith(f) && document.querySelector('.view.cur > :not(.wait)'), f);
      await p.waitForTimeout(300);
      const keys = await p.evaluate(async () => (await import('/app.js')).commands().flatMap(c => [c.key, ...(c.also ?? [])]).filter(Boolean));
      t.deepEqual(keys.filter((k, i) => keys.indexOf(k) !== i), [], f);
    }
  },
  async '옆에 나란히 보기: 아직 읽지 않은 문서도 읽는다'(t) {
    const p = await t.open(...['a', 'b', 'c'].map(n => t.file(n + '.txt', n)));
    await p.locator('.tab').first().click({ button: 'right' });
    await p.click('#menu >> text=옆에 나란히 보기');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .txt').length === 2);
    t.equal(await at(p), '문서');
    // 다른 탭을 옆에 놓으면 그 문서로 초점이 간다
    await p.locator('.tab').last().click({ button: 'right' });
    await p.click('#menu >> text=옆에 나란히 보기');
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === 'c');
    t.equal(await at(p), '문서');
  },
  async '찾기 상자가 다시 읽는 동안에도 치던 글을 지킨다'(t) {
    const p = await t.open(t.file('a.txt', lines(300)), t.file('b.txt', 'b'));
    await p.keyboard.press('Control+Backslash');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .txt').length === 2);
    await p.keyboard.press('Control+f');
    await p.keyboard.type('번');
    await reload(p, 1);
    t.equal(await at(p), '찾기');
    await reload(p, 0);
    t.equal(await at(p), '찾기');
    await p.keyboard.type('째');
    t.equal(await p.inputValue('#find input'), '번째');
  },
  async '메뉴를 연 채 다시 읽어도 메뉴와 초점이 남는다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    await p.locator('.scroll').click({ button: 'right' });
    await reload(p);
    t.equal(await at(p), 'menu');
    await p.keyboard.press('Escape');
    await t.until(p, () => document.activeElement.closest('.view.cur > *'));
  },
  async '메뉴를 열어 둔 동안에는 저절로 다시 읽지 않는다'(t) {
    const looks = await often(t), f = t.dir + '/검토.docx';
    fs.copyFileSync(t.sample('검토.docx'), f);
    const p = await t.open(f), save = s => fs.utimesSync(f, s, s), shut = () => t.until(p, () => !document.querySelector('#menu').matches(':popover-open'));
    let go;
    await p.click('.dock .z');
    save(1e9);
    await looks(p, 5);
    await p.click('#menu >> text=200%');
    await p.waitForSelector('.toast >> text=바뀐 내용을 불러왔습니다');
    await t.until(p, () => document.querySelector('.dock .z').textContent === '200%' && document.querySelector('.scaled').style.transform === 'scale(2)');
    // 읽는 사이에 연 메뉴는 닫힌다
    await t.ctx.route('**/api/open', async r => { await new Promise(ok => { go = ok; }); await r.continue(); });
    save(2e9);
    while (!go) await p.waitForTimeout(20);
    await p.click('.dock .z');
    await p.waitForSelector('#menu:popover-open');
    go();
    await shut();
    await t.ctx.unroute('**/api/open');
    await p.evaluate(async () => { const { docs } = await import('/app.js'); while (docs[0].busy) await new Promise(requestAnimationFrame); });
    // 다시 읽기 전에 연 검색 상자도 새 화면에 대고 일한다
    await p.keyboard.press('Control+k');
    await p.keyboard.type('두 쪽씩');
    await reload(p);
    await p.keyboard.press('Enter');
    await p.waitForFunction(() => { const [a, b] = document.querySelectorAll('.pg'); return a.offsetTop === b.offsetTop; });
  },
  async '시트의 필터 상자와 칸 주소를 쓰는 동안에도 저절로 다시 읽지 않는다'(t) {
    const looks = await often(t), f = t.file('a.csv', '가,나\n1,2'), p = await t.open(f);
    for (const [key, box, time] of [['Alt+ArrowDown', '.bpop .q', 1e9], ['Control+g', 'input.at', 2e9]]) {
      await p.keyboard.press(key);
      await p.fill(box, '가');
      fs.utimesSync(f, time, time);
      await looks(p, 4);
      t.equal(await p.inputValue(box), '가');
      await p.keyboard.press('Escape');
      await p.waitForSelector('.toast >> text=바뀐 내용을 불러왔습니다');
      await p.evaluate(() => document.querySelector('#toasts').replaceChildren());
    }
  },
  async '그림을 넘기는 사이에 연 메뉴는 닫힌다'(t) {
    const [f] = ['1.svg', '2.svg'].map(n => t.file(n, '<svg xmlns="http://www.w3.org/2000/svg" width="90" height="60"/>')), p = await t.open(f);
    let go;
    await t.ctx.route('**/api/open', async r => { await new Promise(ok => { go = ok; }); await r.continue(); });
    await p.keyboard.press('ArrowRight');
    while (!go) await p.waitForTimeout(20);
    await p.mouse.click(600, 400, { button: 'right' });
    await p.waitForSelector('#menu:popover-open');
    go();
    await t.until(p, () => document.title.startsWith('2.svg') && !document.querySelector('#menu').matches(':popover-open'));
  },
  async '오른쪽 클릭의 복사는 Ctrl+C와 같은 것을 복사한다'(t) {
    await clips(t);
    const long = `    들여 쓴 줄\n${'가'.repeat(25000)}\n끝`, big = lines(30000);
    const p = await t.open(t.file('a.py', long), t.file('b.log', big), t.sample('보고서.docx'));
    for (const [i, s] of [[1, long], [2, big]]) {
      await p.keyboard.press(`Control+${i}`);
      await p.waitForSelector('.view.cur .txt');
      await p.keyboard.press('Control+a');
      await p.locator('.view.cur .txt').click({ button: 'right', position: { x: 200, y: 100 } });
      t.ok(await copied(p) === s, `${i}번째`);
    }
    await p.keyboard.press('Control+3');
    await p.waitForSelector('.view.cur table');
    await p.evaluate(() => { const r = document.createRange(); r.selectNode(document.querySelector('.view.cur table')); getSelection().removeAllRanges(); getSelection().addRange(r); });
    await p.locator('.view.cur table').first().click({ button: 'right' });
    t.match(await copied(p, 'text/html'), /<table/);
  },
  async '옆 문서에서 고른 글은 시트의 메뉴에 끼어들지 않는다'(t) {
    await clips(t);
    const p = await t.open(t.file('a.txt', '옆 글'), t.file('b.csv', '가,나\n1,2'));
    await p.keyboard.press('Control+Backslash');
    await p.waitForSelector('.sc .c');
    await p.evaluate(() => getSelection().selectAllChildren(document.querySelector('.txt')));
    await p.locator('.sc').click({ button: 'right', position: { x: 200, y: 120 } });
    t.equal(await p.evaluate(() => getSelection().isCollapsed), false);
    t.equal(await p.locator('#menu button', { hasText: 'Ctrl+C' }).count(), 1);
    t.equal(await copied(p), await p.evaluate(() => document.querySelector('.fx .v').textContent));
  },
  async '메뉴에서 Tab을 누르면 닫히고 초점이 돌아온다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    await p.locator('#look').focus();
    await p.keyboard.press('Enter');
    await p.waitForSelector('#menu:popover-open');
    await p.keyboard.press('Tab');
    await t.until(p, () => !document.querySelector('#menu').matches(':popover-open') && document.activeElement.id === 'look');
  },
  async '처음 화면에서도 탭 차례가 맞고, 옆에 볼 문서를 고르는 메뉴는 나오지 않는다'(t) {
    const p = await t.open(...['a', 'b', 'c'].map(n => t.file(n + '.txt', n)));
    for (const [key, to] of [['Control+Shift+Tab', 'c.txt'], ['Control+Tab', 'a.txt']]) {
      await p.click('#home');
      await p.click('#split', { button: 'right', force: true });
      t.equal(await p.locator('#menu').isVisible(), false);
      await p.keyboard.press(key);
      await t.until(p, to => document.title.startsWith(to), to);
    }
  },
  async '창이 좁아져도 지금 탭이 보인다'(t) {
    const p = await t.open(...Array.from({ length: 7 }, (_, i) => t.file(`문서 ${i + 1}.txt`, 'a')));
    await p.keyboard.press('Control+9');
    await p.setViewportSize({ width: 760, height: 820 });
    await t.until(p, () => { const r = document.querySelector('.tab[aria-selected=true]').getBoundingClientRect(), b = document.querySelector('#tabs').getBoundingClientRect(); return innerWidth === 760 && r.left >= b.left - 1 && r.right <= b.right + 1; });
  },
  async '찾기 상자를 연 채 열지 못한 옆 문서로 옮긴다'(t) {
    const p = await t.open(t.file('a.txt', 'a'), t.file('b.docx', 'x'));
    await p.keyboard.press('Control+Backslash');
    await p.waitForSelector('.fail');
    await p.keyboard.press('Control+f');
    await p.click('.fail h2');
    t.equal(await name(p), 'b.docx');
    t.equal(await p.locator('#find').count(), 0);
    await p.keyboard.press('Control+w');
    t.equal(await name(p), 'a.txt');
    // 배치를 바꾸느라 찾기 상자를 닫을 때는 보던 문서로 돌아온다
    const q = await t.open(t.sample('검토.docx'));
    await q.keyboard.press('Control+f');
    await q.keyboard.press('Control+Shift+m');
    await t.until(q, () => !document.querySelector('#find'));
    t.equal(await at(q), '문서');
  },
  async '나란히 보기에서 한쪽을 닫거나 좌우를 바꾸면 폭에 다시 맞춘다'(t) {
    const p = await t.open(t.sample('보고서.docx'), t.sample('발표.pptx')), z = i => p.locator('.view:not([hidden]) .z').nth(i).innerText();
    const alone = await z(0);
    await p.keyboard.press('Control+Backslash');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .dock').length === 2);
    await p.evaluate(() => document.querySelector('#stage').style.setProperty('--cut', '70%'));
    await run(p, '나란히 보기 좌우 바꾸기');
    const swapped = [await z(0), await z(1)];
    await p.setViewportSize({ width: 1279, height: 820 });
    await p.waitForTimeout(100);
    t.deepEqual(swapped, [await z(0), await z(1)]);
    await p.setViewportSize({ width: 1280, height: 820 });
    await p.locator('.tab', { hasText: '발표' }).locator('button').click();
    t.equal(await z(0), alone);
  },
  async '최근 문서에서 여는 중에 닫은 탭은 다시 나타나지 않는다'(t) {
    const f = t.file('a.txt', 'a');
    await t.ctx.addInitScript(l => { localStorage.recent ??= l; }, JSON.stringify([{ path: f, name: 'a.txt', kind: 'text', t: 1 }]));
    let go;
    await t.ctx.route('**/api/open', async r => { await new Promise(ok => { go = ok; }); await r.continue(); });
    const p = await t.open();
    // openPath는 0.4초를 기다렸다가 탭을 보인다. 그 전에 닫는다
    await p.evaluate(() => { document.querySelector('#rows .open').click(); document.querySelector('.tab button').click(); });
    await p.waitForTimeout(450);
    t.deepEqual(await p.evaluate(() => [document.title, document.querySelector('#start').hidden]), ['BetterMS', false]);
    go();
  },
  async '같이 스크롤을 껐다 켜도 맞춰 둔 자리를 지킨다'(t) {
    const p = await t.open(t.file('a.txt', lines(2000)), t.file('b.txt', lines(2000)));
    await p.keyboard.press('Control+Backslash');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .txt').length === 2);
    // 스크롤 이벤트는 그리기 전에 오므로 두 번 그릴 때까지 기다린다
    const by = y => p.evaluate(async y => { const l = [...document.querySelectorAll('.view:not([hidden]) .scroll')]; l[0].scrollTop += y; for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame); return l.map(e => Math.round(e.scrollTop)); }, y);
    const sync = () => run(p, '나란히 보기 같이 스크롤');
    await by(100); await sync();
    t.deepEqual(await by(100), [200, 100]);
    await sync();
    t.deepEqual(await by(5000), [5200, 100]);
    await sync();
    t.deepEqual(await by(100), [5300, 200]);
  },
  async '바뀐 파일을 바로 읽지 못하면 다시 읽어 본다'(t) {
    await t.ctx.addInitScript(() => { const every = setInterval; window.setInterval = (f, ms) => every(f, ms / 15); });
    const f = t.file('a.txt', '하나 둘 셋'), p = await t.open(f);
    let left = 2;
    await t.ctx.route('**/api/open', r => left-- > 0 ? r.fulfill({ json: { error: '다른 프로그램이 파일을 쓰고 있습니다.' } }) : r.continue());
    fs.writeFileSync(f, '넷');
    await t.until(p, () => document.querySelector('.txt').textContent === '넷');
    t.equal(left, -1);
    // 끝내 읽지 못하는 파일을 언제까지나 붙들지는 않는다
    left = 1e9;
    fs.writeFileSync(f, '다섯째');
    await t.until(p, () => document.querySelector('.toast')?.innerText.includes('쓰고 있습니다'));
    await p.waitForTimeout(1500);
    t.equal(1e9 - left, 5);
  },
  async '알림 단추를 누르거나 창을 닫아도 초점이 문서에 있다'(t) {
    let go;
    const p = await t.open(t.file('a.txt', lines(300)));
    t.file('b.txt', lines(300));
    for (const press of [() => p.click('.toast .x'), async () => { await p.locator('.toast .x').focus(); await p.keyboard.press('Enter'); }]) {
      await p.evaluate(async () => (await import('/base.js')).toast('알림'));
      await press();
      t.equal(await at(p), '문서');
      await p.waitForSelector('.toast', { state: 'detached' });
    }
    // 처음 읽는 동안과 다시 읽는 동안 모두
    await t.ctx.route('**/api/open', async r => { await new Promise(ok => { go = ok; }); await r.continue(); });
    for (const start of [f => p.evaluate(async f => { (await import('/app.js')).openPath(f); }, f), () => { reload(p, 1).catch(() => {}); }]) {
      go = null;
      await start(t.dir + '/b.txt');
      while (!go) await p.waitForTimeout(20);
      await p.keyboard.press('F1');
      await p.waitForSelector('#panel[open]');
      await p.evaluate(() => { window.old = document.querySelector('.view.cur .txt'); });
      go();
      await t.until(p, () => { const e = document.querySelector('.view.cur .txt'); return e && e !== window.old; });
      await p.keyboard.press('Escape');
      await t.until(p, () => document.activeElement.closest('.view.cur > *'));
    }
  },
  async '열지 못한 문서와 암호를 묻는 문서도 초점을 받는다'(t) {
    await t.ctx.route('**/api/open', r => r.request().postData().includes('locked') ? r.fulfill({ json: { error: '암호가 걸린 문서입니다.', locked: true } }) : r.continue());
    const p = await t.open(t.file('locked.docx', 'x'), t.file('bad.docx', 'x'), t.file('a.txt', 'a'));
    t.equal(await p.evaluate(() => document.activeElement.type), 'password');
    await p.keyboard.press('Control+2');
    await p.waitForSelector('.view.cur .fail');
    t.equal(await p.evaluate(() => document.activeElement.className), 'btn main again');
    await p.keyboard.press('Control+1');
    t.equal(await p.evaluate(() => document.activeElement.type), 'password');
  },
  async '보고 있는 문서와 함께 놓은 파일은 탭만 생긴다'(t) {
    const [a, b, c] = ['a', 'b', 'c'].map(n => t.file(n + '.txt', n)), p = await t.open(a);
    await p.evaluate(l => bms.drop(l), [a, b, c]);
    t.deepEqual([await p.locator('.tab').count(), await p.locator('.view:not([hidden])').count(), await name(p)], [3, 1, 'a.txt']);
    t.equal(await p.evaluate(() => JSON.parse(localStorage.session).paths.length), 3);
    // 처음 화면에서 남은 탭을 닫아도 초점이 사라지지 않는다
    await p.click('#home');
    for (const close of [() => p.keyboard.press('Delete'), () => p.locator('.tab button').first().click(), () => p.keyboard.press('Delete')]) {
      await p.locator('.tab').first().focus();
      await close();
    }
    t.equal(await p.locator('.tab').count(), 0);
    t.equal(await at(p), 'sift');
  },
  async '창 바깥을 누르거나 화면이 바뀌는 중에 눌러도 초점이 문서에 있다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    await p.keyboard.press('F1');
    await p.waitForSelector('#panel[open]');
    await p.mouse.click(5, 400);
    await t.until(p, () => !document.querySelector('#panel').open && document.activeElement.closest('.view.cur > *'));
    await p.evaluate(async () => (await import('/base.js')).setPref('tone', 'grey'));
    await p.mouse.click(500, 20);
    t.equal(await at(p), '문서');
  },
  async '메뉴를 연 채 옆 문서로 옮기면 메뉴가 닫히고 초점도 옮겨 간다'(t) {
    const p = await t.open(t.file('a.txt', 'a'), t.file('b.txt', 'b'));
    await p.keyboard.press('Control+Backslash');
    await p.locator('.view.cur').click({ button: 'right', position: { x: 200, y: 300 } });
    await p.waitForSelector('#menu:popover-open');
    const was = await name(p);
    await p.keyboard.press(was === 'a.txt' ? 'Control+2' : 'Control+1');
    await t.until(p, () => !document.querySelector('#menu').matches(':popover-open'));
    t.notEqual(await name(p), was);
    t.equal(await at(p), '문서');
  },
  async '탭을 닫아도 필요 없는 열린 문서 단추가 생기지 않는다'(t) {
    const p = await t.open(...['a', 'b', 'c'].map(n => t.file(n + '.txt', n)));
    await p.keyboard.press('Control+9');
    for (let left = 2; left >= 0; left--) {
      await p.keyboard.press('Control+w');
      t.equal(await p.locator('.tab').count(), left);
      t.equal(await p.locator('#more').isVisible(), false, `${left}개 남음`);
      // 끝을 흐리는 표시도 막대가 다 미끄러지면 없어진다
      if (left) await t.until(p, () => !document.querySelector('#tabs').className);
    }
  },
  async '결과 목록이 지금 결과를 가리지 않는다'(t) {
    const docs = [[t.sample('보고서.docx'), '이전에는 지점'], [t.file('a.txt', Array.from({ length: 300 }, (_, i) => 'x'.repeat(95) + (i % 3 ? '' : ' 찾을말')).join('\n')), '찾을말']];
    for (const [f, q] of docs) {
      const p = await t.open(f);
      await p.keyboard.press('Control+f');
      await p.keyboard.type(q);
      await t.until(p, () => /^\d+ \//.test(document.querySelector('#find output').textContent));
      await p.click('#find .all');
      for (let i = 0; i < 8; i++) {
        const n = await p.locator('#find output').innerText();
        // 옮겨 가는 일은 비동기라 두 번 그릴 때까지 기다린다
        t.deepEqual(await p.evaluate(async () => {
          for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
          const r = [...CSS.highlights.get('find-at')][0].getBoundingClientRect(), b = document.querySelector('#find').getBoundingClientRect(), s = document.querySelector('.view.cur .scroll').getBoundingClientRect();
          return [r.right > b.left && r.left < b.right && r.bottom > b.top && r.top < b.bottom, r.top >= s.top && r.bottom <= s.bottom];
        }), [false, true], n);
        await p.keyboard.press('F3');
        await t.until(p, n => document.querySelector('#find output').textContent !== n, n);
      }
      await p.close();
    }
  },
  async '시트에서도 찾은 칸을 결과 목록이 가리지 않는다'(t) {
    const p = await t.open(t.file('a.csv', Array.from({ length: 400 }, (_, i) => Array.from({ length: 30 }, (_, c) => (i + c) % 9 ? c : '찾을말').join()).join('\n')));
    await p.keyboard.press('Control+f');
    await p.keyboard.type('찾을말');
    await t.until(p, () => /^\d+ \//.test(document.querySelector('#find output').textContent));
    await p.click('#find .all');
    for (let i = 0; i < 12; i++) {
      const n = await p.locator('#find output').innerText();
      t.equal(await p.evaluate(async () => {
        for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
        // 고른 칸의 테두리는 미끄러져 옮겨 간다. 다 옮겨 간 자리를 본다.
        await Promise.allSettled([...document.querySelectorAll('.ly > .sel')].flatMap(e => e.getAnimations()).map(a => a.finished));
        const b = document.querySelector('#find').getBoundingClientRect();
        return [...document.querySelectorAll('.ly > .sel')].map(e => e.getBoundingClientRect()).some(r => r.width && r.right > b.left && r.left < b.right && r.bottom > b.top && r.top < b.bottom);
      }), false, n);
      await p.keyboard.press('F3');
      await t.until(p, n => document.querySelector('#find output').textContent !== n, n);
    }
  },
  async '애니메이션을 끈 컴퓨터에서도 탭을 옮기자마자 초점이 따라온다'(t) {
    const p = await t.open(t.file('a.txt', lines(9)), t.sample('보고서.docx'));
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await p.keyboard.press('Control+Tab');
    await p.waitForSelector('.view.cur .pg');
    // 화면을 바꾼 바로 그 순간에 옮긴 초점이 먹어야 한다. 조금 뒤면 늦다.
    t.equal(await p.evaluate(async () => { const a = await import('/app.js'); a.show(a.docs[0]); a.show(a.docs[1]); return !!document.activeElement.closest('.view.cur > *'); }), true);
    await p.keyboard.press('Control+Tab');
    await p.keyboard.press('Control+f');
    t.equal(await at(p), '찾기');
  },
  async '나란히 보기를 켜고 꺼도 보던 자리가 밀리지 않는다'(t) {
    const p = await t.open(t.sample('시트.xlsx'), t.sample('발표연습.pptx'), t.sample('보고서.docx'));
    const top = () => p.evaluate(() => { const v = document.querySelector('.view.cur'); return Math.round(v.querySelector('.scroll').scrollTop / parseFloat(v.querySelector('.dock .z').textContent) * 100); });
    for (const key of ['Control+2', 'Control+3']) {
      await p.keyboard.press(key);
      await p.waitForSelector('.view.cur .dock .n');
      await p.waitForTimeout(600);
      for (const y of [0, 900]) {
        await p.evaluate(y => { document.querySelector('.view.cur .scroll').scrollTop = y; }, y);
        await p.waitForTimeout(50);
        const at = await top();
        for (let i = 0; i < 2; i++) {
          await p.keyboard.press('Control+Backslash');
          await p.waitForTimeout(600);
          const to = await top();
          t.ok(Math.abs(to - at) < 12, `${key} ${y}: ${at} → ${to}`);
        }
      }
    }
  },
  async '켜지는 사이에 연 문서를 처음 화면으로 덮지 않는다'(t) {
    let go;
    await t.ctx.route('**/api/win', async r => { if (r.request().postData().includes('hello')) await new Promise(ok => { go = ok; }); await r.continue(); });
    const p = await t.open();
    await p.evaluate(f => bms.drop([f]), t.file('a.txt', 'a'));
    await p.waitForSelector('.txt');
    go();
    await p.waitForTimeout(150);
    t.deepEqual([await name(p), await p.locator('#start').isVisible()], ['a.txt', false]);
  },
  async '오래 안 본 탭은 내려놓았다가 보던 자리로 다시 읽는다'(t) {
    const p = await t.open(t.sample('보고서.docx'), ...[1, 2, 3].map(i => t.file(i + '.txt', '글' + i)));
    await p.evaluate(() => { document.querySelector('.view.cur .scroll').scrollTop = 700; });
    await p.waitForTimeout(100);
    for (let i = 0; i < 3; i++) { await p.keyboard.press('Control+Tab'); await p.waitForSelector('.view.cur .txt'); await p.waitForTimeout(400); }
    const states = () => p.evaluate(async () => (await import('/app.js')).docs.map(d => d.status));
    // 3분이 지나지 않았으면 그대로다.
    await p.waitForTimeout(1700);
    t.deepEqual(await states(), ['ready', 'ready', 'ready', 'ready']);
    await p.evaluate(async () => (await import('/app.js')).docs.forEach(d => { d.left = 0; }));
    await t.until(p, () => !document.querySelector('.view').childElementCount);
    // 최근에 본 셋은 남는다.
    t.deepEqual(await states(), ['idle', 'ready', 'ready', 'ready']);
    await p.keyboard.press('Control+1');
    await p.waitForSelector('.view.cur .pg');
    await p.waitForTimeout(500);
    const y = await p.evaluate(() => document.querySelector('.view.cur .scroll').scrollTop);
    t.ok(Math.abs(y - 700) < 3, String(y));
  },
};
