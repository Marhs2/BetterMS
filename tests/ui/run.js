// 화면 시험. `cargo build --example serve` 뒤에 `node tests/ui/run.js [이름…]`. playwright와 Chromium이 필요하다.
// PDF 뷰어까지 있는 온전한 브라우저를 쓴다.
// tests/ui/<이름>.js마다 { '하는 일': async t => … }를 내보낸다. 시험마다 새 브라우저 화면에서 돌아 서로 영향이 없다.
const { chromium } = require('playwright');
const { spawn } = require('child_process');
const fs = require('fs'), os = require('os'), path = require('path'), assert = require('assert');

const root = path.resolve(__dirname, '../..'), exe = path.join(process.env.CARGO_TARGET_DIR ?? path.join(root, 'target'), 'debug/examples/serve');
const only = process.argv.slice(2);

(async () => {
  const server = spawn(exe, ['0']);
  const url = await new Promise(r => server.stdout.once('data', d => r(String(d).trim())));
  const browser = await chromium.launch({ channel: process.env.CI ? 'chrome' : 'chromium' });
  const jobs = [];
  for (const f of fs.readdirSync(__dirname).filter(f => f.endsWith('.js') && f !== 'run.js' && (!only.length || only.includes(f.slice(0, -3)))))
    for (const [name, run] of Object.entries(require(path.join(__dirname, f)))) jobs.push({ name: `${f.slice(0, -3)}: ${name}`, run });
  let bad = 0;
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let j; (j = jobs.shift());) {
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bms-')), ctx = await browser.newContext({ viewport: { width: 1280, height: 820 } }), errors = [];
      ctx.setDefaultTimeout(8000);
      const t = {
        ...assert, assert, ctx, dir,
        /** 시험 문서의 경로 */
        sample: n => path.join(root, 'tests/samples', n),
        /** 임시 파일을 만든다 */
        file: (n, text) => { const p = path.join(dir, n); fs.writeFileSync(p, text); return p; },
        /** 문서를 연 새 화면. 첫 문서가 다 그려질 때까지 기다린다. */
        async open(...files) {
          const p = await ctx.newPage();
          p.on('pageerror', e => errors.push(e.stack ?? e.message));
          await p.goto(url + '/?' + files.map(f => 'open=' + encodeURIComponent(f)).join('&'));
          if (files.length) await p.waitForFunction(() => document.querySelector('.view.cur > :not(.wait)'));
          await p.waitForTimeout(350);
          return p;
        },
        /** 조건이 참이 될 때까지 기다린다 */
        until: (p, f, a) => p.waitForFunction(f, a),
      };
      const from = Date.now();
      try {
        await j.run(t);
        assert.deepEqual(errors, []);
        console.log(`통과 ${j.name} (${Date.now() - from}ms)`);
      } catch (e) {
        bad++;
        console.log(`실패 ${j.name}\n  ${e.stack}\n  ${errors.join('\n  ')}`);
      }
      await ctx.close();
      fs.rmSync(dir, { recursive: true });
    }
  }));
  await browser.close();
  server.kill();
  process.exit(bad ? 1 : 0);
})();
