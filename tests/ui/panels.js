const fs = require('fs'), path = require('path');
const name = p => p.evaluate(() => document.title.replace(' - BetterMS', ''));
const tabs = p => p.locator('.tab').evaluateAll(l => l.map(t => t.ariaLabel));
const hits = p => p.locator('#hits [role=option] b').allInnerTexts();
/** 최근 문서를 채운 처음 화면. ages: 며칠 전 */
async function home(t, names, ages = []) {
  const list = names.map((n, i) => ({ path: /[\\/]/.test(n) ? n : t.file(n, n), name: n.split(/[\\/]/).pop(), kind: 'text', t: Date.now() - (ages[i] ?? 0) * 864e5 - i }));
  await t.ctx.addInitScript(l => { localStorage.recent ??= l; }, JSON.stringify(list));
  return t.open();
}
const rows = p => p.locator('#rows li b').allInnerTexts();

/** 보이는 글자 가운데 바탕과의 명암비가 min보다 낮은 것. 겹쳐 칠한 반투명 색까지 셈한다. */
function dim(min) {
  const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }), bad = [];
  const lum = list => {
    c.clearRect(0, 0, 1, 1);
    for (c.fillStyle of list) c.fillRect(0, 0, 1, 1);
    return [...c.getImageData(0, 0, 1, 1).data].slice(0, 3).reduce((a, v, i) => a + ((v /= 255) <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4) * [.2126, .7152, .0722][i], 0);
  };
  for (const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); w.nextNode();) {
    const el = w.currentNode.parentElement, bg = [];
    if (!w.currentNode.data.trim() || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) || el.closest('svg, .pages, .slide, .cv, .txt, :disabled, #show, #print')) continue;
    for (let e = el; e; e = e.matches('#panel, #menu, .toast') ? null : e.parentElement) bg.unshift(getComputedStyle(e).backgroundColor);
    const [a, b] = [lum(bg), lum([...bg, getComputedStyle(el).color])].sort((a, b) => b - a), k = (a + .05) / (b + .05);
    if (k < min) bad.push(`${k.toFixed(2)} ${el.closest('[id]').id} ${el.className} ${w.currentNode.data.trim()}`);
  }
  return [...new Set(bad)];
}

module.exports = {
  async '이름 찾기: 초성, 쓰는 중인 글자, 한/영 실수, 낱말 차례'(t) {
    const { match } = await import(path.join(__dirname, '../../ui/match.js')), n = '하반기 보고서.docx';
    const got = (q, name = n, sub) => { const m = match(q, name, sub); return m && [...m.at].map(i => name[i]).join(''); };
    for (const q of ['보고서', 'ㅂㄱㅅ', 'ㅂㄳ', '보곳', 'qhrhtj', 'qㄱㅅ', '보고ㅅ']) t.equal(got(q), '보고서', q);
    t.equal(got('ㄷㅌㅊ디', 'Excel.xlsx'), 'Excel');
    t.equal(got('매출 지점', '지점별 매출.xlsx'), '매출지점');
    t.equal(got('영업 매출', '지점별 매출.xlsx', 'C:\\영업본부'), '매출');
    t.equal(got('보서'), '보서');
    for (const q of ['고보', '가', 'go', '보고서 없음']) t.equal(got(q), null, q);
    // 첫머리 > 낱말 첫머리 > 가운데
    const by = ['월간보고', '하반기 보고', '보고서'].sort((a, b) => match('보고', b).s - match('보고', a).s);
    t.deepEqual(by, ['보고서', '하반기 보고', '월간보고']);
  },

  async '처음 화면: 바로 쳐서 찾고 Enter로 연다'(t) {
    const p = await home(t, ['보고서.txt', '회의록.txt', '매출.txt']);
    t.equal(await p.locator('#sift').evaluate(e => getComputedStyle(e).opacity), '0');
    await p.keyboard.type('회의');
    t.deepEqual(await rows(p), ['회의록.txt']);
    t.equal(await p.locator('#rows em').innerText(), '회의');
    await p.keyboard.press('Escape');
    t.equal((await rows(p)).length, 3);
    await p.keyboard.type('없는것');
    t.match(await p.locator('#rows').innerText(), /맞는 최근 문서가 없습니다/);
    await p.fill('#sift', '매출');
    await p.keyboard.press('Enter');
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === '매출.txt');
  },
  async '처음 화면: 날짜로 묶고, 고정하고, 지우고, 되돌린다'(t) {
    const p = await home(t, ['가.txt', '나.txt', '다.txt', '/없는/곳/라.txt'], [0, 1, 40, 400]);
    t.deepEqual((await p.locator('#rows h2').allInnerTexts()).filter(h => h !== '이번 주'), ['오늘', '어제', '이전']);
    await t.until(p, () => document.querySelector('#rows .lost time')?.textContent === '파일이 없습니다');
    t.equal(await p.locator('#rows .lost').count(), 1);
    await p.locator('#rows li', { hasText: '다.txt' }).locator('.pin').click();
    t.deepEqual(await rows(p), ['다.txt', '가.txt', '나.txt', '라.txt']);
    // 화살표로 내려가 Delete로 지운다
    await p.locator('#sift').focus();
    for (const k of ['ArrowDown', 'ArrowDown', 'Delete']) await p.keyboard.press(k);
    await t.until(p, () => document.querySelectorAll('#rows li').length === 3);
    t.equal(await p.evaluate(() => document.activeElement.closest('li').innerText.includes('나.txt')), true);
    await p.click('.toast .act');
    t.deepEqual(await rows(p), ['다.txt', '가.txt', '나.txt', '라.txt']);
    await p.locator('#rows .open').nth(1).click({ button: 'right' });
    await p.click('#menu >> text=고정한 것만 남기고 모두 지우기');
    t.deepEqual(await rows(p), ['다.txt']);
    await p.click('.toast .act');
    t.equal((await rows(p)).length, 4);
    await p.reload();
    await t.until(p, () => document.querySelectorAll('#rows li').length === 4);
  },
  async '처음 화면: 되돌린 뒤에도 바로 쳐서 찾는다'(t) {
    const p = await home(t, ['a.txt', 'b.txt']);
    await p.locator('#rows li').first().hover();
    await p.locator('#rows .rm').first().click();
    await p.click('.toast .act');
    await p.keyboard.type('b');
    t.equal(await p.inputValue('#sift'), 'b');
  },
  async '처음 화면: 지난번 문서를 알려 주고 다시 연다'(t) {
    const files = ['하나.txt', '둘.txt'].map(n => t.file(n, n)), p = await t.open(...files);
    await p.goto(new URL('/', p.url()).href);
    await p.waitForSelector('#again:visible');
    t.match(await p.locator('#again').innerText(), /지난번 문서 2개 다시 열기\s+하나\.txt, 둘\.txt/);
    // 아무것도 열지 않고 다시 시작해도 남아 있다
    await p.reload();
    await p.keyboard.press('Control+Comma');
    await p.click('.settings .btn');
    t.deepEqual(await p.evaluate(() => [document.querySelector('#again').hidden, JSON.parse(localStorage.session).paths]), [true, []]);
    await p.click('.settings .btn');
    await p.keyboard.press('Escape');
    await p.click('#again');
    await t.until(p, () => document.querySelector('.view.cur .txt'));
    t.deepEqual(await tabs(p), ['하나.txt', '둘.txt']);
    t.equal(await name(p), '하나.txt');
    // 같은 문서를 양쪽에 놓아도 한 번만 센다
    await p.keyboard.press('Control+w');
    await p.keyboard.press('Control+Backslash');
    await t.until(p, () => document.querySelectorAll('.tab').length === 2 && JSON.parse(localStorage.session).paths.length === 1);
  },
  async '처음 화면: 빈 곳을 눌러도 바로 쳐서 찾는다'(t) {
    const p = await home(t, ['a.txt', 'b.txt']);
    await p.mouse.click(1200, 790);
    await p.keyboard.press('b');
    await t.until(p, () => document.querySelector('#sift').value === 'b');
    // 제목 표시줄의 단추를 쓴 다음에도
    await p.locator('#look').focus();
    await p.mouse.click(1200, 790);
    await p.keyboard.press('b');
    await t.until(p, () => document.querySelector('#sift').value === 'bb');
  },
  async '처음 쓰는 화면은 여는 형식과 약속을 말한다'(t) {
    const p = await t.open();
    t.match(await p.locator('#intro').innerText(), /한글[\s\S]*보기 전용[\s\S]*광고 없음/);
    t.equal(await p.locator('#recent').isVisible(), false);
    for (const [width, height] of [[720, 480], [640, 410]]) {
      await p.setViewportSize({ width, height });
      t.equal(await p.evaluate(() => document.documentElement.scrollWidth), width);
      await p.locator('#intro dl > :last-child').scrollIntoViewIfNeeded();
      t.equal(await p.locator('#intro dl > :last-child').isVisible(), true);
    }
  },
  async '좁은 창에서도 글이 낱말 안에서 끊기지 않고 단추에 닿는다'(t) {
    const long = '2026년 상반기 지점별 매출 보고서 최종 검토본 (영업본부 수정)_v3.txt', tall = s => p.locator(s).evaluate(e => { const r = document.createRange(); r.selectNodeContents(e); return new Set([...r.getClientRects()].map(b => Math.round(b.top))).size; });
    const files = ['보고서.docx', '매출.xlsx'].map(t.sample);
    await t.ctx.addInitScript(o => { for (const k in o) localStorage[k] ??= JSON.stringify(o[k]); }, { recent: files.map(path => ({ path, name: path.split('/').pop(), kind: 'docx', t: 1 })), session: { paths: files } });
    const p = await t.open();
    for (const [width, height] of [[480, 320], [554, 369], [720, 480], [1280, 820]]) {
      await p.setViewportSize({ width, height });
      t.equal(await tall('#drop .idle'), 1, `제목 ${width}`);
      const [drop, again] = [await p.locator('#drop').boundingBox(), await p.locator('#again').boundingBox()];
      t.ok(again.x >= 0 && again.x + again.width <= width && drop.x >= 0, `지난번 문서 ${width}`);
      t.ok((await p.locator('#rows li').first().boundingBox()).y < height, `최근 문서 ${width}`);
      await p.evaluate(async n => (await import('/base.js')).toast(n, { act: ['되돌리기', () => {}], key: 'k' }), long);
      t.equal(await tall('.toast .act'), 1, `알림 단추 ${width}`);
    }
    await t.ctx.route('**/api/open', r => r.fulfill({ json: { error: '암호가 맞지 않습니다. 다시 입력해 주세요.', locked: true } }));
    const q = await t.open(t.file('가'.repeat(70) + '.docx', 'x'));
    await q.setViewportSize({ width: 480, height: 320 });
    await q.click('.lock .end');
    t.equal(await q.locator('.tab').count(), 0);
  },
  async '파일을 끌어 오면 놓을 자리를 알린다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    t.equal(await p.locator('#over').isVisible(), false);
    await p.evaluate(() => bms.drag(true));
    await p.waitForSelector('#over strong', { state: 'visible' });
    await p.evaluate(f => bms.drop([f]), t.file('b.txt', 'b'));
    await t.until(p, () => document.title.startsWith('b.txt'));
    await p.waitForSelector('#over', { state: 'hidden' });
    // 좁은 창에서는 글이 그림 옆에 있다
    await p.click('#home');
    await p.setViewportSize({ width: 760, height: 600 });
    await p.evaluate(() => bms.drag(true));
    await p.waitForTimeout(700);
    t.ok(await p.evaluate(() => document.querySelector('.fan .p').getBoundingClientRect().right < document.querySelector('#drop .go').getBoundingClientRect().left), '종이가 글을 가리지 않는다');
  },

  async '검색: 쓴 기능을 앞에 두고, 켜짐을 보이고, 쪽으로 간다'(t) {
    const p = await t.open(t.sample('보고서.docx'), t.file('회의록.txt', 'x'));
    const open = async q => { await p.keyboard.press('Control+k'); await p.keyboard.type(q); };
    await open('ㄴㄹㅎ');
    t.equal((await hits(p))[0], '나란히 보기');
    t.equal(await p.locator('#hits em').first().innerText(), '나란히');
    await p.keyboard.press('Enter');
    t.equal(await p.locator('.view:not([hidden])').count(), 2);
    await open('');
    t.equal(await p.locator('#hits [role=group]', { hasText: '기능' }).locator('b').first().innerText(), '나란히 보기');
    t.match(await p.locator('#hits [role=option]', { hasText: '나란히 보기' }).first().innerText(), /켜짐/);
    await p.keyboard.press('Control+k');
    t.equal(await p.locator('#panel').evaluate(e => e.open), false);
    await p.keyboard.press('Control+Backslash');
    await p.evaluate(async () => { const { cur } = await import('/app.js'); Object.assign(cur.view, { goPage: i => { window.went = i; }, count: () => 5 }); });
    await open('쪽 3');
    t.equal((await hits(p))[0], '3쪽으로 이동');
    await p.keyboard.press('Enter');
    t.equal(await p.evaluate(() => window.went), 2);
    await open('77쪽');
    t.match(await p.locator('#hits').innerText(), /5쪽까지/);
    await p.keyboard.press('Escape');
    // 창이 떠 있는 동안 뒤의 문서는 단축키를 받지 않는다
    await open('');
    await p.keyboard.press('Control+w');
    t.equal((await tabs(p)).length, 2);
  },
  async '창에서 다른 창으로 바꿔도 바로 친다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    for (const [from, to] of [['Control+Comma', 'Control+k'], ['F1', 'Control+k'], ['Control+k', 'F1'], ['Control+i', 'Control+k']]) {
      await p.keyboard.press(from);
      await p.keyboard.press(to);
      await p.keyboard.type('ab');
      await t.until(p, () => document.querySelector('#panel input').value === 'ab');
      await p.keyboard.press('Escape');
      await t.until(p, () => !document.querySelector('#panel').open);
    }
  },
  async '단축키: 모든 키를 묶어 보이고 찾는다'(t) {
    const p = await t.open(t.sample('매출.xlsx'));
    await p.keyboard.press('F1');
    const { want, has } = await p.evaluate(async () => {
      const { commands, cur } = await import('/app.js');
      return { want: commands().filter(c => c.key).length + (cur.view.keys?.length ?? 0), has: document.querySelectorAll('.help dt').length };
    });
    t.equal(has, want);
    t.equal((await p.locator('.help dd').allInnerTexts()).some(s => /Arrow|Page(Up|Down)/.test(s)), false);
    await p.keyboard.type('돌아');
    t.match(await p.locator('.help dl').innerText(), /^보던 자리로 돌아가기\s+Alt\s*←$/);
    await p.keyboard.press('F1');
    t.equal(await p.locator('#panel').evaluate(e => e.open), false);
  },
  async '설정: 고른 값이 바로 쓰이고 다시 켜도 남는다'(t) {
    const p = await t.open(t.file('a.txt', 'a'));
    await p.keyboard.press('Control+Comma');
    await p.getByRole('radio', { name: '미색' }).check();
    await p.getByRole('radio', { name: '115%' }).check();
    await p.getByLabel('시작할 때 지난번 문서').check();
    await p.locator('.settings [name=theme][value=dark]').check();
    t.deepEqual(await p.evaluate(() => { const { theme, tone, ui, restore } = JSON.parse(localStorage.prefs); return { theme, tone, ui, restore }; }), { theme: 'dark', tone: 'sepia', ui: 1.15, restore: true });
    await t.until(p, () => document.documentElement.matches('.dark[data-tone=sepia]'));
    await p.click('.settings .btn');
    t.equal(await p.evaluate(() => localStorage.recent), '[]');
    await p.click('.settings .btn');
    t.equal(await p.evaluate(() => JSON.parse(localStorage.recent).length), 1);
    await p.goto(new URL('/', p.url()).href);
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === 'a');
  },
  async '문서 정보: 파일, 내용, 주의를 나눠 보인다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    await p.evaluate(async () => { const { cur } = await import('/app.js'); cur.view.facts = () => [['쪽', 5], ['그리지 못한 것', '<b>수식</b>', true]]; });
    await p.keyboard.press('Control+i');
    const text = await p.locator('#panel').innerText(), { size } = fs.statSync(t.sample('보고서.docx'));
    t.match(text, /보고서\.docx/);
    t.ok(text.includes(`${Math.round(size / 1024)}KB`));
    t.match(text, /\d{4}년 \d+월 \d+일/);
    t.equal(await p.locator('.info .warn dd').innerText(), '<b>수식</b>');
    await p.mouse.click(5, 400);
    t.equal(await p.locator('#panel').evaluate(e => e.open), false);
  },

  async '파일 목록: 훑는 동안 미리 보기 탭 하나만 쓴다'(t) {
    const names = ['2번.txt', '10번.txt', '1번.txt'], [first] = names.map((n, i) => { const f = t.file(n, n); fs.utimesSync(f, 1e9 + i * 1e5, 1e9 + i * 1e5); return f; });
    const p = await t.open(first), shown = n => t.until(p, n => document.querySelector('.view.cur .txt')?.textContent === n, n);
    await p.keyboard.press('Control+Shift+E');
    await p.waitForSelector('#folder [aria-current]');
    const list = () => p.locator('#folder li .mid').allTextContents();
    t.deepEqual(await list(), ['1번.txt', '2번.txt', '10번.txt']);
    await p.keyboard.press('ArrowDown');
    await shown('10번.txt');
    await p.keyboard.press('ArrowUp'); await p.keyboard.press('ArrowUp');
    await shown('1번.txt');
    t.deepEqual(await tabs(p), ['2번.txt', '1번.txt']);
    t.equal(await p.locator('.tab.peek').count(), 1);
    t.equal(await p.evaluate(() => document.activeElement.closest('#folder button')?.title), '1번.txt');
    await p.keyboard.press('Enter');
    t.equal(await p.locator('.tab.peek').count(), 0);
    t.equal(await p.evaluate(() => !!document.activeElement.closest('.view.cur')), true);
    await p.locator('#folder [name=order][value=t]').check();
    await t.until(p, () => document.querySelector('#folder li .mid').textContent === '1번.txt' && document.querySelectorAll('#folder li .mid')[1].textContent === '10번.txt');
    await p.locator('#folder [name=order][value=name]').check();
    await p.fill('#folder input[type=text]', '10');
    t.deepEqual(await list(), ['10번.txt']);
    await p.keyboard.press('Escape');
    t.equal((await list()).length, 3);
    // 이름을 쳐서 Enter로 열어도 문서로 간다
    await p.fill('#folder input[type=text]', '2');
    await p.keyboard.press('Enter');
    await shown('2번.txt');
    await t.until(p, () => document.activeElement.closest('.view.cur'));
    await p.keyboard.press('Control+Shift+E');
    t.equal(await p.locator('#folder').isVisible(), false);
  },
  async '파일 목록: 생기거나 없어진 파일을 창으로 돌아올 때 알아챈다'(t) {
    const [a, b] = ['1.txt', '2.txt', '3.txt'].map(n => t.file(n, n)), p = await t.open(a);
    await p.keyboard.press('Control+Shift+E');
    await p.waitForSelector('#folder [aria-current]');
    const has = l => t.until(p, l => [...document.querySelectorAll('#folder li .mid')].map(e => e.textContent).join() === l, l);
    await has('1.txt,2.txt,3.txt');
    fs.rmSync(b);
    t.file('4.txt', '4');
    await p.evaluate(() => dispatchEvent(new Event('focus')));
    await has('1.txt,3.txt,4.txt');
    t.equal(await p.evaluate(() => document.activeElement.title), '1.txt');
    // 앞뒤 파일로 넘길 때 읽은 목록도 그대로 쓴다
    t.file('2.txt', '2');
    await p.keyboard.press('Alt+PageDown');
    await has('1.txt,2.txt,3.txt,4.txt');
    await t.until(p, () => document.querySelector('#folder [aria-current]').title === '2.txt');
    // 거르던 글을 지워도 초점이 목록에 남는다
    await p.fill('#folder input[type=text]', '3');
    await p.keyboard.press('ArrowDown');
    await p.keyboard.press('Escape');
    t.equal(await p.evaluate(() => !!document.activeElement.closest('#folder li')), true);
    // 고르자마자 목록을 떠났으면 뒤늦게 미리 보기를 열어 화면을 가로채지 않는다
    await p.waitForTimeout(250);
    t.equal(await p.locator('#folder [aria-current]').getAttribute('title'), '2.txt');
    // 처음 화면에 다녀오는 사이에 바뀐 것도 보인다
    await p.click('#home');
    fs.rmSync(t.dir + '/4.txt');
    await p.keyboard.press('Control+1');
    await has('1.txt,2.txt,3.txt');
  },
  async '앞뒤 파일로 넘기고 끝을 알린다'(t) {
    const [a] = ['1.txt', '2.txt', '3.txt', '4.txt'].map(n => t.file(n, n)), p = await t.open(a);
    for (let i = 0; i < 3; i++) await p.keyboard.press('Alt+PageDown');
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === '4.txt');
    t.deepEqual(await tabs(p), ['1.txt', '4.txt']);
    await p.waitForTimeout(150);
    await p.keyboard.press('Alt+PageDown');
    t.match(await p.locator('.toast').innerText(), /마지막 파일/);
    await p.keyboard.press('Alt+PageUp');
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === '3.txt');
    // 문서를 만지면 보통 탭이 되어 다음 파일이 새 탭에 열린다
    await p.click('.view.cur .txt');
    await p.waitForTimeout(150);
    await p.keyboard.press('Alt+PageUp');
    await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent === '2.txt');
    t.deepEqual((await tabs(p)).sort(), ['1.txt', '2.txt', '3.txt']);
  },

  async '나란히 보며 양쪽을 번갈아 넘겨도 옆 화면이 닫히지 않는다'(t) {
    const files = ['1.txt', '2.txt', '3.txt', '4.txt'].map(n => t.file(n, n)), p = await t.open(files[0], files[3]);
    const shown = l => t.until(p, l => [...document.querySelectorAll('.view:not([hidden]) .txt')].map(e => e.textContent).sort().join() === l, l);
    await p.keyboard.press('Control+Backslash');
    await shown('1.txt,4.txt');
    await p.keyboard.press('Alt+PageDown');
    await shown('2.txt,4.txt');
    await p.locator('.view:not([hidden], .cur)').click();
    await p.keyboard.press('Alt+PageUp');
    await shown('2.txt,3.txt');
    t.deepEqual(await p.locator('.tab.peek').evaluateAll(l => l.map(e => e.ariaLabel)), ['3.txt']);
  },
  async '탭: 끌어 옮기고, 자판으로 오가고, 넘치면 목록을 준다'(t) {
    const files = Array.from({ length: 25 }, (_, i) => t.file(`문서 ${i + 1}.txt`, `${i + 1}`)), p = await t.open(...files);
    t.equal(await p.locator('#more span').innerText(), '25');
    const w = await p.locator('.tab').evaluateAll(l => new Set(l.map(x => x.offsetWidth)).size);
    t.equal(w, 1);
    await p.click('#more');
    await p.click('#menu >> text=문서 20.txt');
    t.equal(await name(p), '문서 20.txt');
    await t.until(p, () => document.querySelector('.tab[aria-selected=true]').getBoundingClientRect().right < document.querySelector('#tabs').getBoundingClientRect().right + 2);
    await p.keyboard.press('Control+1');
    await t.until(p, () => document.querySelector('#tabs').scrollLeft === 0);
    const at = await p.locator('.tab').first().boundingBox();
    await p.mouse.move(at.x + 50, 20);
    await p.mouse.down();
    await p.mouse.move(at.x + 50 + at.width * 2, 20, { steps: 12 });
    await p.mouse.up();
    t.deepEqual((await tabs(p)).slice(0, 3), ['문서 2.txt', '문서 3.txt', '문서 1.txt']);
    await p.locator('.tab').nth(2).focus();
    await p.keyboard.press('ArrowLeft');
    t.equal(await name(p), '문서 3.txt');
    await p.keyboard.press('Delete');
    t.equal((await tabs(p)).length, 24);
    t.equal(await p.evaluate(() => document.activeElement.role), 'tab');
    // 눌러서 고르면 바로 문서를 자판으로 움직일 수 있다
    await p.locator('.tab').nth(3).click();
    await t.until(p, () => document.activeElement.closest('.view.cur'));
  },
  async '나란히 보기 단추에서 옆에 볼 문서를 고른다'(t) {
    const p = await t.open(...['a', 'b', 'c'].map(n => t.file(n + '.txt', n)));
    await p.click('#split', { button: 'right' });
    await p.click('#menu >> text=c.txt');
    await t.until(p, () => document.querySelectorAll('.view:not([hidden]) .txt').length === 2);
    t.deepEqual(await p.locator('.tab.pane').evaluateAll(l => l.map(x => x.ariaLabel)), ['a.txt', 'c.txt']);
    t.equal(await name(p), 'a.txt');
    await p.click('#split', { button: 'right' });
    await p.click('#menu >> text=b.txt');
    t.deepEqual(await p.locator('.tab.pane').evaluateAll(l => l.map(x => x.ariaLabel)), ['a.txt', 'b.txt']);
  },
  async 'F6으로 영역을 돌고 Esc로 문서에 돌아온다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    await p.keyboard.press('Control+Shift+E');
    await p.waitForSelector('#folder [aria-current]');
    const where = () => p.evaluate(() => { const a = document.activeElement; return ['#bar', '#folder', '.dock', '.view'].find(s => a.closest(s)); });
    const seen = [];
    for (let i = 0; i < 4; i++) { await p.keyboard.press('F6'); seen.push(await where()); }
    t.deepEqual([...seen].sort(), ['#bar', '#folder', '.dock', '.view'].sort(), seen);
    while (await where() !== '#bar') await p.keyboard.press('Shift+F6');
    await p.keyboard.press('Escape');
    t.equal(await where(), '.view');
  },
  async '창을 최대화하면 단추가 되돌리기로 바뀐다'(t) {
    const p = await t.open(), b = p.locator('#win [data-op=max]');
    await p.evaluate(() => bms.max(true));
    t.deepEqual([await b.getAttribute('aria-label'), await b.locator('use').getAttribute('href')], ['이전 크기로', '#i-restore']);
    await p.evaluate(() => bms.max(false));
    t.deepEqual([await b.getAttribute('aria-label'), await b.locator('use').getAttribute('href')], ['최대화', '#i-max']);
  },
  async '글자의 명암비가 문서 종류와 밝기에 상관없이 4.5를 넘는다'(t) {
    await t.ctx.addInitScript(l => { localStorage.recent ??= l; localStorage.prefs ??= '{"folder":true}'; }, JSON.stringify([{ path: '/없는/가.txt', name: '가.txt', kind: 'text', t: 0 }]));
    const p = await t.open();
    await p.addStyleTag({ content: '* { transition: none !important; animation: none !important; }' });
    const look = async what => { for (const colorScheme of ['light', 'dark']) { await p.emulateMedia({ colorScheme }); await t.until(p, c => document.documentElement.classList.contains('dark') === (c === 'dark'), colorScheme); t.deepEqual([`${what} ${colorScheme}`, ...await p.evaluate(dim, 4.5)], [`${what} ${colorScheme}`]); } };
    await look('처음 화면');
    await p.evaluate(async f => (await import('/app.js')).openPath(f), t.sample('보고서.docx'));
    await p.waitForSelector('.view.cur .pg');
    await p.waitForSelector('#folder [aria-current]');
    await p.evaluate(async () => (await import('/base.js')).toast('알림', { act: ['되돌리기', () => {}], ms: 60000 }));
    for (const kind of ['docx', 'xlsx', 'pptx', 'hwp', 'pdf', 'image', 'text']) {
      await p.evaluate(k => { for (const e of [document.documentElement, ...document.querySelectorAll('.view, .tab, #folder li button')]) e.dataset.kind = k; }, kind);
      for (const key of ['Control+k', 'Control+i']) { await p.keyboard.press(key); await look(`${kind} ${key}`); await p.keyboard.press('Escape'); }
    }
  },
};
