//! 이름으로 찾기: 초성(ㅂㄱㅅ), 쓰는 중인 글자(보곳), 한/영을 잘못 두고 친 글자(qhrhtj), 순서가 바뀐 낱말, 건너뛴 글자. 규칙은 지금 앱(ui/match.js)과 같다.
//!
//! 글자를 두벌식 자판의 글쇠로 풀어 견주면 앞의 셋이 한 번에 풀린다: 보고서 → qhrhtj, 보곳 → qhrht

const JAMO: &str = "r R rt s sw sg e E f fr fa fq ft fx fv fg a q Q qt t T d w W c z x v g k o i O j p u P h hk ho hl y n nj np nl b m ml l";
const CHO: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const JONG: &str = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";

fn jamo(c: char) -> &'static str { (c as usize).checked_sub(0x3131).and_then(|n| JAMO.split(' ').nth(n)).unwrap_or("") }

fn keys(c: char) -> String {
    let at = |s: &'static str, n: u32| jamo(s.chars().nth(n as usize).unwrap());
    match c as u32 {
        n @ 0xac00..=0xd7a3 => { let n = n - 0xac00; format!("{}{}{}", at(CHO, n / 588), JAMO.split(' ').nth(30 + (n % 588 / 28) as usize).unwrap(), at(JONG, n % 28)) }
        _ => Some(jamo(c)).filter(|k| !k.is_empty()).map_or_else(|| c.to_string(), String::from),
    }
}

fn edge(t: &[char], i: usize) -> bool { i == 0 || t[i - 1].is_whitespace() || "_()[]./\\·,-".contains(t[i - 1]) }

/// 낱말 하나를 찾은 점수
fn word(q: &[char], t: &[char]) -> Option<i32> {
    let each: Vec<String> = t.iter().map(|c| keys(*c)).collect();
    let typed: String = q.iter().map(|c| keys(*c)).collect();
    let latin = !q.iter().any(|c| matches!(c, 'ㄱ'..='힣'));
    // 초성이 섞였으면 이름도 글자마다 첫 글쇠만 본다. 입력기가 겹받침으로 묶은 ㄳ은 글쇠로 풀리며 ㄱㅅ이 된다.
    let cho = q.iter().any(|c| matches!(c, 'ㄱ'..='ㅎ'));
    let row: Vec<char> = if cho { each.iter().map(|k| k.chars().next().unwrap_or(' ')).collect() } else { t.to_vec() };
    let part: Vec<char> = if cho { typed.chars().collect() } else { q.to_vec() };
    let run = |i: usize| {
        if t[i..].starts_with(q) || cho && row[i..].starts_with(&part) { return true }
        if latin && q.len() < 2 { return false }
        let mut s = String::new();
        for k in &each[i..] { if s.len() >= typed.len() { break } s += k }
        s.starts_with(&typed)
    };
    let hit = (0..t.len()).filter(|i| run(*i)).map(|i| (if i == 0 { 100 } else if edge(t, i) { 85 } else { 60 }) - if latin && !t[i..].starts_with(q) { 25 } else { 0 }).max();
    // 건너뛴 글자는 낱말 첫머리에서 시작할 때만 받아 엉뚱한 결과를 줄인다.
    hit.or_else(|| (part.len() > 1).then(|| (0..t.len()).filter(|i| edge(t, *i) && row[*i] == part[0]).find_map(|i| {
        let (mut n, mut last) = (0, i);
        for (j, c) in row.iter().enumerate().skip(i) { if n < part.len() && *c == part[n] { n += 1; last = j } }
        let far = last - i;
        (n == part.len() && far < n * 3).then(|| 40 - far as i32 + n as i32)
    }))?)
}

/// 맞으면 점수. 낱말마다 `name`에서, 없으면 `sub`(폴더 등)에서 찾는다.
pub fn seek(query: &str, name: &str, sub: &str) -> Option<i32> {
    let list = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    let (t, u, q) = (list(name), list(sub), query.to_lowercase());
    let (mut sum, mut n) = (0, 0);
    for q in q.split_whitespace() {
        let q: Vec<char> = q.chars().collect();
        sum += word(&q, &t).or_else(|| word(&q, &u).map(|_| 20))?;
        n += 1;
    }
    // 짧은 이름이 조금 앞선다. 길이가 비슷하면 점수도 같아 부른 쪽의 차례(최근 순)가 남는다.
    Some(if n > 0 { (sum * 10 / n) - t.len() as i32 / 10 * 2 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::seek;

    #[test]
    fn finds_names_the_way_people_type() {
        for q in ["보고서", "ㅂㄱㅅ", "보곳", "qhrhtj", "운영 보고", "보고 운영", "하운"] { assert!(seek(q, "하반기 운영 보고서.docx", "").is_some(), "{q}") }
        for q in ["매출", "ㅁㅊ", "z", "보고 매출"] { assert!(seek(q, "하반기 운영 보고서.docx", "").is_none(), "{q}") }
        assert!(seek("보고", "보고서.docx", "") > seek("보고", "하반기 보고서.docx", ""));
        assert!(seek("업무", "보고서.docx", "C:\\업무").is_some());
    }
}
