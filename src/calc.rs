//! 수식을 읽고 계산한다. 파일과 화면은 모른다. 값과 수식을 넣어 두고, 바뀐 칸을 알려 주면 그것을 쓰는 칸만 다시 계산한다.

mod funs;

use crate::numfmt;
use compact_str::CompactString;
use funs::Ctx;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const ROWS: u32 = 1_048_576;
pub const COLS: u32 = 16_384;

/// (시트, 행, 열). 모두 0부터 센다.
pub type At = (usize, u32, u32);

/// 칸 하나의 값
#[derive(Clone, Debug, PartialEq, Default)]
pub enum V {
    #[default]
    None,
    N(f64),
    T(CompactString),
    B(bool),
    E(&'static str),
}

pub const DIV: &str = "#DIV/0!";
pub const VALUE: &str = "#VALUE!";
pub const REF: &str = "#REF!";
pub const NAME: &str = "#NAME?";
pub const NUM: &str = "#NUM!";
pub const NA: &str = "#N/A";
const ERRORS: [&str; 10] = [DIV, VALUE, REF, NAME, NUM, NA, "#NULL!", "#SPILL!", "#CALC!", "#GETTING_DATA"];

/// 파일에 적힌 오류 이름
pub fn error(s: &str) -> Option<&'static str> {
    ERRORS.into_iter().find(|e| e.eq_ignore_ascii_case(s))
}

/// 계산을 멈춘 까닭
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// 엑셀의 오류 값
    Er(&'static str),
    /// 이 칸을 먼저 계산해야 한다.
    Need(At),
    /// 아직 계산할 줄 모르는 것
    Cannot(String),
}
type Res<T> = Result<T, Stop>;
fn er<T>(e: &'static str) -> Res<T> {
    Err(Stop::Er(e))
}
fn cannot<T>(s: &str) -> Res<T> {
    Err(Stop::Cannot(s.into()))
}

/// 네모난 자리: 시트와 [첫 행, 첫 열, 끝 행, 끝 열]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area(pub usize, pub [u32; 4]);
impl Area {
    fn h(&self) -> usize {
        (self.1[2] - self.1[0] + 1) as usize
    }
    fn w(&self) -> usize {
        (self.1[3] - self.1[1] + 1) as usize
    }
    fn one(&self) -> bool {
        self.1[0] == self.1[2] && self.1[1] == self.1[3]
    }
    fn at(&self, i: usize, j: usize) -> At {
        (self.0, self.1[0] + i as u32, self.1[1] + j as u32)
    }
}

/// 행 차례로 늘어놓은 값들
#[derive(Clone, Debug, PartialEq)]
struct Mat {
    h: usize,
    w: usize,
    v: Vec<V>,
}
impl Mat {
    /// 한 줄이나 한 칸짜리는 되풀이해 쓴다. 벗어난 자리는 #N/A다.
    fn get(&self, i: usize, j: usize) -> V {
        let (i, j) = (if self.h == 1 { 0 } else { i }, if self.w == 1 { 0 } else { j });
        if i < self.h && j < self.w { self.v[i * self.w + j].clone() } else { V::E(NA) }
    }
}

#[derive(Clone, Debug)]
enum Val {
    One(V),
    Ref(Area),
    Arr(Mat),
}

#[derive(Clone, Debug)]
enum Ex {
    Lit(V),
    Area(Area),
    Arr(Mat),
    /// 비워 둔 인수
    Gap,
    Neg(Box<Ex>),
    Pct(Box<Ex>),
    Bin(Op, Box<Ex>, Box<Ex>),
    Span(Box<Ex>, Box<Ex>),
    Call(&'static Fun, Vec<Ex>),
    /// 읽었지만 계산할 줄 모르는 것
    Not(String, Vec<Ex>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op { Add, Sub, Mul, Div, Pow, Cat, Eq, Ne, Lt, Gt, Le, Ge }

/// 함수 하나: 이름, 인수의 수, 배열을 넣으면 하나씩 풀어 계산하는 인수(`*`는 모두)
#[derive(Debug)]
pub struct Fun(pub &'static str, u8, u8, &'static str);

const FUNS: &[Fun] = &[
    // 수학
    Fun("SUM", 1, 255, ""), Fun("SUMIF", 2, 3, "1"), Fun("SUMIFS", 3, 255, "even"), Fun("SUMPRODUCT", 1, 255, ""), Fun("PRODUCT", 1, 255, ""), Fun("SUBTOTAL", 2, 255, ""),
    Fun("SUMSQ", 1, 255, ""), Fun("ABS", 1, 1, "*"), Fun("INT", 1, 1, "*"), Fun("TRUNC", 1, 2, "*"), Fun("ROUND", 2, 2, "*"), Fun("ROUNDUP", 2, 2, "*"), Fun("ROUNDDOWN", 2, 2, "*"),
    Fun("MROUND", 2, 2, "*"), Fun("CEILING", 2, 2, "*"), Fun("FLOOR", 2, 2, "*"), Fun("CEILING.MATH", 1, 3, "*"), Fun("FLOOR.MATH", 1, 3, "*"), Fun("MOD", 2, 2, "*"),
    Fun("QUOTIENT", 2, 2, "*"), Fun("POWER", 2, 2, "*"), Fun("SQRT", 1, 1, "*"), Fun("EXP", 1, 1, "*"), Fun("LN", 1, 1, "*"), Fun("LOG", 1, 2, "*"), Fun("LOG10", 1, 1, "*"),
    Fun("PI", 0, 0, ""), Fun("SIGN", 1, 1, "*"), Fun("EVEN", 1, 1, "*"), Fun("ODD", 1, 1, "*"), Fun("RAND", 0, 0, ""), Fun("RANDBETWEEN", 2, 2, "*"), Fun("SIN", 1, 1, "*"),
    Fun("COS", 1, 1, "*"), Fun("TAN", 1, 1, "*"), Fun("ASIN", 1, 1, "*"), Fun("ACOS", 1, 1, "*"), Fun("ATAN", 1, 1, "*"), Fun("ATAN2", 2, 2, "*"), Fun("RADIANS", 1, 1, "*"),
    Fun("DEGREES", 1, 1, "*"), Fun("FACT", 1, 1, "*"), Fun("COMBIN", 2, 2, "*"), Fun("GCD", 1, 255, ""), Fun("LCM", 1, 255, ""),
    // 통계
    Fun("AVERAGE", 1, 255, ""), Fun("AVERAGEA", 1, 255, ""), Fun("AVERAGEIF", 2, 3, "1"), Fun("AVERAGEIFS", 3, 255, "even"), Fun("COUNT", 1, 255, ""), Fun("COUNTA", 1, 255, ""),
    Fun("COUNTBLANK", 1, 1, ""), Fun("COUNTIF", 2, 2, "1"), Fun("COUNTIFS", 2, 255, "odd"), Fun("MAX", 1, 255, ""), Fun("MIN", 1, 255, ""), Fun("MAXIFS", 3, 255, "even"),
    Fun("MINIFS", 3, 255, "even"), Fun("MEDIAN", 1, 255, ""), Fun("MODE", 1, 255, ""), Fun("MODE.SNGL", 1, 255, ""), Fun("LARGE", 2, 2, "1"), Fun("SMALL", 2, 2, "1"),
    Fun("RANK", 2, 3, "0"), Fun("RANK.EQ", 2, 3, "0"), Fun("RANK.AVG", 2, 3, "0"), Fun("STDEV", 1, 255, ""), Fun("STDEV.S", 1, 255, ""), Fun("STDEVP", 1, 255, ""),
    Fun("STDEV.P", 1, 255, ""), Fun("VAR", 1, 255, ""), Fun("VAR.S", 1, 255, ""), Fun("VARP", 1, 255, ""), Fun("VAR.P", 1, 255, ""), Fun("PERCENTILE", 2, 2, "1"),
    Fun("PERCENTILE.INC", 2, 2, "1"), Fun("QUARTILE", 2, 2, "1"), Fun("QUARTILE.INC", 2, 2, "1"), Fun("CORREL", 2, 2, ""),
    // 논리
    Fun("IF", 1, 3, "*"), Fun("IFS", 2, 254, "*"), Fun("IFERROR", 2, 2, "*"), Fun("IFNA", 2, 2, "*"), Fun("AND", 1, 255, ""), Fun("OR", 1, 255, ""), Fun("XOR", 1, 255, ""),
    Fun("NOT", 1, 1, "*"), Fun("TRUE", 0, 0, ""), Fun("FALSE", 0, 0, ""), Fun("SWITCH", 3, 254, "*"), Fun("CHOOSE", 2, 255, "0"),
    // 찾기
    Fun("VLOOKUP", 3, 4, "0"), Fun("HLOOKUP", 3, 4, "0"), Fun("LOOKUP", 2, 3, "0"), Fun("XLOOKUP", 3, 6, "0"), Fun("INDEX", 2, 3, ""), Fun("MATCH", 2, 3, "0"),
    Fun("XMATCH", 2, 4, "0"), Fun("OFFSET", 3, 5, ""), Fun("INDIRECT", 1, 2, ""), Fun("ROW", 0, 1, ""), Fun("COLUMN", 0, 1, ""), Fun("ROWS", 1, 1, ""), Fun("COLUMNS", 1, 1, ""),
    Fun("ADDRESS", 2, 5, "*"), Fun("HYPERLINK", 1, 2, "*"), Fun("SINGLE", 1, 1, ""), Fun("TRANSPOSE", 1, 1, ""),
    // 글자
    Fun("LEFT", 1, 2, "*"), Fun("RIGHT", 1, 2, "*"), Fun("MID", 3, 3, "*"), Fun("LEN", 1, 1, "*"), Fun("FIND", 2, 3, "*"), Fun("SEARCH", 2, 3, "*"), Fun("SUBSTITUTE", 3, 4, "*"),
    Fun("REPLACE", 4, 4, "*"), Fun("TRIM", 1, 1, "*"), Fun("CLEAN", 1, 1, "*"), Fun("UPPER", 1, 1, "*"), Fun("LOWER", 1, 1, "*"), Fun("PROPER", 1, 1, "*"),
    Fun("CONCATENATE", 1, 255, "*"), Fun("CONCAT", 1, 255, ""), Fun("TEXTJOIN", 3, 255, ""), Fun("TEXT", 2, 2, "*"), Fun("VALUE", 1, 1, "*"), Fun("REPT", 2, 2, "*"),
    Fun("EXACT", 2, 2, "*"), Fun("CHAR", 1, 1, "*"), Fun("CODE", 1, 1, "*"), Fun("UNICHAR", 1, 1, "*"), Fun("UNICODE", 1, 1, "*"), Fun("T", 1, 1, ""), Fun("N", 1, 1, ""),
    // 날짜
    Fun("TODAY", 0, 0, ""), Fun("NOW", 0, 0, ""), Fun("DATE", 3, 3, "*"), Fun("TIME", 3, 3, "*"), Fun("YEAR", 1, 1, "*"), Fun("MONTH", 1, 1, "*"), Fun("DAY", 1, 1, "*"),
    Fun("HOUR", 1, 1, "*"), Fun("MINUTE", 1, 1, "*"), Fun("SECOND", 1, 1, "*"), Fun("WEEKDAY", 1, 2, "*"), Fun("WEEKNUM", 1, 2, "*"), Fun("ISOWEEKNUM", 1, 1, "*"),
    Fun("DATEVALUE", 1, 1, "*"), Fun("TIMEVALUE", 1, 1, "*"), Fun("EDATE", 2, 2, "*"), Fun("EOMONTH", 2, 2, "*"), Fun("DATEDIF", 3, 3, "*"), Fun("DAYS", 2, 2, "*"),
    Fun("NETWORKDAYS", 2, 3, "01"), Fun("WORKDAY", 2, 3, "01"),
    // 정보
    Fun("ISBLANK", 1, 1, "*"), Fun("ISNUMBER", 1, 1, "*"), Fun("ISTEXT", 1, 1, "*"), Fun("ISNONTEXT", 1, 1, "*"), Fun("ISLOGICAL", 1, 1, "*"), Fun("ISERROR", 1, 1, "*"),
    Fun("ISERR", 1, 1, "*"), Fun("ISNA", 1, 1, "*"), Fun("ISEVEN", 1, 1, "*"), Fun("ISODD", 1, 1, "*"), Fun("NA", 0, 0, ""),
    // 돈
    Fun("PMT", 3, 5, "*"), Fun("IPMT", 4, 6, "*"), Fun("PPMT", 4, 6, "*"), Fun("FV", 3, 5, "*"), Fun("PV", 3, 5, "*"), Fun("NPER", 3, 5, "*"), Fun("RATE", 3, 6, "*"), Fun("NPV", 2, 255, ""),
    Fun("IRR", 1, 2, ""), Fun("SLN", 3, 3, "*"),
];

/// 엑셀 2010 뒤에 나와 파일에는 `_xlfn.`을 붙여 적는 함수
const NEW: &[&str] = &[
    "CONCAT", "TEXTJOIN", "IFS", "SWITCH", "MAXIFS", "MINIFS", "XLOOKUP", "XMATCH", "IFNA", "DAYS", "ISOWEEKNUM", "STDEV.S", "STDEV.P", "VAR.S", "VAR.P", "PERCENTILE.INC", "QUARTILE.INC",
    "RANK.EQ", "RANK.AVG", "MODE.SNGL", "CEILING.MATH", "FLOOR.MATH", "UNICHAR", "UNICODE", "XOR", "SINGLE",
];

fn fun(name: &str) -> Option<&'static Fun> {
    FUNS.iter().find(|f| f.0.eq_ignore_ascii_case(name))
}
impl Fun {
    /// i번째 인수에 배열을 넣으면 하나씩 풀어 계산하는지
    fn lifts(&self, i: usize) -> bool {
        match self.3 {
            "*" => true,
            "odd" => i % 2 == 1,
            "even" => i > 0 && i % 2 == 0,
            l => l.bytes().any(|b| (b - b'0') as usize == i),
        }
    }
}

/// 표(Ctrl+T로 만든 것). 칸 자리에는 머리글과 요약 행도 들어 있다.
pub struct Table {
    pub at: Area,
    pub head: u32,
    pub foot: u32,
    pub cols: Vec<String>,
}

#[derive(Default)]
pub struct Model {
    pub sheets: Vec<String>,
    /// (그 이름이 통하는 시트, 소문자 이름) → 가리키는 것
    pub names: HashMap<(Option<usize>, String), String>,
    pub tables: HashMap<String, Table>,
    pub date1904: bool,
    /// 지금 (엑셀의 날짜 수, 이 컴퓨터의 시각)
    pub now: f64,
    /// 숨은 행. 두 번째는 필터가 숨겼는지
    pub hidden: Vec<(BTreeSet<u32>, bool)>,
    /// 시트 → 열 → 행 → 값
    cells: Vec<Vec<BTreeMap<u32, V>>>,
    /// 수식이 든 칸 → (그 수식의 번호, 수식, 배열 수식인지)
    forms: HashMap<At, (u32, Box<str>, bool)>,
    /// 수식의 번호 → 칸. 수식을 바꾸면 새 번호를 주므로 `forms`의 번호와 다르면 옛것이다.
    // shortcut: 옛 번호를 치우지 않는다. 한 번에 수백만 번 고치면 그만큼 쌓인다.
    ids: Vec<At>,
    /// 칸 → 그 칸을 쓰는 수식들
    near: HashMap<At, Vec<u32>>,
    /// (시트, 열) → 그 열의 긴 범위를 쓰는 수식들: (첫 행, 끝 행, 번호)
    far: HashMap<(usize, u32), Vec<(u32, u32, u32)>>,
    /// 열이 아주 많은 범위를 쓰는 수식들
    wide: Vec<(Area, u32)>,
    /// 고칠 때마다 다시 계산하는 수식 (TODAY, OFFSET 등)
    loose: HashSet<At>,
    /// 다시 계산해야 하는데 아직 하지 않은 칸: (시트, 열) → 행
    pend: HashMap<(usize, u32), BTreeSet<u32>>,
    /// 파일에 값이 적혀 있지 않아 다음 셈에서 함께 셈할 수식
    bare: Vec<At>,
    /// 계산하지 않고 옛 값으로 두는 수식
    held: HashSet<At>,
    seed: AtomicU64,
}

/// 다시 계산한 결과
#[derive(Default, Debug)]
pub struct Done {
    /// 값이 달라진 칸
    pub changed: Vec<At>,
    /// 계산할 줄 몰라 옛 값으로 둔 칸과 그 까닭
    pub left: Vec<(At, String)>,
    /// 서로를 가리켜 계산할 수 없는 칸
    pub loops: Vec<At>,
}

impl Model {
    pub fn get(&self, at: At) -> &V {
        self.cells.get(at.0).and_then(|s| s.get(at.2 as usize)?.get(&at.1)).unwrap_or(&V::None)
    }
    pub fn put(&mut self, at: At, v: V) {
        let keep = v != V::None || self.forms.contains_key(&at);
        if self.cells.len() <= at.0 {
            self.cells.resize_with(at.0 + 1, Vec::new);
        }
        let cols = &mut self.cells[at.0];
        if cols.len() <= at.2 as usize {
            if !keep {
                return;
            }
            cols.resize_with(at.2 as usize + 1, BTreeMap::new);
        }
        if keep { cols[at.2 as usize].insert(at.1, v) } else { cols[at.2 as usize].remove(&at.1) };
    }
    pub fn formula(&self, at: At) -> Option<&str> {
        self.forms.get(&at).map(|f| &*f.1)
    }
    /// 배열로 셈하는 수식인지
    pub fn is_array(&self, at: At) -> bool {
        self.forms.get(&at).is_some_and(|f| f.2)
    }
    /// 수식이 하나라도 있는지
    pub fn any(&self) -> bool {
        !self.forms.is_empty()
    }
    /// 수식이 든 모든 칸
    pub fn all(&self) -> Vec<At> {
        self.forms.keys().copied().collect()
    }
    /// 여러 칸에 걸친 배열 수식처럼 계산할 수 없는 칸으로 둔다.
    pub fn hold(&mut self, at: At, on: bool) {
        if on {
            self.held.insert(at);
        }
    }
    /// 칸의 수식을 바꾸거나(`=` 없이) 지운다.
    pub fn set(&mut self, at: At, f: Option<&str>, array: bool) {
        self.loose.remove(&at);
        self.held.remove(&at);
        let Some(f) = f else {
            self.forms.remove(&at);
            return;
        };
        let id = self.ids.len() as u32;
        self.ids.push(at);
        let v = self.get(at).clone();
        if v == V::None {
            self.bare.push(at);
        }
        self.forms.insert(at, (id, f.into(), array));
        self.put(at, v);
        // 읽지 못하는 수식은 무엇을 쓰는지 알 수 없어 옛 값 그대로 둔다.
        let Ok(x) = self.parse(f, at) else { return };
        let (mut uses, mut loose) = (vec![], false);
        walk(&x, &mut |x| match x {
            Ex::Area(a) => uses.push(*a),
            Ex::Call(f, _) => loose |= matches!(f.0, "TODAY" | "NOW" | "RAND" | "RANDBETWEEN" | "OFFSET" | "INDIRECT"),
            _ => {}
        });
        if loose {
            self.loose.insert(at);
        }
        for a in uses {
            let [r0, c0, r1, c1] = a.1;
            if a.h() * a.w() <= 64 {
                for (i, j) in (0..a.h()).flat_map(|i| (0..a.w()).map(move |j| (i, j))) {
                    self.near.entry(a.at(i, j)).or_default().push(id);
                }
            } else if a.w() <= 64 {
                for c in c0..=c1 {
                    self.far.entry((a.0, c)).or_default().push((r0, r1, id));
                }
            } else {
                self.wide.push((a, id));
            }
        }
    }

    /// 이 칸을 쓰는 수식이 든 칸들
    fn users(&self, at: At) -> impl Iterator<Item = At> + '_ {
        let near = self.near.get(&at).into_iter().flatten().copied();
        let far = self.far.get(&(at.0, at.2)).into_iter().flatten().filter(move |f| (f.0..=f.1).contains(&at.1)).map(|f| f.2);
        let wide = self.wide.iter().filter(move |(a, _)| a.0 == at.0 && (a.1[0]..=a.1[2]).contains(&at.1) && (a.1[1]..=a.1[3]).contains(&at.2)).map(|w| w.1);
        near.chain(far).chain(wide).map(|id| (id, self.ids[id as usize])).filter(|(id, at)| self.forms.get(at).is_some_and(|f| f.0 == *id)).map(|x| x.1)
    }

    fn pending(&self, at: At) -> bool {
        self.pend.get(&(at.0, at.2)).is_some_and(|p| p.contains(&at.1))
    }
    fn settle(&mut self, at: At) {
        if let Some(p) = self.pend.get_mut(&(at.0, at.2)) {
            p.remove(&at.1);
        }
    }

    /// 값이나 수식을 바꾼 칸들을 알려 주면 그것을 쓰는 칸까지 모두 다시 계산한다.
    pub fn recalc(&mut self, changed: &[At]) -> Done {
        let changed = &[changed, &std::mem::take(&mut self.bare)].concat()[..];
        let mut dirty: Vec<At> = vec![];
        let mut seen: HashSet<At> = HashSet::new();
        for at in changed.iter().chain(&self.loose).filter(|a| self.forms.contains_key(a)) {
            if seen.insert(*at) {
                dirty.push(*at);
            }
        }
        let mut queue: Vec<At> = changed.iter().copied().chain(self.loose.iter().copied()).collect();
        while let Some(p) = queue.pop() {
            for u in self.users(p) {
                if seen.insert(u) {
                    dirty.push(u);
                    queue.push(u);
                }
            }
        }
        for at in &dirty {
            self.pend.entry((at.0, at.2)).or_default().insert(at.1);
        }
        let mut out = Done::default();
        let (mut stack, mut open): (Vec<At>, HashSet<At>) = (vec![], HashSet::new());
        for start in dirty {
            stack.push(start);
            open.insert(start);
            while let Some(&at) = stack.last() {
                if self.pending(at) {
                    match self.eval(at) {
                        Err(Stop::Need(b)) if open.insert(b) => {
                            stack.push(b);
                            continue;
                        }
                        // 서로를 가리킨다. 옛 값이 없으면 엑셀처럼 0이다.
                        Err(Stop::Need(b)) => {
                            let from = stack.iter().position(|s| *s == b).unwrap_or(0);
                            for at in stack[from..].to_vec() {
                                if *self.get(at) == V::None {
                                    self.put(at, V::N(0.0));
                                    out.changed.push(at);
                                }
                                self.settle(at);
                                out.loops.push(at);
                            }
                        }
                        Err(Stop::Cannot(why)) => out.left.push((at, why)),
                        r => {
                            let v = match r {
                                Ok(v) => v,
                                Err(Stop::Er(e)) => V::E(e),
                                _ => unreachable!(),
                            };
                            if *self.get(at) != v {
                                self.put(at, v);
                                out.changed.push(at);
                            }
                        }
                    }
                    self.settle(at);
                }
                open.remove(&at);
                stack.pop();
            }
        }
        self.pend.clear();
        out
    }

    /// 한 칸의 수식을 계산한다.
    fn eval(&self, at: At) -> Res<V> {
        let Some((_, f, array)) = self.forms.get(&at) else { return Ok(self.get(at).clone()) };
        if self.held.contains(&at) {
            return cannot("여러 칸에 걸친 배열 수식은 계산할 수 없습니다.");
        }
        let x = self.parse(f, at).map_err(Stop::Cannot)?;
        let c = Ctx { m: self, at, arr: *array };
        Ok(match c.one(&x)? {
            V::None => V::N(0.0),
            V::N(n) if !n.is_finite() => V::E(NUM),
            v => v,
        })
    }

    /// 수식이 내놓는 값들. 범위면 칸마다 하나씩이다.
    pub fn list(&self, f: &str, at: At) -> Result<Vec<V>, String> {
        let x = self.parse(f, at)?;
        let c = Ctx { m: self, at, arr: true };
        c.val(&x).and_then(|v| c.spread(v)).map(|m| m.v).map_err(|e| match e { Stop::Cannot(w) => w, _ => "목록이 가리키는 자리를 읽을 수 없습니다.".into() })
    }

    /// 사용자가 적은 수식(`=` 없이)을 파일에 적을 글로 바꾼다. 두 번째 값은 배열 수식으로 적어야 하는지다.
    pub fn accept(&self, f: &str, at: At) -> Result<(String, bool), String> {
        let text = f.trim();
        let x = self.parse(text, at)?;
        let mut bad = None;
        let mut array = false;
        walk(&x, &mut |x| match x {
            Ex::Not(why, _) => bad = Some(why.clone()),
            // 이 둘은 배열 수식이 아니어도 범위를 풀어 셈한다.
            Ex::Call(f, a) if !matches!(f.0, "SUMPRODUCT" | "LOOKUP") => array |= a.iter().enumerate().any(|(i, x)| !f.lifts(i) && !matches!(x, Ex::Area(_)) && wide(x, true) && !wide(x, false)),
            _ => {}
        });
        if let Some(w) = bad {
            return Err(w);
        }
        Ok((tidy(text), array))
    }

    fn parse(&self, f: &str, at: At) -> Result<Ex, String> {
        let mut p = Parser { m: self, s: f, i: 0, at, deep: 0 };
        let x = p.compare()?;
        p.space();
        if p.i < f.len() { Err(p.bad()) } else { Ok(x) }
    }

    fn sheet(&self, name: &str) -> Option<usize> {
        let low = name.to_lowercase();
        self.sheets.iter().position(|s| s.to_lowercase() == low)
    }
    /// 자료가 있는 마지막 행 다음과 마지막 열 다음. 모든 시트를 통틀어 센다.
    fn extent(&self) -> (u32, u32) {
        self.cells.iter().fold((1, 1), |m, s| (s.iter().filter_map(|c| c.last_key_value()).map(|c| c.0 + 1).max().unwrap_or(0).max(m.0), m.1.max(s.len() as u32)))
    }
    fn random(&self) -> f64 {
        let mut x = self.seed.load(Relaxed) ^ self.now.to_bits() | 1;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let x = x.wrapping_mul(0x2545_f491_4f6c_dd1d);
        self.seed.store(x, Relaxed);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// 수식의 모든 조각을 훑는다.
fn walk(x: &Ex, f: &mut dyn FnMut(&Ex)) {
    f(x);
    match x {
        Ex::Neg(a) | Ex::Pct(a) => walk(a, f),
        Ex::Bin(_, a, b) | Ex::Span(a, b) => {
            walk(a, f);
            walk(b, f);
        }
        Ex::Call(_, l) | Ex::Not(_, l) => l.iter().for_each(|a| walk(a, f)),
        _ => {}
    }
}

/// 값이 여럿 나올 수 있는지. `arr`: 범위도 배열로 푼다.
fn wide(x: &Ex, arr: bool) -> bool {
    match x {
        Ex::Arr(_) => true,
        Ex::Area(a) => arr && !a.one(),
        Ex::Neg(a) | Ex::Pct(a) => wide(a, arr),
        Ex::Bin(_, a, b) => wide(a, arr) || wide(b, arr),
        Ex::Call(f, a) => match f.0 {
            "ROW" | "COLUMN" => arr && a.first().is_some_and(|x| !matches!(x, Ex::Area(a) if a.one())),
            "TRANSPOSE" => true,
            _ => a.iter().enumerate().any(|(i, x)| f.lifts(i) && wide(x, arr)),
        },
        _ => false,
    }
}

/// 함수 이름은 크게, 새 함수에는 `_xlfn.`을 붙이고, `[@열]`은 파일에 적는 꼴로 바꾼다.
fn tidy(f: &str) -> String {
    let mut o = String::with_capacity(f.len() + 8);
    let mut rest = f;
    while let Some(c) = rest.chars().next() {
        let n = match c {
            '"' | '\'' => rest[1..].find(c).map_or(rest.len(), |n| n + 2),
            '[' => bracket(rest),
            c if word(c) => rest.find(|c| !word(c)).unwrap_or(rest.len()),
            c => c.len_utf8(),
        };
        let (run, next) = rest.split_at(n);
        rest = next;
        if c == '[' && run.starts_with("[@") {
            let col = run[2..run.len() - 1].trim_start_matches('[').trim_end_matches(']');
            o += &if col.is_empty() { "[#This Row]".to_string() } else { format!("[[#This Row],[{col}]]") };
        } else if word(c) && next.trim_start().starts_with('(') {
            let up = run.to_uppercase();
            if NEW.contains(&up.as_str()) {
                o += "_xlfn.";
            }
            o += &up;
        } else if word(c) && !next.starts_with(['!', '[']) && (cell(run).is_some() || matches!(run.to_uppercase().as_str(), "TRUE" | "FALSE")) {
            o += &run.to_uppercase();
        } else {
            o += run;
        }
    }
    o
}

/// 파일에만 적는 머리말을 뗀 수식. 화면에 보일 때 쓴다.
pub fn shown(f: &str) -> std::borrow::Cow<'_, str> {
    if !f.contains("_xl") {
        return f.into();
    }
    f.replace("_xlfn.", "").replace("_xlws.", "").replace("_xlpm.", "").into()
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || "$_.\\?".contains(c)
}

/// `[`로 시작하는 글에서 짝이 맞는 `]`까지의 길이
fn bracket(s: &str) -> usize {
    let mut deep = 0;
    let end = s.char_indices().find(|(_, c)| {
        deep += (*c == '[') as i32 - (*c == ']') as i32;
        deep == 0
    });
    end.map_or(s.len(), |(i, _)| i + 1)
}

/// `$B$12` → (행, 열). 0부터 센다.
fn cell(s: &str) -> Option<(u32, u32)> {
    let s = s.strip_prefix('$').unwrap_or(s);
    let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    let c = column(&s[..n])?;
    let r = s[n..].strip_prefix('$').unwrap_or(&s[n..]);
    if r.starts_with(['0', '+']) {
        return None;
    }
    let r: u32 = r.parse().ok()?;
    (r <= ROWS).then(|| (r - 1, c))
}

fn column(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let n = s.bytes().fold(0, |a, b| a * 26 + (b.to_ascii_uppercase() - 64) as u32);
    (n <= COLS).then(|| n - 1)
}

struct Parser<'a> {
    m: &'a Model,
    s: &'a str,
    i: usize,
    at: At,
    deep: u32,
}

impl<'a> Parser<'a> {
    fn space(&mut self) {
        let r = &self.s[self.i..];
        self.i += r.len() - r.trim_start().len();
    }
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn eat(&mut self, t: &str) -> bool {
        self.space();
        let hit = self.rest().starts_with(t);
        self.i += if hit { t.len() } else { 0 };
        hit
    }
    fn bad(&self) -> String {
        match self.rest().trim() {
            "" => "수식이 끝나지 않았습니다. 괄호나 값이 빠졌는지 봐 주세요.".into(),
            r => format!("수식에서 '{}' 부분을 읽을 수 없습니다.", r.chars().take(20).collect::<String>()),
        }
    }

    fn chain(&mut self, ops: &[(&str, Op)], next: fn(&mut Self) -> Result<Ex, String>) -> Result<Ex, String> {
        let mut a = next(self)?;
        while let Some((_, op)) = ops.iter().find(|(t, _)| self.eat(t)) {
            a = Ex::Bin(*op, Box::new(a), Box::new(next(self)?));
        }
        Ok(a)
    }
    fn compare(&mut self) -> Result<Ex, String> {
        self.deep += 1;
        if self.deep > 200 {
            return Err("수식의 괄호가 너무 깊습니다.".into());
        }
        let x = self.chain(&[("<>", Op::Ne), ("<=", Op::Le), (">=", Op::Ge), ("=", Op::Eq), ("<", Op::Lt), (">", Op::Gt)], Self::cat);
        self.deep -= 1;
        x
    }
    fn cat(&mut self) -> Result<Ex, String> {
        self.chain(&[("&", Op::Cat)], Self::add)
    }
    fn add(&mut self) -> Result<Ex, String> {
        self.chain(&[("+", Op::Add), ("-", Op::Sub)], Self::mul)
    }
    fn mul(&mut self) -> Result<Ex, String> {
        self.chain(&[("*", Op::Mul), ("/", Op::Div)], Self::pow)
    }
    fn pow(&mut self) -> Result<Ex, String> {
        self.chain(&[("^", Op::Pow)], Self::sign)
    }
    /// 엑셀은 `-2^2`를 4로 셈한다. 부호가 거듭제곱보다 먼저다.
    fn sign(&mut self) -> Result<Ex, String> {
        let mut minus = 0;
        loop {
            if self.eat("-") {
                minus += 1;
            } else if !self.eat("+") {
                break;
            }
        }
        let mut x = self.span()?;
        while self.eat("%") {
            x = Ex::Pct(Box::new(x));
        }
        // `--`는 참과 거짓을 1과 0으로 바꾼다.
        let neg = |x| Ex::Neg(Box::new(x));
        Ok(match minus {
            0 => x,
            n if n % 2 == 1 => neg(x),
            _ => neg(neg(x)),
        })
    }
    fn span(&mut self) -> Result<Ex, String> {
        let mut a = self.atom()?;
        while self.eat(":") {
            let b = self.atom()?;
            a = match (&a, &b) {
                (Ex::Area(a), Ex::Area(b)) => Ex::Area(join(*a, *b)),
                _ => Ex::Span(Box::new(a), Box::new(b)),
            };
        }
        Ok(a)
    }

    fn atom(&mut self) -> Result<Ex, String> {
        self.space();
        let r = self.rest();
        let c = r.chars().next().ok_or_else(|| self.bad())?;
        match c {
            '(' => {
                self.i += 1;
                let x = self.compare()?;
                if self.eat(")") { Ok(x) } else { Err(self.bad()) }
            }
            '"' => {
                let t = self.quoted('"')?;
                Ok(Ex::Lit(V::T(t.into())))
            }
            '{' => self.array(),
            '#' => {
                let e = ERRORS.into_iter().find(|e| r.get(..e.len()).is_some_and(|t| t.eq_ignore_ascii_case(e))).ok_or_else(|| self.bad())?;
                self.i += e.len();
                Ok(Ex::Lit(V::E(e)))
            }
            '@' => {
                self.i += 1;
                Ok(Ex::Call(fun("SINGLE").unwrap(), vec![self.span()?]))
            }
            '\'' => {
                let name = self.quoted('\'')?;
                if !self.eat("!") {
                    return Err(self.bad());
                }
                self.on_sheet(&name)
            }
            // 다른 파일을 가리킨다: `[1]시트!A1`
            '[' => {
                let n = bracket(r);
                self.i += n;
                let n = self.rest().find('!').ok_or_else(|| self.bad())?;
                self.i += n + 1;
                self.outside("다른 파일을 쓰는 수식은 계산할 수 없습니다.")
            }
            '0'..='9' | '.' => {
                // 행 전체: `3:5`
                let n = r.bytes().take_while(u8::is_ascii_digit).count();
                if let Some(a) = self.rows(self.at.0) {
                    return Ok(a);
                }
                let mut k = n;
                let b = r.as_bytes();
                if b.get(k) == Some(&b'.') {
                    k += 1 + b[k + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
                }
                if matches!(b.get(k), Some(b'e' | b'E')) {
                    let j = k + 1 + matches!(b.get(k + 1), Some(b'+' | b'-')) as usize;
                    let d = b[j.min(b.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
                    k = if d > 0 { j + d } else { k };
                }
                let v = r[..k].parse().map_err(|_| self.bad())?;
                self.i += k;
                Ok(Ex::Lit(V::N(v)))
            }
            c if word(c) => self.name(),
            _ => Err(self.bad()),
        }
    }

    /// 따옴표로 싼 글. 두 번 겹친 따옴표는 따옴표 하나다.
    fn quoted(&mut self, q: char) -> Result<String, String> {
        let r = self.rest();
        let mut o = String::new();
        let mut it = r.char_indices().skip(1).peekable();
        while let Some((i, c)) = it.next() {
            if c != q {
                o.push(c);
            } else if it.peek().is_some_and(|n| n.1 == q) {
                o.push(q);
                it.next();
            } else {
                self.i += i + 1;
                return Ok(o);
            }
        }
        Err("따옴표가 닫히지 않았습니다.".into())
    }

    fn array(&mut self) -> Result<Ex, String> {
        self.i += 1;
        let (mut v, mut w, mut h, mut k) = (vec![], 0, 1, 0);
        loop {
            let minus = self.eat("-");
            let x = match self.atom()? {
                Ex::Lit(V::N(n)) if minus => V::N(-n),
                Ex::Lit(x) if !minus => x,
                _ => return Err(self.bad()),
            };
            v.push(x);
            k += 1;
            let end = !self.eat(",");
            if end {
                if h > 1 && k != w {
                    return Err("배열의 행마다 값의 수가 다릅니다.".into());
                }
                (w, k) = (k, 0);
                if self.eat("}") {
                    return Ok(Ex::Arr(Mat { h, w, v }));
                }
                if !self.eat(";") {
                    return Err(self.bad());
                }
                h += 1;
            }
        }
    }

    /// `3:5`, `$3:$5`
    fn rows(&mut self, sheet: usize) -> Option<Ex> {
        let (a, b) = self.rest().split_once(':')?;
        let n = b.find(|c: char| !(c.is_ascii_digit() || c == '$')).unwrap_or(b.len());
        let row = |s: &str| s.strip_prefix('$').unwrap_or(s).parse::<u32>().ok().filter(|r| (1..=ROWS).contains(r)).map(|r| r - 1);
        let (x, y) = (row(a)?, row(&b[..n])?);
        self.i += a.len() + 1 + n;
        Some(Ex::Area(Area(sheet, [x.min(y), 0, x.max(y), COLS - 1])))
    }
    /// `A:C`, `$A:$C`
    fn columns(&mut self, sheet: usize) -> Option<Ex> {
        let (a, b) = self.rest().split_once(':')?;
        let n = b.find(|c: char| !word(c)).unwrap_or(b.len());
        let col = |s: &str| column(s.strip_prefix('$').unwrap_or(s));
        let (x, y) = (col(a)?, col(&b[..n])?);
        self.i += a.len() + 1 + n;
        Some(Ex::Area(Area(sheet, [0, x.min(y), ROWS - 1, x.max(y)])))
    }

    /// 계산하지 못하는 자리를 건너뛴다.
    fn outside(&mut self, why: &str) -> Result<Ex, String> {
        let n = self.rest().find(|c: char| !word(c) && c != ':').unwrap_or(self.rest().len());
        self.i += n;
        Ok(Ex::Not(why.into(), vec![]))
    }

    fn on_sheet(&mut self, name: &str) -> Result<Ex, String> {
        if name.contains('[') {
            return self.outside("다른 파일을 쓰는 수식은 계산할 수 없습니다.");
        }
        let Some(s) = self.m.sheet(name) else {
            return if name.contains(':') { self.outside("여러 시트를 한꺼번에 쓰는 수식은 계산할 수 없습니다.") } else { Err(format!("'{name}' 시트가 없습니다.")) };
        };
        if self.eat("#REF!") {
            return Ok(Ex::Lit(V::E(REF)));
        }
        if let Some(x) = self.rows(s).or_else(|| self.columns(s)) {
            return Ok(x);
        }
        let r = self.rest();
        let n = r.find(|c| !word(c)).unwrap_or(r.len());
        self.i += n;
        match cell(&r[..n]) {
            Some((r, c)) => Ok(Ex::Area(Area(s, [r, c, r, c]))),
            None => self.named(&r[..n], s),
        }
    }

    fn named(&mut self, name: &str, sheet: usize) -> Result<Ex, String> {
        let low = name.to_lowercase();
        let to = self.m.names.get(&(Some(sheet), low.clone())).or_else(|| self.m.names.get(&(None, low)));
        let to = to.ok_or_else(|| format!("'{name}'은(는) 모르는 이름입니다. 글자는 큰따옴표로 싸 주세요."))?;
        let mut p = Parser { m: self.m, s: to.trim_start_matches('='), i: 0, at: self.at, deep: self.deep + 20 };
        let x = p.compare()?;
        p.space();
        // 이름이 떨어진 자리 여럿을 가리키는 것은 다루지 않는다.
        Ok(if p.rest().is_empty() { x } else { Ex::Not(format!("'{name}' 이름이 가리키는 자리를 계산할 수 없습니다."), vec![]) })
    }

    fn name(&mut self) -> Result<Ex, String> {
        let r = self.rest();
        let n = r.find(|c| !word(c)).unwrap_or(r.len());
        let (run, next) = r.split_at(n);
        if next.starts_with('!') {
            self.i += n + 1;
            return self.on_sheet(run);
        }
        // `시트1:시트3!A1`
        if let Some((_, k)) = next.strip_prefix(':').map(|t| t.split_at(t.find(|c| !word(c)).unwrap_or(t.len()))).filter(|(a, b)| !a.is_empty() && b.starts_with('!')) {
            self.i = self.s.len() - k.len() + 1;
            return self.outside("여러 시트를 한꺼번에 쓰는 수식은 계산할 수 없습니다.");
        }
        if next.trim_start().starts_with('(') {
            self.i += n;
            self.eat("(");
            return self.call(run);
        }
        if next.starts_with('[') {
            let k = bracket(next);
            self.i += n + k;
            let t = self.m.tables.get(&run.to_lowercase()).ok_or_else(|| format!("'{run}' 표가 없습니다."))?;
            return t.pick(&next[1..k.max(2) - 1], self.at).map(|r| r.map_or(Ex::Lit(V::E(REF)), Ex::Area)).ok_or_else(|| format!("'{run}' 표에 '{}' 열이 없습니다.", &next[1..k.max(2) - 1]));
        }
        if let Some(x) = self.rows(self.at.0).or_else(|| self.columns(self.at.0)) {
            return Ok(x);
        }
        self.i += n;
        if let Some((r, c)) = cell(run) {
            return Ok(Ex::Area(Area(self.at.0, [r, c, r, c])));
        }
        match run.to_uppercase().as_str() {
            "TRUE" => Ok(Ex::Lit(V::B(true))),
            "FALSE" => Ok(Ex::Lit(V::B(false))),
            _ => match self.m.tables.get(&run.to_lowercase()) {
                Some(t) => Ok(t.pick("", self.at).flatten().map_or(Ex::Lit(V::E(REF)), Ex::Area)),
                None => self.named(run, self.at.0),
            },
        }
    }

    fn call(&mut self, name: &str) -> Result<Ex, String> {
        let mut args = vec![];
        if !self.eat(")") {
            loop {
                self.space();
                args.push(if self.rest().starts_with([',', ')']) { Ex::Gap } else { self.compare()? });
                if self.eat(")") {
                    break;
                }
                if !self.eat(",") {
                    return Err(self.bad());
                }
            }
        }
        let name = shown(name);
        let Some(f) = fun(&name) else {
            return Ok(Ex::Not(format!("{} 함수는 아직 계산할 수 없습니다. 이름이 맞는지 봐 주세요.", name.to_uppercase()), args));
        };
        if args.len() < f.1 as usize || args.len() > f.2 as usize {
            return Err(format!("{} 함수에 넣은 값의 수가 맞지 않습니다.", f.0));
        }
        Ok(Ex::Call(f, args))
    }
}

fn join(a: Area, b: Area) -> Area {
    Area(a.0, [a.1[0].min(b.1[0]), a.1[1].min(b.1[1]), a.1[2].max(b.1[2]), a.1[3].max(b.1[3])])
}

impl Table {
    /// 대괄호 안의 글이 가리키는 자리. 그런 열이 없으면 None, 있지만 이 행에는 없으면 Some(None)
    fn pick(&self, s: &str, at: At) -> Option<Option<Area>> {
        let [r0, c0, r1, c1] = self.at.1;
        let mut items: Vec<String> = vec![];
        let mut rest = s.trim();
        let mut this = false;
        if let Some(t) = rest.strip_prefix('@') {
            (this, rest) = (true, t.trim());
        }
        if rest.starts_with('[') {
            while rest.starts_with('[') {
                let n = bracket(rest);
                items.push(rest[1..n.max(2) - 1].into());
                rest = rest[n..].trim_start().trim_start_matches([',', ':']).trim_start();
            }
            if !rest.is_empty() {
                return None;
            }
        } else if !rest.is_empty() {
            items.push(rest.into());
        }
        let (mut rows, mut cols): (Vec<[u32; 2]>, Vec<u32>) = (vec![], vec![]);
        for i in &items {
            match i.to_lowercase().as_str() {
                "#all" => rows.push([r0, r1]),
                "#headers" => rows.push([r0, r0 + self.head.max(1) - 1]),
                "#data" => rows.push([r0 + self.head, r1 - self.foot]),
                "#totals" => rows.push([r1 + 1 - self.foot.max(1), r1]),
                "#this row" => this = true,
                _ => {
                    // 열 이름의 특별한 글자 앞에는 작은따옴표가 붙는다.
                    let (mut name, mut it) = (String::new(), i.chars());
                    while let Some(c) = it.next() {
                        name.extend(if c == '\'' { it.next() } else { Some(c) });
                    }
                    let low = name.to_lowercase();
                    cols.push(c0 + self.cols.iter().position(|c| c.to_lowercase() == low)? as u32);
                }
            }
        }
        if this {
            if at.0 != self.at.0 || !(r0 + self.head..=r1 - self.foot).contains(&at.1) {
                return Some(None);
            }
            rows.push([at.1; 2]);
        }
        if rows.is_empty() {
            rows.push([r0 + self.head, r1 - self.foot]);
        }
        let (a, b) = rows.iter().fold((u32::MAX, 0), |m, r| (m.0.min(r[0]), m.1.max(r[1])));
        let (c, d) = if cols.is_empty() { (c0, c1) } else { cols.iter().fold((u32::MAX, 0), |m, c| (m.0.min(*c), m.1.max(*c))) };
        Some((a <= b).then_some(Area(self.at.0, [a, c, b, d])))
    }
}

// ───────────────────────── 값 ─────────────────────────

/// 15자리까지 같으면 같은 수로 본다. 엑셀도 그렇게 한다.
fn same(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() < a.abs() * 2f64.powi(-48)
}

/// 15자리로 다듬은 수
fn clean(v: f64) -> f64 {
    format!("{v:.14e}").parse().unwrap_or(v)
}

impl V {
    pub fn num(&self) -> Res<f64> {
        match self {
            V::None => Ok(0.0),
            V::N(n) => Ok(*n),
            V::B(b) => Ok(*b as u8 as f64),
            V::T(t) => typed(t, 0.0).map(|t| t.0).ok_or(Stop::Er(VALUE)),
            V::E(e) => er(e),
        }
    }
    pub fn text(&self) -> Res<CompactString> {
        Ok(match self {
            V::None => "".into(),
            V::N(n) => numfmt::plain(*n).into(),
            V::B(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            V::T(t) => t.clone(),
            V::E(e) => return er(e),
        })
    }
    fn truth(&self) -> Res<bool> {
        match self {
            V::T(t) if t.eq_ignore_ascii_case("true") => Ok(true),
            V::T(t) if t.eq_ignore_ascii_case("false") => Ok(false),
            V::T(_) => er(VALUE),
            v => Ok(v.num()? != 0.0),
        }
    }
    fn ok(self) -> Res<V> {
        match self {
            V::E(e) => er(e),
            v => Ok(v),
        }
    }
}

/// 엑셀의 차례: 수 < 글자 < 논리값. 빈 칸은 견주는 쪽에 맞춰 0이나 빈 글이 된다.
fn order(a: &V, b: &V) -> Ordering {
    let kind = |v: &V| match v {
        V::None | V::N(_) => 0,
        V::T(_) => 1,
        _ => 2,
    };
    match (a, b) {
        (V::None, V::T(t)) => if t.is_empty() { Ordering::Equal } else { Ordering::Less },
        (V::T(_), V::None) => order(b, a).reverse(),
        (V::None, V::B(b)) => false.cmp(b),
        (V::B(a), V::None) => a.cmp(&false),
        (V::T(a), V::T(b)) if a.is_ascii() && b.is_ascii() => a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase())),
        (V::T(a), V::T(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (V::B(a), V::B(b)) => a.cmp(b),
        _ if kind(a) == 0 && kind(b) == 0 => {
            let (a, b) = (a.num().unwrap_or(0.0), b.num().unwrap_or(0.0));
            if same(a, b) { Ordering::Equal } else { a.total_cmp(&b) }
        }
        _ => kind(a).cmp(&kind(b)),
    }
}

/// `*`와 `?`가 든 글과 견준다. `~`는 그다음 글자를 그대로 읽는다. 둘 다 소문자여야 한다.
fn wild(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| wild(&p[1..], &s[i..])),
        Some('?') => !s.is_empty() && wild(&p[1..], &s[1..]),
        Some('~') if p.len() > 1 => s.first() == Some(&p[1]) && wild(&p[2..], &s[1..]),
        Some(c) => s.first() == Some(c) && wild(&p[1..], &s[1..]),
    }
}

/// 찾을 값과 같은지. 글자에는 `*`와 `?`를 쓸 수 있다.
fn finder(key: &V, wilds: bool) -> impl Fn(&V) -> bool + '_ {
    let pat: Option<Vec<char>> = match key {
        V::T(t) if wilds && t.contains(['*', '?', '~']) => Some(t.to_lowercase().chars().take(255).collect()),
        _ => None,
    };
    move |v| match (&pat, v) {
        (Some(p), V::T(t)) => wild(p, &t.to_lowercase().chars().collect::<Vec<_>>()),
        (Some(_), _) | (_, V::None | V::E(_)) => false,
        _ => order(key, v) == Ordering::Equal,
    }
}

/// COUNTIF 같은 함수의 조건: `">=10"`, `"김*"`, 12
struct Rule {
    op: Op,
    key: V,
    pat: Option<Vec<char>>,
}
impl Rule {
    fn new(v: &V) -> Rule {
        let V::T(t) = v else { return Rule { op: Op::Eq, key: if *v == V::None { V::N(0.0) } else { v.clone() }, pat: None } };
        let ops = [("<>", Op::Ne), ("<=", Op::Le), (">=", Op::Ge), ("=", Op::Eq), ("<", Op::Lt), (">", Op::Gt)];
        let (op, rest, told) = ops.iter().find_map(|(p, o)| Some((*o, t.strip_prefix(p)?, true))).unwrap_or((Op::Eq, t, false));
        let low = rest.to_lowercase();
        let key = match typed(rest, 0.0) {
            Some((n, _)) => V::N(n),
            None if low == "true" || low == "false" => V::B(low == "true"),
            None => match error(rest) {
                Some(e) => V::E(e),
                // `"="`과 `"<>"`는 빈 칸을, `""`는 빈 칸과 빈 글을 뜻한다.
                None if rest.is_empty() && told => V::None,
                None => V::T(rest.into()),
            },
        };
        let pat = matches!(key, V::T(_)) && matches!(op, Op::Eq | Op::Ne) && low.contains(['*', '?', '~']);
        Rule { op, key, pat: pat.then(|| low.chars().take(255).collect()) }
    }
    fn fits(&self, v: &V) -> bool {
        let eq = || match (&self.pat, &self.key, v) {
            (Some(p), _, V::T(t)) => wild(p, &t.to_lowercase().chars().collect::<Vec<_>>()),
            (Some(_), ..) => false,
            (_, V::None, v) => *v == V::None,
            (_, V::T(k), V::None) => k.is_empty(),
            (_, V::E(a), v) => *v == V::E(a),
            (_, _, V::None | V::E(_)) => false,
            // 글자로 적힌 수도 같은 수로 친다.
            (_, V::N(n), V::T(t)) => t.trim().parse::<f64>().is_ok_and(|t| same(t, *n)),
            (_, V::N(_), V::B(_)) | (_, V::B(_), V::N(_) | V::T(_)) => false,
            (_, k, v) => order(k, v) == Ordering::Equal,
        };
        match self.op {
            Op::Eq => eq(),
            Op::Ne => !eq(),
            op => match (&self.key, v) {
                (V::N(_), V::N(_)) | (V::T(_), V::T(_)) | (V::B(_), V::B(_)) => holds(op, order(v, &self.key)),
                _ => false,
            },
        }
    }
}

fn holds(op: Op, o: Ordering) -> bool {
    match op {
        Op::Eq => o == Ordering::Equal,
        Op::Ne => o != Ordering::Equal,
        Op::Lt => o == Ordering::Less,
        Op::Gt => o == Ordering::Greater,
        Op::Le => o != Ordering::Greater,
        _ => o != Ordering::Less,
    }
}

// ───────────────────────── 날짜와 입력한 글 ─────────────────────────

/// 1970년 1월 1일부터 센 날. 달은 1~12를 벗어나도 된다.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 연월일 → 엑셀의 날짜 수
pub fn serial(y: i64, m: i64, d: i64, d1904: bool) -> f64 {
    let n = days(y, m, d) + 25_569;
    (if d1904 { n - 1462 } else if n < 61 { n - 1 } else { n }) as f64
}

fn length(y: i64, m: i64) -> i64 {
    days(y, m + 1, 1) - days(y, m, 1)
}

/// 사람이 적은 글이 수나 날짜면 그 값과, 일반 형식의 칸에 어울리는 표시 형식. `now`: 연도를 적지 않은 날짜에 쓸 오늘 (1900년 기준).
pub fn typed(s: &str, now: f64) -> Option<(f64, Option<&'static str>)> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.is_empty() || !(b[0].is_ascii_digit() || b"+-.($".contains(&b[0]) || s.starts_with(['₩', '￦', '오'])) || s.len() > 40 {
        return None;
    }
    number(s).or_else(|| moment(s, now))
}

fn number(s: &str) -> Option<(f64, Option<&'static str>)> {
    let (mut t, mut minus) = (s, false);
    if let Some(x) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (t, minus) = (x, true);
    }
    let sign = |t: &mut &str, minus: &mut bool| {
        if let Some(x) = t.strip_prefix(['-', '+']) {
            *minus ^= t.starts_with('-');
            *t = x.trim_start();
        }
    };
    sign(&mut t, &mut minus);
    let mut money = None;
    for (c, plain, cents) in [('₩', "\"₩\"#,##0", "\"₩\"#,##0.00"), ('￦', "\"₩\"#,##0", "\"₩\"#,##0.00"), ('$', "\"$\"#,##0", "\"$\"#,##0.00")] {
        if let Some(x) = t.strip_prefix(c) {
            (t, money) = (x.trim_start(), Some((plain, cents)));
            sign(&mut t, &mut minus);
        }
    }
    let pct = t.strip_suffix('%').map(str::trim_end);
    let t = pct.unwrap_or(t);
    let (body, exp) = t.split_once(['e', 'E']).map_or((t, None), |(b, e)| (b, Some(e)));
    let (int, frac) = body.split_once('.').map_or((body, None), |(a, b)| (a, Some(b)));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let comma = int.contains(',');
    let int_ok = if comma {
        let mut g = int.split(',');
        g.next().is_some_and(|f| (1..=3).contains(&f.len()) && digits(f)) && g.all(|p| p.len() == 3 && digits(p))
    } else {
        digits(int)
    };
    let some = !int.is_empty() || frac.is_some_and(|f| !f.is_empty());
    let exp_ok = exp.is_none_or(|e| { let e = e.strip_prefix(['-', '+']).unwrap_or(e); !e.is_empty() && digits(e) });
    if !int_ok || !some || !exp_ok || !frac.is_none_or(digits) {
        return None;
    }
    let mut v: f64 = t.replace(',', "").parse().ok()?;
    if pct.is_some() {
        v = clean(v / 100.0);
    }
    let cents = frac.is_some_and(|f| !f.is_empty());
    let code = match (pct, money) {
        (Some(_), _) => Some(if cents { "0.00%" } else { "0%" }),
        (_, Some((a, b))) => Some(if cents { b } else { a }),
        _ if comma => Some(if cents { "#,##0.00" } else { "#,##0" }),
        _ if exp.is_some() => Some("0.00E+00"),
        _ => None,
    };
    Some((if minus { -v } else { v }, code)).filter(|v| v.0.is_finite())
}

/// 날짜나 시각
fn moment(s: &str, now: f64) -> Option<(f64, Option<&'static str>)> {
    if let Some(t) = clock(s) {
        return Some(t);
    }
    // 날짜와 시각은 빈칸으로 나뉜다. `2026년 12월 28일`에도 빈칸이 있다.
    for (i, _) in s.char_indices().filter(|c| c.1 == ' ') {
        if let (Some((d, _)), Some((t, _))) = (calendar(&s[..i], now), clock(s[i..].trim())) {
            if t < 1.0 {
                return Some((d + t, Some("yyyy-mm-dd h:mm")));
            }
        }
    }
    calendar(s, now)
}

fn calendar(s: &str, now: f64) -> Option<(f64, Option<&'static str>)> {
    let mut n: Vec<(i64, usize)> = vec![];
    let mut rest = s.trim();
    let ko = rest.contains(['년', '월', '일']);
    let mut marks = vec![];
    while !rest.is_empty() {
        let k = rest.bytes().take_while(u8::is_ascii_digit).count();
        n.push((rest.get(..k)?.parse().ok()?, k));
        rest = rest[k..].trim_start();
        if let Some(c) = rest.chars().next() {
            marks.push(c);
            rest = rest[c.len_utf8()..].trim_start();
        } else if ko {
            return None;
        }
    }
    let year = |(y, k): (i64, usize)| match k {
        4 if y >= 1900 => Some(y),
        1 | 2 => Some(if y < 30 { 2000 + y } else { 1900 + y }),
        _ => None,
    };
    let this = || numfmt::civil(now as i64, false).0;
    let same = |c: char| marks.iter().all(|m| *m == c) && marks.len() + 1 == n.len();
    let (y, m, d, code) = match (&n[..], &marks[..]) {
        ([y, m, d], ['년', '월', '일']) => (year(*y)?, m.0, d.0, "yyyy\"년\" m\"월\" d\"일\""),
        ([y, m], ['년', '월']) => (year(*y)?, m.0, 1, "yyyy\"년\" m\"월\""),
        ([m, d], ['월', '일']) => (this(), m.0, d.0, "m\"월\" d\"일\""),
        ([y, m, d], _) if same('-') || same('/') => (year(*y)?, m.0, d.0, "yyyy-mm-dd"),
        ([y, m], _) if (same('-') || same('/')) && y.1 == 4 => (year(*y)?, m.0, 1, "yyyy-mm"),
        ([m, d], _) if same('-') || same('/') => (this(), m.0, d.0, "m\"월\" d\"일\""),
        _ => return None,
    };
    ((1..=12).contains(&m) && d >= 1 && d <= length(y, m)).then(|| (serial(y, m, d, false), Some(code)))
}

fn clock(s: &str) -> Option<(f64, Option<&'static str>)> {
    let low = s.to_lowercase();
    let (mut t, mut half) = (low.as_str(), None);
    for (w, pm) in [("오전", false), ("오후", true), ("am", false), ("pm", true)] {
        if let Some(x) = t.strip_prefix(w).or_else(|| t.strip_suffix(w)) {
            (t, half) = (x.trim(), Some(pm));
        }
    }
    let p: Vec<f64> = t.split(':').map(|p| Some(p).filter(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()).collect::<Option<_>>()?;
    if !(2..=3).contains(&p.len()) || p[1] > 59.0 || p.get(2).is_some_and(|s| *s > 59.0) || half.is_some() && !(1.0..=12.0).contains(&p[0]) {
        return None;
    }
    let h = match half {
        Some(pm) => p[0] % 12.0 + if pm { 12.0 } else { 0.0 },
        None => p[0],
    };
    let v = (h * 3600.0 + p[1] * 60.0 + p.get(2).unwrap_or(&0.0)) / 86_400.0;
    Some((v, Some(match (half.is_some(), p.len(), h >= 24.0) {
        (_, _, true) => "[h]:mm:ss",
        (true, 2, _) => "h:mm AM/PM",
        (true, ..) => "h:mm:ss AM/PM",
        (_, 2, _) => "h:mm",
        _ => "h:mm:ss",
    })))
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 시트 둘. `A1=1`처럼 적은 줄로 채운다.
    fn model(cells: &[(usize, &str, &str)]) -> Model {
        let mut m = Model { sheets: vec!["시트1".into(), "시트 2".into()], now: 46_384.5, ..Model::default() };
        for (s, at, v) in cells {
            let (r, c) = cell(at).unwrap();
            fill(&mut m, (*s, r, c), v);
        }
        m
    }
    fn fill(m: &mut Model, at: At, v: &str) -> Done {
        m.set(at, None, false);
        match v.strip_prefix('=') {
            Some(f) => {
                let (f, array) = m.accept(f, at).unwrap();
                m.set(at, Some(&f), array)
            }
            None => m.put(at, typed(v, 0.0).map_or(if v.is_empty() { V::None } else { V::T(v.into()) }, |n| V::N(n.0))),
        }
        m.recalc(&[at])
    }
    fn show(v: &V) -> String {
        match v {
            V::E(e) => e.to_string(),
            v => v.text().unwrap().into(),
        }
    }

    #[test]
    fn formulas() {
        let mut m = model(&[
            (0, "A1", "김철수"), (0, "A2", "이영희"), (0, "A3", "김영"), (0, "B1", "12"), (0, "B2", "7"), (0, "B3", "0"), (0, "C1", "2026-01-15"), (0, "C2", "2024-02-29"), (1, "A1", "10"), (1, "A2", "20"),
        ]);
        m.names.insert((None, "세율".into()), "'시트 2'!$A$1".into());
        m.tables.insert("표1".into(), Table { at: Area(0, [0, 0, 3, 1]), head: 1, foot: 0, cols: vec!["이름".into(), "수량".into()] });
        // LibreOffice의 결과와 견주어 확인한 값들. 엑셀과 다르게 셈하는 것은 엑셀을 따랐다.
        for (f, want) in [
            ("1+2*3^2", "19"), ("-2^2", "4"), ("2^3^2", "64"), ("10%", "0.1"), ("0.1+0.2-0.3", "0"), ("\"a\"&1&TRUE", "a1TRUE"), ("\"A\"=\"a\"", "TRUE"), ("TRUE>\"z\"", "TRUE"), ("D9=\"\"", "TRUE"), ("--(1=1)", "1"),
            ("SUM(B1:B3,5,\"3\",TRUE)", "28"), ("SUM(B:B)", "19"), ("SUM('시트 2'!A1:A2)", "30"), ("세율*2", "20"), ("SUM(표1[수량])", "7"), ("A1+1", VALUE), ("1/0", DIV), ("SUM(A1:A3)", "0"), ("AVERAGE(A1:A3)", DIV),
            ("COUNT(A1:C3)", "5"), ("COUNTA(A1:C3)", "8"), ("COUNTBLANK(A1:C3)", "1"), ("COUNTIF(A1:A3,\"김*\")", "2"), ("COUNTIF(A1:A5,\"<>김영\")", "4"), ("COUNTIF(B1:B3,\">=7\")", "2"), ("SUMIF(A1:A3,\"김??\",B1)", "12"),
            ("SUMIFS(B1:B3,A1:A3,\"김*\",B1:B3,\">1\")", "12"), ("SUMPRODUCT((LEFT(A1:A3)=\"김\")*B1:B3)", "12"), ("SUMPRODUCT(--(LEN(A1:A3)=3))", "2"), ("MAX(IF(B1:B3<10,B1:B3))", "7"),
            ("ROUND(2.675,2)", "2.68"), ("ROUND(-2.5,0)", "-3"), ("ROUND(1234.5,-2)", "1200"), ("ROUNDDOWN(4.35,2)", "4.35"), ("INT(-3.2)", "-4"), ("MOD(-10,3)", "2"), ("MOD(0.3,0.1)", "0"), ("CEILING(0.7,0.1)", "0.7"),
            ("RANK(B2,B1:B3)", "2"), ("LARGE(B1:B3,1)", "12"), ("MEDIAN(B1:B3)", "7"), ("SUBTOTAL(9,B1:B3)", "19"), ("IF(B3,1,\"없음\")", "없음"), ("IFERROR(1/0,\"-\")", "-"), ("IFS(B1>20,1,TRUE,2)", "2"),
            ("VLOOKUP(\"이영희\",A1:C3,2,FALSE)", "7"), ("VLOOKUP(\"없음\",A1:C3,2,FALSE)", NA), ("VLOOKUP(5,{1,\"가\";3,\"나\";7,\"다\"},2)", "나"), ("INDEX(A1:C3,MATCH(\"김영\",A1:A3,0),1)", "김영"), ("XLOOKUP(\"x\",A1:A3,B1:B3,\"못 찾음\")", "못 찾음"),
            ("SUM(OFFSET(B1,0,0,2,1))", "19"), ("INDIRECT(\"B\"&2)", "7"), ("LOOKUP(2,1/(B1:B3>5),A1:A3)", "이영희"), ("ROW(B5)", "5"), ("ADDRESS(3,28)", "$AB$3"),
            ("LEFT(\"한글abc\",3)", "한글a"), ("MID(\"abcdef\",2,3)", "bcd"), ("SUBSTITUTE(\"a-b-c\",\"-\",\"/\",2)", "a-b/c"), ("SEARCH(\"C?E\",\"abcde\")", "3"), ("TEXTJOIN(\",\",TRUE,A1:A2,D1)", "김철수,이영희"), ("TEXT(1234.5,\"#,##0\")&\"원\"", "1,235원"),
            ("YEAR(C1)", "2026"), ("EDATE(DATE(2026,1,31),1)-DATE(2026,2,28)", "0"), ("DATEDIF(C2,C1,\"Y\")", "1"), ("WEEKDAY(C1,2)", "4"), ("NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,31),DATE(2026,1,1))", "21"), ("TODAY()", "46384"),
            ("ROUND(PMT(0.05/12,360,-200000),2)", "1073.64"), ("ROUND(IRR({-1000,300,400,500}),4)", "0.0890"), ("ISERROR(#N/A)", "TRUE"), ("\"12\"+3", "15"), ("\"2026-01-15\"+1", "46038"),
        ] {
            let at = (0, 40, 9);
            fill(&mut m, at, &format!("={f}"));
            assert_eq!(show(m.get(at)), want.strip_suffix('0').filter(|w| w.starts_with("0.")).unwrap_or(want), "{f}");
        }
    }

    #[test]
    fn only_what_depends_is_calculated_again() {
        let mut m = model(&[(0, "A1", "1"), (0, "B1", "=A1+1"), (0, "C1", "=SUM(A1:B200)"), (1, "A1", "=시트1!C1*2"), (0, "D1", "=7")]);
        assert_eq!(show(m.get((1, 0, 0))), "6");
        let d = fill(&mut m, (0, 0, 0), "5");
        assert_eq!(d.changed.len(), 3);
        assert_eq!(show(m.get((1, 0, 0))), "22");
        // 비어 있던 칸을 채워도 그 칸이 든 범위의 합계가 바뀐다.
        fill(&mut m, (0, 150, 1), "100");
        assert_eq!(show(m.get((0, 0, 2))), "111");
        // 긴 사슬도 스택을 쓰지 않고 한 번에 이어진다.
        for r in 1..50_000 {
            m.set((0, r, 5), Some(&format!("F{r}+1")), false);
        }
        fill(&mut m, (0, 0, 5), "1");
        assert_eq!(show(m.get((0, 49_999, 5))), "50000");
    }

    #[test]
    fn loops_and_unknown_functions_keep_the_rest() {
        let mut m = model(&[(0, "A1", "1"), (0, "C1", "=A1*2")]);
        assert!(m.accept("NOPE(A1)", (0, 5, 5)).is_err());
        // 파일에 있던 모르는 함수는 옛 값을 둔다.
        m.put((0, 0, 1), V::N(9.0));
        m.set((0, 0, 1), Some("_xlfn.NOPE(A1)"), false);
        let d = fill(&mut m, (0, 0, 0), "3");
        assert_eq!((d.left.len(), show(m.get((0, 0, 1))), show(m.get((0, 0, 2)))), (1, "9".into(), "6".into()));
        let d = fill(&mut m, (0, 0, 0), "=C1");
        assert!(!d.loops.is_empty());
        fill(&mut m, (0, 0, 0), "4");
        assert_eq!(show(m.get((0, 0, 2))), "8");
    }

    #[test]
    fn typed_text() {
        for (s, want) in [
            ("12", Some((12.0, None))), ("1,234", Some((1234.0, Some("#,##0")))), ("1,23", None), ("₩1,000", Some((1000.0, Some("\"₩\"#,##0")))), ("12.5%", Some((0.125, Some("0.00%")))), ("(5)", Some((-5.0, None))),
            ("2026-12-28", Some((46384.0, Some("yyyy-mm-dd")))), ("2026/2/30", None), ("12/28", Some((46019.0, Some("m\"월\" d\"일\"")))), ("9:30", Some((0.395_833_333_333_333_3, Some("h:mm")))), ("오후 3:00", Some((0.625, Some("h:mm AM/PM")))),
            ("2026년 12월 28일", Some((46384.0, Some("yyyy\"년\" m\"월\" d\"일\"")))), ("010-1234-5678", None), ("1-2-3-4", None), ("12개", None), ("1.2.3", None), ("-", None), ("2026-12-28 12:00", Some((46384.5, Some("yyyy-mm-dd h:mm")))), ("3 1/2", None),
        ] {
            assert_eq!(typed(s, 46_000.0), want, "{s}");
        }
    }
}
