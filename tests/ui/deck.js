const DECK = '발표연습.pptx';
const at = p => p.evaluate(() => document.querySelector('#show output')?.textContent);
const showing = p => p.evaluate(() => !document.querySelector('#show').hidden);
const press = async (p, ...keys) => { for (const k of keys) await p.keyboard.press(k); };
const page = p => p.evaluate(() => document.querySelector('.view.cur .dock .n').textContent);
/** 발표를 시작하고 첫 슬라이드가 자리잡을 때까지 기다린다. */
const start = async (t, p, key = 'F5') => {
  await p.keyboard.press(key);
  await t.until(p, () => document.querySelector('#show .slide:not(.near)') && !document.querySelector('#show').hidden && !document.documentElement.matches(':active-view-transition'));
};
/** 지금 슬라이드에서 보이는 글 */
const seen = p => p.evaluate(() => {
  const s = [...document.querySelectorAll('#show .screen > .slide:not(.near)')].at(-1);
  return [...s.querySelectorAll('[data-s], [data-p]')].filter(e => !e.querySelector('[data-p]') && !e.closest('.off')).map(e => e.textContent.replace(/^•/, '').trim());
});

module.exports = {
  async '마지막에서 눌러도 발표가 드러나지 않고, 한 번 더 눌러야 끝난다'(t) {
    const p = await t.open(t.sample(DECK));
    await p.evaluate(() => { navigator.wakeLock.request = async () => { window.awake = true; return { release() { window.awake = false; } }; }; });
    await start(t, p);
    await press(p, 'End', 'PageDown');
    t.ok(await showing(p));
    t.equal(await p.evaluate(() => window.awake), true);
    t.equal(await p.locator('#show .veil').innerText(), '발표가 끝났습니다. Esc를 누르면 돌아갑니다');
    await press(p, 'PageUp');
    t.ok(await p.locator('#show .veil').isHidden());
    await press(p, 'PageDown', 'PageDown');
    await t.until(p, () => document.querySelector('#show').hidden);
    t.equal(await page(p), '6 / 6');
    t.equal(await p.evaluate(() => window.awake), false);
    t.ok(await p.evaluate(() => document.activeElement.matches('.view.cur .scroll')));
  },
  async 'F5는 처음부터, Shift+F5는 보던 슬라이드부터, 끝내면 보여 주던 슬라이드로'(t) {
    const p = await t.open(t.sample(DECK));
    await press(p, 'PageDown', 'PageDown');
    t.equal(await page(p), '3 / 6');
    await start(t, p, 'Shift+F5');
    t.equal(await at(p), '3 / 6');
    // 숨긴 4번은 건너뛰고, 번호로는 갈 수 있다.
    await press(p, '4', 'Enter');
    t.equal(await at(p), '4 / 6');
    await press(p, '9', '9', 'Enter');
    t.equal(await at(p), '4 / 6');
    t.match(await p.locator('#show .tell').innerText(), /6번까지/);
    await press(p, '6', 'Enter', 'Escape');
    await t.until(p, () => document.querySelector('#show').hidden);
    t.equal(await page(p), '6 / 6');
    await start(t, p);
    t.equal(await at(p), '1 / 6');
  },
  async '검은 화면과 흰 화면: 다음을 누르면 가리개만 걷힌다'(t) {
    const p = await t.open(t.sample(DECK)), veil = () => p.evaluate(() => document.querySelector('#show .veil').dataset.v);
    await start(t, p);
    await press(p, 'b'); t.equal(await veil(), 'black');
    await press(p, 'w'); t.equal(await veil(), 'white');
    await press(p, ','); t.equal(await veil(), '');
    await press(p, '.', 'PageDown'); t.equal(await veil(), '');
    t.equal(await at(p), '1 / 6');
    await press(p, 'b', 'Escape'); t.equal(await veil(), '');
    t.ok(await showing(p));
  },
  async '누를 때마다 한 단계씩 보이고, 뒤로도 한 단계씩 간다'(t) {
    const p = await t.open(t.sample(DECK));
    t.equal(await p.evaluate(() => document.querySelectorAll('.view.cur .off').length), 0);
    await start(t, p);
    await press(p, 'PageDown'); t.deepEqual(await seen(p), []);
    await press(p, 'PageDown'); t.deepEqual(await seen(p), ['첫째 항목']);
    await press(p, 'PageDown', 'PageDown'); t.deepEqual(await seen(p), ['첫째 항목', '둘째 항목', '셋째 항목']);
    await press(p, 'Backspace'); t.deepEqual(await seen(p), ['첫째 항목', '둘째 항목']);
    await press(p, 'PageDown', 'PageDown'); t.equal(await at(p), '3 / 6');
    // 사라지는 도형은 그 단계 뒤에 없다. 뒤로 돌아가면 다 지난 모습이다.
    t.ok((await seen(p)).includes('사라짐'));
    await press(p, 'PageDown'); t.ok(!(await seen(p)).includes('사라짐'));
    await press(p, 'PageUp', 'PageUp'); t.equal(await at(p), '2 / 6');
    t.equal((await seen(p)).length, 3);
    // 단계 없이 보기는 기억한다.
    await p.mouse.move(300, 300); await p.mouse.move(320, 320);
    await p.click('#show [data-k=steps]');
    await press(p, '2', 'Enter'); t.equal((await seen(p)).length, 3);
    await press(p, 'PageDown'); t.equal(await at(p), '3 / 6');
  },
  async '빠르게 눌러도 빠뜨리지 않고 화면이 쌓이지 않는다'(t) {
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    await p.evaluate(() => { for (let i = 0; i < 5; i++) dispatchEvent(new KeyboardEvent('keydown', { key: 'PageDown', code: 'PageDown' })); });
    t.equal(await at(p), '3 / 6');
    t.ok(await p.evaluate(() => document.querySelectorAll('#show .screen > .slide:not(.near)').length) <= 2);
    await t.until(p, () => document.querySelectorAll('#show .screen > .slide:not(.near)').length === 1);
  },
  async '확대하고 끌어 옮긴다. Esc는 확대부터 푼다'(t) {
    const p = await t.open(t.sample(DECK)), box = () => p.evaluate(() => { const r = document.querySelector('#show .screen').getBoundingClientRect(); return [r.x, r.width].map(Math.round); });
    await start(t, p);
    const [x0, w0] = await box();
    await p.mouse.move(640, 400);
    await p.keyboard.down('Control'); await p.mouse.wheel(0, -100); await p.mouse.wheel(0, -100); await p.keyboard.up('Control');
    await p.waitForFunction(w => document.querySelector('#show .screen').getBoundingClientRect().width > w * 1.4, w0);
    const [x1] = await box();
    t.ok(x1 < x0);
    await p.mouse.down(); await p.mouse.move(700, 400, { steps: 3 }); await p.mouse.up();
    t.equal((await box())[0], Math.min(0, x1 + 60));
    t.equal(await at(p), '1 / 6');
    await press(p, 'Escape');
    t.deepEqual(await box(), [x0, w0]);
    t.ok(await showing(p));
  },
  async '링크는 가리키는 곳으로만 가고 슬라이드를 넘기지 않는다'(t) {
    const p = await t.open(t.sample(DECK));
    await p.click('.view.cur .scaled > :first-child .hot[data-go="slide4.xml"]');
    await t.until(p, () => document.querySelector('.view.cur .dock .n').textContent === '4 / 6');
    await start(t, p);
    await p.click('#show .slide:not(.near) .hot[data-go="slide4.xml"]');
    t.equal(await at(p), '4 / 6');
    await press(p, 'Home');
    await Promise.all([p.waitForRequest(r => /"url":"https:\/\/example.com\/"/.test(r.postData() ?? '')), p.click('#show .slide:not(.near) a[href^="https://example.com"]')]);
    t.equal(await at(p), '1 / 6');
    await press(p, 'End');
    await p.click('#show .slide:not(.near) .hot[data-go=end]');
    await t.until(p, () => document.querySelector('#show').hidden);
  },
  async '영상은 누르면 재생되고 앞뒤로 옮길 수 있다'(t) {
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    await press(p, '5', 'Enter');
    await p.click('#show .slide:not(.near) .run');
    await t.until(p, () => document.querySelector('#show .slide:not(.near) video').currentTime > .1);
    t.equal(await p.evaluate(async () => { const v = document.querySelector('#show .slide:not(.near) video'); v.pause(); v.currentTime = 1.5; await new Promise(r => { v.onseeked = r; }); return v.currentTime; }), 1.5);
    t.equal(await at(p), '5 / 6');
    t.match(await p.locator('#show .slide:not(.near) .nomedia').innerText(), /WMV 영상은/);
    await press(p, 'Escape');
    await t.until(p, () => document.querySelector('#show').hidden);
    t.equal(await p.locator('.view.cur .nomedia button').innerText(), '다른 앱으로 열기');
  },
  async '펜: 긋고, 되돌리고, 지우고, 슬라이드를 오가도 남는다'(t) {
    const p = await t.open(t.sample(DECK)), n = () => p.locator('#show .ink path').count();
    const line = async y => { await p.mouse.move(300, y); await p.mouse.down(); await p.mouse.move(600, y, { steps: 4 }); await p.mouse.up(); };
    await start(t, p);
    await press(p, 'p');
    await line(600); await line(650); await line(700);
    t.equal(await n(), 3);
    t.equal(await at(p), '1 / 6');
    await press(p, 'Control+z'); t.equal(await n(), 2);
    await press(p, 'Control+e');
    await p.mouse.move(450, 580); await p.mouse.down(); await p.mouse.move(450, 620, { steps: 6 }); await p.mouse.up();
    t.equal(await n(), 1);
    await press(p, 'PageDown'); t.equal(await n(), 0);
    await press(p, 'PageUp'); t.equal(await n(), 1);
    await press(p, 'e'); t.equal(await n(), 0);
    await press(p, 'Escape'); t.ok(await showing(p));
  },
  async '슬라이드 고르기는 글쇠로도 되고 막대는 잠시 뒤 숨는다'(t) {
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    await press(p, 'g', 'ArrowRight', 'ArrowRight', 'ArrowRight');
    t.match(await p.evaluate(() => document.activeElement.ariaLabel), /^슬라이드 4 예비 자료 \(숨김\)/);
    await press(p, 'Enter');
    t.equal(await at(p), '4 / 6');
    t.equal(await p.locator('#show .tiles').count(), 0);
    await p.mouse.move(500, 500); await p.mouse.move(520, 520);
    t.ok(await p.evaluate(() => document.querySelector('#show').classList.contains('move')));
    await t.until(p, () => !document.querySelector('#show').classList.contains('move'));
  },
  async '노트 창: 슬라이드를 따라가고 열림과 크기를 기억한다'(t) {
    const p = await t.open(t.sample(DECK)), text = () => p.locator('.speak .text').innerText();
    await press(p, 'Control+Shift+n');
    t.match(await text(), /^첫인사를 하고/);
    await press(p, 'PageDown');
    t.match(await text(), /하나씩 눌러 보인다[^]*박서준/);
    await press(p, 'PageDown');
    t.equal(await text(), '이 슬라이드에는 노트가 없습니다');
    const size = () => p.evaluate(() => parseFloat(getComputedStyle(document.querySelector('.speak .text > *')).fontSize));
    await press(p, 'Home'); const s0 = await size();
    await p.click('.speak .more'); t.ok(await size() > s0);
    const tall = () => p.evaluate(() => document.querySelector('.speak').offsetHeight), h0 = await tall();
    await p.focus('.speak .rz'); await press(p, 'ArrowUp'); t.equal(await tall(), h0 + 20);
    await press(p, 'Control+w', 'Control+Shift+t');
    await t.until(p, () => document.querySelector('.view.cur .speak'));
    t.equal(await tall(), h0 + 20);
    await p.click('.speak .end'); t.equal(await p.locator('.speak').count(), 0);
  },
  async '발표자 창: 다음 단계와 노트를 보이고 서로를 움직인다'(t) {
    const p = await t.open(t.sample(DECK));
    const [q] = await Promise.all([p.waitForEvent('popup'), press(p, 'Alt+F5')]);
    await t.until(q, () => document.querySelector('#no').textContent === '슬라이드 1 / 6');
    t.match(await q.locator('#notes .text').innerText(), /^첫인사를 하고/);
    t.equal(await q.locator('#next h2').innerText(), '다음 슬라이드 (2)');
    await press(q, 'PageDown', 'PageDown');
    await t.until(q, () => document.querySelector('#next h2').textContent === '다음 단계 (2/3)');
    t.equal(await at(p), '2 / 6');
    t.deepEqual(await seen(p), ['첫째 항목']);
    await press(q, 'b');
    await t.until(p, () => document.querySelector('#show .veil').dataset.v === 'black');
    await press(q, 'b', 'g');
    await q.click('.tiles button:nth-child(5)');
    await t.until(p, () => document.querySelector('#show output').textContent === '5 / 6');
    // 발표자 창만 닫아도 발표는 이어지고, 다시 열면 이어받는다.
    const url = q.url();
    await q.close();
    await press(p, 'PageDown'); t.equal(await at(p), '6 / 6');
    const r = await t.ctx.newPage();
    await r.goto(url);
    await t.until(r, () => document.querySelector('#no').textContent === '슬라이드 6 / 6');
    await press(p, 'Escape');
    await t.until(r, () => !document.querySelector('#wait').hidden);
    t.match(await r.locator('#wait').innerText(), /발표가 끝났습니다/);
  },
  async '발표하는 동안 파일이 바뀌면 보던 자리에서 이어진다'(t) {
    const fs = require('fs'), f = t.dir + '/a.pptx';
    fs.copyFileSync(t.sample(DECK), f);
    const p = await t.open(f);
    await start(t, p);
    await press(p, 'PageDown', 'PageDown');
    await p.evaluate(() => { document.querySelector('#show .slide:not(.near)').dataset.old = 1; });
    fs.copyFileSync(t.sample(DECK), f); fs.utimesSync(f, new Date(), new Date(Date.now() + 5000));
    await t.until(p, () => !document.querySelector('#show .slide[data-old]'));
    t.equal(await at(p), '2 / 6');
    t.deepEqual(await seen(p), ['첫째 항목']);
    await press(p, 'Escape');
    await t.until(p, () => document.querySelector('#show').hidden);
    t.equal(await page(p), '2 / 6');
  },
  async '목록: 구역과 숨김을 글로 알리고, 글쇠와 오른쪽 클릭이 된다'(t) {
    const p = await t.open(t.sample(DECK));
    t.deepEqual(await p.locator('.side .sec').allInnerTexts(), ['도입', '본론']);
    t.equal(await p.locator('.side .t.hid small').innerText(), '숨김');
    await p.focus('.side .t');
    await press(p, 'ArrowDown', 'ArrowDown', 'ArrowDown');
    await t.until(p, () => document.querySelector('.view.cur .dock .n').textContent === '4 / 6');
    t.match(await p.evaluate(() => document.activeElement.ariaLabel), /^슬라이드 4 .*\(숨김\)/);
    await p.click('.side .t:nth-of-type(3)', { button: 'right' });
    await p.locator('#menu').getByText('이 슬라이드부터 발표').click();
    await t.until(p, () => document.querySelector('#show output')?.textContent === '3 / 6');
  },
  async '인쇄: 한 쪽에 한 장, 유인물, 노트'(t) {
    const p = await t.open(t.sample(DECK));
    await p.evaluate(() => { window.print = () => { window.asked = (window.asked ?? 0) + 1; }; });
    const run = async (n, go) => {
      await go();
      await p.waitForFunction(n => window.asked === n, n);
      const pdf = (await p.pdf({ preferCSSPageSize: true })).toString('latin1');
      await p.evaluate(() => dispatchEvent(new Event('afterprint')));
      return [pdf.match(/\/Type\s*\/Page\b/g).length, pdf.match(/\/MediaBox\s*\[0 0 (\d+)/)[1] > 800 ? '가로' : '세로'];
    };
    const command = name => async () => { await press(p, 'Control+k'); await p.keyboard.type(name); await p.waitForTimeout(80); await press(p, 'Enter'); };
    t.deepEqual(await run(1, () => press(p, 'Control+p')), [6, '가로']);
    t.deepEqual(await run(2, command('유인물로 인쇄 (한 쪽에 3장)')), [2, '세로']);
    t.deepEqual(await run(3, command('유인물로 인쇄 (한 쪽에 6장)')), [1, '세로']);
    t.deepEqual(await run(4, command('노트와 함께 인쇄')), [6, '세로']);
  },
};
