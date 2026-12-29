//! 표의 정렬과 필터, 숨은 행과 열, 틀 고정. 칸은 파일에 적힌 그대로 두고 화면의 줄 차례만 바꾼다. 여기의 행은 모두 파일의 행이다.

use super::{col_name, Axis, Body, Order, Sheet, View};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op { Has, Eq, Gt, Lt, In }
impl Op { pub const ALL: [(Op, &'static str); 5] = [(Op::Has, "포함"), (Op::Eq, "같음"), (Op::Gt, "보다 큼"), (Op::Lt, "보다 작음"), (Op::In, "사이")]; }

/// 조건에 적은 값: 견줄 글자와 숫자
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Term { pub said: String, low: String, n: Option<f64> }

/// 열 하나의 필터
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Rule {
    /// `set`에 든 값을 뺀다. 새로 생긴 값이 뜻밖에 섞이지 않도록 고른 쪽과 뺀 쪽 가운데 적은 쪽을 적는다.
    pub not: bool,
    pub set: Option<HashSet<String>>,
    pub op: Option<(Op, Term, Term)>,
}
impl Rule { pub fn has(&self, x: &str) -> bool { self.set.as_ref().is_none_or(|s| s.contains(x) != self.not) } }

#[derive(Clone, PartialEq, Debug)]
pub struct Table {
    /// 머리글이 첫 행이다.
    pub at: [u32; 4],
    /// 파일이 이미 걸러 둔 열
    pub on: Vec<u32>,
    pub rules: BTreeMap<u32, Rule>,
    /// 정렬한 열과, 큰 것부터인지
    pub sort: Option<(u32, bool)>,
    /// 자료의 끝까지다. 파일이 바뀌어 길어지면 따라 늘린다.
    full: bool,
    /// 아래에 이어지는 자료까지 늘려도 되는가. 파일의 표(엑셀의 "표")는 제자리를 지킨다.
    loose: bool,
}
impl Table {
    pub fn loose(self, loose: bool) -> Table { Table { loose, ..self } }
    pub fn new(at: [u32; 4], on: Vec<u32>, end: u32) -> Table { Table { at: [at[0], at[1], at[2].min(end).max(at[0]), at[3]], on, rules: BTreeMap::new(), sort: None, full: at[2] == end, loose: true } }
    pub fn has(&self, r: u32, c: u32) -> bool { inside(self.at, r, c) }
}

fn inside(g: [u32; 4], r: u32, c: u32) -> bool { (g[0]..=g[2]).contains(&r) && (g[1]..=g[3]).contains(&c) }

/// 시트를 옮겨 다니거나 파일을 다시 읽어도 지키는 것. 탭을 닫으면 잊는다.
#[derive(Clone, PartialEq, Debug)]
pub struct Kept { tables: Vec<Table>, rows_off: BTreeSet<u32>, cols_off: BTreeMap<u32, f64>, /** 파일이 처음부터 숨긴 것과 같다 */ same: [bool; 2] }

/// 행이나 열을 넣거나 뺀 것: 축(0 행, 1 열), 뺐는지, 차례대로 [첫 줄, 줄 수, 그 앞 묶음들의 줄 수]. 첫 줄은 그 줄들이 있는 쪽의 번호다.
#[derive(Clone, serde::Deserialize, Debug)]
pub struct Moved(pub usize, pub bool, pub Vec<[u32; 3]>);
impl Moved {
    /// 한 줄이 옮겨 간 자리. 뺐으면 None
    pub fn one(&self, x: u32) -> Option<u32> {
        let k = self.2.partition_point(|r| if self.1 { r[0] } else { r[0] - r[2] } <= x);
        let Some([a, n, was]) = k.checked_sub(1).map(|k| self.2[k]) else { return Some(x) };
        if self.1 { (x >= a + n).then(|| x - was - n) } else { Some(x + was + n) }
    }
    /// 줄 x 바로 앞의 경계가 옮겨 간 자리
    pub fn edge(&self, x: u32) -> u32 {
        if !self.1 { return x.checked_sub(1).and_then(|x| self.one(x)).map_or(0, |x| x + 1) }
        self.one(x).unwrap_or_else(|| { let r = self.2[self.2.partition_point(|r| r[0] <= x) - 1]; r[0] - r[2] })
    }
    fn span(&self, a: u32, b: u32) -> Option<[u32; 2]> { let (a, b) = (self.one(a).unwrap_or_else(|| self.edge(a)), self.edge(b + 1)); (a < b).then(|| [a, b - 1]) }
}
impl Kept {
    /// 행이나 열을 넣거나 뺀 만큼 자리를 옮긴다. 머리글이 사라진 표는 버린다.
    pub fn moved(&mut self, m: &Moved) {
        let k = m.0;
        self.tables.retain_mut(|t| {
            let Some([a, b]) = m.span(t.at[k], t.at[k + 2]).filter(|_| k == 1 || m.one(t.at[0]).is_some()) else { return false };
            (t.at[k], t.at[k + 2]) = (a, b);
            if k == 1 {
                t.on = t.on.iter().filter_map(|c| m.one(*c)).collect();
                t.rules = std::mem::take(&mut t.rules).into_iter().filter_map(|(c, r)| Some((m.one(c)?, r))).collect();
                t.sort = t.sort.and_then(|(c, d)| Some((m.one(c)?, d)));
            }
            true
        });
        if k == 0 { self.rows_off = self.rows_off.iter().filter_map(|r| m.one(*r)).collect() } else { self.cols_off = self.cols_off.iter().filter_map(|(c, w)| Some((m.one(*c)?, *w))).collect() }
    }
}
impl Order {
    /// 넣은 행은 그 바로 위의 행 아래에 놓는다.
    pub(super) fn moved(&self, m: &Moved) -> Order {
        if m.0 == 1 { return self.clone() }
        let was: Vec<u32> = self.at.iter().filter_map(|r| m.one(*r)).collect();
        let len = m.edge(self.inv.len() as u32).max(was.iter().max().map_or(0, |r| r + 1)).max(if m.1 { 0 } else { m.2.last().map_or(0, |r| r[0] + r[1]) });
        let mut at = Vec::with_capacity(was.len());
        if m.1 { at = was } else {
            let mut seen = vec![false; len as usize];
            for r in &was { seen[*r as usize] = true }
            // 바로 위의 행이 보이지 않으면 바로 아래의 행 위에, 그것도 없으면 끝에 놓는다.
            let mut left: BTreeMap<u32, u32> = m.2.iter().map(|r| (r[0], r[1])).collect();
            let below: HashMap<u32, u32> = m.2.iter().filter(|r| r[0] == 0 || !seen[r[0] as usize - 1]).map(|r| (r[0] + r[1], r[0])).collect();
            for r in was {
                if let Some((a, n)) = below.get(&r).and_then(|a| left.remove_entry(a)) { at.extend(a..a + n) }
                at.push(r);
                if let Some(n) = left.remove(&(r + 1)) { at.extend(r + 1..r + 1 + n) }
            }
            for (a, n) in left { at.extend(a..a + n) }
        }
        let mut inv = vec![u32::MAX; len as usize];
        for (i, r) in at.iter().enumerate() { inv[*r as usize] = i as u32 }
        Order { at, inv }
    }
}

/// 너비를 잴 글
pub struct Wide { guess: f64, pub text: String, pub look: usize, pub wrap: bool, /** 글 말고 더 드는 폭 */ pub more: f64 }

/// 고른 칸들의 셈
pub struct Tally { /** 글이 있는 칸 */ pub all: usize, /** 숫자 */ pub n: usize, pub sum: f64, pub lo: f64, pub hi: f64, /** 표시 형식이 모두 같으면 그 스타일과 형식 */ pub kind: Option<(usize, i64)> }

/// `2024-03-01 14:30`, `2024. 3. 1.` → 1900년에서 센 날짜
fn day(s: &str) -> Option<f64> {
    let mut rest = s;
    let mut num = |most: usize, end: &[char]| -> Option<i16> {
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        let v = rest[..n].parse().ok().filter(|_| n <= most)?;
        rest = &rest[n..];
        if !end.is_empty() { rest = rest.strip_prefix(end)?; rest = rest.strip_prefix(' ').unwrap_or(rest) }
        Some(v)
    };
    let sep = ['-', '.', '/'];
    let (y, m, d) = (num(4, &sep).filter(|y| *y > 999)?, num(2, &sep)?, num(2, &[])?);
    let date = jiff::civil::Date::new(y, m.try_into().ok()?, d.try_into().ok()?).ok()?;
    let days = (date - jiff::civil::date(1899, 12, 30)).get_days() as f64;
    let time = rest.strip_prefix('.').unwrap_or(rest).trim();
    if time.is_empty() { return Some(days) }
    let t: Vec<f64> = time.split(':').map(|p| p.parse::<u8>().ok().map(|n| n as f64)).collect::<Option<_>>()?;
    (2..=3).contains(&t.len()).then(|| days + t[0] / 24.0 + t[1] / 1440.0 + t.get(2).unwrap_or(&0.0) / 86400.0)
}

/// 견줄 차례: 빈칸, 기호, 숫자, 한글, 한자, 그 밖의 글자. 대소문자는 끝까지 같을 때만 가린다.
/// shortcut: 윈도우의 한국어 차례를 흉내 낸 것이라 악센트가 붙은 글자는 어긋날 수 있다.
fn ko(s: &str) -> (Vec<(u8, char)>, Vec<bool>) {
    let class = |c: char| match c {
        c if c.is_whitespace() => 0,
        '0'..='9' => 2,
        '가'..='힣' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' => 3,
        '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' => 4,
        c if c.is_alphanumeric() => 5,
        _ => 1,
    };
    (s.chars().map(|c| (class(c), c.to_lowercase().next().unwrap_or(c))).collect(), s.chars().map(char::is_uppercase).collect())
}
pub fn by_text(l: &mut [&str]) { l.sort_by_cached_key(|s| ko(s)) }

/// `B12`, `Sheet2!$B$12`, `'1월 매출'!B12:C20` → (시트 이름, 행, 열)
pub fn address(s: &str) -> Option<(Option<String>, u32, u32)> {
    let s = s.trim();
    let (name, at) = s.rsplit_once('!').map_or((None, s), |(n, a)| (Some(n.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')).unwrap_or(n).replace("''", "'")), a));
    let at = at.split(':').next()?.replace('$', "").to_ascii_uppercase();
    let n = at.bytes().take_while(u8::is_ascii_uppercase).count();
    let c = at[..n].bytes().fold(0u32, |c, b| c.saturating_mul(26).saturating_add((b - b'A') as u32 + 1));
    let r: u32 = at[n..].parse().ok().filter(|_| at[n..].bytes().all(|b| b.is_ascii_digit()))?;
    ((1..=3).contains(&n) && c <= 1 << 14 && (1..=1 << 20).contains(&r)).then(|| (name, r - 1, c - 1))
}

impl Body {
    /// CSV의 첫 줄이 머리글처럼 생겼는가: 모두 채워져 있고, 서로 다르고, 숫자나 날짜가 아니다.
    pub(super) fn titled(&self, end: u32) -> bool {
        let row: Vec<View> = self.row_at(0).map(|i| self.view(i)).collect();
        let all: HashSet<&str> = row.iter().map(|v| v.text.trim()).collect();
        row.len() > 1 && row.len() as u32 == end + 1 && all.len() == row.len() && row.iter().all(|v| v.num.is_none() && !v.mid && !v.text.is_empty() && v.text.chars().count() < 60 && !v.text.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || "().:/+-".contains(c)))
    }
}

impl Sheet {
    /// (행, 열)을 덮은 합친 칸
    pub fn joint(&self, r: u32, c: u32) -> Option<&[u32; 4]> {
        let (l, span) = &*self.joined;
        let a = l.partition_point(|m| m[0] < r.saturating_sub(*span));
        l[a..].iter().take_while(|m| m[0] <= r).find(|m| inside(**m, r, c))
    }
    /// (행, 열)의 값. 합친 칸에 가려진 자리는 합친 칸의 값이다.
    pub fn val(&self, r: u32, c: u32) -> Option<View<'_>> {
        let v = self.at(r, c);
        if v.as_ref().is_some_and(|v| !v.text.is_empty()) || self.joined.0.is_empty() { return v }
        match self.joint(r, c) { Some(m) => self.at(m[0], m[1]), None => v }
    }
    /// 줄 i, 열 c를 덮은 합친 칸이 시작하는 파일의 (행, 열)
    pub fn base(&self, i: u32, c: u32) -> (u32, u32) { let r = self.file(i); self.joint(r, c).map_or((r, c), |m| (m[0], m[1])) }
    fn full(&self, r: u32, c: u32) -> bool { self.val(r, c).is_some_and(|v| !v.text.is_empty()) }

    /// 줄이거나 반올림하지 않은 글. 일반 형식의 긴 수는 화면에서 8.8E+12처럼 줄어 보인다.
    pub fn said<'a>(&self, v: &View<'a>) -> Cow<'a, str> {
        match (v.num, v.raw) {
            (Some(n), raw) if self.fmts.get(v.st) == Some(&0) => match raw { Some(r) if !r.starts_with('=') => r.into(), None => v.text.into(), _ => format!("{n:.14e}").parse::<f64>().map_or(v.text.into(), |n| n.to_string().into()) },
            _ => v.text.into(),
        }
    }

    pub fn term(&self, s: &str, date: bool) -> Term {
        let low = s.trim().to_lowercase();
        let x: String = low.chars().filter(|c| !c.is_whitespace() && !",₩$원".contains(*c)).collect();
        let n = date.then(|| day(&low)).flatten().map(|d| d - if self.d1904 { 1462.0 } else { 0.0 }).or_else(|| match x.strip_suffix('%') { Some(p) => p.parse::<f64>().ok().map(|n| format!("{:.11e}", n / 100.0).parse().unwrap_or(n)), None => x.parse().ok() });
        Term { said: s.into(), low, n: n.filter(|n| n.is_finite()) }
    }
    /// 견줄 때 쓰는 수. CSV의 날짜와 비율은 글자로 오므로 여기서 읽는다.
    pub fn num(&self, v: &View) -> Option<f64> {
        let day = |t: &str| t.len() > 7 && t.as_bytes()[..4].iter().all(u8::is_ascii_digit) && "-./".contains(t.as_bytes()[4] as char);
        v.num.or_else(|| self.csv.as_ref().filter(|_| v.text.ends_with('%') || day(v.text)).and_then(|_| self.term(v.text, true).n))
    }
    pub fn dated(&self, v: &View) -> bool { self.fmts.get(v.st).is_some_and(|f| *f < 0) || v.num.is_none() && !v.text.ends_with('%') }

    fn fits(&self, f: &Rule, v: Option<&View>) -> bool {
        let text = v.map_or("", |v| v.text);
        if !f.has(text) { return false }
        let Some((op, a, b)) = &f.op else { return true };
        // 숫자로 적은 조건은 숫자끼리, 글자로 적은 조건은 글자끼리 견준다.
        let (n, low) = (v.and_then(|v| self.num(v)), text.to_lowercase());
        let less = |a: &Term| match a.n { Some(x) => n.is_some_and(|n| n < x), None => !text.is_empty() && low < a.low };
        let more = |a: &Term| match a.n { Some(x) => n.is_some_and(|n| n > x), None => !text.is_empty() && low > a.low };
        match op {
            Op::Has => low.contains(&a.low),
            Op::Eq => low == a.low || n.is_some() && n == a.n,
            Op::Gt => more(a),
            Op::Lt => less(a),
            Op::In => !text.is_empty() && (a.n.is_none() || n.is_some()) && !less(a) && !more(b),
        }
    }
    /// 이 행이 표의 필터를 모두 지나는가. `but` 열은 빼고 본다.
    pub fn passes(&self, t: &Table, r: u32, but: Option<u32>) -> bool { t.rules.iter().all(|(c, f)| Some(*c) == but || self.fits(f, self.val(r, *c).as_ref())) }

    /// 표의 자료 행을 엑셀과 같은 차례로: 숫자, 글자, 논리값, 빈 칸은 언제나 끝
    fn sorted(&self, t: &Table, (c, down): (u32, bool), gone: &[bool]) -> Vec<u32> {
        let mut words: HashMap<&str, f64> = HashMap::new();
        let mut rows: Vec<(u8, f64, &str, u32)> = (t.at[0] + 1..=t.at[2]).filter(|r| !gone[*r as usize]).map(|r| match self.val(r, c).filter(|v| !v.text.is_empty()) {
            None => (3, 0.0, "", r),
            Some(v) => match self.num(&v) { Some(n) => (0, n, "", r), None => { words.insert(v.text, 0.0); (1 + v.mid as u8, 0.0, v.text, r) } },
        }).collect();
        let mut list: Vec<&str> = words.keys().copied().collect();
        by_text(&mut list);
        for (i, w) in list.into_iter().enumerate() { words.insert(w, i as f64); }
        for r in rows.iter_mut().filter(|r| r.0 == 1 || r.0 == 2) { r.1 = words[r.2] }
        rows.sort_by(|a, b| (a.0 == 3).cmp(&(b.0 == 3)).then_with(|| { let o = a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)); if down { o.reverse() } else { o } }));
        rows.into_iter().map(|r| r.3).collect()
    }

    /// 정렬·필터·숨은 행에 맞춰 화면의 줄 차례를 다시 만든다.
    pub fn arrange(&mut self) { self.line_up(None) }
    /// `old`: 고치기 전의 차례. 칸을 고칠 때마다 다시 정렬하거나 걸러 그 행이 달아나지 않게 한다.
    pub(super) fn line_up(&mut self, old: Option<&Order>) {
        let len = self.ends[0].max(self.rows_off.last().copied().unwrap_or(0)) as usize + 1;
        let mut gone = vec![false; len];
        let some = !self.rows_off.is_empty() || self.tables.iter().any(|t| !t.rules.is_empty() || t.sort.is_some());
        if some {
            for r in &self.rows_off { gone[*r as usize] = true }
            for t in self.tables.iter().filter(|t| !t.rules.is_empty()) {
                for r in t.at[0] + 1..=t.at[2] { if !gone[r as usize] && !self.passes(t, r, None) { gone[r as usize] = true } }
            }
            let (mut at, mut inv, mut r) = (Vec::with_capacity(len), vec![u32::MAX; len], 0);
            if let Some(o) = old.filter(|o| o.inv.len() <= len) {
                at.extend(o.at.iter().copied().chain(o.inv.len() as u32..len as u32));
                for (g, i) in gone.iter_mut().zip(&o.inv) { *g = *i == u32::MAX }
                for g in &mut gone[o.inv.len()..] { *g = false }
                r = len;
            }
            while r < len {
                match self.tables.iter().find(|t| t.sort.is_some() && t.at[0] as usize + 1 == r) {
                    Some(t) => { at.extend(self.sorted(t, t.sort.unwrap(), &gone)); r = t.at[2] as usize + 1 }
                    None => { if !gone[r] { at.push(r as u32) } r += 1 }
                }
            }
            for (i, r) in at.iter().enumerate() { inv[*r as usize] = i as u32 }
            self.order = Some(Arc::new(Order { at, inv }));
        } else { self.order = None }
        let rank = |r: u32| r - gone.iter().take(r as usize).filter(|g| **g).count() as u32;
        self.used = [rank(self.ends[0] + 1).saturating_sub(1), self.ends[1]];
        // 표보다 조금 넓게 빈 칸을 보인다. 끝에 놓인 메모도 볼 수 있어야 한다.
        let (r, c) = self.notes.keys().fold((0, 0), |m, n| (m.0.max(self.shown(n.0).unwrap_or(0)), m.1.max(n.1)));
        self.fig_rows = self.figs.iter().map(|f| if f.at.0 < len as u32 && f.at.1 + f.h <= self.high.size(f.at.0) + 3.0 { self.shown(f.at.0) } else { Some(self.rank(f.at.0)) }).collect();
        let (r, c) = self.figs.iter().zip(&self.fig_rows).fold((r, c), |m, (f, r)| (m.0.max(r.map_or(0, |r| r + (f.h / self.high.size.max(1.0)) as u32 + 3)), m.1.max(f.at.2 + (f.w / self.cols.size.max(1.0)) as u32 + 2)));
        self.count = [(self.used[0].max(r) + 41).clamp(80, 1 << 20), (self.used[1].max(c) + 11).clamp(40, 1 << 14)];
        self.lines = Axis::new(self.high.size, if some { self.high.odd.iter().filter_map(|o| Some((self.shown(o.0)?, o.1))).collect() } else { self.high.odd.iter().map(|o| (o.0, o.1)).collect() });
        // 합친 칸은 보이는 줄만큼만 차지한다. 위쪽 줄이 숨어도 값은 남는다.
        self.merges = if !some { self.joined.0.clone() } else {
            self.joined.0.iter().filter_map(|m| { let (a, b) = ((m[0]..=m[2]).find_map(|r| self.shown(r))?, (m[0]..=m[2]).rev().find_map(|r| self.shown(r))?); Some([a, m[1], b, m[3]]) }).collect()
        };
        self.freeze = [self.fixed_rows(), self.fixed[1]];
    }
    /// 고정한 곳이 창(`room`, 시트의 크기)을 다 덮으면 나머지를 볼 수 없으므로 그쪽은 0이다.
    pub fn held(&self, room: [f64; 2]) -> [u32; 2] {
        let want = [self.fixed_rows(), self.fixed[1]];
        [if self.lines.pos(want[0]) + 3.0 * self.lines.size <= room[1] { want[0] } else { 0 }, if self.cols.pos(want[1]) + self.cols.size <= room[0] { want[1] } else { 0 }]
    }
    /// 고정하기로 한 줄의 수. 정렬하기 전의 차례로 센다.
    pub fn fixed_rows(&self) -> u32 { self.rank(self.fixed[0]) }
    /// 파일의 행 r보다 앞에 있는 보이는 행의 수
    fn rank(&self, r: u32) -> u32 {
        match &self.order { None => r, Some(o) => { let n = (r as usize).min(o.inv.len()); o.inv[..n].iter().filter(|i| **i != u32::MAX).count() as u32 + r - n as u32 } }
    }
    /// 고른 줄보다 위에 있는 줄들을 고정한다. 정렬했더라도 화면에서 위에 있는 수만큼이다.
    pub fn freeze_at(&self, i: u32, c: u32) -> [u32; 2] {
        let (mut r, mut n) = (0, 0);
        while n < i { if self.shown(r).is_some() { n += 1 } r += 1 }
        [r, c]
    }
    /// 파일의 a~b행이 놓인 줄의 처음과 끝
    pub fn span(&self, a: u32, b: u32) -> Option<[u32; 2]> {
        if self.order.is_none() { return Some([a, b]) }
        (a..=b).filter_map(|r| self.shown(r)).fold(None, |t: Option<[u32; 2]>, i| Some(t.map_or([i; 2], |t| [t[0].min(i), t[1].max(i)])))
    }
    /// 파일의 행 r이 숨었으면 그다음에 보이는 줄
    pub fn near(&self, r: u32) -> u32 { (r..=self.ends[0].max(r)).find_map(|r| self.shown(r)).unwrap_or(self.used[0]) }

    /// 파일의 행 r에서 `y`만큼 내려간 자리: (행, 행 안의 자리). 파일에 숨은 행은 높이가 없다.
    pub fn below(&self, mut r: u32, mut y: f64) -> (u32, f64) {
        loop {
            let h = if self.rows_off.contains(&r) { 0.0 } else { self.high.size(r) };
            if y < h || r + 1 >= 1 << 20 { return (r, y) }
            y -= h;
            r += 1;
        }
    }

    // ── 크기와 숨기기 ──

    pub fn size_col(&mut self, new: impl IntoIterator<Item = (u32, f64)>) { self.cols.set(new) }
    /// 다 바꾼 뒤 `arrange`를 불러야 보인다.
    pub fn size_row(&mut self, new: impl IntoIterator<Item = (u32, f64)>) { self.high.set(new) }
    /// 글이 다 보이는 행 높이
    pub fn tall(&self, r: u32) -> f64 { self.row_at(r).map(|i| self.view(i)).filter(|v| !v.text.is_empty()).map(|v| self.height(self.cols.size(v.c), v.s, v.text)).fold(self.high.size, f64::max) }
    /// 열마다 가장 넓어 보이는 글 몇 개. 정확한 폭은 화면에서 잰다.
    pub fn widest(&self, cols: &[u32]) -> BTreeMap<u32, Vec<Wide>> {
        let mut l: BTreeMap<u32, Vec<Wide>> = cols.iter().map(|c| (*c, vec![])).collect();
        let (Some(a), Some(b)) = (cols.first(), cols.last()) else { return l };
        for (i, v) in self.within([0, *a, self.used[0], *b]).filter(|(_, v)| !v.text.is_empty()) {
            let Some(top) = l.get_mut(&v.c) else { continue };
            let (r, k) = (self.file(i), self.look(v.s));
            if self.joint(r, v.c).is_some() { continue }
            let more = (k.pad[0] + k.pad[1]) as f64 + if self.tables.iter().any(|t| t.at[0] == r && t.has(r, v.c)) { 18.0 } else { 0.0 };
            for t in v.text.split('\n') {
                let guess = t.chars().map(|c| if c as u32 > 0x1100 { 1.0 } else { 0.6 }).sum::<f64>() * k.size as f64 + more;
                if top.len() == 12 && top[11].guess >= guess { continue }
                top.insert(top.partition_point(|w| w.guess >= guess), Wide { guess, text: t.chars().take(400).collect(), look: v.s, wrap: k.wrap && v.num.is_none(), more });
                top.truncate(12);
            }
        }
        l
    }
    pub fn hide_cols(&mut self, a: u32, b: u32) {
        let l: Vec<(u32, f64)> = (a..=b).map(|c| (c, self.cols.size(c))).filter(|c| c.1 > 0.0).collect();
        self.cols.set(l.iter().map(|c| (c.0, 0.0)));
        self.cols_off.extend(l);
    }
    pub fn show_cols(&mut self) { let l = std::mem::take(&mut self.cols_off); self.cols.set(l) }
    pub fn show_rows(&mut self) { self.rows_off.clear(); for t in &mut self.tables { t.on.clear() } self.arrange() }

    // ── 표 ──

    pub fn table_at(&self, r: u32, c: u32) -> Option<usize> { self.tables.iter().position(|t| t.has(r, c)) }

    /// 엑셀처럼 빈 행과 빈 열로 둘러싸인 덩어리. 첫 행은 머리글이고 그 위의 제목 줄은 뺀다.
    pub fn region(&self, r: u32, c: u32) -> Option<[u32; 4]> {
        let end = self.ends;
        if self.csv.is_some() { return Some([0, 0, end[0], end[1]]) }
        let [mut a, mut b, mut e, mut f] = [r, c, r, c];
        let row = |r: u32, b: u32, f: u32| (self.from_at(r, b.saturating_sub(1))..self.row_at(r).end).map(|i| self.view(i)).take_while(|v| v.c <= f + 1).any(|v| !v.text.is_empty());
        let col = |c: u32, a: u32, e: u32| (a..=e).any(|r| self.full(r, c));
        if !self.full(r, c) && !row(r, b, f) { return None }
        loop {
            let old = [a, b, e, f];
            while b > 0 && col(b - 1, a, e) { b -= 1 }
            while f < end[1] && col(f + 1, a, e) { f += 1 }
            while a > 0 && row(a - 1, b, f) { a -= 1 }
            while e < end[0] && row(e + 1, b, f) { e += 1 }
            if old == [a, b, e, f] { break }
        }
        let many = |r: u32| (b..=f).filter(|c| self.at(r, *c).is_some_and(|v| !v.text.is_empty())).count();
        let most = (a..=e.min(a + 9)).map(many).max().unwrap_or(0);
        if f > b { while a < e && (many(a) as f64) < (most as f64 * 0.6).max(2.0) { a += 1 } }
        // 바로 아래 붙은 합계 줄은 자료와 섞지 않는다.
        if e > a + 1 && self.total(e) { e -= 1 }
        // 두 줄 머리글은 아래 줄을 쓴다. 세로로 합친 칸의 이름은 `val`이 찾아 준다.
        let first = a;
        for m in self.joined.0.iter().filter(|m| m[0] == first && m[2] - m[0] < 4 && m[2] < e && m[1] >= b && m[3] <= f) { a = a.max(m[2]) }
        Some([a, b, e, f])
    }
    fn total(&self, r: u32) -> bool {
        let t = self.row_at(r).map(|i| self.view(i)).find(|v| !v.text.is_empty()).map(|v| v.text.split_whitespace().collect::<String>().to_lowercase());
        t.is_some_and(|t| ["합계", "총계", "계", "total"].contains(&t.as_str()))
    }
    /// 필터가 걸려야 할 마지막 행. 파일에 적힌 자리 아래로 늘어난 자료와, 빈 행을 사이에 두고 이어지는 같은 표의 자료까지다.
    /// 합계 줄이나 따로 있는 표는 거르지 않는다. 엑셀은 빈 행에서 멈추지만, 그러면 화면 아래쪽이 걸러지지 않은 것을 알기 어렵다.
    pub fn reach(&self, t: &Table) -> u32 {
        let [a, b, mut e, f] = t.at;
        if !t.loose || self.csv.is_some() { return e }
        let next = self.tables.iter().map(|t| t.at).chain(self.pivots.iter().copied()).filter(|x| x[0] > e && x[1] <= f && x[3] >= b).map(|x| x[0]).min();
        let end = next.map_or(self.ends[0], |r| r - 1).min(self.ends[0]);
        let some = |r: u32| (b..=f).any(|c| self.full(r, c));
        while e < end {
            // shortcut: 빈 행이 열 줄 넘게 이어지면 다른 표로 본다.
            let Some(r) = (e + 1..=end.min(e + 11)).find(|r| some(*r)).filter(|r| !self.total(*r)) else { break };
            if r > e + 1 {
                // 숫자가 있던 열에 숫자가 있거나 위에 나온 글이 다시 나오면 같은 표다. 숫자 자리에 글이 있으면 다른 표의 머리글이고, 옆으로 더 넓어도 다른 표다.
                let num = |r: u32, c: u32| self.val(r, c).filter(|v| !v.text.is_empty()).map(|v| self.num(&v).is_some());
                let was = |c: u32| (a + 1..=e).rev().take(50).find_map(|r| num(r, c));
                let l: Vec<(bool, bool)> = (b..=f).filter_map(|c| Some((was(c)?, num(r, c)?))).collect();
                let again = || (b..=f).any(|c| self.val(r, c).is_some_and(|v| !v.text.is_empty() && (a + 1..=e).rev().take(200).any(|r| self.val(r, c).is_some_and(|x| x.text == v.text))));
                if !l.contains(&(true, true)) && !again() || l.contains(&(true, false)) || b > 0 && self.full(r, b - 1) || self.full(r, f + 1) { break }
            }
            e = r;
        }
        e
    }
    /// 표를 `reach`까지 늘린다.
    pub fn stretch(&mut self, t: usize) { let e = self.reach(&self.tables[t]); let end = self.ends[0]; let t = &mut self.tables[t]; if e > t.at[2] { t.at[2] = e; t.full = e == end } }
    /// 필터를 걸 표. 없으면 만들고, 여러 줄을 골랐으면 고른 곳(파일의 행)을 모두 넣는다.
    pub fn sieve(&mut self, r: u32, c: u32, one: bool, sel: [u32; 4]) -> Result<usize, String> {
        let n = self.tables.len();
        let i = self.table(r, c, one)?;
        if i == n && sel[2] > sel[0] && self.csv.is_none() {
            let (at, end) = (self.tables[i].at, self.ends);
            let mut to = [at[0], at[1].min(sel[1]), at[2].max(sel[2].min(end[0])), at[3].max(sel[3].min(end[1]))];
            if to[2] > at[2] && self.total(to[2]) { to[2] -= 1 }
            let clear = |t: &Table| t.at[0] > to[2] || t.at[2] < to[0] || t.at[1] > to[3] || t.at[3] < to[1];
            if self.tables[..i].iter().all(clear) { self.tables[i] = Table::new(to, vec![], end[0]) }
        }
        self.stretch(i);
        Ok(i)
    }
    /// 표 아래에 걸러지지 않는 자료가 더 있는가. 합계 한 줄은 세지 않는다.
    pub fn more(&self, t: usize) -> bool { let [_, b, e, f] = self.tables[t].at; (e + 1..=self.ends[0]).any(|r| !self.total(r) && (b..=f).any(|c| self.full(r, c))) }
    /// 고른 자리의 표. 없으면 둘레를 살펴 새로 만든다. `one`: 한 줄만 골랐으므로 그 줄이 머리글이다.
    pub fn table(&mut self, r: u32, c: u32, one: bool) -> Result<usize, String> {
        if let Some(i) = self.table_at(r, c) { return Ok(i) }
        let good = |g: &[u32; 4]| g[2] > g[0];
        // 제목이나 빈 칸을 고르고 있으면 시트의 첫 표를 쓴다.
        let first = || self.rows[..self.rows.len() - 1].iter().take(200).find_map(|(r, _)| { let k = self.row_at(*r).map(|i| self.view(i)).find(|v| !v.text.is_empty())?; self.region(*r, k.c).filter(|g| good(g) && g[3] > g[1]) });
        let mut at = self.region(r, c).filter(good).or_else(first).ok_or("정렬하거나 거를 표가 없습니다. 표 안의 칸을 고른 뒤 다시 해 주세요.")?;
        if one && r < at[2] { at[0] = r }
        if let Some(i) = self.tables.iter().position(|t| t.at[0] <= at[2] && t.at[2] >= at[0] && t.at[1] <= at[3] && t.at[3] >= at[1]) { return Ok(i) }
        self.tables.push(Table::new(at, vec![], self.ends[0]));
        Ok(self.tables.len() - 1)
    }
    pub fn name(&self, t: usize, c: u32) -> String { self.head_of(self.tables[t].at[0], c) }
    pub fn head_of(&self, r: u32, c: u32) -> String {
        let t = self.val(r, c).map_or(String::new(), |v| v.text.split_whitespace().collect::<Vec<_>>().join(" "));
        if t.is_empty() { format!("{}열", col_name(c)) } else { t }
    }
    /// 정렬할 수 있는지 보고, 보이는 자료 행을 새 차례로 적는다. 숨은 행은 엑셀처럼 제자리에 둔다.
    pub fn order(&self, t: usize, c: u32, down: bool) -> Result<Vec<u32>, String> {
        self.sortable(t)?;
        let gone: Vec<bool> = (0..=self.tables[t].at[2]).map(|r| self.shown(r).is_none()).collect();
        Ok(self.sorted(&self.tables[t], (c, down), &gone))
    }
    fn sortable(&self, t: usize) -> Result<(), String> {
        let [a, _, e, _] = self.tables[t].at;
        if let Some(m) = self.joined.0.iter().find(|m| m[2] > m[0] && m[0] <= e && m[2] > a) {
            return Err(format!("{}{}:{}{} 칸이 여러 행에 걸쳐 병합되어 있어 정렬할 수 없습니다", col_name(m[1]), m[0] + 1, col_name(m[3]), m[2] + 1));
        }
        Ok(())
    }
    /// 보이는 차례만 바꾼다. 같은 정렬을 다시 하면 푼다.
    pub fn sort(&mut self, t: usize, c: u32, down: bool) -> Result<String, String> {
        self.sortable(t)?;
        let [a, _, e, _] = self.tables[t].at;
        // 행을 통째로 옮기므로 같은 행을 쓰는 다른 표의 정렬은 푼다.
        for (i, x) in self.tables.iter_mut().enumerate() { if i != t && x.at[0] < e && x.at[2] > a { x.sort = None } }
        let new = Some((c, down)).filter(|s| self.tables[t].sort != Some(*s));
        self.tables[t].sort = new;
        self.arrange();
        Ok(if new.is_some() { format!("{} {}으로 정렬했습니다", self.name(t, c), if down { "내림차순" } else { "오름차순" }) } else { "정렬을 풀었습니다".into() })
    }
    /// 파일에 저장된 필터가 숨긴 행을 보인다.
    pub fn unhide(&mut self, t: usize) {
        let t = &mut self.tables[t];
        if !std::mem::take(&mut t.on).is_empty() { let at = t.at; self.rows_off.retain(|r| *r <= at[0] || *r > at[2]) }
    }
    /// 표의 필터와 정렬을 푼다.
    pub fn wipe(&mut self, t: usize) { self.tables[t].rules.clear(); self.tables[t].sort = None; self.unhide(t) }
    pub fn dirty(&self) -> bool { self.tables.iter().any(|t| !t.rules.is_empty() || t.sort.is_some() || !t.on.is_empty()) }
    /// 표에서 지금 보이는 자료 행의 수
    pub fn left(&self, t: usize) -> usize { let at = self.tables[t].at; (at[0] + 1..=at[2]).filter(|r| self.shown(*r).is_some()).count() }

    // ── 지키기 ──

    pub fn keep(&self, first: &Kept) -> Kept { Kept { tables: self.tables.clone(), rows_off: self.rows_off.clone(), cols_off: self.cols_off.clone(), same: [self.rows_off == first.rows_off, self.cols_off == first.cols_off] } }
    pub fn first(&self) -> Kept { Kept { tables: vec![], rows_off: self.rows_off.clone(), cols_off: self.cols_off.clone(), same: [true; 2] } }
    /// 파일에 적힌 필터 가운데 아는 조건을 옮겨 온다. 걸러 둔 모습과 조건이 어긋나는 표는 파일의 모습대로 둔다.
    pub(super) fn adopt(&mut self) {
        for (i, l) in std::mem::take(&mut self.filed).into_iter().enumerate() {
            let mut t = self.tables[i].clone();
            for p in l.as_array().into_iter().flatten() {
                let Some(c) = p[0].as_u64().map(|c| c as u32) else { continue };
                if let Some(r) = self.rule_of(&t, c, &p[1]) { t.on.retain(|o| *o != c); t.rules.insert(c, r); }
            }
            let rows = || (t.at[0] + 1..=t.at[2]).filter(|r| !self.passes(&t, *r, None));
            if t.rules.is_empty() || !rows().all(|r| self.rows_off.contains(&r)) { continue }
            if t.on.is_empty() { for r in rows().collect::<Vec<_>>() { self.rows_off.remove(&r); } }
            self.tables[i] = t;
        }
    }
    fn rule_of(&self, t: &Table, c: u32, r: &serde_json::Value) -> Option<Rule> {
        if let Some(l) = r["ops"].as_array() {
            let l: Vec<(&str, &str)> = l.iter().filter_map(|o| Some((o[0].as_str()?, o[1].as_str()?))).collect();
            let term = |s: &str| Some(self.term(s, false)).filter(|t| t.n.is_some());
            let op = match l[..] {
                [("greaterThan", a)] => (Op::Gt, term(a)?, Term::default()),
                [("lessThan", a)] => (Op::Lt, term(a)?, Term::default()),
                [("greaterThanOrEqual", a), ("lessThanOrEqual", b)] if r["and"] == true => (Op::In, term(a)?, term(b)?),
                [("equal", a)] => (Op::Has, self.term(&a.strip_prefix('*')?.strip_suffix('*').filter(|a| !a.is_empty() && !a.contains(['*', '?', '~']))?, false), Term::default()),
                _ => return None,
            };
            return Some(Rule { op: Some(op), ..Rule::default() });
        }
        let mut set: HashSet<String> = r["vals"].as_array()?.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
        if r["blank"] == true { set.insert(String::new()); }
        let days: HashSet<Vec<u32>> = r["dates"].as_array().into_iter().flatten().filter_map(|d| d.as_array().map(|d| d.iter().filter_map(|n| n.as_u64().map(|n| n as u32)).collect())).collect();
        if !days.is_empty() {
            for r in t.at[0] + 1..=t.at[2] {
                let Some(v) = self.val(r, c) else { continue };
                if self.when(&v).is_some_and(|d| (1..=6).any(|n| days.contains(&d[..n]))) { set.insert(v.text.into()); }
            }
        }
        Some(Rule { set: Some(set), ..Rule::default() })
    }
    /// 날짜로 보이는 수의 [년, 월, 일, 시, 분, 초]
    fn when(&self, v: &View) -> Option<[u32; 6]> {
        let n = v.num.filter(|n| self.fmts.get(v.st).is_some_and(|f| *f < 0) && (1.0..2_958_466.0).contains(n))? + if self.d1904 { 1462.0 } else { 0.0 };
        let secs = (n * 86_400.0).round() as i64;
        let d = jiff::civil::date(1899, 12, 30).checked_add(jiff::Span::new().days(secs.div_euclid(86_400))).ok()?;
        let s = secs.rem_euclid(86_400) as u32;
        Some([d.year() as u32, d.month() as u32, d.day() as u32, s / 3600, s / 60 % 60, s % 60])
    }
    /// 파일에 적을 보는 모습: 고정한 곳, 숨은 행과 열, 필터
    pub fn sight(&self) -> serde_json::Value {
        use serde_json::json;
        let filters: Vec<_> = self.tables.iter().map(|t| {
            let cols: Vec<_> = t.rules.iter().filter(|r| *r.1 != Rule::default()).map(|(c, f)| {
                let n = |t: &Term| t.n.map(|n| n.to_string());
                let ops = match f.op.as_ref().filter(|_| f.set.is_none()) {
                    Some((Op::Gt, a, _)) => n(a).map(|a| json!([["greaterThan", a]])),
                    Some((Op::Lt, a, _)) => n(a).map(|a| json!([["lessThan", a]])),
                    Some((Op::In, a, b)) => n(a).zip(n(b)).map(|(a, b)| json!([["greaterThanOrEqual", a], ["lessThanOrEqual", b]])),
                    Some((Op::Has, a, _)) if !a.low.is_empty() && !a.low.contains(['*', '?', '~']) => Some(json!([["equal", format!("*{}*", a.low)]])),
                    _ => None,
                };
                if let Some(o) = ops { let and = o.as_array().map_or(0, Vec::len) > 1; return json!([c, { "ops": o, "and": and }]) }
                // 나머지는 지금 지나는 값을 모두 적는다.
                let (mut vals, mut days, mut blank) = (BTreeSet::new(), BTreeSet::new(), false);
                for r in t.at[0] + 1..=t.at[2] {
                    let v = self.val(r, *c);
                    if !self.fits(f, v.as_ref()) { continue }
                    match v.filter(|v| !v.text.is_empty()) {
                        None => blank = true,
                        Some(v) => match self.when(&v) { Some(d) => { days.insert(if d[3..] == [0; 3] { d[..3].to_vec() } else { d.to_vec() }); } None => { vals.insert(v.text.to_string()); } },
                    }
                }
                let mut o = json!({ "vals": vals, "blank": blank });
                if !days.is_empty() { o["dates"] = json!(days) }
                json!([c, o])
            }).collect();
            json!({ "at": t.at, "cols": cols, "keep": t.on.iter().filter(|c| !t.rules.contains_key(c)).collect::<Vec<_>>() })
        }).collect();
        let len = self.order.as_ref().map_or(0, |o| o.inv.len() as u32);
        json!({ "freeze": self.fixed, "rows": (0..len).filter(|r| self.shown(*r).is_none()).collect::<Vec<_>>(), "cols": self.cols_off.keys().collect::<Vec<_>>(), "filters": filters })
    }
    pub fn back(&mut self, k: &Kept) {
        // 파일이 바뀌었을 수 있으므로 손대지 않은 것은 파일을 따른다.
        if !k.same[0] { self.rows_off = k.rows_off.iter().copied().filter(|r| *r < 1 << 20).collect() }
        if !k.same[1] { self.show_cols(); for c in k.cols_off.keys() { self.hide_cols(*c, *c) } }
        let end = self.ends[0];
        self.tables = k.tables.iter().map(|t| {
            // 조건으로 풀지 못한 채 숨은 행은 필터를 지울 때 함께 보여야 한다.
            let on = self.tables.iter().find(|x| (x.at[0], x.at[1]) == (t.at[0], t.at[1])).filter(|_| t.on.is_empty() && !t.rules.is_empty()).map_or(t.on.clone(), |x| x.on.clone());
            Table { at: [t.at[0], t.at[1], if t.full { end } else { t.at[2].min(end) }.max(t.at[0]), t.at[3]], on, ..t.clone() }
        }).collect();
        self.arrange();
    }

    // ── 셈 ──

    pub fn tally(&self, at: [u32; 4]) -> Tally {
        let mut t = Tally { all: 0, n: 0, sum: 0.0, lo: f64::INFINITY, hi: f64::NEG_INFINITY, kind: None };
        let mut same = true;
        for (_, v) in self.within(at).filter(|(_, v)| !v.text.is_empty() && self.cols.size(v.c) > 0.0) {
            t.all += 1;
            let Some(n) = v.num else { continue };
            (t.n, t.sum, t.lo, t.hi) = (t.n + 1, t.sum + n, t.lo.min(n), t.hi.max(n));
            let f = self.fmts.get(v.st).copied().unwrap_or(0);
            match t.kind { None => t.kind = Some((v.st, f)), Some((_, k)) => same &= k == f }
        }
        if !same { t.kind = None }
        t
    }
    /// 열 하나의 요약: 이름과 [이름, 값]. 걸러진 표에서는 보이는 행만 센다.
    #[allow(clippy::type_complexity)]
    pub fn summary(&self, r: u32, c: u32) -> Option<(String, Vec<(String, String)>, Vec<(String, String)>)> {
        let at = self.table_at(r, c).map(|t| self.tables[t].at).or_else(|| self.region(r, c))?;
        let (mut all, mut nums, mut blank, mut n) = (HashMap::<&str, usize>::new(), vec![], 0usize, 0usize);
        let mut dated = false;
        for r in (at[0] + 1..=at[2]).filter(|r| self.shown(*r).is_some()) {
            let Some(v) = self.val(r, c).filter(|v| !v.text.is_empty()) else { blank += 1; continue };
            n += 1;
            *all.entry(v.text).or_default() += 1;
            if let Some(x) = v.num { nums.push(x); dated |= self.fmts.get(v.st).is_some_and(|f| *f < 0) }
        }
        let num = |n: usize| crate::view::number(n as f64);
        let mut l = vec![("값이 있는 칸".into(), num(n)), ("빈 칸".into(), num(blank)), ("서로 다른 값".into(), num(all.len()))];
        nums.sort_by(f64::total_cmp);
        if !nums.is_empty() && !dated {
            let h = nums.len() / 2;
            l.push(("중앙값".into(), crate::view::number(if nums.len() % 2 == 1 { nums[h] } else { (nums[h - 1] + nums[h]) / 2.0 })));
        }
        let mut top: Vec<(&str, usize)> = all.into_iter().filter(|x| x.1 > 1).collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let top = top.into_iter().take(5).map(|(t, k)| (t.chars().take(80).collect(), format!("{}개 ({}%)", num(k), crate::view::number((k as f64 / n.max(1) as f64 * 1000.0).round() / 10.0)))).collect();
        Some((self.head_of(at[0], c), l, top))
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::Term;

    /// 줄마다의 글을 탭으로 나눠 적은 시트
    fn sheet(rows: &[&str], more: &str) -> Sheet {
        let cell = |c: usize, t: &str| match t.replace(',', "").parse::<f64>() { Ok(n) => format!("[{c},0,\"{t}\",1,{n}]"), _ => format!("[{c},0,\"{t}\",0]") };
        let all: Vec<Vec<&str>> = rows.iter().map(|r| r.split('|').collect()).collect();
        let body: Vec<String> = all.iter().enumerate().map(|(r, l)| format!("[{r},[{}]]", l.iter().enumerate().filter(|t| !t.1.is_empty()).map(|(c, t)| cell(c, t)).collect::<Vec<_>>().join(","))).collect();
        let head = format!("{{\"defW\":60,\"defH\":20,\"grid\":true,\"maxR\":{},\"maxC\":{}{more}}}", rows.len() - 1, all.iter().map(Vec::len).max().unwrap() - 1);
        Sheet::parse(format!("{head}\n[{}]", body.join(",")).as_bytes(), &[Look::default()]).unwrap()
    }
    fn col(s: &Sheet, c: u32) -> Vec<&str> { (0..=s.used[0]).map(|i| s.cell(i, c).map_or("", |v| v.text)).collect() }

    #[test]
    fn order_and_filters_follow_moved_lines() {
        // 2행과 4~5행을 뺀다. 되돌리면 제자리로 온다.
        let (cut, back) = (Moved(0, true, vec![[1, 1, 0], [3, 2, 1]]), Moved(0, false, vec![[1, 1, 0], [3, 2, 1]]));
        assert_eq!([0, 1, 2, 3, 4, 5, 9].map(|r| cut.one(r)), [Some(0), None, Some(1), None, None, Some(2), Some(6)]);
        assert_eq!([0, 1, 2, 6].map(|r| back.one(r)), [Some(0), Some(2), Some(5), Some(9)]);
        assert_eq!([0, 1, 2, 4, 5, 9].map(|r| cut.edge(r)), [0, 1, 1, 2, 2, 6]);
        assert_eq!([0, 1, 2, 6].map(|r| back.edge(r)), [0, 1, 3, 9]);
        let o = Order { at: vec![0, 5, 2], inv: vec![0, u32::MAX, 2, u32::MAX, u32::MAX, 1] };
        let n = o.moved(&cut);
        assert_eq!((&n.at[..], &n.inv[..]), (&[0, 2, 1][..], &[0, 2, 1][..]));
        assert_eq!(n.moved(&back).at, [0, 1, 5, 2, 3, 4]);
        // 위의 행이 걸러져 있으면 아래 행 위에 놓는다.
        assert_eq!(o.moved(&Moved(0, false, vec![[5, 2, 0]])).at, [0, 5, 6, 7, 2]);
        let mut t = Table::new([0, 1, 5, 3], vec![2], 5);
        t.rules.insert(3, Rule::default());
        t.sort = Some((2, true));
        let mut k = Kept { tables: vec![t], rows_off: [1, 4].into(), cols_off: [(3, 9.0)].into(), same: [false; 2] };
        k.moved(&Moved(1, true, vec![[2, 1, 0]]));
        k.moved(&cut);
        let t = &k.tables[0];
        assert_eq!((t.at, &t.on[..], t.sort, t.rules.keys().collect::<Vec<_>>(), k.rows_off.len(), k.cols_off.get(&2)), ([0, 1, 2, 2], &[][..], None, vec![&2], 0, Some(&9.0)));
        k.moved(&Moved(0, true, vec![[0, 1, 0]]));
        assert!(k.tables.is_empty());
    }

    #[test]
    fn sorts_and_filters() {
        let mut s = sheet(&["매출", "지점|금액", "나|30", "가|1,200", "apple|", "가|5", "합계|1,235"], "");
        assert_eq!(s.region(3, 1), Some([1, 0, 5, 1]));
        let t = s.table(3, 1, false).unwrap();
        assert_eq!(s.sort(t, 1, false).unwrap(), "금액 오름차순으로 정렬했습니다");
        assert_eq!(col(&s, 0), ["매출", "지점", "가", "나", "가", "apple", "합계"]);
        assert_eq!((s.file(2), s.shown(2), s.shown(9), s.file(9)), (5, Some(3), Some(9), 9));
        s.sort(t, 0, true).unwrap();
        assert_eq!(col(&s, 0), ["매출", "지점", "apple", "나", "가", "가", "합계"]);
        assert_eq!(s.sort(t, 0, true).unwrap(), "정렬을 풀었습니다");
        // 거르면 줄이 줄고, 합계 줄은 바로 아래로 온다.
        s.tables[t].rules.insert(0, Rule { set: Some(["가".to_string()].into()), ..Rule::default() });
        s.arrange();
        assert_eq!((col(&s, 1), s.left(t), s.shown(2), s.near(2)), (vec!["", "금액", "1,200", "5", "1,235"], 2, None, 2));
        assert_eq!(s.copy([2, 0, 3, 1], Some(1)), "지점\t금액\n가\t1,200\n가\t5");
        assert_eq!(s.find(&crate::find::Finder::new(&crate::find::Need { q: "가".into(), ..Default::default() }).unwrap()).0, [(2, 0), (3, 0)]);
        let more = s.term("100", false);
        s.tables[t].rules.insert(1, Rule { op: Some((Op::Gt, more, Term::default())), ..Rule::default() });
        s.arrange();
        assert_eq!(s.left(t), 1);
        // 시트를 다녀와도 그대로다.
        let first = sheet(&["매출", "지점|금액", "나|30", "가|1,200", "apple|", "가|5", "합계|1,235"], "");
        let mut again = first.clone();
        again.back(&s.keep(&first.first()));
        assert_eq!(col(&again, 1), col(&s, 1));
        s.wipe(t);
        s.arrange();
        assert!(s.used[0] == 6 && !s.dirty());
    }

    /// 빈 행 아래로 이어지는 자료와, 저장한 뒤 늘어난 자료까지 거른다. 합계와 따로 있는 표는 그대로 둔다.
    #[test]
    fn filters_reach_the_end() {
        let on = |rows: &[&str], more: &str, sel: [u32; 4]| { let mut s = sheet(rows, more); let i = s.sieve(sel[0], sel[1], false, sel).unwrap(); (s.tables[i].at, s.more(i)) };
        let one = [1, 0, 1, 0];
        assert_eq!(on(&["지점|금액", "가|1", "나|2", "|", "가|3", "|", "|", "다|4", "합계|10"], "", one), ([0, 0, 7, 1], false));
        assert_eq!(on(&["이름|부서", "가|총무", "나|영업", "|", "다|영업"], "", one), ([0, 0, 4, 1], false));
        // 따로 있는 표: 숫자 자리에 머리글이 있거나 옆으로 더 넓다. 모두 골랐으면 고른 대로 한다.
        let two = ["지점|금액", "가|1", "나|2", "|", "지점|수량", "가|3"];
        assert_eq!((on(&two, "", one), on(&two, "", [0, 0, 99, 1])), (([0, 0, 2, 1], true), ([0, 0, 5, 1], false)));
        assert_eq!(on(&["지점|금액|", "가|1|", "||", "가|3|x"], "", one), ([0, 0, 1, 1], true));
        assert_eq!(on(&["이름|부서", "가|총무", "|", "제목|"], "", one), ([0, 0, 1, 1], true));
        // 파일에 적힌 자리는 거를 때 늘어난다. 엑셀의 "표"는 제자리를 지킨다.
        let grown = ["지점|금액", "가|1", "나|2", "가|3", "나|4", "합계|10"];
        for (loose, e) in [(true, 4), (false, 2)] { assert_eq!(on(&grown, &format!(",\"tables\":[{{\"at\":[0,0,2,1],\"on\":[],\"loose\":{loose}}}]"), one).0, [0, 0, e, 1]) }
        let mut s = sheet(&grown, ",\"tables\":[{\"at\":[0,0,2,1],\"on\":[],\"loose\":true}]");
        s.tables[0].rules.insert(0, Rule { set: Some(["가".to_string()].into()), ..Rule::default() });
        s.stretch(0);
        s.arrange();
        assert_eq!(col(&s, 1), ["금액", "1", "3", "10"]);
    }

    #[test]
    fn hides_freezes_and_joins() {
        let mut s = sheet(&["a|b|c", "1|2|3", "4|5|6", "7|8|9"], ",\"cols\":[[1,1,0,0,70]],\"hidden\":[[2,30]],\"heights\":[[2,0]],\"merges\":[[1,2,3,2]],\"freeze\":[3,0],\"tables\":[{\"at\":[0,0,3,2],\"on\":[0]}]");
        assert_eq!((col(&s, 0), s.freeze, s.merges.clone(), s.lines.pos(3)), (vec!["a", "1", "7"], [2, 0], vec![[1, 2, 2, 2]], 60.0));
        assert_eq!((s.cols.pos(3), s.copy([0, 0, 1, 2], None)), (120.0, "a\tc\n1\t3".into()));
        assert!(s.sort(0, 0, false).unwrap_err().starts_with("C2:C4"));
        // 합친 칸의 첫 행이 숨어도 값은 보인다.
        s.rows_off = [1].into();
        s.arrange();
        assert_eq!((s.merges[0], s.base(2, 2), s.at(1, 2).unwrap().text), ([1, 2, 2, 2], (1, 2), "3"));
        s.show_cols();
        s.show_rows();
        assert_eq!((s.cols.size(1), s.lines.size(2), s.used, s.freeze), (70.0, 30.0, [3, 2], [3, 0]));
        assert_eq!((s.held([500.0, 100.0]), s.held([500.0, 130.0]), s.freeze_at(2, 1)), ([0, 0], [3, 0], [2, 1]));
    }

    #[test]
    fn reads_addresses_and_dates() {
        assert_eq!(address("'1월 ''매출'''!$b$12:C20"), Some((Some("1월 '매출'".into()), 11, 1)));
        assert_eq!([address("AB3"), address("3"), address("ABCD1"), address("B0"), address("매출")], [Some((None, 2, 27)), None, None, None, None]);
        assert_eq!([super::day("2024-03-01"), super::day("2024. 3. 1."), super::day("2024/03/01 12:00"), super::day("2024-13-01"), super::day("12.5")], [Some(45352.0), Some(45352.0), Some(45352.5), None, None]);
        let s = sheet(&["날짜|비율", "2024-03-01|5%"], ",\"csv\":{\"enc\":\"UTF-8\",\"sep\":\",\",\"rows\":2,\"cols\":2}");
        assert_eq!((s.num(&s.at(1, 0).unwrap()), s.num(&s.at(1, 1).unwrap()), s.fixed), (Some(45352.0), Some(0.05), [1, 0]));
        let mut l = vec!["b", "가", "A", "漢", "2", "a", "나", "-"];
        super::by_text(&mut l);
        assert_eq!(l, ["-", "2", "가", "나", "漢", "a", "A", "b"]);
    }
}
