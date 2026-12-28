//! Excel 표시 형식(`#,##0.00`, `yyyy-mm-dd`, `[빨강]…`) 해석기.

use std::fmt::Write;

/// 한 번만 해석해 두고 셀마다 다시 쓰는 표시 형식.
#[derive(Default)]
pub struct Code {
    general: bool,
    pub date: bool,
    /// 날짜가 보이는 형식. 시각만 적는 형식과 가른다.
    pub day: bool,
    /// 하루를 넘는 시간을 이어 세는 형식 (`[h]`)
    span: bool,
    /// 시각만 적어 값이 커지면 0으로 돌아가는 형식: (한 바퀴의 초, 이어 셀 때의 형식)
    pub turn: Option<(f64, &'static str)>,
    /// 파일에 적힌 형식 그대로
    pub src: String,
    conds: Vec<Option<(String, f64)>>,
    parts: Vec<(Vec<T>, Option<&'static str>)>,
    /// 문자열에 적용할 `@` 구역
    text: Option<Vec<T>>,
}

impl Code {
    pub fn new(code: &str) -> Code {
        let parts = sections(code);
        let first = tokens(&parts[0]);
        let has = |f: fn(&str) -> bool| first.iter().any(|t| matches!(t, T::Date(k) if f(k)));
        let at = if parts.len() > 3 { Some(&parts[3]) } else { parts.iter().find(|p| p.contains('@')) };
        let (date, span) = (has(|_| true), has(|k| k.starts_with('[')));
        let day = has(|k| k.starts_with(['y', 'd', 'e']) || k.starts_with("mmm") || k.starts_with("aaa"));
        let lap = if has(|k| k.starts_with('h')) { 86_400.0 } else { 3_600.0 };
        Code {
            general: code.is_empty() || code.eq_ignore_ascii_case("general"),
            date,
            day,
            span,
            turn: (date && !day && !span).then_some((lap, if has(|k| k.starts_with('s')) { "[h]:mm:ss" } else { "[h]:mm" })),
            src: code.into(),
            conds: parts.iter().map(|p| condition(p)).collect(),
            text: at.map(|p| tokens(p)),
            parts: parts.iter().map(|p| (tokens(p), color_of(p))).collect(),
        }
    }
    /// 문자열 셀에 `@` 구역을 적용한다.
    pub fn text(&self, s: &str) -> String {
        let Some(t) = &self.text else { return s.into() };
        let show = |t: &T| match t {
            T::Lit(l) => l.clone(),
            T::At => s.into(),
            _ => String::new(),
        };
        t.iter().map(show).collect()
    }
    /// 백분율로 보이는 형식
    pub fn percent(&self) -> bool {
        self.parts[0].0.contains(&T::Percent)
    }
    pub fn is_general(&self) -> bool {
        self.general
    }
    pub fn format(&self, v: f64, date1904: bool) -> (String, Option<&'static str>) {
        if self.general {
            return (general(v), None);
        }
        pick(v, &self.conds, &self.parts, date1904)
    }
    /// 형식이 감추거나 줄인 것까지 모두 적은 값: 지수 없는 15자리 수, 날짜는 연-월-일 시:분:초.
    pub fn full(&self, v: f64, date1904: bool) -> String {
        if !self.date || !(0.0..2_958_466.0).contains(&v) {
            return if self.percent() { plain(v * 100.0) + "%" } else { plain(v) };
        }
        let secs = (v * 86_400.0).round() as i64;
        let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
        if !self.day && (v < 1.0 || self.span) {
            return format!("{h}:{m:02}:{s:02}");
        }
        let (y, mo, d) = civil(secs / 86_400, date1904);
        let time = if secs % 86_400 == 0 { String::new() } else { format!(" {:02}:{m:02}:{s:02}", h % 24) };
        format!("{y:04}-{mo:02}-{d:02}{time}")
    }
}

/// 표시 문자열과 형식이 지정한 글자색.
pub fn format(v: f64, code: &str, date1904: bool) -> (String, Option<&'static str>) {
    Code::new(code).format(v, date1904)
}

fn pick(v: f64, conds: &[Option<(String, f64)>], parts: &[(Vec<T>, Option<&'static str>)], date1904: bool) -> (String, Option<&'static str>) {
    let numeric = parts.len().min(3);
    // 조건이 있으면 조건으로, 없으면 양수;음수;0 순서로 고른다.
    let (idx, abs) = if conds.iter().any(Option::is_some) {
        let hit = conds.iter().take(numeric).position(|c| match c {
            Some((op, n)) => match op.as_str() {
                ">" => v > *n,
                "<" => v < *n,
                ">=" => v >= *n,
                "<=" => v <= *n,
                "<>" => v != *n,
                _ => v == *n,
            },
            None => true,
        });
        (hit.unwrap_or(numeric - 1), false)
    } else if v < 0.0 && numeric >= 2 {
        (1, true)
    } else if v == 0.0 && numeric >= 3 {
        (2, false)
    } else {
        (0, false)
    };
    let (toks, color) = (&parts[idx].0, parts[idx].1);
    let v = if abs { v.abs() } else { v };
    let text = if toks.iter().any(|t| matches!(t, T::Date(_))) {
        date(v, toks, date1904).unwrap_or_else(|| "########".into())
    } else {
        numeric_text(v, toks)
    };
    (text, color)
}

fn general(v: f64) -> String {
    let a = v.abs();
    if a < 1e11 && v.fract() == 0.0 {
        return (v as i64).to_string();
    }
    if a >= 1e11 {
        return sci(v, 5);
    }
    if a < 1e-4 {
        let s = plain(v);
        return if s.trim_start_matches('-').len() <= 11 { s } else { sci(v, 5) };
    }
    let int = a.log10().floor().max(0.0) as usize + 1;
    let s = format!("{:.*}", 10usize.saturating_sub(int), v);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

/// 15자리로 정리한 값을 지수 없이 적는다. 0이 끝없이 이어질 만큼 크거나 작은 수만 지수로 적는다.
pub fn plain(v: f64) -> String {
    let a = v.abs();
    if a < 1e15 && v.fract() == 0.0 {
        return (v as i64).to_string();
    }
    if !(1e-15..1e21).contains(&a) {
        return sci(v, 14);
    }
    let s = v.to_string();
    if s.len() <= 15 {
        return s;
    }
    format!("{v:.14e}").parse::<f64>().unwrap_or(v).to_string()
}

fn sci(v: f64, places: usize) -> String {
    let s = format!("{v:.places$E}");
    let (m, e) = s.split_once('E').unwrap_or((&s, "0"));
    let m = m.trim_end_matches('0').trim_end_matches('.');
    let e: i32 = e.parse().unwrap_or(0);
    format!("{m}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}

/// 따옴표·대괄호 안의 `;`를 무시하고 구역을 나눈다.
fn sections(code: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let (mut quote, mut brack, mut skip) = (false, false, false);
    for c in code.chars() {
        if skip {
            skip = false;
        } else {
            match c {
                '\\' if !quote => skip = true,
                '"' => quote = !quote,
                '[' if !quote => brack = true,
                ']' if !quote => brack = false,
                ';' if !quote && !brack => {
                    out.push(String::new());
                    continue;
                }
                _ => {}
            }
        }
        out.last_mut().unwrap().push(c);
    }
    // Windows에 정해 둔 긴 날짜와 시각을 따르라는 형식이라 뒤에 적힌 영어식 모양은 쓰지 않는다.
    for s in &mut out {
        let lang = brackets(s).find_map(|b| b.strip_prefix("$-")).unwrap_or("").to_lowercase();
        match lang.as_str() {
            "f800" | "x-sysdate" => *s = "yyyy\"년\" m\"월\" d\"일\" aaaa".into(),
            "f400" | "x-systime" => *s = "AM/PM h:mm:ss".into(),
            _ => {}
        }
    }
    out
}

fn brackets(sec: &str) -> impl Iterator<Item = &str> {
    sec.split('[').skip(1).filter_map(|s| s.split(']').next())
}

fn condition(sec: &str) -> Option<(String, f64)> {
    brackets(sec).find_map(|b| {
        let n = b.trim_start_matches(['<', '>', '=']);
        let op = &b[..b.len() - n.len()];
        (!op.is_empty()).then(|| Some((op.to_string(), n.trim().parse().ok()?)))?
    })
}

fn color_of(sec: &str) -> Option<&'static str> {
    brackets(sec).find_map(|b| {
        Some(match b.to_ascii_lowercase().as_str() {
            "red" | "빨강" => "#ff0000",
            "blue" | "파랑" => "#0000ff",
            "green" | "녹색" => "#00a000",
            "black" | "검정" => "#000000",
            "white" | "흰색" => "#ffffff",
            "yellow" | "노랑" => "#e0c000",
            "magenta" | "자홍" => "#ff00ff",
            "cyan" | "녹청" => "#00b0b0",
            _ => return None,
        })
    })
}

#[derive(Debug, Clone, PartialEq)]
enum T {
    Lit(String),
    /// `0`, `#`, `?`
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+`/`E-`; true면 양수에도 부호 표시
    Exp(bool),
    Slash,
    At,
    /// 날짜·시간 토큰 (소문자로 통일)
    Date(String),
}

fn tokens(sec: &str) -> Vec<T> {
    let c: Vec<char> = sec.chars().collect();
    let mut o = vec![];
    let mut i = 0;
    // 날짜 형식인지는 형식 글자만 보고 정한다. `[Red]`나 `"day"`의 d는 날짜가 아니다.
    let mut lower = String::new();
    let mut quoted = false;
    for part in sec.split_inclusive(['"', '[', ']']) {
        let was = quoted;
        quoted = if was { !part.ends_with(['"', ']']) } else { part.ends_with(['"', '[']) };
        if !was {
            lower += &part.to_lowercase();
        }
    }
    // `[$-409]`처럼 언어를 밝힌 형식: 한국어인가
    let mut ko = None;
    let dateish = !lower.contains(['0', '#', '?']) || lower.contains(['y', 'd', 'h']) || lower.contains("ss");
    while i < c.len() {
        let ch = c[i];
        match ch {
            '"' => {
                let end = (i + 1..c.len()).find(|&j| c[j] == '"').unwrap_or(c.len());
                o.push(T::Lit(c[i + 1..end].iter().collect()));
                i = end;
            }
            '\\' => {
                i += 1;
                o.extend(c.get(i).map(|x| T::Lit(x.to_string())));
            }
            '_' => {
                i += 1;
                o.push(T::Lit(" ".into()));
            }
            '*' => i += 1,
            '[' => {
                let end = (i..c.len()).find(|&j| c[j] == ']').unwrap_or(c.len() - 1);
                let b: String = c[i + 1..end.max(i + 1)].iter().collect();
                let bl = b.to_lowercase();
                if let Some(cur) = b.strip_prefix('$') {
                    let (sym, lang) = cur.split_once('-').unwrap_or((cur, ""));
                    if !lang.is_empty() {
                        ko = Some(lang.ends_with("412") || lang.starts_with("ko"));
                    }
                    if !sym.is_empty() {
                        o.push(T::Lit(sym.into()));
                    }
                } else if !bl.is_empty() && ["h", "m", "s"].iter().any(|k| bl.chars().all(|x| x.to_string() == *k)) {
                    o.push(T::Date(format!("[{bl}]")));
                }
                i = end;
            }
            '0' | '#' | '?' => o.push(T::Digit(ch)),
            '.' => o.push(T::Point),
            ',' => o.push(T::Comma),
            '%' => o.push(T::Percent),
            '@' => o.push(T::At),
            '/' if !dateish => o.push(T::Slash),
            'E' | 'e' if matches!(c.get(i + 1), Some('+' | '-')) => {
                o.push(T::Exp(c[i + 1] == '+'));
                i += 1;
            }
            _ if dateish && "ymdhsaeYMDHSAE".contains(ch) => {
                let rest: String = c[i..].iter().collect::<String>().to_lowercase();
                if let Some(k) = ["am/pm", "a/p"].iter().find(|k| rest.starts_with(**k)) {
                    o.push(T::Date(if ko == Some(false) { k.to_uppercase() } else { k.to_string() }));
                    i += k.len() - 1;
                } else {
                    let l = ch.to_ascii_lowercase();
                    let n = c[i..].iter().take_while(|x| x.to_ascii_lowercase() == l).count();
                    match (l, n) {
                        ('d', 3..) if ko == Some(true) => o.push(T::Date("a".repeat(n.min(4)))),
                        ('m', 3..) if ko == Some(true) => o.extend([T::Date("m".into()), T::Lit(if n == 4 { "월" } else { "" }.into())]),
                        _ => o.push(T::Date(l.to_string().repeat(n))),
                    }
                    i += n - 1;
                }
            }
            _ => {
                if c[i..].iter().collect::<String>().starts_with("General") {
                    o.push(T::At);
                    i += 6;
                } else {
                    o.push(T::Lit(ch.to_string()));
                }
            }
        }
        i += 1;
    }
    o
}

fn numeric_text(v: f64, toks: &[T]) -> String {
    let neg = v < 0.0;
    let mut a = v.abs();
    if toks.contains(&T::At) {
        return toks.iter().map(|t| match t {
            T::At => general(v),
            T::Lit(l) => l.clone(),
            _ => String::new(),
        }).collect();
    }
    if let Some(sl) = toks.iter().position(|t| *t == T::Slash) {
        return fraction(v, toks, sl);
    }
    let is_digit = |t: &T| matches!(t, T::Digit(_));
    let Some(last) = toks.iter().rposition(is_digit) else {
        // 숫자 자리가 없는 형식: 글자만 보인다.
        return toks.iter().filter_map(|t| if let T::Lit(l) = t { Some(l.as_str()) } else { None }).collect();
    };
    let first = toks.iter().position(is_digit).unwrap();
    a *= 100f64.powi(toks.iter().filter(|t| **t == T::Percent).count() as i32);
    let exp_at = toks.iter().position(|t| matches!(t, T::Exp(_)));
    let mant_end = exp_at.unwrap_or(toks.len());
    let point = toks[..mant_end].iter().position(|t| *t == T::Point);
    let int_end = point.unwrap_or(mant_end);
    let mant_last = toks[..mant_end].iter().rposition(is_digit).unwrap_or(last);
    // 마지막 숫자 뒤의 쉼표는 천 단위로 나눈다.
    let scale = toks[mant_last + 1..mant_end].iter().take_while(|t| **t == T::Comma).count();
    a /= 1000f64.powi(scale as i32);
    let group = toks[first..int_end.max(first)].iter().enumerate().any(|(i, t)| *t == T::Comma && first + i < mant_last);
    let digits = |r: &[T]| r.iter().filter(|t| is_digit(t)).count();
    let zeros = |r: &[T]| r.iter().filter(|t| **t == T::Digit('0')).count();
    let int_toks = &toks[..int_end];
    let frac_toks = point.map_or(&toks[0..0], |p| &toks[p + 1..mant_end]);
    let (min_int, decs) = (zeros(int_toks), digits(frac_toks).min(30));

    let mut exp = 0i32;
    if exp_at.is_some() && a > 0.0 {
        let step = digits(int_toks).max(1) as i32;
        exp = a.log10().floor() as i32;
        exp = if step > 1 { exp.div_euclid(step) * step } else { exp - (min_int as i32 - 1).max(0) };
        a /= 10f64.powi(exp);
        if format!("{a:.decs$}").parse::<f64>().unwrap_or(0.0) >= 10f64.powi(step) {
            a /= 10f64.powi(step);
            exp += step;
        }
    }
    let s = round_text(a, decs);
    let (ip, fp) = s.split_once('.').unwrap_or((&s, ""));
    // 남는 자리 중 `0`인 자리에만 0을 적는다.
    let digit = if ip == "0" { "" } else { ip };
    let slots = digits(int_toks);
    let pad = int_toks.iter().filter(|t| is_digit(t)).take(slots.saturating_sub(digit.len())).filter(|t| **t == T::Digit('0')).count();
    let mut ip = "0".repeat(pad) + digit;
    if group {
        ip = thousands(&ip);
    }
    // `#`·`?` 자리는 뒤쪽 0을 지우거나 공백으로 바꾼다.
    let mut fp: Vec<char> = fp.chars().collect();
    let kinds: Vec<char> = frac_toks.iter().filter_map(|t| if let T::Digit(c) = t { Some(*c) } else { None }).collect();
    for i in (0..fp.len()).rev() {
        match kinds.get(i) {
            Some('#') if fp[i] == '0' => {
                fp.pop();
            }
            Some('?') if fp[i] == '0' => fp[i] = ' ',
            _ => break,
        }
    }

    let shown_zero = !s.bytes().any(|b| (b'1'..=b'9').contains(&b));
    let mut o = String::new();
    if neg && !shown_zero {
        o.push('-');
    }
    // 정수 자리 사이에 끼인 글자(전화번호 형식 등)를 위해 뒤에서부터 채운다.
    let chars: Vec<char> = digit.chars().collect();
    let plain = !group && int_toks[first.min(int_end)..].iter().any(|t| matches!(t, T::Lit(_)))
        && int_toks.iter().rposition(is_digit).is_some_and(|l| int_toks[first.min(l)..l].iter().any(|t| matches!(t, T::Lit(_))));
    let (mut used, mut slot, mut int_done) = (0, 0, false);
    for (i, t) in toks.iter().enumerate() {
        match t {
            T::Lit(l) => o.push_str(l),
            T::Percent => o.push('%'),
            T::Digit(_) if i < int_end => {
                if plain {
                    let upto = (chars.len() as i64 - (slots - slot - 1) as i64).max(used as i64) as usize;
                    if upto == 0 && *t == T::Digit('0') {
                        o.push('0');
                    }
                    o.extend(&chars[used..upto.min(chars.len())]);
                    used = upto;
                    slot += 1;
                } else if !int_done {
                    o.push_str(&ip);
                    int_done = true;
                }
            }
            T::Point if Some(i) == point => {
                if !int_done && slots == 0 {
                    o.push_str(&ip);
                }
                if !fp.is_empty() || !kinds.contains(&'#') || kinds.contains(&'0') {
                    o.push('.');
                }
                o.extend(&fp);
            }
            T::Exp(plus) => {
                let n = digits(&toks[i..]).max(1);
                let sign = if exp < 0 { "-" } else if *plus { "+" } else { "" };
                let _ = write!(o, "E{sign}{:0n$}", exp.abs());
            }
            _ => {}
        }
    }
    o
}

/// 엑셀처럼 15자리 유효숫자로 정리한 뒤 반올림한다 (1.005 → 1.01).
fn round_text(a: f64, decs: usize) -> String {
    let clean: f64 = format!("{a:.14e}").parse().unwrap_or(a);
    let p = 10f64.powi(decs as i32);
    let r = (clean * p * (1.0 + 1e-15)).round() / p;
    format!("{:.decs$}", if r.is_finite() && a < 1e15 { r } else { a })
}

fn thousands(s: &str) -> String {
    let n = s.len();
    s.chars().enumerate().flat_map(|(i, c)| [(i > 0 && (n - i).is_multiple_of(3)).then_some(','), Some(c)]).flatten().collect()
}

fn fraction(v: f64, toks: &[T], slash: usize) -> String {
    let a = v.abs();
    let tail: String = toks[slash + 1..].iter().filter_map(|t| match t {
        T::Lit(l) => Some(l.as_str()),
        T::Digit('0') => Some("0"),
        _ => None,
    }).collect();
    let mixed = toks[..slash].iter().filter(|t| matches!(t, T::Digit(_))).count() > 1
        && toks[..slash].iter().any(|t| matches!(t, T::Lit(l) if l == " "));
    let whole = if mixed { a.floor() } else { 0.0 };
    let x = a - whole;
    let places = toks[slash + 1..].iter().filter(|t| matches!(t, T::Digit(_))).count().clamp(1, 4) as u32;
    let fixed: Option<i64> = tail.trim().parse().ok();
    let range = match fixed {
        Some(d) if d > 0 => d..=d,
        _ => 1..=10i64.pow(places) - 1,
    };
    let (n, d) = range
        .map(|d| ((x * d as f64).round() as i64, d))
        .min_by(|p, q| (x - p.0 as f64 / p.1 as f64).abs().total_cmp(&(x - q.0 as f64 / q.1 as f64).abs()))
        .unwrap_or((0, 1));
    let sign = if v < 0.0 { "-" } else { "" };
    match (n, mixed) {
        (0, _) => format!("{sign}{whole}"),
        (n, true) if n == d => format!("{sign}{}", whole + 1.0),
        (_, true) if whole > 0.0 => format!("{sign}{whole} {n}/{d}"),
        _ => format!("{sign}{n}/{d}"),
    }
}

/// 엑셀 일련번호 → (년, 월, 일).
pub fn civil(serial: i64, date1904: bool) -> (i64, u32, u32) {
    // 엑셀은 1900년 2월 29일이 있었다고 친다.
    if !date1904 && serial == 60 {
        return (1900, 2, 29);
    }
    let days = if date1904 { serial + 1462 } else if serial < 60 { serial + 1 } else { serial };
    let z = days - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

fn date(v: f64, toks: &[T], date1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let sub = toks.windows(2).position(|w| w[0] == T::Point && w[1] == T::Digit('0'));
    let places = sub.map_or(0, |i| toks[i + 1..].iter().take_while(|t| **t == T::Digit('0')).count().min(6));
    let unit = 10f64.powi(places as i32);
    let ticks = (v * 86_400.0 * unit).round();
    let secs = (ticks / unit).floor() as i64;
    let sub_ticks = (ticks - secs as f64 * unit) as i64;
    let (day, sod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, mo, d) = civil(day, date1904);
    let (h, mi, s) = (sod / 3600, sod / 60 % 60, sod % 60);
    let dow = (day + if date1904 { 1462 } else { 0 } + 6).rem_euclid(7) as usize;
    const EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MON: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
    ];
    let ko = ["일", "월", "화", "수", "목", "금", "토"][dow];
    let ampm = toks.iter().any(|t| matches!(t, T::Date(k) if matches!(k.to_lowercase().as_str(), "am/pm" | "a/p")));
    let h12 = if ampm { (h + 11) % 12 + 1 } else { h };
    let dates: Vec<(usize, &str)> =
        toks.iter().enumerate().filter_map(|(i, t)| if let T::Date(k) = t { Some((i, k.as_str())) } else { None }).collect();
    let mut o = String::new();
    let mut skip_to = 0;
    for (i, t) in toks.iter().enumerate() {
        if i < skip_to {
            continue;
        }
        match t {
            T::Lit(l) => o.push_str(l),
            T::Comma => o.push(','),
            T::Slash => o.push('/'),
            T::Point => {
                if Some(i) == sub {
                    let _ = write!(o, ".{sub_ticks:0places$}");
                    skip_to = i + 1 + places;
                } else {
                    o.push('.')
                }
            }
            T::Digit(c) => o.push(*c),
            T::Date(k) => {
                let pos = dates.iter().position(|(j, _)| *j == i).unwrap();
                let near = |j: Option<usize>| j.and_then(|j| dates.get(j)).map_or("", |d| d.1);
                // `m`은 시 뒤나 초 앞에서만 분이다.
                let minute = near(pos.checked_sub(1)).contains('h') || near(Some(pos + 1)).contains('s');
                let _ = match k.as_str() {
                    "yy" | "y" => write!(o, "{:02}", y % 100),
                    k if k.starts_with(['y', 'e']) => write!(o, "{y}"),
                    "m" if minute => write!(o, "{mi}"),
                    "mm" if minute => write!(o, "{mi:02}"),
                    "m" => write!(o, "{mo}"),
                    "mm" => write!(o, "{mo:02}"),
                    "mmm" => write!(o, "{}", &MON[mo as usize - 1][..3]),
                    "mmmmm" => write!(o, "{}", &MON[mo as usize - 1][..1]),
                    k if k.starts_with("mmmm") => write!(o, "{}", MON[mo as usize - 1]),
                    "d" => write!(o, "{d}"),
                    "dd" => write!(o, "{d:02}"),
                    "ddd" => write!(o, "{}", &EN[dow][..3]),
                    k if k.starts_with("dddd") => write!(o, "{}", EN[dow]),
                    "aaa" => write!(o, "{ko}"),
                    "aaaa" => write!(o, "{ko}요일"),
                    "h" => write!(o, "{h12}"),
                    "hh" => write!(o, "{h12:02}"),
                    "s" => write!(o, "{s}"),
                    "ss" => write!(o, "{s:02}"),
                    "am/pm" => write!(o, "{}", if h < 12 { "오전" } else { "오후" }),
                    "AM/PM" => write!(o, "{}", if h < 12 { "AM" } else { "PM" }),
                    "a/p" | "A/P" => write!(o, "{}", if h < 12 { "A" } else { "P" }),
                    k if k.starts_with("[h") => write!(o, "{:0w$}", secs / 3600, w = k.len() - 2),
                    k if k.starts_with("[m") => write!(o, "{:0w$}", secs / 60, w = k.len() - 2),
                    k if k.starts_with("[s") => write!(o, "{:0w$}", secs, w = k.len() - 2),
                    _ => Ok(()),
                };
            }
            _ => {}
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_number_formats() {
        for (v, code, want) in [
            (1234567.891, "General", "1234567.891"),
            (0.1 + 0.2, "General", "0.3"),
            (1e12, "General", "1E+12"),
            (1234567.0, "#,##0", "1,234,567"),
            (-1234.5, "#,##0.00", "-1,234.50"),
            (-1234.5, "#,##0;(#,##0)", "(1,235)"),
            (0.0, "0;-0;\"-\"", "-"),
            (1.005, "0.00", "1.01"),
            (0.256, "0.0%", "25.6%"),
            (1234.0, "[$₩-412]#,##0", "₩1,234"),
            (1500000.0, "#,##0,\"천원\"", "1,500천원"),
            (12345.0, "0.00E+00", "1.23E+04"),
            (1.5, "# ?/?", "1 1/2"),
            (1012345678.0, "000-0000-0000", "010-1234-5678"),
            (5.0, "[>=5]\"합격\";\"불합격\"", "합격"),
            (0.5, "#.##", ".5"),
            (-0.001, "0.0", "0.0"),
            (46380.0, "yyyy-mm-dd", "2026-12-24"),
            (46380.0, "yyyy\"년\" m\"월\" d\"일\" (aaa)", "2026년 12월 24일 (목)"),
            (46380.75, "m/d/yy h:mm", "12/24/26 18:00"),
            (0.75, "h:mm AM/PM", "6:00 오후"),
            (1.5, "[h]:mm:ss", "36:00:00"),
            (0.5 + 1.5 / 86400.0, "mm:ss.0", "00:01.5"),
            (60.0, "yyyy-mm-dd", "1900-02-29"),
            (1.0, "yyyy-mm-dd", "1900-01-01"),
            (1.5e-9, "General", "1.5E-09"),
            (0.0000123456, "General", "1.23456E-05"),
            (-0.00012, "General", "-0.00012"),
            (0.000001, "General", "0.000001"),
            (1.3, "# ?/10", "1 3/10"),
            (0.25, "# ??/100", "25/100"),
            (0.25, "# 0/0", "1/4"),
            (0.5, "[Red]# ?/?", "1/2"),
            (2.5, "# ?/? \"day\"", "2 1/2"),
            (1012345678.0, "[<=99999999]####\\-####;\\(0##\\)\\ ####\\-####", "(010) 1234-5678"),
            (212345678.0, "[<=99999999]####\\-####;\\(0##\\)\\ ####\\-####", "(02) 1234-5678"),
            (5.0, "000-####", "000-5"),
            (0.0, "000-0000", "000-0000"),
            (5.0, "0##", "05"),
            (5.0, "0,000", "0,005"),
            (45000.0, "[$-F800]dddd\\,\\ mmmm\\ dd\\,\\ yyyy", "2023년 3월 15일 수요일"),
            (45000.0, "[$-412]mmmm d\"일\" dddd", "3월 15일 수요일"),
            (45000.0, "[$-409]mmmm d, dddd", "March 15, Wednesday"),
            (0.75, "[$-409]h:mm AM/PM", "6:00 PM"),
            (0.75, "[$-F400]h:mm:ss AM/PM", "오후 6:00:00"),
        ] {
            assert_eq!(format(v, code, false).0, want, "{v} / {code}");
        }
        assert_eq!(format(-3.0, "0;[Red]0", false), ("3".into(), Some("#ff0000")));
        assert_eq!(Code::new("@\" 님\"").text("김"), "김 님");
        let date = |c: &str| (Code::new(c).date, Code::new(c).day);
        assert_eq!([date("yyyy-mm-dd"), date("h:mm"), date("#,##0"), date("[Red]0")], [(true, true), (true, false), (false, false), (false, false)]);
    }

    #[test]
    fn full_values() {
        for (v, code, want) in [
            (8801234567890.0, "General", "8801234567890"),
            (1234567890123456.0, "0", "1234567890123460"),
            (std::f64::consts::PI, "0.00", "3.14159265358979"),
            (0.1 + 0.2, "0", "0.3"),
            (-1.5e-9, "General", "-0.0000000015"),
            (1e100, "General", "1E+100"),
            (-0.0, "0", "0"),
            (46380.0, "m\"월\" d\"일\"", "2026-12-24"),
            (46380.0 + 47101.0 / 86400.0, "m\"월\" d\"일\"", "2026-12-24 13:05:01"),
            (46380.75, "h:mm", "2026-12-24 18:00:00"),
            (0.75, "h:mm AM/PM", "18:00:00"),
            (1.5, "[h]:mm", "36:00:00"),
            (-3.0, "yyyy-mm-dd", "-3"),
        ] {
            assert_eq!(Code::new(code).full(v, false), want, "{v} / {code}");
        }
    }
}
