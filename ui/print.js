// 인쇄와 PDF 저장 (Ctrl+P). 화면마다 종이에 맞는 쪽을 따로 만들고, 창은 WebView2의 인쇄 창을 쓴다.
import { $, toast } from '/base.js';

/** view.print() → { css, html | node }. css에는 @page 크기를 적는다. */
export async function print(d) {
  const box = $('#print'), title = document.title;
  let job;
  try { job = await d.view.print(); } catch (e) { return toast(`인쇄할 쪽을 만들지 못했습니다: ${e.message}`); }
  if (!job) return;
  box.innerHTML = `<style>${job.css}</style>`;
  if (job.node) box.append(job.node); else box.insertAdjacentHTML('beforeend', job.html);
  // PDF로 저장할 때 파일 이름이 된다.
  document.title = d.name.replace(/\.[^.]+$/, '');
  await Promise.all([...box.querySelectorAll('img')].map(i => i.decode().catch(() => {})));
  addEventListener('afterprint', () => { box.innerHTML = ''; document.title = title; }, { once: true });
  window.print();
}
