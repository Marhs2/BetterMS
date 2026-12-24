// Markdown을 읽기 모양으로 바꾼다. 문서에서 온 글자는 모두 esc를 거치고, 태그는 여기서 만든 것만 나온다.
// 되풀이 횟수를 정해 둔 식만 써서 일부러 꼬아 만든 글도 금방 끝난다.
// shortcut: 참조 링크([글][이름]), 각주, HTML 태그는 적힌 그대로 보인다. 자주 쓰이면 여기에 더한다.
import { esc } from '/base.js';

const DEEP = 12;
const FENCE = /^ {0,3}(`{3,}|~{3,})([^`]*)$/, HR = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/, HEAD = /^ {0,3}(#{1,6})(?=\s|$)/;
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])( {1,4}(?=\S)| |$)/, QUOTE = /^ {0,3}>/, RULE = /^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?\s*$/;
const INLINE = new RegExp([
  /\\([!-/:-@[-`{-~])/,
  /(`{1,3})(?!`)(.{1,1000}?)(?<!`)\2(?!`)/,
  /<((?:https?:\/\/|mailto:)[^\s<>]{1,1000})>/,
  /(!?)\[((?:[^[\]\\]|\\.|\[[^[\]]{0,200}\]){0,500})\]\(\s{0,9}(?:<([^<>\n]{0,1000})>|([^\s()<>]{0,1000}(?:\([^\s()]{0,200}\)[^\s()<>]{0,500})?))(?:\s{1,9}"[^"]{0,300}"|\s{1,9}'[^']{0,300}')?\s{0,9}\)/,
  /(https?:\/\/[!#-&(-;=?-_a-~]{1,1000})/,
].map(r => r.source).join('|'), 'gs');
const W = String.raw`[\p{L}\p{N}_]`;
const MARKS = [
  [/\*\*\*(?=[^\s*])(.{1,800}?)(?<=[^\s*])\*\*\*/gs, '<strong><em>$1</em></strong>'],
  [/\*\*(?=[^\s*])(.{1,800}?)(?<=\S)\*\*(?!\*)/gs, '<strong>$1</strong>'],
  [RegExp(`(?<!${W})__(?=\\S)(.{1,800}?)(?<=\\S)__(?!${W})`, 'gsu'), '<strong>$1</strong>'],
  [/\*(?=[^\s*])([^*]{1,800}?)(?<=\S)\*/g, '<em>$1</em>'],
  [RegExp(`(?<!${W})_(?=[^\\s_])([^_]{1,800}?)(?<=\\S)_(?!${W})`, 'gu'), '<em>$1</em>'],
  [/~~(?=\S)(.{1,800}?)(?<=\S)~~/gs, '<del>$1</del>'],
  [/&#60;br ?\/?&#62;|\x01/gi, '<br>'],
  [/&#38;(nbsp|amp|lt|gt|quot|copy|middot|#\d{1,6});/g, '&$1;'],
];

/** 이름(제목)을 주소에 쓰는 모양으로. GitHub와 같은 규칙이라 문서 안의 차례 링크가 맞는다. */
const slug = s => s.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').trim().replace(/\s/g, '-');
/** 표의 한 줄을 칸으로 나눈다. */
const cells = l => l.trim().replace(/^\|/, '').replace(/(?<!\\)\|$/, '').split(/(?<!\\)\|/).map(c => c.trim().replaceAll('\\|', '|'));

/** pic(주소) → 보여줘도 되는 그림이면 그 주소, 아니면 null */
export function markdown(src, pic) {
  const ids = new Map();

  function inline(s) {
    const kept = [], put = h => `\0${kept.push(h) - 1}\0`;
    const a = (to, html) => /^(https?:|mailto:|#)/i.test(to) || !/^([a-z][a-z\d+.-]*:|[/\\])/i.test(to) ? `<a href="${esc(to)}" title="${esc(to)}">${html}</a>` : html;
    s = s.replace(INLINE, (all, c, _, code, auto, img, label, u1, u2, bare) => {
      if (c) return put(esc(c));
      if (code) return put(`<code>${esc(code.replaceAll('\n', ' ').replace(/^ (.+) $/, '$1'))}</code>`);
      if (auto) return put(a(auto, esc(auto)));
      if (bare) { const u = bare.replace(/[.,;:!?*_~)\]]{1,9}$/, ''); return put(a(u, esc(u))) + bare.slice(u.length); }
      const to = u1 ?? u2;
      if (!img) return put(a(to, inline(label) || esc(to)));
      const ok = pic(to);
      return put(ok ? `<img src="${esc(ok)}" alt="${esc(label)}">` : a(to, `[그림: ${esc(label || to)}]`));
    });
    s = esc(s);
    for (const [re, to] of MARKS) s = s.replace(re, to);
    return s.replace(/\0(\d+)\0/g, (_, i) => kept[i]);
  }

  /** 문단을 끊고 새로 시작하는 줄인가 */
  const starts = l => FENCE.test(l) || HEAD.test(l) || HR.test(l) || QUOTE.test(l) || /^ {0,3}([-*+]|1[.)]) +\S/.test(l);
  const heading = (n, s) => {
    const html = inline(s), id = slug(html.replace(/<[^>]{0,2000}>/g, '')), k = ids.get(id) ?? 0;
    ids.set(id, k + 1);
    return `<h${n} data-id="${esc(k ? `${id}-${k}` : id)}">${html}</h${n}>`;
  };

  /** tight: 문단을 <p>로 싸지 않는다 (빈 줄 없이 이어진 목록) */
  function blocks(lines, deep, tight) {
    let o = '';
    for (let i = 0; i < lines.length;) {
      const l = lines[i];
      let m;
      if (!l.trim()) i++;
      else if ((m = FENCE.exec(l))) {
        const from = ++i, end = t => { t = t.trim(); return t.length >= m[1].length && t === m[1][0].repeat(t.length); };
        while (i < lines.length && !end(lines[i])) i++;
        o += `<pre><code>${esc(lines.slice(from, i++).join('\n'))}</code></pre>`;
      } else if (/^ {4}/.test(l)) {
        const from = i;
        while (i < lines.length && (/^ {4}/.test(lines[i]) || !lines[i].trim())) i++;
        o += `<pre><code>${esc(lines.slice(from, i).map(t => t.slice(4)).join('\n').trimEnd())}</code></pre>`;
      } else if ((m = HEAD.exec(l))) { o += heading(m[1].length, l.slice(m[0].length).trim().replace(/(^|\s)#{1,99}$/, '')); i++; }
      else if (HR.test(l)) { o += '<hr>'; i++; }
      else if (QUOTE.test(l) && deep < DEEP) {
        const from = i;
        while (i < lines.length && (QUOTE.test(lines[i]) || lines[i].trim() && !starts(lines[i]))) i++;
        o += `<blockquote>${blocks(lines.slice(from, i).map(t => t.replace(/^ {0,3}> ?/, '')), deep + 1)}</blockquote>`;
      } else if ((m = ITEM.exec(l)) && deep < DEEP) {
        const [html, to] = items(lines, i, m[2].at(-1), deep);
        o += html;
        i = to;
      } else if (l.includes('|') && RULE.test(lines[i + 1] ?? '') && lines[i + 1].includes('-') && cells(l).length === cells(lines[i + 1]).length) {
        const at = cells(lines[i + 1]).map(c => /^:.*:$/.test(c) ? 'center' : c.endsWith(':') ? 'right' : '');
        const row = (l, tag) => `<tr>${cells(l).slice(0, at.length).map((c, k) => `<${tag}${at[k] ? ` style="text-align:${at[k]}"` : ''}>${inline(c)}</${tag}>`).join('')}</tr>`;
        o += `<div class="wide"><table><thead>${row(l, 'th')}</thead><tbody>`;
        for (i += 2; i < lines.length && lines[i].trim() && lines[i].includes('|'); i++) o += row(lines[i], 'td');
        o += '</tbody></table></div>';
      } else {
        const text = [];
        let under;
        do text.push(lines[i++]); while (i < lines.length && lines[i].trim() && !(under = /^ {0,3}(=+|-+)\s*$/.exec(lines[i])) && !starts(lines[i]));
        // 줄 끝의 빈칸 두 개나 \는 줄바꿈이다.
        const s = text.map((t, k) => k < text.length - 1 && /( {2}|\\)$/.test(t) ? t.trim().replace(/\\$/, '') + '\x01' : t.trim()).join('\n');
        if (under) { o += heading(under[1][0] === '=' ? 1 : 2, s); i++; }
        else o += tight ? inline(s) : `<p>${inline(s)}</p>`;
      }
    }
    return o;
  }

  /** 목록 하나 → [HTML, 다음 줄] */
  function items(lines, i, kind, deep) {
    const list = [], first = parseInt(lines[i].trim());
    let loose = false;
    for (let m; i < lines.length && (m = ITEM.exec(lines[i])) && m[2].at(-1) === kind && !HR.test(lines[i]);) {
      const pad = m[0].length, body = [lines[i++].slice(pad)];
      while (i < lines.length) {
        const t = lines[i], ind = t.length - t.trimStart().length;
        if (!t.trim()) {
          let j = i;
          while (j < lines.length && !lines[j].trim()) j++;
          const deeper = /^ {2}/.test(lines[j] ?? '');
          if (deeper || ITEM.exec(lines[j] ?? '')?.[2].at(-1) === kind) loose = true;
          i = j;
          if (!deeper) break;
          body.push('');
        } else if (ind >= Math.min(pad, 2)) { body.push(t.slice(Math.min(ind, pad))); i++; }
        else if (starts(t) || ITEM.test(t)) break;
        else { body.push(t); i++; }
      }
      list.push(body);
    }
    const tag = '.)'.includes(kind) ? 'ol' : 'ul';
    return [`<${tag}${tag === 'ol' && first !== 1 ? ` start="${first}"` : ''}>${list.map(b => {
      const m = /^\[([ xX])\] /.exec(b[0]);
      if (m) b[0] = b[0].slice(4);
      return `<li${m ? ' class="task"' : ''}>${m ? `<input type="checkbox" disabled${m[1] === ' ' ? '' : ' checked'}>` : ''}${blocks(b, deep + 1, !loose)}</li>`;
    }).join('')}</${tag}>`, i];
  }

  const lines = src.replace(/[\0\x01]/g, '').split('\n').map(l => l.replace(/^[ \t]+/, w => w.replaceAll('\t', '    ')));
  let head = '';
  // 맨 앞의 --- 사이는 문서 정보다.
  const end = lines[0]?.trimEnd() === '---' ? lines.slice(0, 200).findIndex((l, i) => i && l.trimEnd() === '---') : -1;
  if (end > 1) head = `<pre><code>${esc(lines.splice(0, end + 1).slice(1, -1).join('\n'))}</code></pre>`;
  return head + blocks(lines, 0);
}
