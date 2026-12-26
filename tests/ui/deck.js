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
/** 실제 창인 것처럼 답하고, 받은 명령을 적어 둔다. more: 명령 이름 → 답 */
const shell = async (t, more = {}) => {
  const ops = [];
  let full = false;
  await t.ctx.route('**/api/win', r => {
    const m = r.request().postDataJSON(), was = full;
    if (!['hello', 'screens', 'scale'].includes(m.op)) ops.push(m.op + ('on' in m ? ':' + m.on : ''));
    if (m.op === 'full') full = m.on;
    r.fulfill({ json: { ok: true, files: m.op === 'hello' ? [t.sample(DECK)] : undefined, was, n: 1, ...more[m.op] } });
  });
  return ops;
};
/** 지금 슬라이드에서 보이는 글 */
const seen = p => p.evaluate(() => {
  const s = [...document.querySelectorAll('#show .screen > .slide:not(.near)')].at(-1);
  return [...s.querySelectorAll('[data-s], [data-p]')].filter(e => !e.querySelector('[data-p]') && !e.closest('.off')).map(e => e.textContent.replace(/^•/, '').trim());
});

module.exports = {
  async '창을 줄였다 키우고 나란히 보기를 켰다 꺼도 보던 슬라이드가 그대로다'(t) {
    const p = await t.open(t.sample(DECK));
    await p.emulateMedia({ reducedMotion: 'reduce' });
    // 배율이 바뀌면 새 크기에 맞춘 것이다
    const z = await p.locator('.dock .z').innerText(), other = () => t.until(p, z => document.querySelector('.view.cur .dock .z').textContent !== z, z);
    for (const n of ['3', '6']) {
      await press(p, 'Control+g', n, 'Enter');
      await t.until(p, n => document.querySelector('.dock .n').textContent.startsWith(n), n);
      const y = await p.evaluate(() => document.querySelector('.view.cur .scroll').scrollTop);
      const same = () => t.until(p, ([z, y, n]) => { const v = document.querySelector('.view.cur'); return v.querySelector('.dock .z').textContent === z && v.querySelector('.dock .n').textContent.startsWith(n) && Math.abs(v.querySelector('.scroll').scrollTop - y) < 2; }, [z, y, n]);
      for (const [width, height] of [[1000, 640], [1900, 1000]]) {
        await p.setViewportSize({ width, height });
        await other();
        await p.setViewportSize({ width: 1280, height: 820 });
        await same();
      }
      await press(p, 'Control+\\');
      await other();
      await press(p, 'Control+\\');
      await same();
    }
  },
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
    // 아직 옮겨 가는 중이어도 가려던 슬라이드부터다. Shift를 먼저 누르는 것은 다른 곳으로 가는 일이 아니다.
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
    // 누른 링크가 다음 스페이스를 가로채지 않는다. 오른쪽 단추로 눌렀어도 같다.
    await press(p, 'Space'); t.equal(await at(p), '2 / 6');
    await press(p, 'Home');
    await p.click('#show .slide:not(.near) a[href^="https://example.com"]', { button: 'right' });
    await press(p, 'Escape', 'Space'); t.equal(await at(p), '2 / 6');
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
    t.equal(await p.locator('.view.cur .nomedia button').textContent(), '다른 앱으로 열기');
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
    // 가린 화면에서는 보이지 않는 선이 그어지지 않는다.
    await press(p, 'p', 'b'); await line(500); t.equal(await n(), 1);
    // 긋는 도중에 가려도 거기서 멎는다.
    const last = () => p.evaluate(() => document.querySelector('#show .ink path:last-of-type').getAttribute('d'));
    await press(p, 'b'); await p.mouse.move(300, 500); await p.mouse.down(); await press(p, 'b');
    const was = await last();
    await p.mouse.move(600, 500, { steps: 4 }); await p.mouse.up(); t.equal(await last(), was);
    await press(p, 'b', 'e'); t.equal(await n(), 0);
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
    t.match(await p.locator('.speak .says').getAttribute('aria-label'), /^메모 \d+개$/);
    await press(p, 'PageDown');
    t.equal(await text(), '이 슬라이드에는 노트가 없습니다');
    const size = () => p.evaluate(() => parseFloat(getComputedStyle(document.querySelector('.speak .text > *')).fontSize));
    await press(p, 'Home'); await p.waitForTimeout(700); const s0 = await size();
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
  async '발표자 창: 마우스로 누른 단추가 다음 스페이스를 가로채지 않는다'(t) {
    const p = await t.open(t.sample(DECK));
    const [q] = await Promise.all([p.waitForEvent('popup'), press(p, 'Alt+F5')]);
    await t.until(q, () => document.querySelector('#no').textContent === '슬라이드 1 / 6');
    await q.click('#hold');
    await press(q, 'Space');
    await t.until(q, () => document.querySelector('#no').textContent === '슬라이드 2 / 6');
    t.equal(await q.locator('#hold').innerText(), '계속');
  },
  async '발표를 시작하면 보던 화면의 소리가 멈춘다'(t) {
    const p = await t.open(t.sample(DECK));
    await press(p, 'End', 'PageUp');
    await p.evaluate(() => { window.media = document.querySelector('.view.cur audio'); media.loop = true; media.play().catch(() => {}); });
    await t.until(p, () => media.src.startsWith('blob:') && !media.paused);
    await start(t, p);
    t.equal(await p.evaluate(() => media.paused), true);
  },
  async '발표하는 동안 다른 문서가 열리면, 끝낸 뒤 그 문서가 글쇠를 듣는다'(t) {
    const p = await t.open(t.sample(DECK));
    for (const [f, seen, to] of [['보고서.docx', '.view.cur .pages', '.view.cur .scroll'], ['잠금2010.xlsx', '.view.cur .fail input', '.view.cur .fail input']]) {
      await press(p, 'Control+1');
      await t.until(p, () => document.activeElement.matches('.view.cur .scroll') && document.querySelector('.view.cur .deck'));
      await start(t, p);
      await p.evaluate(f => bms.drop([f]), t.sample(f));
      await t.until(p, s => document.querySelector(s), seen);
      await press(p, 'Escape');
      await t.until(p, s => document.querySelector('#show').hidden && document.activeElement.matches(s), to);
    }
  },
  async '슬라이드의 글은 속성처럼 생겨도 그대로 보인다'(t) {
    await t.ctx.route('**/api/open', async r => {
      const a = await r.fetch(), v = await a.json();
      v.slides[0].html += '<p id="x">url(#abc)</p><svg fill="url(#x)"></svg>';
      await r.fulfill({ response: a, json: v });
    });
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    const all = await p.evaluate(() => [...document.querySelectorAll('.deck > .slide:first-child, #show .slide:not(.near)')].map(s => [s.querySelector('p[id$=x]').textContent, s.querySelector('svg[fill]:last-child').getAttribute('fill') === `url(#${s.querySelector('p[id$=x]').id})`]));
    t.deepEqual(all, [['url(#abc)', true], ['url(#abc)', true]]);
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
  async '찾는 동안 파일이 바뀌어도 보던 자리가 그대로다'(t) {
    const fs = require('fs'), f = t.dir + '/a.pptx';
    fs.copyFileSync(t.sample(DECK), f);
    const p = await t.open(f), top = () => p.evaluate(() => document.querySelector('.view.cur .scroll').scrollTop);
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await press(p, 'Control+f');
    await p.keyboard.type('첫째');
    await t.until(p, () => [...CSS.highlights.get('find-at') ?? []].length);
    // 결과가 화면 가운데에서 조금 벗어난 자리
    await p.evaluate(() => { const s = document.querySelector('.view.cur .scroll'); s.scrollTop += 80; s.dataset.old = 1; });
    const y = await top();
    fs.copyFileSync(t.sample(DECK), f); fs.utimesSync(f, new Date(), new Date(Date.now() + 5000));
    await t.until(p, () => { const r = [...CSS.highlights.get('find-at') ?? []][0]; return !document.querySelector('.scroll[data-old]') && r?.startContainer.isConnected && r.toString() === '첫째'; });
    t.ok(Math.abs(await top() - y) < 5, `${y} → ${await top()}`);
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
      // 슬라이드가 저마다 제 쪽 안에 온전히 놓이고, 유인물의 줄이나 노트와 겹치지 않는다.
      await p.emulateMedia({ media: 'print' });
      t.deepEqual(await p.evaluate(() => {
        const r = e => e.getBoundingClientRect(), all = [...document.querySelectorAll('#print section .slide')].map(e => e.parentNode);
        const inside = (a, b) => a.left >= b.left - 1 && a.top >= b.top - 1 && a.right <= b.right + 1 && a.bottom <= b.bottom + 1;
        const meet = (a, b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1;
        return [all.length, all.filter(e => !inside(r(e), r(e.closest('section'))) || [...e.closest('section').querySelectorAll('figcaption, figure > i, p')].some(x => !e.contains(x) && meet(r(e), r(x)))).length];
      }), [6, 0]);
      await p.emulateMedia({ media: null });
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
  async '찾기로 옮겨 가면 쪽 번호와 발표할 슬라이드도 따라간다'(t) {
    const p = await t.open(t.sample(DECK));
    await p.click('.side .t:nth-of-type(2)');
    await t.until(p, () => document.querySelector('.view.cur .dock .n').textContent === '2 / 6');
    await press(p, 'Control+f');
    await p.keyboard.type('끝');
    await t.until(p, () => document.querySelector('.view.cur .dock .n').textContent === '6 / 6');
    await press(p, 'Escape');
    await start(t, p, 'Shift+F5');
    t.equal(await at(p), '6 / 6');
  },
  async '문서 자리의 이름은 파일 이름이다'(t) {
    const p = await t.open(t.sample(DECK));
    t.equal(await p.getByRole('region', { name: DECK, exact: true }).count(), 1);
  },
  async 'Home과 End, 처음과 마지막 단추는 숨긴 슬라이드를 건너뛴다'(t) {
    await t.ctx.route('**/api/open', async r => {
      const a = await r.fetch(), v = await a.json();
      v.slides[0].hidden = v.slides[5].hidden = true;
      v.slides[1].html += '<a class="hot" data-go="last" href="#">마지막</a>';
      await r.fulfill({ response: a, json: v });
    });
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    t.equal(await at(p), '2 / 6');
    await press(p, 'End'); t.equal(await at(p), '5 / 6');
    await press(p, 'Home'); t.equal(await at(p), '2 / 6');
    await p.locator('#show .slide:not(.near) .hot[data-go=last]').dispatchEvent('click');
    t.equal(await at(p), '5 / 6');
  },
  async '영상을 다 받기 전에 넘기면 재생하지 않는다'(t) {
    let free;
    const wait = new Promise(r => { free = r; });
    const p = await t.open(t.sample(DECK));
    await p.route('**/m/**', async r => { if (r.request().resourceType() === 'fetch') await wait; await r.continue(); });
    await p.evaluate(() => { const { play } = HTMLMediaElement.prototype; HTMLMediaElement.prototype.play = function () { window.media = this; return play.call(this); }; });
    await start(t, p);
    await press(p, '5', 'Enter');
    await Promise.all([p.waitForRequest(r => r.url().includes('/m/') && r.resourceType() === 'fetch'), p.click('#show .slide:not(.near) .run')]);
    await press(p, 'PageDown');
    await t.until(p, () => !window.media.isConnected);
    free();
    await t.until(p, () => window.media.src.startsWith('blob:'));
    t.equal(await p.evaluate(() => window.media.paused), true);
  },
  async '영상만 따로 전체 화면이 되지 않는다'(t) {
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    await press(p, '5', 'Enter');
    await p.click('#show .slide:not(.near) .run');
    await t.until(p, () => document.querySelector('#show .slide:not(.near) video').currentTime > .1);
    await p.evaluate(() => document.addEventListener('fullscreenchange', () => { window.whole = document.fullscreenElement?.localName; }));
    await p.dblclick('#show .slide:not(.near) video');
    await p.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
    t.notEqual(await p.evaluate(() => window.whole ?? document.fullscreenElement?.localName), 'video');
  },
  async '확대한 채로 창 크기가 바뀌어도 눌러서 넘어간다'(t) {
    const p = await t.open(t.sample(DECK));
    await start(t, p);
    await press(p, '=', '=');
    t.equal(await p.evaluate(() => document.querySelector('#show').dataset.tool), 'pan');
    await p.setViewportSize({ width: 1100, height: 700 });
    await t.until(p, () => document.querySelector('#show').dataset.tool === '');
    await p.mouse.click(1000, 600);
    t.equal(await at(p), '2 / 6');
  },
  async '슬라이드 고르기가 떠 있으면 뒤의 슬라이드는 가만히 있다'(t) {
    const p = await t.open(t.sample(DECK)), tiles = () => p.locator('#show .tiles').count();
    await start(t, p);
    await press(p, 'p', 'g');
    await p.click('#show .tiles', { button: 'right', position: { x: 10, y: 600 } });
    t.equal(await p.evaluate(() => document.querySelector('#menu').matches(':popover-open')), false);
    // Tab은 고르는 화면 안에서 돈다.
    const on = () => p.evaluate(() => document.activeElement.ariaLabel?.slice(0, 6));
    await press(p, 'End', 'Tab'); t.equal(await on(), '슬라이드 1');
    await press(p, 'Shift+Tab'); t.equal(await on(), '슬라이드 6');
    t.equal(await tiles(), 1);
    await p.mouse.move(100, 600); await p.mouse.down(); await p.mouse.move(400, 650, { steps: 3 }); await p.mouse.up();
    t.equal(await tiles(), 0);
    t.equal(await p.locator('#show .ink path').count(), 0);
    t.equal(await at(p), '1 / 6');
  },
  async '발표가 끝나면 창은 발표하기 전의 전체 화면 상태로 돌아간다'(t) {
    const ops = await shell(t), p = await t.open(), end = async () => { await press(p, 'Escape'); await t.until(p, () => document.querySelector('#show').hidden); };
    await t.until(p, () => document.querySelector('.view.cur .slide'));
    await press(p, 'F11');
    await start(t, p); await end();
    t.deepEqual(ops.splice(0), ['full:true', 'full:true']);
    // 발표 중에 풀었으면 다시 켠다. 바깥의 F11도 한 번에 듣는다.
    await start(t, p); await press(p, 'F11'); await end();
    await Promise.all([p.waitForResponse('**/api/win'), press(p, 'F11')]);
    t.deepEqual(ops.splice(0), ['full:true', 'full:false', 'full:true', 'full:false']);
    await start(t, p);
    // 숨은 제목 표시줄이 슬라이드 위쪽을 창 끄는 자리로 만들지 않는다.
    t.equal(await p.evaluate(() => getComputedStyle(document.querySelector('#show')).getPropertyValue('app-region')), 'no-drag');
    await end();
    t.deepEqual(ops, ['full:true', 'full:false']);
  },
  async '모니터가 둘이면 발표 중의 F11이 슬라이드를 청중 화면에서 내리지 않는다'(t) {
    const ops = await shell(t, { screens: { n: 2 } }), p = await t.open();
    await t.until(p, () => document.querySelector('.view.cur .slide'));
    await start(t, p);
    await press(p, 'F11', 'F11', 'Escape');
    await t.until(p, () => document.querySelector('#show').hidden);
    t.deepEqual(ops, ['present:true', 'present:false']);
  },
  async '발표자 창: 좁아도 슬라이드와 단추가 창 안에 있다'(t) {
    const p = await t.open(t.sample(DECK));
    const [q] = await Promise.all([p.waitForEvent('popup'), press(p, 'Alt+F5')]);
    await t.until(q, () => document.querySelector('#no').textContent);
    await q.evaluate(async () => { await document.fonts.ready; });
    for (const [width, height] of [[1180, 720], [960, 600], [800, 600], [480, 320]]) {
      await q.setViewportSize({ width, height });
      t.deepEqual(await q.evaluate(() => {
        const r = e => e.getBoundingClientRect(), out = [...document.querySelectorAll('header, main, footer, button, output, time, #here .slide, #next .slide, .text')].filter(e => { const b = r(e); return b.left < -1 || b.top < -1 || b.right > innerWidth + 1 || b.bottom > innerHeight + 1 || !b.width || !b.height; });
        // 단추 글이 한 줄이다.
        const tall = [...document.querySelectorAll('.watch .btn')].filter(b => { const t = document.createRange(); t.selectNodeContents(b); return t.getClientRects().length > 1; });
        return { out: out.map(e => e.outerHTML.slice(0, 60)), tall: tall.length, wide: r(document.querySelector('body > header')).width === innerWidth, big: r(document.querySelector('#here .slide')).width > innerWidth * .2 };
      }), { out: [], tall: 0, wide: true, big: true }, `${width}x${height}`);
    }
  },
};
