// 텍스트, Markdown, 이미지, PDF, 찾기, 인쇄
const fs = require('fs');
/** 지금 화면의 모듈에서 꺼낸 값 */
const view = (p, f, a) => p.evaluate(`(async a => { const { cur } = await import('/app.js'); return (${f})(cur.view, cur, a); })(${JSON.stringify(a) ?? ''})`);
/** 캔버스로 그림 파일을 만든다: 왼쪽 위만 빨갛다. */
async function picture(t, p, name, w, h, edit = b => b) {
  const type = name.endsWith('.png') ? 'image/png' : 'image/jpeg';
  const data = await p.evaluate(([w, h, type]) => {
    const c = Object.assign(document.createElement('canvas'), { width: w, height: h }), g = c.getContext('2d');
    g.fillStyle = '#9cf'; g.fillRect(0, 0, w, h);
    g.fillStyle = '#f00'; g.fillRect(0, 0, w / 4, h / 4);
    return c.toDataURL(type).split(',')[1];
  }, [w, h, type]);
  const f = `${t.dir}/${name}`;
  fs.writeFileSync(f, edit(Buffer.from(data, 'base64')));
  return f;
}
const lines = (n, f = i => `${i + 1}번째 줄`) => Array.from({ length: n }, (_, i) => f(i)).join('\n');
const menu = async (p, name) => { await p.locator('.scroll').click({ button: 'right', position: { x: 300, y: 200 } }); await p.locator('#menu').getByText(name).click(); };

module.exports = {
  async '텍스트: 줄로 이동하고, 줄 번호는 글에 섞이지 않는다'(t) {
    const text = lines(5000, i => `${i + 1}번째 항목`), p = await t.open(t.file('기록.log', text));
    t.equal(await p.evaluate(() => document.querySelector('.txt').textContent), text);
    await p.keyboard.press('Control+g');
    await p.keyboard.type('3210');
    await p.keyboard.press('Enter');
    await t.until(p, () => document.querySelector('[data-n="3210"]')?.textContent === '3210번째 항목\n');
    const box = await p.locator('[data-n="3210"]').boundingBox();
    t.ok(box.y > 100 && box.y < 500, `y=${box.y}`);
    t.equal(await p.evaluate(() => document.activeElement.className), 'scroll');
    // 여러 줄을 골라 복사하면 원문 그대로다.
    const got = await p.evaluate(() => {
      const a = document.querySelector('[data-n="3209"]').firstChild, b = document.querySelector('[data-n="3211"]').firstChild, d = new DataTransfer();
      getSelection().setBaseAndExtent(a, 4, b, 4);
      document.querySelector('.scroll').dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true }));
      return d.getData('text/plain');
    });
    t.equal(got, '번째 항목\n3210번째 항목\n3211');
    // 모두 고르고 끝까지 내려가며 줄 번호가 새로 붙어도 고른 것은 그대로다.
    const q = await t.open(t.file('짧은.log', text));
    await q.click('.txt');
    await q.keyboard.press('Control+a');
    await q.evaluate(() => { document.querySelector('.scroll').scrollTop = 1e9; });
    await t.until(q, () => document.querySelector('[data-n="5000"]'));
    t.equal(await q.evaluate(() => { const d = new DataTransfer(); document.querySelector('.scroll').dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true })); return d.getData('text/plain'); }), text);
  },
  async '텍스트: 줄 바꿈을 바꿔도 보던 줄을 지키고 고른 모양을 기억한다'(t) {
    const p = await t.open(t.file('a.log', lines(3000, i => `${i + 1} ${'긴 줄입니다 '.repeat(40)}`)));
    await view(p, v => v.restore({ z: 1, at: v.sc.querySelector('.txt').textContent.indexOf('\n1500 ') + 1, dy: 0 }));
    const line = () => p.locator('.dock .n').innerText();
    await t.until(p, () => /^1,500 /.test(document.querySelector('.dock .n').textContent));
    await p.keyboard.press('Alt+z');
    t.ok(await p.evaluate(() => { const s = document.querySelector('.scroll'); return s.scrollWidth > s.clientWidth * 2; }));
    await t.until(p, () => /^1,500 /.test(document.querySelector('.dock .n').textContent));
    await p.keyboard.press('Alt+z');
    await t.until(p, () => /^1,500 /.test(document.querySelector('.dock .n').textContent));
    t.match(await line(), /3,000줄/);
    await menu(p, '줄 번호');
    t.equal(await p.evaluate(() => JSON.parse(localStorage.prefs).code.nums), false);
  },
  async '텍스트: 인코딩을 알아내고, 틀리면 바꿀 수 있다'(t) {
    const f = t.file('일본어.txt', Buffer.from([0x83, 0x65, 0x83, 0x58, 0x83, 0x67, 0x0a, 0x93, 0xfa, 0x96, 0x7b, 0x0a])), p = await t.open(f);
    await menu(p, '인코딩 바꾸기');
    await p.locator('#menu').getByText('Shift_JIS').click();
    await t.until(p, () => document.querySelector('.txt').textContent === 'テスト\n日本\n');
    const u = await t.open(t.file('u.txt', Buffer.from('BOM 없는 글\r\n둘째 줄', 'utf16le')));
    t.equal(await u.locator('.txt').innerText(), 'BOM 없는 글\n둘째 줄');
  },
  async 'JSON: 한 줄짜리를 정리해서 보고 되돌린다'(t) {
    const src = `{"큰 수":12345678901234567890,"목록":[${lines(60, i => `{"id":${i},"값":1.0}`).replaceAll('\n', ',')}]}`, p = await t.open(t.file('a.json', src));
    await p.click('.tell button');
    await t.until(p, () => document.querySelector('.txt').textContent.startsWith('{\n  "큰 수": 12345678901234567890,\n'));
    await p.keyboard.press('Control+u');
    await t.until(p, s => document.querySelector('.txt').textContent === s, src);
  },
  async '텍스트: 큰 파일을 모두 골라 복사해도 멈추지 않는다'(t) {
    const text = lines(60000, i => `${i + 1}번째 줄에 적은 기록`), p = await t.open(t.file('큰.log', text)), copy = () => p.evaluate(() => { const d = new DataTransfer(); document.querySelector('.scroll').dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true })); return d.getData('text/plain'); });
    await p.keyboard.press('Control+a');
    t.ok(await p.evaluate(() => CSS.highlights.get('all').size > 0 && document.querySelectorAll('[data-n]').length < 5000));
    t.equal(await copy(), text);
    await p.click('.txt');
    t.equal(await p.evaluate(() => CSS.highlights.has('all')), false);
    t.equal(await copy(), '');
  },
  async '로그: 찾는 동안 덧붙은 글도 결과에 든다'(t) {
    const f = t.file('자람.log', 'start\n'), p = await t.open(f), says = s => t.until(p, s => document.querySelector('#find output').textContent === s, s);
    await p.keyboard.press('Control+f');
    await p.keyboard.type('ERROR');
    await says('없음');
    fs.appendFileSync(f, 'ERROR 1\nERROR 2\n');
    await says('0 / 2');
    await p.keyboard.press('Enter');
    await says('1 / 2');
    await p.keyboard.press('Enter');
    await says('2 / 2');
    fs.appendFileSync(f, 'ERROR 3\n');
    await says('2 / 3');
  },
  async '로그: 빈 파일에 첫 글이 생기거나 깨진 글자가 붙으면 안내도 달라진다'(t) {
    const f = t.file('빈.log', ''), p = await t.open(f);
    t.match(await p.locator('.tell').innerText(), /빈 파일/);
    // 쉬지 않고 쓰이는 파일에서도 그렇다.
    const pen = setInterval(() => fs.appendFileSync(f, 'log\n'), 100);
    try {
      await t.until(p, () => document.querySelector('.view.cur .txt')?.textContent.includes('log') && !document.querySelector('.view.cur .tell'));
      fs.appendFileSync(f, Buffer.from([0x61, 0xff, 0x0a]));
      await t.until(p, () => /읽을 수 없는 글자/.test(document.querySelector('.view.cur .tell')?.textContent));
    } finally { clearInterval(pen); }
  },
  async '찾던 파일이 다시 읽혀도 보던 결과가 그대로다'(t) {
    const f = t.file('글.txt', lines(300, i => `${i} 매출`)), p = await t.open(f), says = s => t.until(p, s => document.querySelector('#find output').textContent === s, s);
    await p.keyboard.press('Control+f');
    await p.keyboard.type('매출');
    for (let i = 1; i <= 5; i++) { await says(`${i} / 300`); if (i < 5) await p.keyboard.press('Enter'); }
    fs.writeFileSync(f, lines(300, i => `${i} 매출.`));
    // 새로 실은 글에서 같은 결과가 다시 칠해질 때까지
    await t.until(p, () => { const r = [...CSS.highlights.get('find-at') ?? []][0], s = r?.startContainer.textContent; return r?.startContainer.isConnected && s.includes('매출.') && s.slice(0, r.startOffset).endsWith('\n4 '); });
    await says('5 / 300');
  },
  async 'Markdown: 복사한 글에 종이의 글자색이 따라가지 않는다'(t) {
    const p = await t.open(t.file('a.md', '# 제목\n\n| 이름 | 값 |\n|---|---|\n| 가 | 1 |\n\n```\n줄1\n줄2\n```\n\n3. 셋\n4. 넷\n5. 다섯\n'));
    await p.evaluate(() => { document.documentElement.dataset.tone = 'dark'; });
    const copy = s => p.evaluate(s => { const d = new DataTransfer(), l = document.querySelectorAll('.md ' + s), e = l[0], r = document.createRange(); r.setStart(e, 0); r.setEnd(l[1] ?? e, (l[1] ?? e).childNodes.length); getSelection().removeAllRanges(); getSelection().addRange(r); e.dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true })); return [d.getData('text/plain'), d.getData('text/html')]; }, s);
    const [text, html] = await copy('table');
    t.match(text, /이름\t값\n가\t1/);
    t.match(html, /<table>.*<td>가/s);
    t.doesNotMatch(html, /color/);
    t.match((await copy('pre code'))[1], /^<pre>줄1\n줄2/);
    t.match((await copy('li:not(:last-child)'))[1], /^<ol start="3"><li>셋<\/li>\s*<li>넷<\/li><\/ol>$/);
  },
  async '로그: 덧붙은 만큼만 읽고, 끝을 보고 있었으면 끝에 머문다'(t) {
    const f = t.file('서버.log', lines(1000) + '\n'), p = await t.open(f), opened = [];
    p.on('request', r => { if (/\/api\/open/.test(r.url())) opened.push(r.url()); });
    const low = () => p.evaluate(() => { const s = document.querySelector('.scroll'); return s.scrollHeight - s.scrollTop - s.clientHeight; });
    await view(p, v => v.end());
    await t.until(p, () => { const s = document.querySelector('.scroll'); return s.scrollTop > 1000 && s.scrollHeight - s.scrollTop - s.clientHeight < 4; });
    fs.appendFileSync(f, lines(300, i => `새 줄 ${i}`) + '\n');
    await t.until(p, () => document.querySelector('.txt').textContent.endsWith('새 줄 299\n'));
    await p.waitForTimeout(100);
    t.ok(await low() < 4, `끝에서 ${await low()}`);
    await p.evaluate(() => { document.querySelector('.scroll').scrollTop = 500; });
    fs.appendFileSync(f, '마지막\n');
    t.equal(await view(p, v => v.grow()), true);
    await t.until(p, () => document.querySelector('.txt').textContent.endsWith('마지막\n'));
    t.equal(await p.evaluate(() => document.querySelector('.scroll').scrollTop), 500);
    t.deepEqual(opened, []);
    // 통째로 바뀌었으면 이어 붙이지 않는다. (다시 읽는 일은 app.js가 맡는다)
    fs.writeFileSync(f, lines(1500, i => `다른 글 ${i}`));
    t.equal(await view(p, v => v.grow()), false);
  },
  async '텍스트: 아주 긴 한 줄도 멈추지 않는다'(t) {
    const text = '가나다 abc 😀 '.repeat(200000), p = await t.open(t.file('한 줄.txt', text));
    t.equal(await p.evaluate(() => document.querySelector('.txt').textContent.length), text.length);
    const ms = await p.evaluate(async () => { const s = document.querySelector('.scroll'), t = performance.now(); for (let i = 1; i <= 10; i++) { s.scrollTop = s.scrollHeight * i / 10; await new Promise(requestAnimationFrame); } return performance.now() - t; });
    t.ok(ms < 5000, `${ms}ms`);
  },
  async 'Markdown: 안전하게 그리고 원문을 오간다'(t) {
    const p0 = await t.open();
    await picture(t, p0, '그림 1.png', 20, 10);
    t.file('다음.md', '# 다음 문서');
    const src = '# 제목\n\n<script>window.bad=1</script><img src=x onerror="window.bad=1">\n\n[나쁨](javascript:window.bad=1) [다음](./다음.md) [안](#둘째-제목)\n\n![그림](그림%201.png) ![밖](https://example.com/a.png) ![위](../a.png)\n\n| 가 | 나 |\n|---|--:|\n| 1 | 2 |\n\n- [x] 한 일\n- 목록\n  1. 안쪽\n\n```\n<b>코드</b>\n```\n\n' + '글\n\n'.repeat(60) + '## 둘째 제목\n';
    const p = await t.open(t.file('읽기.md', src)), out = [];
    p.on('request', r => out.push(r.url()));
    t.deepEqual(await p.evaluate(() => [window.bad, document.querySelectorAll('.md script, .md [onerror], .md a[href^="javascript"]').length]), [null, 0].map(x => x ?? undefined));
    t.deepEqual(await p.evaluate(() => ['h1', 'td', 'li li', '.task input', 'pre', 'img'].map(q => document.querySelectorAll('.md ' + q).length)), [1, 2, 1, 1, 1, 1]);
    t.equal(await p.locator('.md img').evaluate(i => i.naturalWidth), 20);
    await p.getByText('안', { exact: true }).click();
    await t.until(p, () => document.querySelector('.scroll').scrollTop > 300);
    await p.keyboard.press('Control+f');
    await p.keyboard.type('제목');
    await t.until(p, () => /\/ 2$/.test(document.querySelector('#find output').textContent));
    await p.keyboard.press('Escape');
    await p.keyboard.press('Control+u');
    await t.until(p, s => document.querySelector('pre.txt')?.textContent === s, src);
    await p.keyboard.press('Control+u');
    await p.getByText('다음', { exact: true }).click();
    await t.until(p, () => document.querySelector('.view.cur h1')?.textContent === '다음 문서');
    t.ok(!out.some(u => u.includes('example.com')));
  },
  async 'Markdown: 할 일 네모는 앱이 아니라 종이의 밝기를 따르고, 문서 자리에는 이름이 있다'(t) {
    const p = await t.open(t.file('할 일.md', '- [ ] 남은 일\n- [x] 끝낸 일\n'));
    t.equal(await p.getByRole('region', { name: '할 일.md', exact: true }).getAttribute('class'), 'scroll');
    for (const [theme, tone, want] of [['dark', 'sepia', 'light'], ['dark', 'grey', 'light'], ['light', 'dark', 'dark'], ['dark', 'white', 'dark'], ['light', 'white', 'light']]) {
      await p.evaluate(async ([theme, tone]) => { const { setPref } = await import('/base.js'); setPref('theme', theme); setPref('tone', tone); }, [theme, tone]);
      // 네모는 color-scheme에 따라 색이 달라지는 light-dark()로 본다.
      await p.waitForFunction(want => { const i = document.querySelector('.task input'); i.style.setProperty('outline-color', 'light-dark(rgb(1, 1, 1), rgb(2, 2, 2))'); return getComputedStyle(i).outlineColor === (want === 'light' ? 'rgb(1, 1, 1)' : 'rgb(2, 2, 2)'); }, want);
    }
  },
  async 'Markdown: 일부러 꼬아 쓴 글에도 멈추지 않는다'(t) {
    const p = await t.open();
    const slow = await p.evaluate(async () => {
      const { markdown } = await import('/md.js'), bad = [];
      for (const s of ['[', '![', '*', '**a', '_a', '`', '<', '> ', '- ', '|', '~~', '[a](', '\\', '# ', '1. ', '&', '***a ', '[[a]']) for (const text of [s.repeat(20000), (s + '\n').repeat(5000)]) {
        // 함께 도는 시험이 CPU를 나눠 쓰면 열 배까지 늘어지므로, 느리면 다시 재어 가장 빠른 값으로 본다.
        let html, best = Infinity;
        for (let i = 0; i < 3 && best > 700; i++) { const t = performance.now(); html = markdown(text, () => null); best = Math.min(best, performance.now() - t); }
        if (best > 700) bad.push([s, Math.round(best)]);
        if (/<(script|img)/.test(html)) bad.push([s, 'html']);
      }
      return bad;
    });
    t.deepEqual(slow, []);
  },
  async '이미지: 두 번 눌러 실제 크기, 휠로 확대, 돌리기'(t) {
    const p = await t.open(await picture(t, await t.open(), '큰.png', 3000, 2000)), z = () => view(p, v => v.scale());
    const whole = await z();
    t.ok(whole < .5);
    await p.mouse.dblclick(500, 300);
    t.equal(await z(), 1);
    await p.mouse.dblclick(500, 300);
    t.equal(await z(), whole);
    // 그림이 창보다 커진 뒤로 휠은 포인터 아래의 점을 붙잡고 확대한다.
    await p.mouse.move(500, 400);
    for (let i = 0; i < 6; i++) await p.mouse.wheel(0, -120);
    await t.until(p, () => parseInt(document.querySelector('.dock .z').textContent) > 90);
    const at = () => p.locator('.pic').evaluate(e => { const r = e.getBoundingClientRect(); return [(500 - r.left) / r.width, (400 - r.top) / r.height]; });
    const [x, y] = await at();
    for (let i = 0; i < 6; i++) await p.mouse.wheel(0, -120);
    await t.until(p, () => parseInt(document.querySelector('.dock .z').textContent) > 200);
    const [x2, y2] = await at();
    t.ok(Math.abs(x - x2) < .01 && Math.abs(y - y2) < .02, `${[x, y, x2, y2]}`);
    for (let i = 0; i < 6; i++) await p.mouse.wheel(0, -120);
    await t.until(p, () => document.querySelector('.pic').classList.contains('sharp'));
    // 끌어서 옮긴다.
    const top = () => p.evaluate(() => document.querySelector('.scroll').scrollTop), was = await top();
    await p.mouse.down(); await p.mouse.move(500, 340); await p.mouse.up();
    t.equal(was + 60, await top());
    await p.mouse.dblclick(500, 300);
    await p.keyboard.press('Control+]');
    await p.waitForTimeout(300);
    const r = await p.locator('.pic').boundingBox();
    t.ok(r.height > r.width && r.y > 44 && r.y + r.height < 760, JSON.stringify(r));
  },
  async '이미지: 화살표로 같은 탭에서 넘기고 깨진 것은 건너뛴다'(t) {
    const p0 = await t.open(), a = await picture(t, p0, '1.png', 40, 30);
    fs.writeFileSync(t.dir + '/2.png', '그림 아님');
    // 옆으로 누운 채 저장하고 방향만 적어 둔 사진 (EXIF 6)
    const exif = Buffer.from('ffe100224578696600004d4d002a00000008000101120003000000010006000000000000', 'hex');
    await picture(t, p0, '10.jpg', 60, 20, b => Buffer.concat([b.subarray(0, 2), exif, b.subarray(2)]));
    await picture(t, p0, '11.jpg', 600, 900, b => b.subarray(0, b.length / 2));
    const p = await t.open(a), name = () => p.title();
    await p.keyboard.press('ArrowRight');
    await t.until(p, () => document.title.startsWith('10.jpg'));
    t.match(await p.locator('#toasts').innerText(), /2\.png: 열 수 없어/);
    t.equal(await p.locator('.dock .n').innerText(), '20 × 60');
    t.equal(await p.locator('[role=tab]').count(), 1);
    t.deepEqual(await p.evaluate(() => JSON.parse(localStorage.recent).map(r => r.path.split('/').pop())), ['10.jpg']);
    await p.keyboard.press('ArrowRight');
    await t.until(p, () => /11\.jpg: 파일이 잘려/.test(document.querySelector('#toasts').innerText));
    await p.keyboard.press('ArrowRight');
    await t.until(p, () => /마지막 그림/.test(document.querySelector('#toasts').innerText));
    await p.keyboard.press('ArrowLeft'); await t.until(p, () => document.title.startsWith('10.jpg'));
    await p.keyboard.press('ArrowLeft'); await t.until(p, () => document.title.startsWith('1.png'));
    t.match(await name(), /^1\.png/);
  },
  async 'PDF: 탭을 오가도 다시 읽지 않는다'(t) {
    const asked = [], tab = async (p, n) => { await p.locator('[role=tab] span').nth(n).click(); await p.waitForTimeout(250); };
    t.ctx.on('request', r => { if (/\/m\/.*\.pdf$/.test(r.url())) asked.push(r.url()); });
    const p = await t.open(t.file('a.txt', '글'), t.sample('보고서.pdf'));
    t.equal(asked.length, 0);
    await tab(p, 1);
    // 브라우저의 PDF 뷰어는 처음 열 때 두 번 읽기도 한다. 더 읽지 않을 때까지 기다린다.
    let once = -1;
    while (asked.length !== once || !once) { once = asked.length; await p.waitForTimeout(1500); }
    for (const n of [0, 1, 0, 1]) await tab(p, n);
    t.equal(asked.length, once);
  },
  async '찾기: 풀어 쓴 한글, 숨은 글자, 단어 단위, 돌아가기'(t) {
    const text = `사과나무 ${'사과'.normalize('NFD')} 사\u00ad과 사\u200b과\n포도 사과 끝`, p = await t.open(t.file('a.txt', text)), out = p.locator('#find output');
    await p.keyboard.press('Control+f');
    await p.keyboard.type('사과');
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 5');
    t.deepEqual(await p.evaluate(() => [...CSS.highlights.get('find')].map(r => r.toString().replace(/[\u00ad\u200b]/g, '').normalize('NFC'))), Array(5).fill('사과'));
    t.ok(await p.locator('.ticks').count());
    await p.keyboard.press('Shift+Enter');
    t.equal(await p.locator('#find .turned').innerText(), '끝에서부터 다시');
    await p.click('#find .word');
    await t.until(p, () => document.querySelector('#find output').textContent.endsWith('/ 4'));
    await p.click('#find .all');
    t.equal(await p.locator('#find ol button').count(), 4);
    // 앞서 찾은 말
    await p.fill('#find input', '포도');
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 1');
    await p.keyboard.press('Enter');
    await p.focus('#find input');
    await p.keyboard.press('ArrowUp'); await p.keyboard.press('ArrowUp');
    t.equal(await p.inputValue('#find input'), '사과');
    await p.keyboard.press('ArrowDown'); await p.keyboard.press('ArrowDown');
    t.equal(await p.inputValue('#find input'), '포도');
    t.equal(await out.innerText(), '1 / 1');
  },
  async '찾기: 한글을 조합하는 동안에도 찾고 Enter가 걸리지 않는다'(t) {
    const p = await t.open(t.file('a.txt', '한글 한국 한')), cdp = await t.ctx.newCDPSession(p);
    await p.keyboard.press('Control+f');
    await cdp.send('Input.imeSetComposition', { text: '한', selectionStart: 1, selectionEnd: 1 });
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 3');
    await cdp.send('Input.imeSetComposition', { text: '한그', selectionStart: 2, selectionEnd: 2 });
    await cdp.send('Input.imeSetComposition', { text: '한글', selectionStart: 2, selectionEnd: 2 });
    await t.until(p, () => document.querySelector('#find output').textContent === '1 / 1');
    await cdp.send('Input.insertText', { text: '한글' });
    await p.keyboard.press('Enter');
    t.equal(await p.inputValue('#find input'), '한글');
    t.equal(await p.locator('#find output').innerText(), '1 / 1');
  },
  async '찾기: 결과를 쪽마다 묶고 다시 읽은 뒤에도 이어 찾는다'(t) {
    const p = await t.open(t.sample('보고서.docx'));
    await p.keyboard.press('Control+f');
    await p.keyboard.type('재고');
    await t.until(p, () => / \/ \d{2,}/.test(document.querySelector('#find output').textContent));
    await p.click('#find .all');
    const g = await p.locator('#find li.g').allInnerTexts();
    t.ok(g.length > 1 && /쪽/.test(g[0]) && /\d개/.test(g[0]), g.join());
    await p.focus('#find input'); await p.keyboard.press('Enter');
    const was = await p.locator('#find output').innerText();
    await p.keyboard.press('Control+r');
    await t.until(p, () => document.querySelector('#find') && CSS.highlights.get('find')?.size);
    t.equal((await p.locator('#find output').innerText()).split('/')[1], was.split('/')[1]);
  },
  async '찾기: 다시 읽어도 보던 슬라이드가 움직이지 않는다'(t) {
    const p = await t.open(t.sample('발표연습.pptx'));
    await p.keyboard.press('Control+f');
    await p.keyboard.type('이');
    await t.until(p, () => /^1 /.test(document.querySelector('#find output').textContent));
    await p.waitForTimeout(500);
    const top = () => p.evaluate(() => Math.round(document.querySelector('.view.cur .scroll').scrollTop));
    await p.evaluate(() => { document.querySelector('.view.cur .scroll').scrollTop -= 250; });
    await p.waitForTimeout(300);
    const was = await top();
    await p.evaluate(() => { window.old = document.querySelector('.view.cur .scroll'); });
    await p.keyboard.press('Control+r');
    await t.until(p, () => document.querySelector('.view.cur .scroll') !== old && CSS.highlights.get('find-at')?.size);
    t.equal(await top(), was);
  },
  async '인쇄: 크기가 적히지 않은 SVG도 화면에서 본 크기로 나온다'(t) {
    const p = await t.open(t.file('a.svg', '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="200" height="100"/></svg>'));
    await p.evaluate(() => { window.print = () => { window.asked = true; }; });
    await p.keyboard.press('Control+p');
    await t.until(p, () => window.asked);
    await p.emulateMedia({ media: 'print' });
    t.deepEqual(await p.evaluate(() => { const i = document.querySelector('#print img'); return [i.clientWidth, i.clientHeight]; }), await p.evaluate(() => { const i = document.querySelector('.pic'); return [i.naturalWidth, i.naturalHeight]; }));
  },
  async '인쇄: 어두운 화면을 옮기지 않고, 끝나면 되돌리고, 잇달아 할 수 있다'(t) {
    const p = await t.open(t.file('보고.txt', lines(100)));
    await p.evaluate(() => {
      document.documentElement.classList.add('dark');
      document.documentElement.dataset.tone = 'sepia';
      window.seen = [];
      window.print = () => seen.push([document.title, document.documentElement.classList.contains('dark'), document.documentElement.dataset.tone, document.querySelector('#print').textContent.includes('100번째 줄')].join());
    });
    const now = () => p.evaluate(() => [document.title, document.documentElement.classList.contains('dark'), document.documentElement.dataset.tone, document.querySelector('#print').childElementCount].join());
    for (let i = 1; i <= 3; i++) {
      await p.keyboard.press('Control+p');
      await t.until(p, i => seen.length === i, i);
      // 두 번째는 afterprint가 오지 않은 채로 다시 인쇄한다.
      if (i !== 2) await p.evaluate(() => dispatchEvent(new Event('afterprint')));
    }
    t.deepEqual(await p.evaluate(() => seen), Array(3).fill('보고,false,white,true'));
    t.equal(await now(), '보고.txt - BetterMS,true,sepia,0');
    // 준비가 길어지면 알리고, 준비하는 동안 또 눌러도 한 번만 인쇄한다.
    await view(p, v => { const was = v.print; v.print = async () => { await new Promise(r => setTimeout(r, 700)); return was(); }; });
    await p.keyboard.press('Control+p'); await p.keyboard.press('Control+p');
    await t.until(p, () => /준비하는 중/.test(document.querySelector('#toasts').innerText));
    await t.until(p, () => seen.length === 4);
    await p.waitForTimeout(400);
    t.equal(await p.evaluate(() => seen.length), 4);
    t.equal(await p.locator('#toasts').innerText(), '');
  },
};
