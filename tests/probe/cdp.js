// bun cdp.js <식>: 원격 디버깅으로 앱 화면에서 식을 계산해 찍는다.
const list = await (await fetch('http://127.0.0.1:9333/json')).json();
const t = list.find(x => x.type === 'page' && /bms/.test(x.url)) ?? list[0];
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: process.argv[2], awaitPromise: true, returnByValue: true, userGesture: true } }));
const m = await new Promise(r => ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id === 1) r(m); });
console.log(JSON.stringify(m.result?.result?.value ?? m.result));
process.exit(0);
