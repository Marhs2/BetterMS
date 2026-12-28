//! 옛 Excel의 수식은 글이 아니라 뒤집어 적은 토막(ptg)이다. 이것을 글로 되돌린다.

use super::*;
use crate::xlsx::col_name;

/// 번호 차례의 함수 이름과 인수의 수. `+n`은 쓰지 않는 번호 n개
const FUNS: &str = "\
    COUNT IF ISNA:1 ISERROR:1 SUM AVERAGE MIN MAX ROW COLUMN NA:0 NPV STDEV DOLLAR FIXED SIN:1 COS:1 TAN:1 ATAN:1 PI:0 SQRT:1 EXP:1 LN:1 LOG10:1 ABS:1 INT:1 SIGN:1 ROUND:2 LOOKUP INDEX REPT:2 \
    MID:3 LEN:1 VALUE:1 TRUE:0 FALSE:0 AND OR NOT:1 MOD:2 DCOUNT:3 DSUM:3 DAVERAGE:3 DMIN:3 DMAX:3 DSTDEV:3 VAR DVAR:3 TEXT:2 LINEST TREND LOGEST GROWTH +3 PV FV NPER PMT RATE MIRR:3 IRR RAND:0 \
    MATCH DATE:3 TIME:3 DAY:1 MONTH:1 YEAR:1 WEEKDAY HOUR:1 MINUTE:1 SECOND:1 NOW:0 AREAS:1 ROWS:1 COLUMNS:1 OFFSET +3 SEARCH TRANSPOSE:1 +2 TYPE:1 +5 SERIESSUM:4 +4 ATAN2:2 ASIN:1 ACOS:1 CHOOSE \
    HLOOKUP VLOOKUP +2 ISREF:1 +3 LOG +1 CHAR:1 LOWER:1 UPPER:1 PROPER:1 LEFT RIGHT EXACT:2 TRIM:1 REPLACE:4 SUBSTITUTE CODE:1 +2 FIND CELL ISERR:1 ISTEXT:1 ISNUMBER:1 ISBLANK:1 T:1 N:1 +8 \
    DATEVALUE:1 TIMEVALUE:1 SLN:3 SYD:4 DDB +3 INDIRECT +13 CLEAN:1 MDETERM:1 MINVERSE:1 MMULT:2 +1 IPMT PPMT COUNTA +13 PRODUCT FACT:1 +4 DPRODUCT:3 ISNONTEXT:1 +2 STDEVP VARP DSTDEVP:3 DVARP:3 \
    TRUNC ISLOGICAL:1 DCOUNTA:3 +4 USDOLLAR FINDB SEARCHB REPLACEB:4 LEFTB RIGHTB MIDB:3 LENB:1 ROUNDUP:2 ROUNDDOWN:2 ASC:1 DBCS:1 RANK +2 ADDRESS DAYS360 TODAY:0 VDB +4 MEDIAN SUMPRODUCT SINH:1 \
    COSH:1 TANH:1 ASINH:1 ACOSH:1 ATANH:1 DGET:3 +8 INFO:1 +2 DB +4 FREQUENCY:2 +8 ERROR.TYPE:1 +7 AVEDEV BETADIST GAMMALN:1 BETAINV BINOMDIST:4 CHIDIST:2 CHIINV:2 COMBIN:2 CONFIDENCE:3 \
    CRITBINOM:3 EVEN:1 EXPONDIST:3 FDIST:3 FINV:3 FISHER:1 FISHERINV:1 FLOOR:2 GAMMADIST:4 GAMMAINV:3 CEILING:2 HYPGEOMDIST:4 LOGNORMDIST:3 LOGINV:3 NEGBINOMDIST:3 NORMDIST:4 NORMSDIST:1 \
    NORMINV:3 NORMSINV:1 STANDARDIZE:3 ODD:1 PERMUT:2 POISSON:3 TDIST:3 WEIBULL:4 SUMXMY2:2 SUMX2MY2:2 SUMX2PY2:2 CHITEST:2 CORREL:2 COVAR:2 FORECAST:3 FTEST:2 INTERCEPT:2 PEARSON:2 RSQ:2 \
    STEYX:2 SLOPE:2 TTEST:4 PROB DEVSQ GEOMEAN HARMEAN SUMSQ KURT SKEW ZTEST LARGE:2 SMALL:2 QUARTILE:2 PERCENTILE:2 PERCENTRANK MODE TRIMMEAN:2 TINV:2 +3 CONCATENATE POWER:2 +4 RADIANS:1 \
    DEGREES:1 SUBTOTAL SUMIF COUNTIF:2 COUNTBLANK:1 +2 ISPMT:4 DATEDIF:3 DATESTRING:1 NUMBERSTRING:2 ROMAN +3 GETPIVOTDATA:2 HYPERLINK PHONETIC:1 AVERAGEA MAXA MINA STDEVPA VARPA STDEVA VARA \
    BAHTTEXT:1 THAIDAYOFWEEK:1 THAIDIGIT:1 THAIMONTHOFYEAR:1 THAINUMSOUND:1 THAINUMSTRING:1 THAISTRINGLENGTH:1 ISTHAIDIGIT:1 ROUNDBAHTDOWN:1 ROUNDBAHTUP:1 THAIYEAR:1 RTD";
/// 수식의 최대 길이. Excel은 8,192자까지 받는다.
const LONG: usize = 1 << 15;

/// 시트와 이름을 번호로 가리키는 목록들
#[derive(Default)]
pub struct Names {
    /// Excel 5·95 형식
    pub old: bool,
    pub code: Option<&'static Encoding>,
    pub tabs: Vec<String>,
    pub names: Vec<String>,
    pub books: Vec<(Whose, Vec<String>)>,
    /// (books의 번호, 첫 시트, 끝 시트)
    pub refs: Vec<(usize, i16, i16)>,
    funs: Vec<(&'static str, Option<usize>)>,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Whose { Own, AddIn, Other }

/// 수식 하나를 읽는 자리. 상대 자리는 `at`(행, 열)에서 센다.
struct Pen<'a> { fixed: bool, n: &'a Names, at: (i32, i32), b: &'a [u8], i: usize, more: &'a [u8], stack: Vec<String> }

pub fn error(n: u8) -> &'static str {
    match n { 0 => "#NULL!", 7 => "#DIV/0!", 15 => "#VALUE!", 23 => "#REF!", 29 => "#NAME?", 36 => "#NUM!", _ => "#N/A" }
}

impl Names {
    pub fn new(old: bool) -> Names {
        let mut funs = vec![];
        for w in FUNS.split_ascii_whitespace() {
            if let Some(n) = w.strip_prefix('+') { funs.resize(funs.len() + n.parse().unwrap_or(0), ("", None)); continue }
            let (name, n) = w.split_once(':').map_or((w, None), |(a, n)| (a, n.parse().ok()));
            funs.push((name, n));
        }
        Names { old, funs, ..Names::default() }
    }
    /// 수식의 글. 모르는 토막이 있으면 None이고, 그 칸은 저장된 값만 보인다. `more`: 토막 뒤에 따로 적힌 배열의 값
    pub fn formula(&self, b: &[u8], more: &[u8], at: (u32, u32)) -> Option<String> { self.read(b, more, at, false) }
    /// 차트가 가리키는 자리. 늘 절대 자리로 적는다.
    pub fn place(&self, b: &[u8]) -> Option<String> { self.read(b, &[], (0, 0), true) }
    fn read(&self, b: &[u8], more: &[u8], at: (u32, u32), fixed: bool) -> Option<String> {
        let mut p = Pen { fixed, n: self, at: (at.0 as i32, at.1 as i32), b, i: 0, more, stack: vec![] };
        while p.i < b.len() {
            p.step()?;
            if p.stack.last().is_some_and(|s| s.len() > LONG) || p.stack.len() > 1024 { return None }
        }
        if p.stack.len() == 1 { p.stack.pop() } else { None }
    }
    fn quoted(&self, first: i16, last: i16) -> Option<String> {
        if first < 0 { return Some("#REF!".into()) }
        let a = self.tabs.get(first as usize)?;
        let name = if last > first { format!("{a}:{}", self.tabs.get(last as usize)?) } else { a.clone() };
        // A1처럼 칸으로 읽힐 수 있는 이름과 빈칸이 든 이름은 따옴표로 싼다.
        let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_numeric()) && !celled(&name) && !matches!(name.to_uppercase().as_str(), "R" | "C" | "RC" | "TRUE" | "FALSE");
        Some(if plain { format!("{name}!") } else { format!("'{}'!", name.replace('\'', "''")) })
    }
    fn sheet(&self, i: usize) -> Option<String> {
        let r = self.refs.get(i)?;
        // shortcut: 다른 파일을 가리키는 수식은 저장된 값만 보인다. 이으려면 externalLink 파트를 만들어야 한다.
        if self.books.get(r.0)?.0 == Whose::Own { self.quoted(r.1, r.2) } else { None }
    }
}

impl Pen<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let b = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(b)
    }
    fn byte(&mut self) -> Option<u8> { self.take(1).map(|b| b[0]) }
    fn word(&mut self) -> Option<u16> { self.take(2).map(|b| u16_at(b, 0)) }

    /// 행 하나: (번호, 상대인지)
    fn row(&self, v: u16, col: u16, near: bool) -> (i32, bool) {
        let rel = if self.n.old { v & 0x8000 != 0 } else { col & 0x8000 != 0 };
        let raw = if self.n.old { v & 0x3fff } else { v };
        let turn = if self.n.old { 1 << 14 } else { 1 << 16 };
        (if near && rel { (self.at.0 + raw as i32).rem_euclid(turn) } else { raw as i32 }, rel && !self.fixed)
    }
    fn col(&self, row: u16, v: u16, near: bool) -> (i32, bool) {
        let rel = if self.n.old { row & 0x4000 != 0 } else { v & 0x4000 != 0 };
        (if near && rel { (self.at.1 + (v & 0xff) as i32) & 0xff } else { (v & 0xff) as i32 }, rel && !self.fixed)
    }
    fn cell(&mut self, near: bool) -> Option<String> {
        let r = self.word()?;
        let c = if self.n.old { self.byte()? as u16 } else { self.word()? };
        Some(at(self.col(r, c, near)) + &line(self.row(r, c, near)))
    }
    fn area(&mut self, near: bool) -> Option<String> {
        let (r1, r2) = (self.word()?, self.word()?);
        let (c1, c2) = if self.n.old { (self.byte()? as u16, self.byte()? as u16) } else { (self.word()?, self.word()?) };
        let (a, b, c, d) = (self.row(r1, c1, near), self.row(r2, c2, near), self.col(r1, c1, near), self.col(r2, c2, near));
        // 열 전체와 행 전체는 끝 번호로 적혀 있다.
        let end = if self.n.old { 0x3fff } else { 0xffff };
        Some(if !near && a.0 == 0 && b.0 == end { format!("{}:{}", at(c), at(d)) } else if !near && c.0 == 0 && d.0 == 255 { format!("{}:{}", line(a), line(b)) } else { format!("{}{}:{}{}", at(c), line(a), at(d), line(b)) })
    }
    fn join(&mut self, op: &str) -> Option<()> {
        let b = self.stack.pop()?;
        let a = self.stack.last_mut()?;
        *a += op;
        *a += &b;
        Some(())
    }
    /// 시트를 앞에 적은 자리의 시트
    fn place(&mut self) -> Option<Option<String>> {
        if !self.n.old { let i = self.word()?; return Some(self.n.sheet(i as usize)) }
        let b = self.take(14)?;
        let (own, a, z) = (i16_at(b, 0) < 0, i16_at(b, 10), i16_at(b, 12));
        Some(if own { self.n.quoted(a, z) } else { None })
    }
    fn call(&mut self, f: u16, n: usize) -> Option<()> {
        let from = self.stack.len().checked_sub(n)?;
        let mut args = self.stack.split_off(from);
        let name = match f & 0x7fff {
            // 분석 도구나 나중에 나온 함수는 첫 인수가 이름이다.
            255 => { if args.is_empty() { return None } args.remove(0) }
            f => self.n.funs.get(f as usize).map(|f| f.0).filter(|f| !f.is_empty())?.into(),
        };
        self.stack.push(format!("{name}({})", args.join(",")));
        Some(())
    }
    /// 토막 뒤에 따로 적힌 배열 상수
    fn array(&mut self) -> Option<String> {
        let b = self.more;
        let (cols, rows) = if self.n.old { (match u8_at(b, 0) { 0 => 256, n => n as usize }, u16_at(b, 1) as usize) } else { (u8_at(b, 0) as usize + 1, u16_at(b, 1) as usize + 1) };
        let (mut i, mut o) = (3, String::from("{"));
        for r in 0..rows {
            for c in 0..cols {
                if c > 0 { o.push(',') } else if r > 0 { o.push(';') }
                let kind = *b.get(i)?;
                i += 9;
                match kind {
                    0 => {}
                    1 => o += &crate::numfmt::plain(f64_at(b, i - 8)),
                    2 => {
                        i -= 8;
                        let (t, n) = if self.n.old { (self.n.code.unwrap_or(encoding_rs::WINDOWS_1252).decode_without_bom_handling(cut(b, i + 1, u8_at(b, i) as usize)).0.into_owned(), 1 + u8_at(b, i) as usize) } else { text(cut(b, i, usize::MAX), 2) };
                        i += n;
                        o += &quote(&t);
                    }
                    4 => o += if u8_at(b, i - 8) != 0 { "TRUE" } else { "FALSE" },
                    16 => o += error(u8_at(b, i - 8)),
                    _ => return None,
                }
                if o.len() > LONG { return None }
            }
        }
        self.more = cut(b, i, usize::MAX);
        Some(o + "}")
    }

    fn step(&mut self) -> Option<()> {
        let t = self.byte()?;
        // 값의 갈래(참조, 값, 배열)는 글에 드러나지 않는다.
        let t = if t < 0x20 { t } else { t & 0x1f | 0x20 };
        let old = self.n.old;
        let s = match t {
            0x03..=0x11 => return self.join(["+", "-", "*", "/", "^", "&", "<", "<=", "=", ">=", ">", "<>", " ", ",", ":"][t as usize - 3]),
            0x12 | 0x13 => { self.stack.last_mut()?.insert(0, if t == 0x12 { '+' } else { '-' }); return Some(()) }
            0x14 => { self.stack.last_mut()?.push('%'); return Some(()) }
            0x15 => { let s = self.stack.last_mut()?; s.insert(0, '('); s.push(')'); return Some(()) }
            0x16 => String::new(),
            0x17 => {
                if old { let n = self.byte()? as usize; let code = self.n.code.unwrap_or(encoding_rs::WINDOWS_1252); quote(&code.decode_without_bom_handling(self.take(n)?).0) } else { let (t, n) = text(cut(self.b, self.i, usize::MAX), 1); self.i += n; quote(&t) }
            }
            0x19 => {
                let (f, n) = (self.byte()?, self.word()? as usize);
                if f & 4 != 0 { self.take((n + 1) * 2)?; }
                if f & 16 != 0 { let s = self.stack.pop()?; self.stack.push(format!("SUM({s})")) }
                return Some(());
            }
            0x1c => error(self.byte()?).into(),
            0x1d => if self.byte()? != 0 { "TRUE".into() } else { "FALSE".into() },
            0x1e => self.word()?.to_string(),
            0x1f => crate::numfmt::plain(f64_at(self.take(8)?, 0)),
            0x20 => { self.take(7)?; self.array()? }
            0x21 => { let f = self.word()?; let n = self.n.funs.get(f as usize)?.1?; return self.call(f, n) }
            0x22 => { let n = self.byte()? & 0x7f; let f = self.word()?; return self.call(f, n as usize) }
            0x23 => { let i = self.word()? as usize; self.take(if old { 12 } else { 2 })?; self.n.names.get(i.checked_sub(1)?)?.clone() }
            0x24 => self.cell(false)?,
            0x25 => self.area(false)?,
            // 계산해 둔 자리는 건너뛰고 뒤에 이어지는 원래 식을 읽는다.
            0x26..=0x28 => { self.take(6)?; if t == 0x26 { self.more = cut(self.more, 2 + u16_at(self.more, 0) as usize * if old { 6 } else { 8 }, usize::MAX) } return Some(()) }
            0x29 => { self.take(2)?; return Some(()) }
            0x2a => { self.take(if old { 3 } else { 4 })?; "#REF!".into() }
            0x2b => { self.take(if old { 6 } else { 8 })?; "#REF!".into() }
            0x2c => self.cell(true)?,
            0x2d => self.area(true)?,
            0x39 if old => return None,
            0x39 => {
                let (x, i) = (self.word()? as usize, self.word()? as usize);
                self.take(2)?;
                let (whose, names) = self.n.books.get(self.n.refs.get(x)?.0)?;
                if *whose == Whose::Own { self.n.names.get(i.checked_sub(1)?)? } else if *whose == Whose::AddIn { names.get(i.checked_sub(1)?)? } else { return None }.clone()
            }
            0x3a => { let s = self.place()?; let c = self.cell(false)?; s? + &c }
            0x3b => { let s = self.place()?; let c = self.area(false)?; s? + &c }
            0x3c | 0x3d => { self.place()?; self.take(match (old, t) { (true, 0x3c) => 3, (true, _) => 6, (_, 0x3c) => 4, _ => 8 })?; "#REF!".into() }
            _ => return None,
        };
        self.stack.push(s);
        Some(())
    }
}

fn celled(n: &str) -> bool { let k = n.trim_end_matches(|c: char| c.is_ascii_digit()); k.len() < n.len() && k.len() < 4 && k.bytes().all(|b| b.is_ascii_alphabetic()) }
fn quote(t: &str) -> String { format!("\"{}\"", t.replace('"', "\"\"")) }
fn at(c: (i32, bool)) -> String { format!("{}{}", if c.1 { "" } else { "$" }, col_name(c.0 as u32)) }
fn line(r: (i32, bool)) -> String { format!("{}{}", if r.1 { "" } else { "$" }, r.0 + 1) }

/// 길이(`size`바이트)와 표시 뒤에 적힌 글. (글, 읽은 바이트 수)
pub fn text(b: &[u8], size: usize) -> (String, usize) {
    let n = if size == 1 { u8_at(b, 0) as usize } else { u16_at(b, 0) as usize };
    let f = u8_at(b, size);
    let mut i = size + 1;
    let runs = if f & 8 != 0 { i += 2; u16_at(b, i - 2) as usize * 4 } else { 0 };
    let more = if f & 4 != 0 { i += 4; u32_at(b, i - 4) as usize } else { 0 };
    let t = if f & 1 != 0 { let t = wide(cut(b, i, n * 2)); i += n * 2; t } else { let t = thin(cut(b, i, n)); i += n; t };
    (t, i.saturating_add(runs).saturating_add(more))
}
