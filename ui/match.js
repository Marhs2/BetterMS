// 이름으로 찾기: 초성(ㅂㄱㅅ), 쓰는 중인 글자(보곳), 한/영을 잘못 두고 친 글자(qhrhtj), 순서가 바뀐 낱말, 건너뛴 글자. 화면은 모른다.
// 글자를 두벌식 자판의 글쇠로 풀어 견주면 앞의 셋이 한 번에 풀린다: 보고서 → qhrhtj, 보곳 → qhrht
const JAMO = 'r R rt s sw sg e E f fr fa fq ft fx fv fg a q Q qt t T d w W c z x v g k o i O j p u P h hk ho hl y n nj np nl b m ml l'.split(' ');
const CHO = 'ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ', JONG = ' ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ';
const jamo = c => JAMO[c.charCodeAt() - 0x3131] ?? '';
function keys(c) {
  const n = c.charCodeAt() - 0xac00;
  return n >= 0 && n < 11172 ? jamo(CHO[Math.floor(n / 588)]) + JAMO[30 + Math.floor(n % 588 / 28)] + jamo(JONG[n % 28]) : jamo(c) || c;
}
const edge = (t, i) => !i || /[\s_()[\]./\\·,-]/.test(t[i - 1]);

function word(q, t) {
  const each = t.split('').map(keys), typed = q.split('').map(keys).join(''), latin = !/[ㄱ-힣]/.test(q);
  // 초성이 섞였으면 이름도 글자마다 첫 글쇠만 본다. 입력기가 겹받침으로 묶은 ㄳ은 글쇠로 풀리며 ㄱㅅ이 된다.
  const cho = /[ㄱ-ㅎ]/.test(q), part = cho ? typed : q, row = cho ? each.map(k => k[0]) : t;
  /** i번째부터 맞은 글자 수 */
  const run = i => {
    if (t.startsWith(q, i)) return q.length;
    if (cho && row.slice(i, i + typed.length).join('') === typed) return typed.length;
    if (latin && q.length < 2) return 0;
    let s = '', n = i;
    while (s.length < typed.length && n < t.length) s += each[n++];
    return s.startsWith(typed) ? n - i : 0;
  };
  let best = null;
  for (let i = 0; i < t.length; i++) {
    const n = run(i), s = n && (!i ? 100 : edge(t, i) ? 85 : 60) - (latin && !t.startsWith(q, i) ? 25 : 0);
    if (s > (best?.s ?? 0)) best = { s, at: Array.from({ length: n }, (_, k) => i + k) };
  }
  // 건너뛴 글자는 낱말 첫머리에서 시작할 때만 받아 엉뚱한 결과를 줄인다.
  for (let i = 0; !best && part.length > 1 && i < t.length; i++) {
    if (!edge(t, i) || row[i] !== part[0]) continue;
    const at = [];
    for (let j = i; j < t.length && at.length < part.length; j++) if (row[j] === part[at.length]) at.push(j);
    const far = at.at(-1) - i;
    if (at.length === part.length && far < part.length * 3) best = { s: 40 - far + part.length, at };
  }
  return best;
}

/** 맞으면 { s: 점수, at: 맞은 글자의 자리들 }, 아니면 null. 낱말마다 name에서, 없으면 sub(폴더 등)에서 찾는다. */
export function match(query, name, sub = '') {
  const low = name.toLowerCase(), t = low.length === name.length ? low : name, u = sub.toLowerCase(), at = new Set();
  const words = query.normalize('NFC').toLowerCase().split(/\s+/).filter(Boolean);
  let s = 0;
  for (const q of words) {
    const hit = word(q, t);
    if (hit) hit.at.forEach(i => at.add(i));
    else if (!word(q, u)) return null;
    s += hit?.s ?? 20;
  }
  // 짧은 이름이 조금 앞선다. 길이가 비슷하면 점수도 같아 부른 쪽의 차례(최근 순)가 남는다.
  return { s: words.length ? s / words.length - Math.floor(name.length / 10) / 5 : 0, at };
}
