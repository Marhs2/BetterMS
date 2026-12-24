// 이미지와 PDF: 브라우저가 스스로 그리는 파일.
import { $, esc, api, calm, toast, zoomStop } from '/base.js';
import { frame } from '/frame.js';
import { become } from '/app.js';
import { size } from '/text.js';
export { textView } from '/text.js';

/** 내용까지 읽은 그림. 큰 사진은 미리 풀지 않고 브라우저가 화면에 맞는 크기로만 풀게 한다. */
async function picture(id, name) {
  const img = new Image();
  img.alt = name;
  img.draggable = false;
  img.decoding = 'async';
  img.src = `/m/${id}/file`;
  await new Promise((ok, no) => { img.onload = ok; img.onerror = () => no(Error('이미지가 손상되었거나 지원하지 않는 형식이라 표시할 수 없습니다.')); });
  if (img.naturalWidth * img.naturalHeight < BIG) await img.decode().catch(() => {});
  return img;
}
/** 이보다 화소가 많으면 미리 풀지 않는다. */
const BIG = 3e7;
/** 받다 만 JPEG은 브라우저가 말없이 앞부분만 그린다. 투명할 수 없는 그림의 맨 아래가 투명하면 잘린 것이다. */
function cutOff(img) {
  // shortcut: 3천만 화소가 넘으면 확인하는 데 화면이 멈춰 보지 않는다. 필요해지면 엔진이 파일 구조를 따라가 확인한다.
  if (img.naturalWidth * img.naturalHeight >= BIG) return false;
  const g = Object.assign(document.createElement('canvas'), { width: 8, height: 64 }).getContext('2d', { willReadFrequently: true });
  g.drawImage(img, 0, 0, 8, 64);
  return g.getImageData(4, 63, 1, 1).data[3] === 0;
}

export async function imageView(el, v, d) {
  // 옆 그림으로 넘길 때는 미리 읽어 둔 것을 쓴다.
  const img = v.img ?? await picture(v.id, v.name), w = img.naturalWidth || 800, h = img.naturalHeight || 600;
  img.className = 'pic';
  let turn = 0, root;
  const box = () => turn % 180 ? { w: h, h: w, tops: [0] } : { w, h, tops: [0] };
  const place = () => { const b = box(); root.style.width = b.w + 'px'; root.style.height = b.h + 'px'; img.style.transform = `translate(-50%,-50%) rotate(${turn}deg)`; return b; };
  const view = await frame(el, {
    fit: 'page', unit: '그림', range: [.02, 32],
    body: r => { root = r; img.style.width = w + 'px'; img.style.height = h + 'px'; root.append(img); return place(); },
  });
  const { sc } = view;
  $('.dock .n', el).outerHTML = `<span class="n">${w.toLocaleString()} × ${h.toLocaleString()}</span>`;
  d.info = [['그림 크기', `${w.toLocaleString()} × ${h.toLocaleString()} 픽셀`], ['파일 크기', v.stamp ? size(v.stamp[1]) : '']];
  setTimeout(() => { if (!d.gone && d.id === v.id && (v.torn || /\.jpe?g$/i.test(v.name) && cutOff(img))) toast(`${v.name}: 파일이 잘려 있어 일부만 보입니다. 원본을 다시 받아 보세요`, { key: 'torn' }); }, 300);

  // ───────── 확대·이동 ─────────
  const { zoom, restore, state, resize } = view;
  /** 처음 모습의 배율. 지금 배율이 이와 같으면 창 크기를 따라간다. */
  let kept;
  const whole = () => view.scale() === kept;
  /** 창에 채운다. 작은 그림은 부풀린다. */
  const fill = () => restore({ mode: 'page', x: 0, y: 0 });
  /** 처음 모습: 창에 맞추되 창보다 작은 그림은 부풀리지 않는다. */
  const fit = () => { fill(); if (view.scale() > 1) restore({ z: 1, x: 0, y: 0 }); kept = view.scale(); };
  const real = () => view.scale() !== 1 && (whole() || kept === 1);
  const swap = (x, y) => real() ? view.zoomBy(1 / view.scale(), x, y) : fill();
  const wide = () => sc.scrollWidth > sc.clientWidth + 1;
  const middle = () => { const r = sc.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
  fit();
  new ResizeObserver(() => {
    root.style.setProperty('--z', view.scale());
    img.classList.toggle('sharp', view.scale() > 4);
    sc.classList.toggle('grab', wide() || root.parentNode.offsetHeight + 60 > sc.clientHeight);
  }).observe(root.parentNode);
  sc.addEventListener('dblclick', e => swap(e.clientX, e.clientY));
  // 마우스 휠은 확대, 터치패드의 잘게 들어오는 움직임은 이동이다.
  sc.addEventListener('wheel', e => {
    if (e.ctrlKey || e.shiftKey || e.deltaX || Math.abs(e.deltaY) < 50) return;
    e.preventDefault();
    view.zoomBy(e.deltaY < 0 ? 1.2 : 1 / 1.2, e.clientX, e.clientY);
  }, { passive: false });
  sc.addEventListener('pointerdown', e => {
    if (e.button || e.pointerType === 'touch' || e.offsetX > sc.clientWidth && e.target === sc) return;
    let [x, y] = [e.clientX, e.clientY];
    const move = e => { sc.scrollLeft -= e.clientX - x; sc.scrollTop -= e.clientY - y; [x, y] = [e.clientX, e.clientY]; };
    sc.setPointerCapture(e.pointerId);
    sc.addEventListener('pointermove', move);
    sc.addEventListener('lostpointercapture', () => sc.removeEventListener('pointermove', move), { once: true });
  });

  const rotate = by => {
    turn += by;
    const was = whole();
    view.update(place());
    if (was) fit();
    if (!calm.matches) img.animate([{ transform: `translate(-50%,-50%) rotate(${turn - by}deg)` }, { transform: `translate(-50%,-50%) rotate(${turn}deg)` }], { duration: 240, easing: 'cubic-bezier(.2,.8,.2,1)' });
  };

  // ───────── 같은 폴더의 그림 ─────────
  let going = false;
  /** 같은 탭에서 옆 그림으로 넘긴다. 다음 그림이 다 준비될 때까지 지금 그림을 둔다. */
  const flip = async by => {
    if (going) return;
    going = true;
    try {
      const { files } = await api('folder', { path: d.path }), list = files.filter(f => f.kind === 'image').sort((a, b) => a.name.localeCompare(b.name, 'ko', { numeric: true }));
      for (let i = list.findIndex(f => f.path === d.path) + by; ; i += by) {
        if (!list[i]) return toast(by > 0 ? '폴더의 마지막 그림입니다' : '폴더의 첫 그림입니다', { key: 'neighbor', ms: 1800 });
        let next;
        try {
          next = await api('open', { path: list[i].path });
          next.img = await picture(next.id, next.name);
        } catch {
          if (next) api('close', { id: next.id }).catch(() => {});
          toast(`${list[i].name}: 열 수 없어 건너뛰었습니다`, { key: 'skip' });
          continue;
        }
        if (d.gone) return void api('close', { id: next.id }).catch(() => {});
        return await become(d, next, by < 0);
      }
    } catch (e) { toast(e.message); } finally { going = false; }
  };
  const copy = async () => {
    const c = document.createElement('canvas'), b = box(), g = c.getContext('2d');
    [c.width, c.height] = [b.w, b.h];
    g.translate(b.w / 2, b.h / 2);
    g.rotate(turn * Math.PI / 180);
    g.drawImage(img, -w / 2, -h / 2, w, h);
    const png = new Promise((ok, no) => c.toBlob(b => b ? ok(b) : no(Error()), 'image/png'));
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]).then(() => toast('그림을 복사했습니다', { key: 'copy', ms: 1800 }), () => toast('그림을 클립보드에 복사하지 못했습니다', { key: 'copy' }));
  };
  // 단추에 초점이 있어도 듣는다. 확대해서 옆으로 움직일 수 있으면 방향키는 이동이다.
  el.onkeydown = e => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key], mod = e.ctrlKey || e.metaKey;
    if (by && !mod && !e.altKey && !e.shiftKey && !wide()) flip(by);
    else if (mod && !e.shiftKey && e.code === 'KeyC' && getSelection().isCollapsed) copy();
    else return;
    e.preventDefault();
  };

  const commands = () => [
    { name: '다음 그림', run: () => flip(1) },
    { name: '이전 그림', run: () => flip(-1) },
    { name: '왼쪽으로 돌리기', key: 'Ctrl+[', run: () => rotate(-90) },
    { name: '오른쪽으로 돌리기', key: 'Ctrl+]', run: () => rotate(90) },
    { name: '그림 복사', run: copy },
  ];
  return Object.assign(view, {
    goto: null,
    resize: () => { if (sc.clientWidth) whole() ? fit() : resize(); },
    // 공용 단계는 400%에서 끝난다. 그림은 픽셀이 보일 때까지 더 키운다.
    zoom: by => { const z = view.scale(); by && zoomStop(z, by) === z || z > 4 ? by ? view.zoomBy(by > 0 ? 1.5 : 1 / 1.5, ...middle()) : zoom(0) : zoom(by); },
    commands,
    menu: () => {
      const keys = { '다음 그림': '→', '이전 그림': '←', '그림 복사': 'Ctrl+C' };
      const list = commands().map(c => ({ ...c, key: c.key ?? keys[c.name] }));
      return [list[4], null, { name: real() ? '실제 크기로 보기' : '창에 맞춰 보기', run: () => swap(...middle()) }, list[2], list[3], null, list[0], list[1]];
    },
    keys: [['← / →', '이전 / 다음 그림'], ['마우스 휠', '확대와 축소'], ['끌기', '확대한 그림 옮기기'], ['두 번 누르기', '창에 맞춤 / 실제 크기'], ['Ctrl+C', '그림 복사']],
    // 보통 모습 그대로면 남기지 않는다. 사진을 넘겨 보는 동안 다른 문서의 자리가 밀려나지 않는다.
    state: () => turn % 360 || !whole() || d.state ? { ...state(), turn, whole: whole() } : null,
    restore: s => { turn = s.turn ?? 0; view.update(place()); fit(); if (!s.whole) restore(s); },
    print: () => { const b = box(); return { css: `@page{size:A4 ${b.w > b.h ? 'landscape' : 'portrait'};margin:10mm}`, html: `<div class="photo"><img src="${img.src}" alt="" style="rotate:${turn}deg${turn % 180 ? ';max-width:100vh;max-height:100vw' : ''}"></div>` }; },
  });
}

/** PDF는 WebView2에 들어 있는 뷰어가 맡는다. 확대·찾기 단추도 그 안에 있다. */
export function pdfView(el, v) {
  el.innerHTML = `<iframe src="/m/${v.id}/file.pdf" title="${esc(v.name)}"></iframe>`;
  const f = $('iframe', el);
  return {
    focus: () => f.focus(),
    // 인쇄할 쪽은 뷰어가 만든다.
    print: () => { f.focus(); f.contentWindow.print(); },
    keys: [['Ctrl+F', 'PDF 안에서 찾기 (PDF를 누른 뒤)'], ['탭 클릭', 'PDF를 누른 뒤 앱 단축키 다시 쓰기']],
  };
}
