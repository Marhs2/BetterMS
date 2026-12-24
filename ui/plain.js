// 쪽 배치가 필요 없는 문서: 텍스트, 이미지, PDF.
import { $, esc, icon, clamp, zoomStop } from '/base.js';
import { frame } from '/frame.js';
import { domFind } from '/find.js';

/** 긴 글은 200줄씩 나눠 화면 밖은 배치하지 않는다. */
function blocks(t) {
  const o = [];
  for (let a = 0; a < t.length;) {
    let b = a;
    for (let i = 0; i < 200 && b >= 0 && b < t.length; i++) { b = t.indexOf('\n', b); if (b >= 0) b++; }
    if (b < 0) b = t.length;
    o.push(`<div>${esc(t.slice(a, b))}</div>`);
    a = b;
  }
  return o.join('');
}

export function textView(el, v) {
  el.innerHTML = `<div class="scroll" tabindex="0"><pre class="txt">${blocks(v.text)}</pre></div>
    <div class="dock"><button class="ib out" aria-label="축소" title="축소 (Ctrl+-)">${icon('minus')}</button><button class="z" title="원래 크기 (Ctrl+0)">100%</button><button class="ib in" aria-label="확대" title="확대 (Ctrl++)">${icon('plus')}</button></div>`;
  const sc = $('.scroll', el), pre = $('.txt', el);
  let z = 1;
  const setZoom = to => {
    const at = sc.scrollTop / Math.max(1, sc.scrollHeight);
    z = clamp(to, .5, 4);
    pre.style.fontSize = 14.5 * z + 'px';
    $('.z', el).textContent = Math.round(z * 100) + '%';
    sc.scrollTop = at * sc.scrollHeight;
  };
  const view = {
    sc, root: pre, el,
    zoom: d => setZoom(d ? zoomStop(z, d) : 1), zoomBy: k => setZoom(z * k),
    focus: () => sc.focus({ preventScroll: true }),
    state: () => ({ z, y: sc.scrollTop }),
    restore: s => { setZoom(s.z); sc.scrollTop = s.y; },
    away: () => sc.scrollTop > sc.clientHeight, top: () => { sc.scrollTop = 0; },
    print: () => ({ css: '@page{size:A4;margin:18mm}', html: `<pre class="txt">${esc(v.text)}</pre>` }),
  };
  view.find = domFind(view, () => [pre], () => '');
  $('.in', el).onclick = () => view.zoom(1);
  $('.out', el).onclick = () => view.zoom(-1);
  $('.z', el).onclick = () => view.zoom(0);
  return view;
}

export async function imageView(el, v) {
  const img = new Image();
  img.className = 'pic';
  img.alt = v.name;
  img.src = `/m/${v.id}/file`;
  await img.decode().catch(() => { throw Error('이미지가 손상되어 표시할 수 없습니다.'); });
  const w = img.naturalWidth || 800, h = img.naturalHeight || 600;
  const view = await frame(el, {
    fit: 'page', unit: '그림',
    body: root => {
      root.style.cssText += `;width:${w}px;height:${h}px`;
      root.append(img);
      return { w, h, tops: [0] };
    },
  });
  $('.dock .n', el).outerHTML = `<span class="n">${w} × ${h}</span>`;
  view.goto = null;
  view.print = () => ({ css: `@page{size:A4 ${w > h ? 'landscape' : 'portrait'};margin:10mm}`, html: `<img class="pic" src="${img.src}" alt="">` });
  return view;
}

/** PDF는 WebView2에 들어 있는 뷰어가 맡는다. 확대·찾기·인쇄 단추도 그 안에 있다. */
export function pdfView(el, v) {
  el.innerHTML = `<iframe src="/m/${v.id}/file.pdf" title="${esc(v.name)}"></iframe>`;
  return { focus: () => $('iframe', el).focus() };
}
