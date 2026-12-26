// 한글 문서: 쪽 나눔, 표, 떠 있는 글상자, 찾기
module.exports = {
  async '쪽을 나누고 머리말과 쪽 번호를 싣는다'(t) {
    const p = await t.open(t.sample('공문.hwpx'));
    t.equal(await p.locator('.view.cur .pg:not(.front)').count(), 4);
    t.deepEqual(await p.$$eval('.view.cur .pg .ft', l => l.map(e => e.textContent.trim())), ['- 1 -', '- 2 -', '- 3 -', '- 4 -']);
    // 첫 쪽에서는 머리말을 감춘 문서다.
    const head = await p.$$eval('.view.cur .pg:not(.front)', l => l.map(e => e.querySelector('.hd')?.textContent.trim() ?? ''));
    t.deepEqual(head, ['', '가람시 도서관 운영 안내', '가람시 도서관 운영 안내', '가람시 도서관 운영 안내']);
    const [tall, wide] = await p.$$eval('.view.cur .pages', l => l.map(e => e.offsetWidth));
    t.ok(wide > tall, '눕힌 구역');
  },

  async '표가 병합과 테두리를 지키고 쪽을 넘어 이어진다'(t) {
    const p = await t.open(t.sample('공문.hwpx'));
    const r = await p.evaluate(() => {
      const list = [...document.querySelectorAll('.view.cur .wt')], long = list.find(e => e.textContent.includes('45호점')), of = s => [...long.rows].find(r => r.textContent.includes(s)).getBoundingClientRect().top;
      const pages = [...document.querySelectorAll('.view.cur .pg:not(.front)')].map(e => e.getBoundingClientRect()), on = y => pages.findIndex(b => y >= b.top && y < b.bottom) + 1;
      return { rows: long.rows.length, from: on(of(' 1호점')), to: on(of('45호점')), merged: list.flatMap(e => [...e.querySelectorAll('td')]).filter(c => c.rowSpan > 1 || c.colSpan > 1).map(c => c.textContent),
        line: getComputedStyle(long.rows[3].cells[1]).borderTopStyle, cut: [...long.rows].filter(r => on(r.getBoundingClientRect().top + 2) !== on(r.getBoundingClientRect().bottom - 2)).length };
    });
    t.deepEqual(r, { rows: 46, from: 2, to: 3, merged: ['2027년 이용 시간 변경과 좌석 예약 시작', '시범 운영'], line: 'solid', cut: 0 });
  },

  async '본문과 떠 있는 글상자의 글을 모두 찾는다'(t) {
    const p = await t.open(t.sample('공문.hwpx'));
    await p.keyboard.press('Control+f');
    const count = async (q, want) => { await p.fill('#find input', q); await t.until(p, w => document.querySelector('#find output').textContent === w, want); };
    await count('글상자 속의 글', '1 / 1');
    await count('자료운영팀', '1 / 1');
    await count('39호점', '1 / 1');
    await t.until(p, () => { const v = document.querySelector('.view.cur .scroll').getBoundingClientRect(), r = [...document.querySelectorAll('.view.cur .wt tr')].find(r => r.textContent.includes('39호점')).getBoundingClientRect(); return r.top > v.top && r.bottom < v.bottom; });
  },

  async '모두 골라 복사하면 떠 있는 글상자의 글도 담긴다'(t) {
    const p = await t.open(t.sample('공문.hwpx'));
    await p.locator('.scroll').focus();
    await p.keyboard.press('Control+a');
    const s = await p.evaluate(() => { const d = new DataTransfer(); document.activeElement.dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true })); return d.getData('text/plain'); });
    t.match(s, /담당: 자료운영팀/);
    t.doesNotMatch(s, /- \d -/, '쪽 번호는 빼고 담는다');
  },

  async '어두운 종이에서 밑줄과 취소선도 글자만큼 밝아진다'(t) {
    const p = await t.open(t.sample('공문.hwpx'));
    const lines = () => p.$$eval('.flow [style*="text-decoration"]', l => l.map(e => { const c = getComputedStyle(e); return [c.textDecorationColor, c.color, e.getAttribute('style')]; })), was = await lines();
    t.ok(was.length > 1);
    await p.evaluate(() => { document.documentElement.dataset.tone = 'dark'; });
    // 이 문서의 줄은 글자와 색이 같다. 어두운 종이에서도 같아야 한다.
    for (const [line, text] of await lines()) t.equal(line, text);
    await p.evaluate(() => { document.documentElement.dataset.tone = 'white'; });
    t.deepEqual(await lines(), was);
  },

  async '한글이 나눈 쪽보다 조금 넘치면 줄여 넣고 많이 넘치면 그대로 둔다'(t) {
    const text = n => '<div class="p" style="line-height:20px;font-size:14px">글</div>'.repeat(n);
    let html, pages;
    await t.ctx.route('**/api/open', async r => {
      const a = await r.fetch(), v = await a.json();
      Object.assign(v.sections[0], { h: 1000, mt: 100, mb: 100, hf: {}, html, pages });
      v.sections.length = 1;
      await r.fulfill({ response: a, json: v });
    });
    const see = async (...a) => {
      [html, pages] = a;
      const p = await t.open(t.sample('공문.hwpx'));
      return p.evaluate(() => [document.querySelectorAll('.pg:not(.front)').length, document.querySelectorAll('.body > [style*=zoom]').length > 0]);
    };
    t.deepEqual(await see(text(40), 1), [1, false]);
    t.deepEqual(await see(text(42), 1), [1, true]);
    t.deepEqual(await see(text(42), null), [2, false]);
    t.deepEqual(await see(text(60), 1), [2, false]);
    t.deepEqual(await see(text(42) + '<div class="break" data-at="1"></div>' + text(3), 2), [2, true]);
  },

  async '열 수 없는 한글 파일은 까닭을 말한다'(t) {
    const p = await t.open(t.file('옛날.hwp', 'HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05'));
    t.match(await p.locator('.view.cur').textContent(), /한글 97 이전 형식/);
  },
};
