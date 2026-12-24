const fs = require('fs');
const name = p => p.evaluate(() => document.title.replace(' - BetterMS', ''));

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
};
