//! 글에서 찾기. 대소문자, 풀어 쓴 한글(Mac에서 온 문서), 글자에 얹은 부호, 보이지 않는 글자를 가리지 않는다. 규칙은 지금 앱(ui/find.js)과 같다.

use icu_normalizer::ComposingNormalizerBorrowed;
use std::borrow::Cow;

/// 찾을 말과 찾는 방법
#[derive(Clone, Default, PartialEq)]
pub struct Need { pub q: String, /** 대소문자를 가린다. */ pub exact: bool, /** 낱말 전체가 같을 때만 */ pub word: bool }

pub struct Finder { q: String, exact: bool, word: bool }

/// 앞 글자에 붙는 것: 부호, 풀어 쓴 한글의 가운뎃소리와 끝소리
fn joins(c: char) -> bool { matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}' | '\u{1160}'..='\u{11ff}' | '\u{d7b0}'..='\u{d7fb}') }
fn unseen(c: char) -> bool { matches!(c, '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}') }

/// 견주기 좋게 고른 글과, 길이가 달라진 곳마다 (고른 글의 자리, 원래 자리)
fn smooth(s: &str, exact: bool) -> (Cow<'_, str>, Vec<(usize, usize)>) {
    if s.is_ascii() { return (if exact || !s.bytes().any(|b| b.is_ascii_uppercase()) { s.into() } else { s.to_ascii_lowercase().into() }, vec![]) }
    let (mut out, mut map) = (String::with_capacity(s.len()), vec![]);
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let was = out.len();
        let mut end = i + c.len_utf8();
        let first = map.len();
        // 한 덩어리의 가운데에서 시작하거나 끝나는 결과는 덩어리의 끝으로 본다.
        let mut one = |c: char| { if out.len() > was { map.push((out.len(), usize::MAX)) } out.push(c) };
        let mut put = |c: char| if exact { one(c) } else { c.to_lowercase().for_each(&mut one) };
        if it.peek().is_some_and(|n| joins(n.1)) && !unseen(c) {
            while let Some(n) = it.next_if(|n| joins(n.1)) { end = n.0 + n.1.len_utf8() }
            ComposingNormalizerBorrowed::new_nfc().normalize(&s[i..end]).chars().for_each(put);
        } else if !unseen(c) { put(if c == '\u{a0}' { ' ' } else { c }) }
        for m in &mut map[first..] { m.1 = end }
        if map.len() > first || out.len() - was != end - i { map.push((out.len(), end)) }
    }
    (out.into(), map)
}
fn back(map: &[(usize, usize)], i: usize) -> u32 { (match map.partition_point(|m| m.0 <= i) { 0 => i, k => map[k - 1].1 + i - map[k - 1].0 }) as u32 }

impl Finder {
    /// 찾을 것이 없으면 없다.
    pub fn new(n: &Need) -> Option<Finder> { let q = smooth(&n.q, n.exact).0.into_owned(); (!q.is_empty()).then_some(Finder { q, exact: n.exact, word: n.word }) }
    /// 찾은 자리의 처음과 끝을 차례로 준다. `f`가 거짓을 주면 멈춘다.
    fn each(&self, text: &str, mut f: impl FnMut(u32, u32) -> bool) {
        if text.is_ascii() && !self.q.is_ascii() { return }
        let (t, map) = smooth(text, self.exact);
        let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        for (i, _) in t.match_indices(&self.q) {
            let e = i + self.q.len();
            if self.word && (letter(t[..i].chars().next_back()) || letter(t[e..].chars().next())) { continue }
            let (a, b) = (back(&map, i), back(&map, e));
            if a < b && !f(a, b) { return }
        }
    }
    pub fn all(&self, text: &str) -> Vec<(u32, u32)> { let mut o = vec![]; self.each(text, |a, b| { o.push((a, b)); true }); o }
    /// 찾은 곳을 모두 `new`로 바꾼 글. 찾는 것이 없으면 없다.
    pub fn swap(&self, text: &str, new: &str) -> Option<String> {
        let l = self.all(text);
        let mut o = text.to_string();
        for (a, b) in l.iter().rev() { o.replace_range(*a as usize..*b as usize, new) }
        (!l.is_empty()).then_some(o)
    }
    pub fn first(&self, text: &str) -> Option<(u32, u32)> { let mut o = None; self.each(text, |a, b| { o = Some((a, b)); false }); o }
}

/// 찾은 자리의 앞뒤 문장과 그 안에서 찾은 글자의 자리
pub fn around(text: &str, (a, b): (u32, u32)) -> (String, [usize; 2]) {
    let (a, b) = (a as usize, b as usize);
    let from = text[..a].char_indices().rev().take(30).take_while(|c| c.1 != '\n').last().map_or(a, |c| c.0);
    let to = text[b..].char_indices().take(60).take_while(|c| c.1 != '\n').last().map_or(b, |c| b + c.0 + c.1.len_utf8());
    // 한 줄로 보이게 바꾸되 길이는 그대로 둔다.
    (text[from..to].replace(['\n', '\t', '\r'], " "), [a - from, b - from])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all<'a>(t: &'a str, q: &str, exact: bool, word: bool) -> Vec<&'a str> { Finder::new(&Need { q: q.into(), exact, word }).map_or(vec![], |f| f.all(t).into_iter().map(|(a, b)| &t[a as usize..b as usize]).collect()) }

    #[test]
    fn letters_match_however_they_are_written() {
        // 풀어 쓴 한글과 부호, 줄 바꿈 자리 표시, 붙임 빈칸
        assert_eq!(all("앞 \u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} 뒤", "한글", false, false), ["\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}"]);
        assert_eq!(all("한글", "\u{1112}\u{1161}\u{11ab}", false, false), ["한"]);
        assert_eq!(all("가 cafe\u{301}!", "CAFÉ", false, false), ["cafe\u{301}"]);
        assert_eq!(all("가 보\u{ad}고\u{a0}서", "고 서", false, false), ["고\u{a0}서"]);
        assert_eq!(all("가İx나", "i", false, false), ["İ"]);
        assert_eq!(all("가İx나", "x나", false, false), ["x나"]);
        assert_eq!(all("각\u{302}x", "x", false, false), ["x"]);
        assert_eq!(all("가İ", "\u{307}", false, false), [""; 0]);
        assert_eq!(all("가\u{200b}", "\u{200b}", false, false), [""; 0]);
    }

    #[test]
    fn every_place_is_swapped() {
        let f = Finder::new(&Need { q: "ab".into(), ..Default::default() }).unwrap();
        assert_eq!((f.swap("Ab가ab", "ab!"), f.swap("가", "x")), (Some("ab!가ab!".into()), None));
    }

    #[test]
    fn case_and_whole_words() {
        assert_eq!(all("Word word 단어", "word", false, false), ["Word", "word"]);
        assert_eq!(all("Word word 단어", "word", true, false), ["word"]);
        assert_eq!(all("보고서 보고, 보고_1 (보고)", "보고", false, true), ["보고", "보고"]);
        assert_eq!(around("첫 줄\n앞 보고 뒤\n끝", (12, 18)), ("앞 보고 뒤".into(), [4, 10]));
    }
}
