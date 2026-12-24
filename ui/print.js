// 인쇄와 PDF 저장 (Ctrl+P). 화면마다 종이에 맞는 쪽을 따로 만들고, 창은 WebView2의 인쇄 창을 쓴다.
import { $, toast } from '/base.js';

const box = $('#print'), root = document.documentElement;
/** 인쇄가 끝나면 되돌릴 일. 준비 중이거나 인쇄 창이 떠 있는 동안에만 있다. */
let undo = null, busy = false;
function clean() {
  box.replaceChildren();
  undo?.();
  undo = null;
}
// 인쇄하든 취소하든 온다.
addEventListener('afterprint', clean);

const shut = key => $(`#toasts [data-key="${key}"]:not([inert]) .x`)?.click();
/** 그림은 화면 밖에 있으면 읽지 않는 것들까지 미리 읽는다. */
function pictures() {
  const urls = new Set();
  for (const e of box.querySelectorAll('img, image')) { e.loading &&= 'eager'; urls.add(e.getAttribute('src') ?? e.getAttribute('href')); }
  for (const e of box.querySelectorAll('[style*="url("]')) for (const m of e.getAttribute('style').matchAll(/url\(["']?([^"')]+)/g)) urls.add(m[1]);
  return Promise.all([...urls].filter(u => u && u[0] !== '#').map(u => { const i = new Image(); i.src = u; return i.decode().catch(() => {}); }));
}

/** view.print(sure) → { css, html | node }. css에는 @page 크기를 적는다. 스스로 인쇄했거나 그만두면 아무것도 주지 않는다. */
export async function print(d, sure) {
  if (busy) return;
  busy = true;
  clean();
  const slow = setTimeout(() => toast('인쇄할 쪽을 준비하는 중입니다', { key: 'print-wait', ms: 60000 }), 300);
  try {
    const job = await d.view.print(sure);
    if (!job || d.gone) return;
    box.innerHTML = `<style>${job.css}</style>`;
    if (job.node) box.append(job.node); else box.insertAdjacentHTML('beforeend', job.html);
    await Promise.all([pictures(), ...[...document.fonts].map(f => f.load().catch(() => {}))]);
    if (d.gone) return clean();
    // 문서 이름이 PDF로 저장할 때의 파일 이름이 된다. 어두운 화면과 종이 색은 종이에 옮기지 않는다.
    const was = { title: document.title, dark: root.classList.contains('dark'), tone: root.dataset.tone };
    undo = () => {
      if (document.title === name) document.title = was.title;
      root.classList.toggle('dark', was.dark);
      root.dataset.tone = was.tone;
    };
    const name = d.name.replace(/\.[^.]+$/, '');
    document.title = name;
    root.classList.remove('dark');
    root.dataset.tone = 'white';
    clearTimeout(slow);
    shut('print-wait');
    window.print();
  } catch (e) {
    clean();
    toast(`인쇄할 쪽을 만들지 못했습니다: ${e.message}`, { key: 'print' });
  } finally {
    clearTimeout(slow);
    shut('print-wait');
    busy = false;
  }
}
