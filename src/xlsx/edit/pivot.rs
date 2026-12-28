//! 피벗 테이블: 자료를 묶어 셈한 표를 칸에 적고, 엑셀이 읽는 피벗 파트도 함께 적는다.

use super::look::{kids, merges, range, set_cols};
use super::tabs::{spot, without};
use super::*;
use crate::parts::REL;
use crate::raw::without_attr;
use std::cmp::Ordering;
use std::collections::HashSet;

const MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
/// 셈의 (파일에 적는 이름, 보이는 이름)
const HOWS: [(&str, &str); 5] = [("sum", "합계"), ("count", "개수"), ("average", "평균"), ("max", "최대"), ("min", "최소")];
const LOCKED: &str = "피벗 테이블 안의 칸은 따로 고칠 수 없습니다. 원본을 고친 뒤 새로 고쳐 주세요.";
/// 필드를 아직 고르지 않은 피벗 테이블의 크기. 엑셀과 같다.
const BARE: [u32; 2] = [18, 3];
/// 엑셀처럼 글자 차례가 아니라 이 차례로 늘어놓는 말들
const LISTS: [&str; 12] = [
    "1월,2월,3월,4월,5월,6월,7월,8월,9월,10월,11월,12월", "일,월,화,수,목,금,토", "일요일,월요일,화요일,수요일,목요일,금요일,토요일", "1사분기,2사분기,3사분기,4사분기", "제 1사분기,제 2사분기,제 3사분기,제 4사분기",
    "음력1월,음력2월,음력3월,음력4월,음력5월,음력6월,음력7월,음력8월,음력9월,음력10월,음력11월,음력12월", "갑,을,병,정,무,기,경,신,임,계", "자,축,인,묘,진,사,오,미,신,유,술,해",
    "sun,mon,tue,wed,thu,fri,sat", "sunday,monday,tuesday,wednesday,thursday,friday,saturday", "jan,feb,mar,apr,may,jun,jul,aug,sep,oct,nov,dec", "january,february,march,april,may,june,july,august,september,october,november,december",
];

/// 필드 하나에 나오는 값
struct Item { key: String, v: V, text: String }

struct Field {
    name: String,
    /// 차례대로 늘어놓은 값들과, 자료의 행마다 그 번호
    all: Vec<Item>,
    of: Vec<u32>,
    /// 처음 나오는 수의 표시 형식
    code: String,
    day: bool,
}

/// 원본에서 읽은 자료
struct Data { fields: Vec<Field>, n: usize }

#[derive(Clone)]
struct Val { f: usize, how: usize, name: Option<String>, id: Option<String> }

/// 필드를 어디에 놓았는지
#[derive(Clone, Default)]
struct Plan {
    /// 행, 열, 필터
    on: [Vec<usize>; 3],
    vals: Vec<Val>,
    /// 필드마다 감춘 값들
    off: BTreeMap<usize, HashSet<String>>,
    /// 부분합을 적지 않는 필드
    flat: BTreeSet<usize>,
    /// 사람이 정한 값의 차례
    order: BTreeMap<usize, Vec<String>>,
    down: BTreeSet<usize>,
}

struct Pivot { path: String, sheet: usize, cache: String, name: String }

/// 셈하는 동안의 값
#[derive(Clone, Default)]
struct Acc { all: u32, nums: u32, sum: f64, min: f64, max: f64, err: Option<&'static str> }

impl Acc {
    fn add(&mut self, v: &V) {
        self.all += (*v != V::None) as u32;
        match v {
            V::N(n) => {
                (self.min, self.max) = if self.nums == 0 { (*n, *n) } else { (self.min.min(*n), self.max.max(*n)) };
                self.sum += n;
                self.nums += 1;
            }
            V::E(e) => self.err = self.err.or(Some(e)),
            _ => {}
        }
    }
    fn get(&self, how: usize) -> V {
        match (how, self.err) {
            _ if self.all == 0 => V::None,
            (1, _) => V::N(self.all as f64),
            (_, Some(e)) => V::E(e),
            (0, _) => V::N(self.sum),
            (2, _) => if self.nums == 0 { V::E(calc::DIV) } else { V::N(self.sum / self.nums as f64) },
            (3, _) => V::N(self.max),
            _ => V::N(self.min),
        }
    }
}

/// 행이나 열 한 줄
#[derive(Clone, Copy, PartialEq)]
enum Kind { Item, Sub, Grand }
struct Line { key: Vec<u32>, val: usize, kind: Kind }

/// 칸의 생김새: 표시 형식, 들여쓰기(있으면 왼쪽 맞춤), 단추
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Wear { code: String, left: Option<u32>, button: bool }

/// 다 셈한 표. 자리는 피벗 테이블의 왼쪽 위에서 센다.
struct Table { size: [u32; 2], head: u32, side: u32, cells: BTreeMap<Pos, (V, Wear)>, rows: Vec<Line>, cols: Vec<Line> }

fn rank(v: &V) -> u8 { match v { V::N(_) => 0, V::T(_) => 1, V::B(_) => 2, V::E(_) => 3, V::None => 4 } }
fn order(a: &V, b: &V) -> Ordering {
    match (a, b) {
        (V::N(a), V::N(b)) => a.total_cmp(b),
        (V::T(a), V::T(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (V::B(a), V::B(b)) => a.cmp(b),
        (V::E(a), V::E(b)) => a.cmp(b),
        _ => rank(a).cmp(&rank(b)),
    }
}
/// 같은 값인지 가리는 글. 엑셀은 대문자와 소문자를 가리지 않는다.
fn key(v: &V) -> String {
    match v { V::N(n) => format!("n{}", number(*n)), V::T(t) => format!("s{}", t.to_lowercase()), V::B(b) => format!("b{}", *b as u8), V::E(e) => format!("e{e}"), V::None => "m".into() }
}
/// 속성에 적을 글. 줄바꿈은 그대로 적으면 빈칸으로 읽힌다.
fn quoted(s: &str) -> String { quote(s).replace('\n', "_x000a_").replace('\t', "&#9;") }

/// 피벗 캐시는 때를 초까지만 적는다. 그보다 잘게 다른 값은 같은 것으로 본다.
fn second(n: f64) -> f64 { (n * 86_400.0).round() / 86_400.0 }
fn moment(n: f64, d1904: bool) -> String {
    let secs = (n * 86_400.0).round() as i64;
    let ((y, m, d), t) = (numfmt::civil(secs.div_euclid(86_400), d1904), secs.rem_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
fn unmoment(s: &str, d1904: bool) -> Option<f64> {
    let (d, t) = s.trim_end_matches('Z').split_once('T').unwrap_or((s, "0:0:0"));
    let n = |s: &str, c| s.split(c).map(|n| n.parse::<f64>().ok()).collect::<Option<Vec<_>>>();
    let (d, t) = (n(d, '-')?, n(t, ':')?);
    if d.len() != 3 || t.len() != 3 { return None }
    Some(second(calc::serial(d[0] as i64, d[1] as i64, d[2] as i64, d1904) + (t[0] * 3600.0 + t[1] * 60.0 + t[2]) / 86_400.0))
}

/// 피벗 테이블이 차지한 자리. 위에 따로 놓이는 필터까지 넣는다.
pub fn zone(x: &El) -> Option<[u32; 4]> {
    let at = x.c("location")?;
    let g = at.a("ref").and_then(parse_range)?;
    let n = x.c("pageFields").map_or(0, |p| p.cs("pageField").count()) as u32;
    if n == 0 { return Some(g) }
    let high = at.num("rowPageCount").map_or(n, |r| r as u32);
    let wide = at.num("colPageCount").map_or(1, |c| c as u32).max(1) * 3 - 1;
    Some([g[0].saturating_sub(high + 1), g[1], g[2], g[3].max(g[1] + wide - 1)])
}
fn meets(a: &[u32; 4], b: &[u32; 4]) -> bool { a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1] }

/// 화면에 입힐 모양: 머리글과 총합계는 굵게 하고 옅게 칠하며, 맨 바깥 묶음은 굵게 한다. (첫 행부터 끝 행까지, [굵게, 칠하기, 아래 선, 위 선])
pub fn looks(x: &El) -> Option<([u32; 4], Vec<[bool; 4]>)> {
    let (at, g) = (x.c("location")?, x.c("location")?.a("ref").and_then(parse_range)?);
    let count = |n: &str| x.c(n).map_or(0, |l| l.kids.len());
    if count("rowFields") + count("colFields") + count("dataFields") == 0 { return Some((g, vec![[false, true, false, false]; (g[2] - g[0] + 1).min(1 << 20) as usize])) }
    let head = at.num("firstDataRow").unwrap_or(1.0) as u32;
    let mut l: Vec<[bool; 4]> = (0..head).map(|r| [true, true, r + 1 == head, false]).collect();
    for i in x.c("rowItems").iter().flat_map(|r| r.cs("i")) {
        let deep = i.num("r").unwrap_or(0.0) as usize + i.cs("x").count();
        l.push(match i.a("t") { Some("grand") => [true, true, false, true], _ => [count("rowFields") > 1 && deep == 1, false, false, false] });
    }
    l.truncate((g[2] - g[0] + 1) as usize);
    Some((g, l))
}

/// 고칠 줄 모르는 것이 든 피벗 테이블이면 그 까닭
fn odd(x: &El) -> Option<&'static str> {
    let on = |e: &El, k: &str| e.a(k).is_some_and(|v| is_true(Some(v)));
    let off = |e: &El, k: &str| e.a(k).is_some_and(|v| !is_true(Some(v)));
    let has = |n: &str| x.c(n).is_some_and(|l| !l.kids.is_empty());
    if has("pivotHierarchies") || has("rowHierarchiesUsage") || has("colHierarchiesUsage") || has("calculatedMembers") { return Some("데이터 모델이나 분석 서비스(OLAP)를 쓰는") }
    if has("calculatedItems") { return Some("계산 항목이 있는") }
    if has("filters") { return Some("레이블이나 값으로 거르는") }
    if has("conditionalFormats") { return Some("조건부 서식을 건") }
    if has("chartFormats") { return Some("피벗 차트가 이어진") }
    let axis = |n: &str| x.c(n).iter().flat_map(|l| l.cs("field")).filter_map(|f| f.num("x")).map(|n| n as i64).collect::<Vec<_>>();
    let (rows, cols) = (axis("rowFields"), axis("colFields"));
    if rows.contains(&-2) || cols.iter().rev().skip(1).any(|c| *c == -2) { return Some("값을 행이나 다른 필드의 앞에 놓은") }
    let shaped = "개요나 테이블 형식으로 펼친";
    if (off(x, "compact") || on(x, "gridDropZones")) && !(rows.is_empty() && cols.is_empty()) { return Some(shaped) }
    if x.num("pageWrap").is_some_and(|n| n > 0.0) || on(x, "pageOverThenDown") || on(x, "mergeItem") { return Some("필터나 레이블을 따로 늘어놓은") }
    for f in x.c("pivotFields").iter().flat_map(|l| l.cs("pivotField")) {
        if f.a("axis").is_none() { continue }
        if f.a("axis") != Some("axisPage") && (off(f, "compact") || off(f, "outline") || off(f, "subtotalTop") || on(f, "insertBlankRow") || on(f, "insertPageBreak")) { return Some(shaped) }
        if !off(f, "showAll") { return Some("자료가 없는 항목도 보이는") }
        if ["sumSubtotal", "countASubtotal", "avgSubtotal", "maxSubtotal", "minSubtotal", "productSubtotal", "countSubtotal", "stdDevSubtotal", "stdDevPSubtotal", "varSubtotal", "varPSubtotal"].iter().any(|k| on(f, k)) { return Some("부분합의 셈을 바꾼") }
        if f.c("autoSortScope").is_some() || on(f, "autoShow") || on(f, "measureFilter") { return Some("값으로 정렬하거나 거르는") }
        if f.c("items").iter().flat_map(|l| l.cs("item")).any(|i| off(i, "sd") || i.a("n").is_some() || on(i, "f")) { return Some("접었거나 이름을 바꾼 항목이 있는") }
    }
    for d in x.c("dataFields").iter().flat_map(|l| l.cs("dataField")) {
        if !HOWS.iter().any(|h| h.0 == d.a("subtotal").unwrap_or("sum")) { return Some("합계, 개수, 평균, 최대, 최소가 아닌 셈을 쓰는") }
        if d.a("showDataAs").is_some_and(|s| s != "normal") || d.c("extLst").is_some() { return Some("값을 비율이나 순위로 보이는") }
    }
    None
}
fn odd_cache(x: &El) -> Option<&'static str> {
    if x.c("cacheHierarchies").is_some() || x.at("cacheSource").and_then(|s| s.a("type")) != Some("worksheet") || x.at("cacheSource/worksheetSource").is_none_or(|w| w.a("r:id").is_some()) { return Some("다른 파일이나 데이터베이스의 자료를 쓰는") }
    let any = |f: &dyn Fn(&El) -> bool| x.c("cacheFields").iter().flat_map(|l| l.cs("cacheField")).any(f);
    if x.c("calculatedItems").is_some() || any(&|f| f.a("formula").is_some()) { return Some("계산 필드나 계산 항목이 있는") }
    if any(&|f| f.c("fieldGroup").is_some() || f.a("databaseField").is_some_and(|d| !is_true(Some(d)))) { return Some("날짜나 항목을 묶은") }
    None
}

impl Data {
    fn find(&self, name: &str) -> Option<usize> { let n = name.to_lowercase(); self.fields.iter().position(|f| f.name.to_lowercase() == n) }
}

impl Plan {
    fn placed(&self) -> impl Iterator<Item = usize> + '_ { self.on.iter().flatten().copied() }
    /// 파일에 적힌 대로 읽는다. 원본에서 사라진 필드는 뺀다.
    fn read(x: &El, cache: &El, data: &Data, d1904: bool) -> Plan {
        let olds: Vec<&El> = cache.c("cacheFields").iter().flat_map(|l| l.cs("cacheField")).collect();
        let to = |i: usize| olds.get(i).and_then(|f| data.find(&unescape(f.a("name")?)));
        let axis = |n: &str, e: &str, k: &str| x.c(n).iter().flat_map(|l| l.cs(e)).filter_map(|f| to(f.num(k).filter(|n| *n >= 0.0)? as usize)).collect::<Vec<_>>();
        let mut p = Plan { on: [axis("rowFields", "field", "x"), axis("colFields", "field", "x"), axis("pageFields", "pageField", "fld")], ..Plan::default() };
        for d in x.c("dataFields").iter().flat_map(|l| l.cs("dataField")) {
            let (Some(f), how) = (d.num("fld").and_then(|n| to(n as usize)), HOWS.iter().position(|h| h.0 == d.a("subtotal").unwrap_or("sum")).unwrap_or(0)) else { continue };
            p.vals.push(Val { f, how, name: d.a("name").map(|n| unescape(n).into_owned()), id: Some(d.a("numFmtId").unwrap_or("0").into()) });
        }
        for (i, f) in x.c("pivotFields").iter().flat_map(|l| l.cs("pivotField")).enumerate() {
            let Some(n) = to(i).filter(|_| f.a("axis").is_some()) else { continue };
            if f.a("defaultSubtotal").is_some_and(|d| !is_true(Some(d))) { p.flat.insert(n); }
            if f.a("sortType") == Some("descending") { p.down.insert(n); }
            let shared: Vec<V> = olds[i].c("sharedItems").iter().flat_map(|s| &s.kids).map(|k| match (k.name.as_str(), k.a("v").unwrap_or("")) {
                ("n", v) => num(v).map_or(V::None, V::N),
                ("d", v) => unmoment(v, d1904).map_or(V::None, V::N),
                ("b", v) => V::B(is_true(Some(v))),
                ("e", v) => V::E(calc::error(v).unwrap_or(calc::VALUE)),
                ("s", v) => V::T(unescape(v).as_ref().into()),
                _ => V::None,
            }).collect();
            let items: Vec<(&V, bool)> = f.c("items").iter().flat_map(|l| l.cs("item")).filter_map(|i| Some((shared.get(i.num("x")? as usize)?, is_true(i.a("h"))))).collect();
            // 필터에서 하나만 고른 것이면 새로 생긴 값도 감춘다.
            let picked = x.c("pageFields").iter().flat_map(|l| l.cs("pageField")).find(|g| g.num("fld") == Some(i as f64)).and_then(|g| items.get(g.num("item")? as usize)).map(|i| key(i.0));
            // 여럿 고르기를 켜지 않은 필터는 감춘 표시가 남아 있어도 모두 센다.
            let multi = f.a("axis") != Some("axisPage") || is_true(f.a("multipleItemSelectionAllowed"));
            let off: HashSet<String> = match picked { Some(k) => data.fields[n].all.iter().map(|i| i.key.clone()).filter(|i| *i != k).collect(), None => items.iter().filter(|i| i.1 && multi).map(|i| key(i.0)).collect() };
            if !off.is_empty() { p.off.insert(n, off); }
            let vs: Vec<&V> = items.iter().map(|i| i.0).collect();
            let (list, down) = (listed(&vs.iter().filter(|v| ***v != V::None).map(|v| key(v)).collect::<Vec<_>>()), p.down.contains(&n));
            if !vs.is_sorted_by(|a, b| by(&list, down, a, b).is_le()) { p.order.insert(n, vs.into_iter().map(key).collect()); }
        }
        p
    }
    /// 화면에서 고른 대로 바꾼다.
    fn set(&mut self, ask: &Value, data: &Data) -> Res<()> {
        let find = |v: &Value| v.as_str().and_then(|n| data.find(n)).ok_or("원본에 없는 필드입니다. 새로 고친 뒤에 다시 해 주세요.".to_string());
        for (k, n) in ["rows", "cols", "pages"].iter().enumerate() { self.on[k] = ask[*n].as_array().into_iter().flatten().map(find).collect::<Res<_>>()? }
        let mut old = std::mem::take(&mut self.vals);
        for v in ask["vals"].as_array().into_iter().flatten() {
            let f = find(&v[0])?;
            let how = HOWS.iter().position(|h| Some(h.0) == v[1].as_str()).ok_or("모르는 셈입니다.")?;
            let had = old.iter().position(|o| o.f == f && o.how == how);
            self.vals.push(had.map_or(Val { f, how, name: None, id: None }, |k| old.remove(k)));
        }
        let mut seen = HashSet::new();
        if !self.placed().all(|f| seen.insert(f)) { return Err("한 필드는 행, 열, 필터 가운데 한 곳에만 놓을 수 있습니다.".into()) }
        self.off.retain(|k, _| seen.contains(k));
        for (n, l) in ask["off"].as_object().into_iter().flatten() {
            let Some(f) = data.find(n) else { continue };
            let l: HashSet<&str> = l.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let off: HashSet<String> = data.fields[f].all.iter().filter(|i| l.contains(i.text.as_str())).map(|i| i.key.clone()).collect();
            if off.len() == data.fields[f].all.len() { return Err("값을 하나는 남겨 주세요.".into()) }
            if off.is_empty() { self.off.remove(&f); } else { self.off.insert(f, off); }
        }
        Ok(())
    }
    /// 이름과 표시 형식을 정한다.
    fn name(&mut self, data: &Data) {
        let mut taken: HashSet<String> = data.fields.iter().map(|f| f.name.to_lowercase()).collect();
        for v in &mut self.vals {
            let stem = v.name.clone().unwrap_or_else(|| format!("{} : {}", HOWS[v.how].1, data.fields[v.f].name));
            let said = std::iter::once(stem.clone()).chain((2..).map(|n| format!("{stem}{n}"))).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
            taken.insert(said.to_lowercase());
            v.name = Some(said);
        }
    }
    /// 이 피벗 테이블이 값을 늘어놓는 차례: 자리 → 값의 번호
    fn perm(&self, f: usize, data: &Data) -> Vec<u32> {
        let all = &data.fields[f].all;
        let mut l: Vec<u32> = (0..all.len() as u32).collect();
        // 빈 값은 어느 쪽으로 늘어놓아도 끝에 온다.
        if self.down.contains(&f) { let n = l.len() - all.last().is_some_and(|i| i.v == V::None) as usize; l[..n].reverse() }
        if let Some(o) = self.order.get(&f) {
            let at: HashMap<&String, usize> = o.iter().enumerate().map(|(i, k)| (k, i)).collect();
            l.sort_by_key(|i| at.get(&all[*i as usize].key).copied().unwrap_or(usize::MAX));
        }
        l
    }
}

/// 값이 모두 그 안에 든, 차례가 정해진 말들
fn listed(keys: &[String]) -> Option<Vec<String>> {
    if keys.is_empty() || keys.len() > 12 { return None }
    LISTS.iter().map(|l| l.split(',').map(|w| format!("s{w}")).collect::<Vec<_>>()).find(|l| keys.iter().all(|k| l.iter().any(|w| w == k)))
}
fn by(list: &Option<Vec<String>>, down: bool, a: &V, b: &V) -> Ordering {
    let at = |v: &V| list.as_ref().and_then(|l| l.iter().position(|w| *w == key(v)));
    let o = match (at(a), at(b)) { (Some(a), Some(b)) => a.cmp(&b), _ => order(a, b) };
    if down && *a != V::None && *b != V::None { o.reverse() } else { o }
}

/// `<rowItems>`나 `<colItems>`. 앞줄과 같은 앞부분은 적지 않는다.
fn lines_xml(name: &str, l: &[Line], multi: bool) -> String {
    let mut o = format!("<{name} count=\"{}\">", l.len());
    let mut prev: Vec<u32> = vec![];
    for n in l {
        let mut path = if n.kind == Kind::Grand { vec![0] } else { n.key.clone() };
        if multi && n.kind == Kind::Item { path.push(n.val as u32) }
        let same = if n.kind == Kind::Grand { 0 } else { path.iter().zip(&prev).take_while(|(a, b)| a == b).count().min(path.len().saturating_sub(1)) };
        let t = match n.kind { Kind::Item => "", Kind::Sub => " t=\"default\"", Kind::Grand => " t=\"grand\"" };
        let r = if same > 0 { format!(" r=\"{same}\"") } else { String::new() };
        let i = if n.val > 0 { format!(" i=\"{}\"", n.val) } else { String::new() };
        let xs: String = path[same..].iter().map(|x| if *x == 0 { "<x/>".into() } else { format!("<x v=\"{x}\"/>") }).collect();
        o += &if xs.is_empty() { format!("<i{t}{r}{i}/>") } else { format!("<i{t}{r}{i}>{xs}</i>") };
        prev = path;
    }
    o + &format!("</{name}>")
}

/// 묶고 셈한다. `word`: 행 레이블, 열 레이블, 총합계의 이름. `grand`: 오른쪽과 아래에 총합계를 둘지. 값의 번호는 이 피벗 테이블의 차례를 따른다.
fn compute(p: &Plan, d: &Data, perms: &HashMap<usize, Vec<u32>>, word: &[String; 3], grand: [bool; 2], codes: &[String]) -> Res<Table> {
    let ([rf, cf, _], k) = (&p.on, p.vals.len());
    let multi = k > 1;
    // 원본의 번호 → 이 피벗의 자리와, 감춘 값인지
    let to: HashMap<usize, Vec<u32>> = perms.iter().map(|(f, l)| { let mut o = vec![0; l.len()]; for (i, x) in l.iter().enumerate() { o[*x as usize] = i as u32 } (*f, o) }).collect();
    let hid: Vec<(usize, Vec<bool>)> = p.off.iter().map(|(f, l)| (*f, d.fields[*f].all.iter().map(|i| l.contains(&i.key)).collect())).collect();
    let mut ids: [BTreeMap<Vec<u32>, u32>; 2] = Default::default();
    let mut sums: HashMap<(u32, u32), Vec<Acc>> = HashMap::new();
    for n in 0..d.n {
        if hid.iter().any(|(f, h)| h[d.fields[*f].of[n] as usize]) { continue }
        let at = [rf, cf].map(|l| l.iter().map(|f| to[f][d.fields[*f].of[n] as usize]).collect::<Vec<u32>>());
        let mut id = [vec![], vec![]];
        for (a, key) in at.iter().enumerate() {
            for l in 0..=key.len() { let next = ids[a].len() as u32; id[a].push(match ids[a].get(&key[..l]) { Some(i) => *i, None => { ids[a].insert(key[..l].to_vec(), next); next } }) }
        }
        for r in &id[0] { for c in &id[1] {
            let s = sums.entry((*r, *c)).or_insert_with(|| vec![Acc::default(); k]);
            for (s, v) in s.iter_mut().zip(&p.vals) { let f = &d.fields[v.f]; s.add(&f.all[f.of[n] as usize].v) }
        } }
    }
    let mut rows: Vec<Line> = if rf.is_empty() { (k > 0).then(|| Line { key: vec![], val: 0, kind: Kind::Item }).into_iter().collect() } else { ids[0].keys().filter(|k| !k.is_empty()).map(|k| Line { key: k.clone(), val: 0, kind: Kind::Item }).collect() };
    if !rf.is_empty() && grand[1] { rows.push(Line { key: vec![], val: 0, kind: Kind::Grand }) }
    let mut cols: Vec<Line> = vec![];
    let each = |l: &mut Vec<Line>, key: &[u32], kind| l.extend((0..k.max(1)).map(|val| Line { key: key.to_vec(), val, kind }));
    if cf.is_empty() { if k > 0 { each(&mut cols, &[], Kind::Item) } } else {
        let full: Vec<&Vec<u32>> = ids[1].keys().filter(|k| k.len() == cf.len()).collect();
        for (i, key) in full.iter().enumerate() {
            each(&mut cols, key, Kind::Item);
            // 묶음이 끝나는 곳에서 안쪽부터 부분합을 적는다.
            for l in (1..cf.len()).rev() { if full.get(i + 1).is_none_or(|n| n[..l] != key[..l]) && !p.flat.contains(&cf[l - 1]) { each(&mut cols, &key[..l], Kind::Sub) } }
        }
        if grand[0] { each(&mut cols, &[], Kind::Grand) }
    }
    let side = (!rf.is_empty() || !cf.is_empty()) as u32;
    let head = if cf.is_empty() { 1 } else { 1 + cf.len() as u32 + multi as u32 };
    let size = [head + rows.len() as u32, side + cols.len() as u32];
    if rows.len() >= MAX_ROW as usize || cols.len() >= MAX_COL as usize { return Err("결과가 시트보다 커집니다. 값의 종류가 적은 필드를 골라 주세요.".into()) }
    if rows.len() * cols.len().max(1) > MOST { return Err("결과의 칸이 너무 많습니다. 값의 종류가 적은 필드를 골라 주세요.".into()) }

    let mut cells = BTreeMap::new();
    let said = |t: &str| V::T(t.into());
    let item = |f: usize, i: u32| &d.fields[f].all[perms[&f][i as usize] as usize];
    let label = |f: usize, i: u32, left: Option<u32>| { let (x, day) = (item(f, i), d.fields[f].day); (match x.v { V::N(_) => x.v.clone(), _ => said(&x.text) }, Wear { code: if day && matches!(x.v, V::N(_)) { d.fields[f].code.clone() } else { String::new() }, left, button: false }) };
    let button = Wear { button: true, ..Wear::default() };
    let names: Vec<&str> = p.vals.iter().map(|v| v.name.as_deref().unwrap_or("")).collect();
    if !rf.is_empty() { cells.insert((head - 1, 0), (said(&word[0]), button.clone())); }
    if cf.is_empty() { for (i, n) in names.iter().enumerate() { cells.insert((0, side + i as u32), (said(n), Wear::default())); } } else {
        if k == 1 { cells.insert(if rf.is_empty() { (head, 0) } else { (0, 0) }, (said(names[0]), Wear::default())); } else if multi && rf.is_empty() { cells.insert((head, 0), (said("요약"), Wear::default())); }
        cells.insert((0, 1), (said(&word[1]), button));
        for (j, l) in cols.iter().enumerate() {
            let (c, prev) = (1 + j as u32, j.checked_sub(1).map(|j| &cols[j]));
            match l.kind {
                Kind::Item => {
                    for n in 0..l.key.len() { if prev.and_then(|p| p.key.get(..=n)) != Some(&l.key[..=n]) { cells.insert((1 + n as u32, c), label(cf[n], l.key[n], None)); } }
                    if multi { cells.insert((head - 1, c), (said(names[l.val]), Wear::default())); }
                }
                Kind::Sub => { let n = l.key.len() - 1; cells.insert((1 + n as u32, c), (said(&format!("{} {}", item(cf[n], l.key[n]).text, if multi { names[l.val] } else { "요약" })), Wear::default())); }
                Kind::Grand => { cells.insert((1, c), (said(&if multi { format!("전체 {}", names[l.val]) } else { word[2].clone() }), Wear::default())); }
            }
        }
    }
    for (i, l) in rows.iter().enumerate() {
        let r = head + i as u32;
        if !rf.is_empty() {
            let n = l.key.len();
            cells.insert((r, 0), if l.kind == Kind::Grand { (said(&word[2]), Wear { left: Some(0), ..Wear::default() }) } else { label(rf[n - 1], l.key[n - 1], Some(n as u32 - 1)) });
            if l.kind == Kind::Item && n < rf.len() && p.flat.contains(&rf[n - 1]) { continue }
        }
        if k == 0 { continue }
        let Some(a) = ids[0].get(&l.key) else { continue };
        for (j, c) in cols.iter().enumerate() {
            let Some(s) = ids[1].get(&c.key).and_then(|b| sums.get(&(*a, *b))) else { continue };
            let v = s[c.val].get(p.vals[c.val].how);
            if v != V::None { cells.insert((r, side + j as u32), (v, Wear { code: codes[c.val].clone(), ..Wear::default() })); }
        }
    }
    Ok(Table { size, head, side, cells, rows, cols })
}

/// 캐시의 필드들과 자료. 축에 놓인 필드(`axis`)는 값을 모아 두고 번호로 가리킨다.
fn cache_xml(d: &Data, ids: &[String], axis: &BTreeSet<usize>, d1904: bool) -> (String, String) {
    let one = |f: &Field, v: &V| match v {
        V::N(n) if f.day => format!("<d v=\"{}\"/>", moment(*n, d1904)),
        V::N(n) => format!("<n v=\"{}\"/>", number(*n)),
        V::T(t) => format!("<s v=\"{}\"/>", quoted(t)),
        V::B(b) => format!("<b v=\"{}\"/>", *b as u8),
        V::E(e) => format!("<e v=\"{}\"/>", esc(e)),
        V::None => "<m/>".into(),
    };
    let mut plain = vec![];
    let mut fields = format!("<cacheFields count=\"{}\">", d.fields.len());
    for (i, f) in d.fields.iter().enumerate() {
        let kinds: BTreeSet<u8> = f.all.iter().map(|i| rank(&i.v)).collect();
        let (nums, words, blank) = (kinds.contains(&0), kinds.iter().any(|k| (1..4).contains(k)), kinds.contains(&4));
        let inline = !words && nums && !axis.contains(&i);
        plain.push(inline);
        let ns = || f.all.iter().filter_map(|i| if let V::N(n) = i.v { Some(n) } else { None });
        let (lo, hi) = (ns().fold(f64::MAX, f64::min), ns().fold(f64::MIN, f64::max));
        let mut a = String::new();
        if nums && !words {
            if !blank { a += " containsSemiMixedTypes=\"0\"" }
            if f.day { a += " containsNonDate=\"0\" containsDate=\"1\"" }
            a += " containsString=\"0\"";
        }
        if blank { a += " containsBlank=\"1\"" }
        if kinds.iter().filter(|k| **k < 4).count() > 1 { a += " containsMixedTypes=\"1\"" }
        if nums && f.day {
            if words { a += " containsDate=\"1\"" }
            a += &format!(" minDate=\"{}\" maxDate=\"{}\"", moment(lo, d1904), moment(hi.floor() + 1.0, d1904));
        } else if nums {
            a += " containsNumber=\"1\"";
            if ns().all(|n| n.fract() == 0.0) { a += " containsInteger=\"1\"" }
            a += &format!(" minValue=\"{}\" maxValue=\"{}\"", number(lo), number(hi));
        }
        if !inline { a += &format!(" count=\"{}\"", f.all.len()) }
        if f.all.iter().any(|i| matches!(&i.v, V::T(t) if t.encode_utf16().count() > 255)) { a += " longText=\"1\"" }
        let list: String = if inline { String::new() } else { f.all.iter().map(|i| one(f, &i.v)).collect() };
        fields += &format!("<cacheField name=\"{}\" numFmtId=\"{}\"><sharedItems{a}{}</cacheField>", quoted(&f.name), ids[i], if list.is_empty() { "/>".into() } else { format!(">{list}</sharedItems>") });
    }
    let mut rows = String::new();
    for n in 0..d.n {
        rows += "<r>";
        for (f, inline) in d.fields.iter().zip(&plain) { rows += &if *inline { one(f, &f.all[f.of[n] as usize].v) } else { format!("<x v=\"{}\"/>", f.of[n]) } }
        rows += "</r>";
    }
    (fields + "</cacheFields>", rows)
}

impl Book {
    fn part(&self, path: &str) -> Res<(String, El)> {
        let t = self.pkg.text(path).ok_or(ODD)?;
        let x = parse_xml(&t).map_err(|_| ODD)?;
        Ok((t, x))
    }
    fn pivots(&self) -> Vec<Pivot> {
        let mut o = vec![];
        for (sheet, s) in self.sheets.iter().enumerate() {
            let mut l: Vec<String> = self.pkg.rels(&s.path).into_values().filter(|r| r.kind == "pivotTable").map(|r| r.target).collect();
            l.sort();
            for path in l {
                let cache = rel_of(&self.pkg.rels(&path), "pivotCacheDefinition").unwrap_or("").to_string();
                let name = self.part(&path).ok().and_then(|p| p.1.a("name").map(str::to_string)).unwrap_or_default();
                o.push(Pivot { path, sheet, cache, name });
            }
        }
        o
    }
    /// 시트에 있는 피벗 테이블이 차지한 자리들
    pub(super) fn zones(&self, i: usize) -> Vec<[u32; 4]> {
        self.pkg.rels(&self.sheets[i].path).values().filter(|r| r.kind == "pivotTable").filter_map(|r| zone(&self.part(&r.target).ok()?.1)).collect()
    }
    /// 피벗 테이블에 걸치면 막는다.
    pub(super) fn unpivoted(&self, i: usize, hit: &dyn Fn(&[u32; 4]) -> bool) -> Res<()> {
        if self.zones(i).iter().any(hit) { Err(LOCKED.into()) } else { Ok(()) }
    }
    /// `at`: 피벗 테이블 안의 칸이나 이름. 필드를 바꾸면 자리가 밀리므로 잇달아 바꿀 때는 이름으로 찾는다.
    fn pivot_at(&self, i: usize, at: &Value) -> Res<Pivot> {
        if let Some(n) = at.as_str() { return self.pivots().into_iter().find(|p| p.sheet == i && p.name == n).ok_or("피벗 테이블을 찾을 수 없습니다.".into()) }
        let [r, c] = [0, 1].map(|k| at[k].as_u64().unwrap_or(u64::MAX) as u32);
        self.pivots().into_iter().find(|p| p.sheet == i && self.part(&p.path).ok().and_then(|x| zone(&x.1)).is_some_and(|g| meets(&g, &[r, c, r, c]))).ok_or("피벗 테이블 안의 칸을 골라 주세요.".into())
    }
    /// 이 피벗 테이블에 슬라이서나 차트가 이어졌는지
    fn tied(&self, name: &str) -> Option<&'static str> {
        let said = esc(name);
        let has = |dir: &str, mark: &str| self.pkg.list().iter().filter(|p| p.contains(dir) && p.ends_with(".xml")).filter_map(|p| self.pkg.text(p)).any(|t| t.contains(mark) && t.contains(&said));
        if has("licerCaches/", "<pivotTable ") || has("imelineCaches/", "<pivotTable ") { return Some("슬라이서나 시간 표시 막대가 이어진") }
        has("/charts/", "pivotSource").then_some("피벗 차트가 이어진")
    }
    fn refusal(&self, p: &Pivot, x: &El, cache: &El) -> Res<()> {
        odd_cache(cache).or_else(|| odd(x)).or_else(|| self.tied(&p.name)).map_or(Ok(()), |w| Err(format!("{w} 피벗 테이블은 아직 고칠 수 없습니다. Excel에서 고쳐 주세요.")))
    }

    /// 원본의 자리
    fn source(&self, w: &El) -> Res<(usize, [u32; 4])> {
        let gone = || "피벗 테이블의 원본을 찾을 수 없습니다. 시트나 표가 지워졌는지 확인해 주세요.".to_string();
        let sheet = |n: &str| self.sheets.iter().position(|s| s.name.to_lowercase() == n.to_lowercase());
        if let Some(n) = w.a("name").map(|n| unescape(n).to_lowercase()) {
            let m = self.edit.model.as_ref().ok_or(ODD)?;
            if let Some(t) = m.tables.get(&n) {
                if t.head == 0 { return Err("머리글이 없는 표로는 피벗 테이블을 만들 수 없습니다.".into()) }
                let a = t.at.1;
                return Ok((t.at.0, [a[0], a[1], a[2] - t.foot.min(a[2] - a[0]), a[3]]));
            }
            let at = w.a("sheet").and_then(|s| sheet(&unescape(s)));
            let f = self.names.get(&(at, n.clone())).or_else(|| self.names.get(&(None, n))).ok_or_else(gone)?;
            let (s, r) = f.trim_start_matches('=').rsplit_once('!').ok_or_else(gone)?;
            return Ok((sheet(&s.trim_matches('\'').replace("''", "'")).ok_or_else(gone)?, parse_range(r).ok_or_else(gone)?));
        }
        Ok((w.a("sheet").and_then(|s| sheet(&unescape(s))).ok_or_else(gone)?, w.a("ref").and_then(parse_range).ok_or_else(gone)?))
    }
    fn gather(&self, i: usize, a: [u32; 4]) -> Res<Data> {
        let (text, m) = (self.text(i)?, self.edit.model.as_ref().ok_or(ODD)?);
        let wide = (a[3] - a[1] + 1) as usize;
        let (mut end, mut codes) = (a[0], vec![(None::<usize>, true); wide]);
        for row in rows(&text, body(&text)?.ok_or("칸이 없는 시트입니다.")?) {
            let row = row?;
            if row.n > a[2] { break }
            if row.n <= a[0] { continue }
            for c in cells(&text, row.body) {
                let (c, x, y) = c?;
                if !(a[1]..=a[3]).contains(&c) { continue }
                let v = m.get((i, row.n, c));
                if *v != V::None { end = row.n }
                if let (V::N(_), s) = (v, style_of(&text[x..y]) as usize) {
                    let k = &mut codes[(c - a[1]) as usize];
                    k.0 = k.0.or(Some(s));
                    k.1 &= self.styles.codes.get(s).is_some_and(|c| c.day);
                }
            }
        }
        // 열 전체가 원본이면 엑셀처럼 빈 행도 하나로 친다.
        end += (end > a[0] && end < a[2]) as u32;
        let n = (end - a[0]) as usize;
        if n == 0 { return Err("머리글 한 행과 그 아래의 자료가 있어야 피벗 테이블을 만들 수 있습니다.".into()) }
        // shortcut: 자료를 통째로 메모리에 펼친다. 더 큰 자료를 다루려면 열마다 나눠 읽어야 한다.
        if n * wide > 20_000_000 { return Err("자료가 너무 많아 피벗 테이블을 만들 수 없습니다.".into()) }
        let mut fields: Vec<Field> = vec![];
        let mut taken = HashSet::new();
        for (k, (style, day)) in codes.into_iter().enumerate() {
            let c = a[1] + k as u32;
            let head = m.get((i, a[0], c)).text().map(|t| t.trim().to_string()).unwrap_or_default();
            if head.is_empty() { return Err(format!("{}열의 머리글이 비어 있습니다. 머리글을 적은 뒤에 다시 해 주세요.", col_name(c))) }
            let name = std::iter::once(head.clone()).chain((2..).map(|n| format!("{head}{n}"))).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
            taken.insert(name.to_lowercase());
            let code = style.and_then(|s| self.styles.codes.get(s));
            let day = day && style.is_some();
            let (mut all, mut of, mut seen) = (vec![], Vec::with_capacity(n), HashMap::new());
            for r in a[0] + 1..=end {
                let v = &match m.get((i, r, c)) { V::N(n) if day => V::N(second(*n)), v => v.clone() };
                of.push(*seen.entry(key(v)).or_insert_with_key(|k| {
                    let text = match v {
                        V::None => "(비어 있음)".to_string(),
                        V::N(n) => if day { code.map_or(String::new(), |c| c.format(*n, self.date1904).0) } else { number(*n) },
                        v => v.text().map(|t| t.to_string()).unwrap_or_else(|_| if let V::E(e) = v { e.to_string() } else { String::new() }),
                    };
                    all.push(Item { key: k.clone(), v: v.clone(), text });
                    all.len() as u32 - 1
                }));
            }
            // 표시 형식이 시각을 숨겨 똑같이 보이는 날짜는 때까지 적어 가린다.
            if day {
                let mut n: HashMap<String, usize> = HashMap::new();
                for i in &all { *n.entry(i.text.clone()).or_default() += 1 }
                for i in &mut all { if let V::N(v) = i.v { if n[&i.text] > 1 { i.text = moment(v, self.date1904).replace('T', " ") } } }
            }
            let list = listed(&all.iter().filter(|i| i.v != V::None).map(|i| i.key.clone()).collect::<Vec<_>>());
            let mut at: Vec<usize> = (0..all.len()).collect();
            at.sort_by(|a, b| by(&list, false, &all[*a].v, &all[*b].v));
            let mut to = vec![0; at.len()];
            for (new, old) in at.iter().enumerate() { to[*old] = new as u32 }
            of.iter_mut().for_each(|o| *o = to[*o as usize]);
            let mut all: Vec<Option<Item>> = all.into_iter().map(Some).collect();
            fields.push(Field { name, all: at.iter().filter_map(|i| all[*i].take()).collect(), of, code: code.filter(|c| !c.is_general()).map_or(String::new(), |c| c.src.clone()), day });
        }
        Ok(Data { fields, n })
    }

    /// 고른 칸이 든 피벗 테이블의 필드와 놓인 자리. 고칠 수 없는 것이면 `why`에 까닭이 있다.
    pub fn pivot_info(&mut self, ask: &Value) -> Res<Value> {
        let i = self.find(ask)?;
        self.pkg.size.reset();
        self.wake(ask["take"]["now"].as_f64().unwrap_or(0.0))?;
        let p = self.pivot_at(i, &ask["take"]["pivot"])?;
        let (x, cache) = (self.part(&p.path)?.1, self.part(&p.cache)?.1);
        let mut o = json!({ "at": zone(&x), "name": p.name, "top": x.c("location").and_then(|l| parse_range(l.a("ref")?)).map(|g| [g[0], g[1]]) });
        let w = cache.at("cacheSource/worksheetSource").cloned().unwrap_or_default();
        // 캐시를 함께 쓰는 것도 같이 바뀌므로 그쪽도 우리가 아는 것이어야 한다.
        let near = |q: Pivot| self.refusal(&q, &self.part(&q.path)?.1, &cache);
        let got = self.refusal(&p, &x, &cache).and_then(|_| self.pivots().into_iter().filter(|q| q.cache == p.cache && q.path != p.path).try_for_each(near)).and_then(|_| self.source(&w)).and_then(|(s, a)| Ok((s, a, self.gather(s, a)?)));
        let (s, a, data) = match got { Ok(g) => g, Err(e) => { o["why"] = json!(e); return Ok(o) } };
        let plan = Plan::read(&x, &cache, &data, self.date1904);
        o["src"] = json!(w.a("name").map_or_else(|| format!("{}!{}", self.sheets[s].name, range(a)), |n| unescape(n).into_owned()));
        o["fields"] = data.fields.iter().map(|f| json!([f.name, !f.day && f.all.iter().any(|i| rank(&i.v) == 0) && !f.all.iter().any(|i| (1..3).contains(&rank(&i.v)))])).collect();
        for (k, n) in ["rows", "cols", "pages"].iter().enumerate() { o[*n] = json!(plan.on[k].iter().map(|f| &data.fields[*f].name).collect::<Vec<_>>()) }
        o["vals"] = json!(plan.vals.iter().map(|v| (&data.fields[v.f].name, HOWS[v.how].0)).collect::<Vec<_>>());
        for f in plan.placed() {
            let (n, off) = (&data.fields[f].name, plan.off.get(&f));
            let hid = |i: &u32| off.is_some_and(|o| o.contains(&data.fields[f].all[*i as usize].key));
            let l = plan.perm(f, &data);
            o["items"][n] = json!(l.iter().map(|i| &data.fields[f].all[*i as usize].text).collect::<Vec<_>>());
            o["off"][n] = json!(l.iter().filter(|i| hid(i)).map(|i| &data.fields[f].all[*i as usize].text).collect::<Vec<_>>());
        }
        Ok(o)
    }

    /// `ask`: { do: "new", at: 자료의 자리 } | { do: "set", at: [행, 열]이나 이름, rows, cols, pages, vals: [[이름, 셈]], off: { 이름: 감출 값들 } } | { do: "refresh" | "drop", at }
    pub(super) fn pivot(&mut self, i: usize, ask: &Value, now: f64) -> Res<Value> {
        self.pkg.size.reset();
        if self.pkg.main_part().and_then(|m| self.pkg.text(&m)).is_some_and(|t| t.contains("purl.oclc.org/ooxml/spreadsheetml")) { return Err("엄격한 형식(Strict)의 파일은 피벗 테이블을 고칠 수 없습니다. Excel에서 보통 통합 문서로 저장해 주세요.".into()) }
        if ask["do"] == "new" {
            let mut a = area(&ask["at"])?;
            let m = self.edit.model.as_ref().ok_or(ODD)?;
            a[2] = self.within(&self.text(i)?, &a)?.into_iter().filter(|k| *m.get((i, k.0, k.1)) != V::None).map(|k| k.0).max().unwrap_or(a[0]);
            self.gather(i, a)?;
            return self.whole(i, a, |b| b.born_pivot(i, a, now));
        }
        let p = self.pivot_at(i, &ask["at"])?;
        let (x, cache) = (self.part(&p.path)?.1, self.part(&p.cache)?.1);
        let g = zone(&x).ok_or(ODD)?;
        if ask["do"] == "drop" {
            if let Some(w) = self.tied(&p.name) { return Err(format!("{w} 피벗 테이블은 지울 수 없습니다. 이어진 것을 Excel에서 먼저 지워 주세요.")) }
            return self.whole(i, g, |b| {
                let text = b.text(i)?;
                let puts = b.within(&text, &g)?.into_iter().map(|k| (k, Put::new(V::None, None, Some(0)))).collect();
                b.change(i, &text, puts)?;
                let own = b.sheets[i].path.clone();
                b.unlink(&own, &p.path)?;
                b.uncache(&p.cache)
            });
        }
        self.refusal(&p, &x, &cache)?;
        self.whole(i, g, |b| b.refreshed(&p.cache, (ask["do"] == "set").then_some((p.path.as_str(), ask)), now))
    }

    fn born_pivot(&mut self, i: usize, a: [u32; 4], now: f64) -> Res<()> {
        // 표를 원본으로 하면 표가 늘어날 때 따라간다.
        let table = self.pkg.rels(&self.sheets[i].path).values().filter(|r| r.kind == "table").filter_map(|r| {
            let x = self.part(&r.target).ok()?.1;
            let g = x.a("ref").and_then(parse_range)?;
            (g[0] == a[0] && g[1] == a[1] && g[3] == a[3] && (a[2]..=a[2] + 1).contains(&g[2])).then(|| x.a("displayName").or(x.a("name")).map(str::to_string))?
        }).next();
        let source = table.map_or_else(|| format!("ref=\"{}\" sheet=\"{}\"", range(a), quoted(&self.sheets[i].name)), |t| format!("name=\"{}\"", quoted(&t)));
        let taken: HashSet<String> = self.pivots().into_iter().map(|p| p.name).collect();
        let name = (1..).map(|n| format!("피벗 테이블{n}")).find(|n| !taken.contains(n)).unwrap();
        self.tab(i, &json!({ "do": "add", "to": i }), now)?;
        let main = self.pkg.main_part().ok_or(ODD)?;
        let ns = self.pkg.text(&main).and_then(|t| attr(tag(&t, t.find("<workbook")?)?.attrs, "xmlns").map(str::to_string)).unwrap_or("http://schemas.openxmlformats.org/spreadsheetml/2006/main".into());
        let head = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        let [def, recs] = ["Definition", "Records"].map(|k| self.pkg.fresh(&format!("xl/pivotCache/pivotCache{k}"), "xml"));
        let path = self.pkg.fresh("xl/pivotTables/pivotTable", "xml");
        self.pkg.born(&recs, format!("{head}<pivotCacheRecords xmlns=\"{ns}\" xmlns:r=\"{REL}\" count=\"0\"></pivotCacheRecords>"), &format!("{MIME}pivotCacheRecords+xml"))?;
        self.pkg.born(&def, String::new(), &format!("{MIME}pivotCacheDefinition+xml"))?;
        let to = self.pkg.link(&def, &recs, &format!("{REL}/pivotCacheRecords"), false)?;
        self.pkg.parts.insert(def.clone(), format!("{head}<pivotCacheDefinition xmlns=\"{ns}\" xmlns:r=\"{REL}\" r:id=\"{to}\" refreshedDate=\"{}\" createdVersion=\"6\" refreshedVersion=\"6\" minRefreshableVersion=\"3\" recordCount=\"0\"><cacheSource type=\"worksheet\"><worksheetSource {source}/></cacheSource><cacheFields count=\"0\"/></pivotCacheDefinition>", number(now)));
        // 통합 문서에 캐시를 올린다.
        let rel = self.pkg.link(&main, &def, &format!("{REL}/pivotCacheDefinition"), false)?;
        let mut wb = self.pkg.text(&main).ok_or(ODD)?;
        let id = spot(&wb, "pivotCaches").map_or(0, |(a, b)| kids(&wb[a..b]).iter().filter_map(|k| attr(tag(k.1, 0)?.attrs, "cacheId")?.parse::<u32>().ok()).max().unwrap_or(0)) + 1;
        let el = format!("<pivotCache cacheId=\"{id}\" xmlns:r=\"{REL}\" r:id=\"{rel}\"/>");
        match spot(&wb, "pivotCaches").filter(|(_, b)| wb[..*b].ends_with("</pivotCaches>")) {
            Some((_, b)) => wb.insert_str(b - "</pivotCaches>".len(), &el),
            None => {
                let at = ["smartTagPr", "smartTagTypes", "webPublishing", "fileRecoveryPr", "webPublishObjects", "extLst"].iter().filter_map(|n| spot(&wb, n).map(|s| s.0)).min().or_else(|| wb.rfind("</workbook>")).ok_or(ODD)?;
                wb.insert_str(at, &format!("<pivotCaches>{el}</pivotCaches>"));
            }
        }
        self.pkg.parts.insert(main, wb);
        let table = format!("{head}<pivotTableDefinition xmlns=\"{ns}\" name=\"{}\" cacheId=\"{id}\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" applyFontFormats=\"0\" applyPatternFormats=\"0\" applyAlignmentFormats=\"0\" applyWidthHeightFormats=\"1\" dataCaption=\"값\" updatedVersion=\"6\" minRefreshableVersion=\"3\" useAutoFormatting=\"1\" itemPrintTitles=\"1\" createdVersion=\"6\" indent=\"0\" outline=\"1\" outlineData=\"1\" multipleFieldFilters=\"0\"><location ref=\"A3:C20\" firstHeaderRow=\"1\" firstDataRow=\"1\" firstDataCol=\"0\"/><pivotTableStyleInfo name=\"PivotStyleLight16\" showRowHeaders=\"1\" showColHeaders=\"1\" showRowStripes=\"0\" showColStripes=\"0\" showLastColumn=\"1\"/></pivotTableDefinition>", quoted(&name));
        self.pkg.born(&path, table, &format!("{MIME}pivotTable+xml"))?;
        self.pkg.link(&path, &def, &format!("{REL}/pivotCacheDefinition"), false)?;
        let own = self.sheets[i].path.clone();
        self.pkg.link(&own, &path, &format!("{REL}/pivotTable"), false)?;
        self.refreshed(&def, None, now)
    }

    /// 원본을 다시 읽어 이 캐시를 쓰는 피벗 테이블을 모두 새로 적는다. `set`은 (필드를 바꿀 피벗 테이블, 바꿀 것)
    fn refreshed(&mut self, cache: &str, set: Option<(&str, &Value)>, now: f64) -> Res<()> {
        self.wake(now)?;
        let (mut text, x) = self.part(cache)?;
        let (s, a) = self.source(x.at("cacheSource/worksheetSource").ok_or(ODD)?)?;
        let data = self.gather(s, a)?;
        let mut all = vec![];
        for p in self.pivots().into_iter().filter(|p| p.cache == cache) {
            let def = self.part(&p.path)?;
            self.refusal(&p, &def.1, &x)?;
            let mut plan = Plan::read(&def.1, &x, &data, self.date1904);
            if let Some((_, ask)) = set.filter(|s| s.0 == p.path) { plan.set(ask, &data)? }
            // 새로 고친 뒤 모두 감춘 값만 남으면 다시 보인다.
            plan.off.retain(|f, l| !data.fields[*f].all.iter().all(|i| l.contains(&i.key)));
            plan.name(&data);
            all.push((p, def, plan));
        }
        let ids: Vec<String> = data.fields.iter().map(|f| if f.code.is_empty() { Some("0".into()) } else { self.code_id(&f.code) }.unwrap_or("0".into())).collect();
        let axis: BTreeSet<usize> = all.iter().flat_map(|a| a.2.placed().collect::<Vec<_>>()).collect();
        for (p, def, plan) in all { self.lay(&p, def, plan, &data, &x, &ids)? }
        let (fields, records) = cache_xml(&data, &ids, &axis, self.date1904);
        let (from, to) = spot(&text, "cacheFields").ok_or(ODD)?;
        text.replace_range(from..to, &fields);
        let root = text.find("<pivotCacheDefinition").ok_or(ODD)?;
        let end = tag(&text, root).ok_or(ODD)?.end;
        let mut open = with_attr(&text[root..end], "refreshedDate", &number(now));
        if let Some(r) = rel_of(&self.pkg.rels(cache), "pivotCacheRecords").map(str::to_string) {
            open = with_attr(&open, "recordCount", &data.n.to_string());
            let t = self.pkg.text(&r).ok_or(ODD)?;
            let at = t.find("<pivotCacheRecords").ok_or(ODD)?;
            let g = tag(&t, at).ok_or(ODD)?;
            let head = with_attr(&t[at..g.end], "count", &data.n.to_string());
            let head = if g.empty { format!("{}>", head[..head.len() - 2].trim_end()) } else { head };
            self.pkg.parts.insert(r, [&t[..at], &head, &records, "</pivotCacheRecords>"].concat());
        }
        text.replace_range(root..end, &open);
        self.pkg.parts.insert(cache.into(), text);
        Ok(())
    }

    /// 표시 형식의 번호가 뜻하는 것
    fn code_of(&self, id: &str) -> String {
        let own = self.style_part().and_then(|(_, t)| { let mut o = None; super::lines::each(&t, "numFmt", &mut |e| { let a = tag(e, 0)?.attrs; if attr(a, "numFmtId") == Some(id) { o = attr(a, "formatCode").map(plain) } None }); o });
        let c = own.unwrap_or_else(|| builtin_code(id).into());
        if c.eq_ignore_ascii_case("general") { String::new() } else { c }
    }
    fn worn(&mut self, w: &Wear) -> Res<u32> {
        if *w == Wear::default() { return Ok(0) }
        let mut look = json!({});
        if !w.code.is_empty() { look["code"] = json!(w.code) }
        if let Some(n) = w.left { look["align"] = if n > 0 { json!({ "horizontal": "left", "indent": n.to_string() }) } else { json!({ "horizontal": "left" }) } }
        let s = self.styled(&look, &BTreeSet::from([(0, [None; 4])]))?.into_values().next().unwrap_or(0);
        Ok(if w.button { self.restyle(s, &[("pivotButton", "1")]) } else { s })
    }

    /// 피벗 테이블 하나를 셈해 칸과 정의를 적는다.
    fn lay(&mut self, p: &Pivot, (text, x): (String, El), plan: Plan, data: &Data, cache: &El, ids: &[String]) -> Res<()> {
        let (i, old, loc) = (p.sheet, zone(&x).ok_or(ODD)?, x.c("location").and_then(|l| parse_range(l.a("ref")?)).ok_or(ODD)?);
        let perms: HashMap<usize, Vec<u32>> = plan.placed().map(|f| (f, plan.perm(f, data))).collect();
        let word = [("rowHeaderCaption", "행 레이블"), ("colHeaderCaption", "열 레이블"), ("grandTotalCaption", "총합계")].map(|(k, d)| x.a(k).map_or(d.to_string(), |t| unescape(t).into_owned()));
        let grand = ["rowGrandTotals", "colGrandTotals"].map(|k| x.a(k).is_none_or(|v| is_true(Some(v))));
        // 새로 놓은 값의 표시 형식은 원본을 따른다. 개수는 그냥 수다.
        let fmts: Vec<String> = plan.vals.iter().map(|v| v.id.clone().unwrap_or_else(|| if v.how == 1 || data.fields[v.f].day && matches!(v.how, 0 | 2) { "0".into() } else { ids[v.f].clone() })).collect();
        let codes: Vec<String> = fmts.iter().map(|f| self.code_of(f)).collect();
        let t = compute(&plan, data, &perms, &word, grand, &codes)?;
        let bare = plan.placed().next().is_none() && plan.vals.is_empty();
        let pages = &plan.on[2];
        let size = if t.cells.is_empty() { BARE } else { t.size };
        // 필터가 늘어 위쪽 자리가 모자라면 표를 아래로 민다.
        let top = loc[0].max(if pages.is_empty() { 0 } else { pages.len() as u32 + 1 });
        let new = [top, loc[1], top + size[0] - 1, loc[1] + size[1] - 1];
        if new[2] >= MAX_ROW || new[3] >= MAX_COL { return Err("결과가 시트의 끝을 넘습니다.".into()) }
        let mut cells: BTreeMap<Pos, (V, Wear)> = t.cells.into_iter().map(|(k, c)| ((top + k.0, loc[1] + k.1), c)).collect();
        for (n, f) in pages.iter().enumerate() {
            let r = top - 1 - pages.len() as u32 + n as u32;
            let left: Vec<&Item> = plan.off.get(f).map_or(vec![], |o| data.fields[*f].all.iter().filter(|i| !o.contains(&i.key)).collect());
            let caption = x.c("pivotFields").and_then(|l| l.kids.get(self.field_was(cache, &data.fields[*f].name)?)?.a("name")).map_or(data.fields[*f].name.clone(), |n| unescape(n).into_owned());
            cells.insert((r, loc[1]), (V::T(caption.into()), Wear { button: true, ..Wear::default() }));
            let one = if let [i] = left[..] { (if let V::N(_) = i.v { i.v.clone() } else { V::T(i.text.as_str().into()) }, Wear { code: if data.fields[*f].day { data.fields[*f].code.clone() } else { String::new() }, left: Some(0), button: false }) } else { (V::T(if left.is_empty() { "(모두)" } else { "(다중 항목)" }.into()), Wear::default()) };
            cells.insert((r, loc[1] + 1), one);
        }
        let full = if pages.is_empty() { new } else { [top - 1 - pages.len() as u32, new[1], new[2], new[3].max(new[1] + 1)] };
        let sheet = self.text(i)?;
        let m = self.edit.model.as_ref().ok_or(ODD)?;
        let taken = "피벗 테이블이 커져 옆이나 아래의 내용을 덮게 됩니다. 자리를 비운 뒤에 다시 해 주세요.";
        let within = |g: &[u32; 4], k: &Pos| (g[0]..=g[2]).contains(&k.0) && (g[1]..=g[3]).contains(&k.1);
        if self.within(&sheet, &full)?.iter().any(|k| !within(&old, k) && (*m.get((i, k.0, k.1)) != V::None || m.formula((i, k.0, k.1)).is_some())) { return Err(taken.into()) }
        if m.tables.values().any(|t| t.at.0 == i && meets(&t.at.1, &full)) || merges(&sheet).iter().any(|g| meets(g, &full)) { return Err(taken.into()) }
        let others: Vec<[u32; 4]> = self.pivots().into_iter().filter(|q| q.sheet == i && q.path != p.path).filter_map(|q| zone(&self.part(&q.path).ok()?.1)).collect();
        if others.iter().any(|g| meets(g, &full)) { return Err("피벗 테이블이 커져 다른 피벗 테이블을 덮게 됩니다. 사이를 띄운 뒤에 다시 해 주세요.".into()) }
        // 값만 달라졌으면 사람이 입힌 서식을 그대로 둔다.
        let mark = |k: &Pos| k.0 < top + t.head || k.1 < loc[1] + t.side;
        let same = full == old && !bare && grid(&full).filter(mark).all(|k| *m.get((i, k.0, k.1)) == cells.get(&k).map_or(V::None, |c| c.0.clone()));
        let mut puts: BTreeMap<Pos, Put> = self.within(&sheet, &old)?.into_iter().map(|k| (k, Put::new(V::None, None, if same { None } else { Some(0) }))).collect();
        let mut worn: BTreeMap<Wear, u32> = BTreeMap::new();
        for (k, (v, w)) in &cells {
            let s = if same { None } else { Some(match worn.get(w) { Some(s) => *s, None => { let s = self.worn(w)?; worn.insert(w.clone(), s); s } }) };
            puts.insert(*k, Put::new(v.clone(), None, s));
        }
        self.change(i, &sheet, puts)?;
        if !same && !bare && is_true(x.a("useAutoFormatting")) {
            let mut wide: BTreeMap<u32, f64> = (new[1]..=new[3]).map(|c| (c, 0.0)).collect();
            for (k, (v, w)) in &cells {
                let said = match v { V::N(n) if !w.code.is_empty() => numfmt::Code::new(&w.code).format(*n, self.date1904).0, V::N(n) => numfmt::Code::new("General").format(*n, false).0, v => v.text().map(|t| t.to_string()).unwrap_or_default() };
                let n = said.chars().map(|c| if c.is_ascii() { 1.05 } else { 1.8 }).sum::<f64>() + if w.button { 4.0 } else { 2.0 } + w.left.unwrap_or(0) as f64 * 1.2;
                let old = wide.entry(k.1).or_insert(0.0);
                *old = old.max(n.min(50.0));
            }
            let mut t = self.text(i)?;
            set_cols(&mut t, &wide.keys().copied().collect(), &mut |c, x| [("width", format!("{:.2}", wide[&c].max(8.43))), ("bestFit", "1".into()), ("customWidth", "1".into())].iter().fold(x.to_string(), |x, (k, v)| with_attr(&x, k, v)))?;
            self.pkg.parts.insert(self.sheets[i].path.clone(), t);
        }

        // 정의를 적는다. 아는 것만 바꾸고 나머지는 둔다.
        let root = text.find("<pivotTableDefinition").ok_or(ODD)?;
        let end = tag(&text, root).ok_or(ODD)?.end;
        let olds: Vec<String> = spot(&text, "pivotFields").map_or(vec![], |(a, b)| kids(&text[a..b]).into_iter().map(|k| k.1.to_string()).collect());
        let multi = plan.vals.len() > 1;
        let mut o = with_attr(&with_attr(&format!("<location ref=\"{}\"/>", range(new)), "firstHeaderRow", if plan.on[1].is_empty() && multi { "0" } else { "1" }), "firstDataRow", &if bare { 1 } else { t.head }.to_string());
        o = with_attr(&o, "firstDataCol", &t.side.to_string());
        if !pages.is_empty() { o = with_attr(&with_attr(&o, "rowPageCount", &pages.len().to_string()), "colPageCount", "1") }
        o += &format!("<pivotFields count=\"{}\">", data.fields.len());
        for (n, f) in data.fields.iter().enumerate() {
            let was = self.field_was(cache, &f.name).and_then(|k| olds.get(k)).and_then(|e| Some(&e[..tag(e, 0)?.end])).map_or("<pivotField showAll=\"0\"/>".to_string(), |e| if e.ends_with("/>") { e.into() } else { format!("{}/>", &e[..e.len() - 1]) });
            let mut el = ["axis", "dataField", "multipleItemSelectionAllowed"].iter().fold(was, |e, k| without_attr(&e, k));
            if plan.vals.iter().any(|v| v.f == n) { el = with_attr(&el, "dataField", "1") }
            if let Some(k) = plan.on.iter().position(|l| l.contains(&n)) {
                el = ["compact", "outline", "subtotalTop"].iter().fold(el, |e, k| without_attr(&e, k));
                el = with_attr(&with_attr(&el, "axis", ["axisRow", "axisCol", "axisPage"][k]), "showAll", "0");
                if f.day { el = with_attr(&el, "numFmtId", &ids[n]) }
                let off = plan.off.get(&n);
                let left = off.map_or(0, |o| f.all.iter().filter(|i| !o.contains(&i.key)).count());
                if k == 2 && left > 1 { el = with_attr(&el, "multipleItemSelectionAllowed", "1") }
                let hid = |x: u32| off.is_some_and(|o| (k < 2 || left > 1) && o.contains(&f.all[x as usize].key));
                let l: String = perms[&n].iter().map(|x| format!("<item{} x=\"{x}\"/>", if hid(*x) { " h=\"1\"" } else { "" })).collect();
                let sum = !plan.flat.contains(&n);
                el = format!("{}><items count=\"{}\">{l}{}</items></pivotField>", el[..el.len() - 2].trim_end(), f.all.len() + sum as usize, if sum { "<item t=\"default\"/>" } else { "" });
            }
            o += &el;
        }
        o += "</pivotFields>";
        let axis = |n: &str, l: &[usize], vals: bool| { let l: Vec<String> = l.iter().map(|f| f.to_string()).chain(vals.then(|| "-2".into())).collect(); if l.is_empty() { String::new() } else { format!("<{n} count=\"{}\">{}</{n}>", l.len(), l.iter().map(|x| format!("<field x=\"{x}\"/>")).collect::<String>()) } };
        o += &axis("rowFields", &plan.on[0], false);
        if !t.rows.is_empty() { o += &lines_xml("rowItems", &t.rows, false) }
        o += &axis("colFields", &plan.on[1], multi);
        if !t.cols.is_empty() { o += &lines_xml("colItems", &t.cols, multi) } else if !bare { o += "<colItems count=\"1\"><i/></colItems>" }
        if !pages.is_empty() {
            o += &format!("<pageFields count=\"{}\">", pages.len());
            for f in pages {
                let left: Vec<usize> = plan.off.get(f).map_or(vec![], |o| perms[f].iter().enumerate().filter(|(_, x)| !o.contains(&data.fields[*f].all[**x as usize].key)).map(|x| x.0).collect());
                o += &format!("<pageField fld=\"{f}\"{} hier=\"-1\"/>", if let [n] = left[..] { format!(" item=\"{n}\"") } else { String::new() });
            }
            o += "</pageFields>";
        }
        if !plan.vals.is_empty() {
            o += &format!("<dataFields count=\"{}\">", plan.vals.len());
            for (v, id) in plan.vals.iter().zip(&fmts) { o += &format!("<dataField name=\"{}\" fld=\"{}\"{} baseField=\"0\" baseItem=\"0\"{}/>", quoted(v.name.as_deref().unwrap_or("")), v.f, if v.how == 0 { String::new() } else { format!(" subtotal=\"{}\"", HOWS[v.how].0) }, if id == "0" { String::new() } else { format!(" numFmtId=\"{id}\"") }) }
            o += "</dataFields>";
        }
        for (n, k) in kids(&text[root..]) { if n == "formats" && same || n == "pivotTableStyleInfo" || n == "extLst" { o += k } }
        let open = ["dataOnRows", "dataPosition"].iter().fold(text[root..end].to_string(), |t, k| without_attr(&t, k));
        let text = [&text[..root], &open, &o, "</pivotTableDefinition>"].concat();
        self.pkg.parts.insert(p.path.clone(), text);
        Ok(())
    }
    /// 이 이름의 필드가 옛 캐시에서 몇 번째였는지
    fn field_was(&self, cache: &El, name: &str) -> Option<usize> { cache.c("cacheFields")?.cs("cacheField").position(|f| f.a("name").is_some_and(|n| unescape(n).to_lowercase() == name.to_lowercase())) }

    /// `from`이 가리키던 파트를 지우고 목록에서도 뺀다.
    fn unlink(&mut self, from: &str, part: &str) -> Res<()> {
        let (rels, ids) = (self.pkg.text(&rels_path(from)).ok_or(ODD)?, self.pkg.rels(from));
        self.pkg.parts.insert(rels_path(from), without(rels, "Relationship", &|t| attr(t, "Id").and_then(|n| ids.get(n)).is_some_and(|r| r.target == part)));
        let types = self.pkg.text("[Content_Types].xml").ok_or(ODD)?;
        self.pkg.parts.insert("[Content_Types].xml".into(), without(types, "Override", &|t| attr(t, "PartName").is_some_and(|n| plain(n).trim_start_matches('/').eq_ignore_ascii_case(part))));
        self.pkg.parts.insert(part.into(), String::new());
        self.pkg.parts.insert(rels_path(part), String::new());
        Ok(())
    }
    /// 아무 피벗 테이블도 쓰지 않게 된 캐시를 지운다.
    pub(super) fn uncache(&mut self, cache: &str) -> Res<()> {
        if cache.is_empty() || self.pivots().iter().any(|p| p.cache == cache) { return Ok(()) }
        let main = self.pkg.main_part().ok_or(ODD)?;
        let ids: Vec<String> = self.pkg.rels(&main).into_iter().filter(|r| r.1.target == cache).map(|r| r.0).collect();
        let wb = self.pkg.text(&main).ok_or(ODD)?;
        let wb = without(wb, "pivotCache", &|t| super::tabs::rid(t).is_some_and(|r| ids.iter().any(|i| i == r.1)));
        self.pkg.parts.insert(main.clone(), super::lines::recount(&wb, "pivotCaches"));
        if let Some(r) = rel_of(&self.pkg.rels(cache), "pivotCacheRecords").map(str::to_string) { self.unlink(cache, &r)? }
        self.unlink(&main, cache)
    }
    /// 이 시트의 피벗 테이블들이 쓰는 캐시
    pub(super) fn caches(&self, i: usize) -> Vec<String> { self.pivots().into_iter().filter(|p| p.sheet == i).map(|p| p.cache).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: [[&str; 4]; 7] = [["지역", "월", "제품", "금액"], ["서울", "10월", "펜", "100"], ["부산", "2월", "펜", "20"], ["서울", "2월", "자", "3"], ["", "2월", "자", "4000"], ["부산", "10월", "펜", "0.5"], ["서울", "10월", "펜", "7"]];
    fn sheet() -> String {
        let rows: String = DATA.iter().enumerate().map(|(r, l)| format!("<row r=\"{}\">{}</row>", r + 1, l.iter().enumerate().filter(|c| !c.1.is_empty()).map(|(c, t)| if t.parse::<f64>().is_ok() { format!("<c r=\"{}\" s=\"1\"><v>{t}</v></c>", name(r as u32, c as u32)) } else { format!("<c r=\"{}\" t=\"str\"><v>{t}</v></c>", name(r as u32, c as u32)) }).collect::<String>())).collect();
        format!("<sheetData>{rows}</sheetData>")
    }
    fn start() -> Book {
        let rel = |id: &str, k: &str, to: &str| format!("<Relationship Id=\"{id}\" Type=\"x/{k}\" Target=\"{to}\"/>");
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (path, text) in [
            ("_rels/.rels", format!("<R>{}</R>", rel("o", "officeDocument", "b.xml"))),
            ("[Content_Types].xml", "<Types><Override PartName=\"/s.xml\" ContentType=\"a\"/></Types>".into()),
            ("_rels/b.xml.rels", format!("<Relationships>{}{}</Relationships>", rel("s1", "worksheet", "s.xml"), rel("st", "styles", "st.xml"))),
            ("b.xml", r#"<workbook><sheets><sheet name="가" sheetId="1" r:id="s1"/></sheets></workbook>"#.into()),
            ("s.xml", format!("<worksheet>{}</worksheet>", sheet())),
            ("st.xml", r##"<styleSheet><numFmts count="1"><numFmt numFmtId="170" formatCode="#,##0"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellXfs count="2"><xf/><xf numFmtId="170" applyNumberFormat="1"/></cellXfs></styleSheet>"##.into()),
        ] {
            z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, text.as_bytes()).unwrap();
        }
        Book::open(Package::open(1, z.finish().unwrap().into_inner()).unwrap()).unwrap().0
    }
    fn ask(b: &mut Book, i: usize, p: Value) -> Res<Value> { b.edit(&json!({ "sheet": i, "now": 45000.0, "pivot": p })) }
    fn put(b: &mut Book, i: usize, r: u32, c: u32, t: &str) -> Res<Value> { b.edit(&json!({ "sheet": i, "now": 45000.0, "cells": [[r, c, t]] })) }
    fn info(b: &mut Book, at: [u32; 2]) -> Value { b.pivot_info(&json!({ "sheet": 0, "take": { "pivot": at, "now": 45000.0 } })).unwrap() }
    /// 첫 시트에 보이는 글을 행마다 `|`로 이은 것
    fn seen(b: &Book) -> Vec<String> {
        let mut o = vec![];
        for l in b.sheet(0).unwrap().lines().skip(1) {
            for r in serde_json::from_str::<Vec<Value>>(l).unwrap() {
                let mut l = vec![];
                for c in r[1].as_array().unwrap() { l.resize(c[0].as_u64().unwrap() as usize, ""); l.push(c[2].as_str().unwrap_or("")) }
                if l.iter().any(|t| !t.is_empty()) { o.push(l.join("|").trim_end_matches('|').to_string()) }
            }
        }
        o
    }
    fn made(set: Value) -> Book {
        let mut b = start();
        ask(&mut b, 0, json!({ "do": "new", "at": [0, 0, 6, 3] })).unwrap();
        let mut p = json!({ "do": "set", "at": [2, 0] });
        for (k, v) in set.as_object().unwrap() { p[k] = v.clone() }
        ask(&mut b, 0, p).unwrap();
        b
    }
    fn again(b: &Book) -> Book { Book::open(Package::open(1, b.bytes().unwrap()).unwrap()).unwrap().0 }
    fn all(b: &Book) -> Vec<(String, Option<String>)> { b.pkg.list().into_iter().map(|p| (p.clone(), b.pkg.text(&p))).collect() }

    #[test]
    fn a_pivot_table_has_subtotals_totals_and_korean_labels() {
        let b = made(json!({ "rows": ["지역", "제품"], "cols": ["월"], "vals": [["금액", "sum"]] }));
        // 월은 글자 차례가 아니라 달의 차례로 늘어놓는다.
        assert_eq!(seen(&b), ["합계 : 금액|열 레이블", "행 레이블|2월|10월|총합계", "부산|20|1|21", "펜|20|1|21", "서울|3|107|110", "자|3||3", "펜||107|107", "(비어 있음)|4,000||4,000", "자|4,000||4,000", "총합계|4,023|108|4,131"]);
        let mut b = again(&b);
        let o = info(&mut b, [4, 1]);
        assert_eq!((&o["rows"], &o["cols"], &o["vals"], &o["src"]), (&json!(["지역", "제품"]), &json!(["월"]), &json!([["금액", "sum"]]), &json!("가!A1:D7")));
        assert_eq!(o["fields"], json!([["지역", false], ["월", false], ["제품", false], ["금액", true]]));
        let x = b.part("xl/pivotTables/pivotTable1.xml").unwrap().1;
        assert_eq!((x.c("location").unwrap().a("ref"), x.c("rowItems").unwrap().kids.len(), x.c("colItems").unwrap().kids.len()), (Some("A3:D12"), 8, 3));
    }

    #[test]
    fn several_values_and_filters_are_laid_out() {
        let mut b = made(json!({ "rows": ["제품"], "pages": ["지역"], "vals": [["금액", "average"], ["지역", "count"], ["금액", "max"], ["금액", "min"]], "off": { "지역": ["서울", "(비어 있음)"] } }));
        assert_eq!(seen(&b), ["지역|부산", "행 레이블|평균 : 금액|개수 : 지역|최대 : 금액|최소 : 금액", "펜|10|2|20|1", "총합계|10|2|20|1"]);
        ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["제품"], "cols": [], "pages": ["지역"], "vals": [["금액", "sum"]], "off": { "지역": ["서울"] } })).unwrap();
        assert_eq!(seen(&b), ["지역|(다중 항목)", "행 레이블|합계 : 금액", "자|4,000", "펜|21", "총합계|4,021"]);
        assert_eq!(info(&mut again(&b), [0, 0])["off"], json!({ "지역": ["서울"], "제품": [] }));
        // 여럿 고르기가 꺼진 필터에 남은 감춘 표시는 무시한다.
        let (p, mut c) = ("xl/pivotTables/pivotTable1.xml", again(&b));
        let x = c.pkg.text(p).unwrap();
        assert!(x.contains(" multipleItemSelectionAllowed=\"1\""));
        c.pkg.parts.insert(p.into(), x.replace(" multipleItemSelectionAllowed=\"1\"", ""));
        ask(&mut c, 0, json!({ "do": "refresh", "at": [2, 0] })).unwrap();
        assert_eq!((seen(&c)[0].as_str(), seen(&c).last().unwrap().as_str()), ("지역|(모두)", "총합계|4,131"));
        // 모두 감추거나 없는 필드를 고르면 그대로 둔다.
        let was = all(&b);
        assert!(ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["없음"] })).is_err());
        assert!(ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["제품"], "vals": [], "off": { "제품": ["자", "펜"] } })).is_err());
        assert_eq!(all(&b), was);
    }

    #[test]
    fn a_pivot_table_follows_its_source_and_can_be_undone_and_deleted() {
        let mut b = made(json!({ "rows": ["지역"], "vals": [["금액", "sum"]] }));
        put(&mut b, 1, 1, 3, "900").unwrap();
        put(&mut b, 1, 1, 0, "광주").unwrap();
        assert_eq!(seen(&b)[2], "서울|110");
        ask(&mut b, 0, json!({ "do": "refresh", "at": [3, 0] })).unwrap();
        assert_eq!(seen(&b), ["행 레이블|합계 : 금액", "광주|900", "부산|21", "서울|10", "(비어 있음)|4,000", "총합계|4,931"]);
        b.turn(false).unwrap();
        assert_eq!(seen(&b)[2], "서울|110");
        b.turn(true).unwrap();
        assert_eq!(seen(&b)[1], "광주|900");
        // 원본에 행을 넣고 시트 이름을 바꿔도 따라간다.
        b.edit(&json!({ "sheet": 1, "now": 1.0, "lines": { "axis": 0, "runs": [[2, 1]] } })).unwrap();
        b.edit(&json!({ "sheet": 1, "now": 1.0, "tab": { "do": "name", "name": "자료 1" } })).unwrap();
        assert_eq!(info(&mut b, [2, 0])["src"], "자료 1!A1:D8");
        let full = b.pkg.list().len();
        ask(&mut b, 0, json!({ "do": "drop", "at": [2, 0] })).unwrap();
        assert!(seen(&b).is_empty() && !again(&b).pkg.list().iter().any(|p| p.contains("pivot")));
        assert!(!b.pkg.text("b.xml").unwrap().contains("pivotCache") && !b.pkg.text("[Content_Types].xml").unwrap().contains("pivot"));
        b.turn(false).unwrap();
        assert_eq!((seen(&b).len(), b.pkg.list().len()), (6, full));
        // 시트째 지우면 캐시도 함께 지운다.
        b.edit(&json!({ "sheet": 0, "now": 1.0, "tab": { "do": "drop" } })).unwrap();
        assert!(!again(&b).pkg.list().iter().any(|p| p.contains("pivot")));
    }

    #[test]
    fn nothing_else_writes_into_a_pivot_table() {
        let mut b = made(json!({ "rows": ["지역"], "vals": [["금액", "sum"]] }));
        put(&mut b, 0, 9, 0, "아래").unwrap();
        let was = all(&b);
        assert!(put(&mut b, 0, 3, 1, "1").is_err());
        assert!(b.edit(&json!({ "sheet": 0, "now": 1.0, "lines": { "axis": 0, "runs": [[4, 1]] } })).is_err());
        assert!(b.edit(&json!({ "sheet": 0, "now": 1.0, "sort": { "at": [3, 0, 6, 1], "rows": [4, 3, 5, 6] } })).is_err());
        // 커져서 아래의 내용을 덮는 것도 막는다.
        assert!(ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["지역", "제품"], "vals": [["금액", "sum"]] })).unwrap_err().contains("덮게"));
        assert_eq!(all(&b), was);
        b.edit(&json!({ "sheet": 0, "now": 1.0, "lines": { "axis": 0, "runs": [[0, 2]] } })).unwrap();
        assert_eq!(info(&mut b, [4, 0])["at"], json!([4, 0, 8, 1]));
    }

    #[test]
    fn pivot_tables_we_do_not_know_are_left_alone() {
        let b = made(json!({ "rows": ["지역"], "vals": [["금액", "sum"]] }));
        let (t, c) = ("xl/pivotTables/pivotTable1.xml", "xl/pivotCache/pivotCacheDefinition1.xml");
        for (path, from, to, why) in [
            (t, "axis=\"axisRow\"", "axis=\"axisRow\" outline=\"0\"", "개요나 테이블"),
            (t, " fld=\"3\"", " fld=\"3\" showDataAs=\"percentOfTotal\"", "Excel에서"),
            (c, "<cacheSource type=\"worksheet\"", "<cacheSource type=\"external\"", "Excel에서"),
            (c, "<cacheField name=\"월\"", "<cacheField formula=\"1\" name=\"월\"", "Excel에서"),
        ] {
            let mut b = again(&b);
            let x = b.pkg.text(path).unwrap();
            assert!(x.contains(from), "{from} {x}");
            b.pkg.parts.insert(path.into(), x.replacen(from, to, 1));
            let mut b = again(&b);
            let was = all(&b);
            assert!(info(&mut b, [2, 0])["why"].as_str().unwrap().contains(why), "{to}");
            assert!(ask(&mut b, 0, json!({ "do": "refresh", "at": [2, 0] })).is_err());
            assert_eq!(all(&b), was);
        }
    }

    #[test]
    fn times_are_told_apart_by_the_second() {
        let mut b = start();
        for (r, t) in [(1, "2024-03-02 09:30:15"), (2, "2024-03-02 09:30:15"), (3, "2024-03-02 09:30:16")] { put(&mut b, 0, r, 1, t).unwrap(); }
        let t = b.pkg.text("s.xml").unwrap();
        let at = t.find("r=\"B2\"").unwrap();
        let v = at + t[at..].find("<v>").unwrap() + 3;
        let e = v + t[v..].find("</v>").unwrap();
        let n = t[v..e].parse::<f64>().unwrap() + 0.3 / 86_400.0;
        b.pkg.parts.insert("s.xml".into(), [&t[..v], &n.to_string(), &t[e..]].concat());
        let mut b = again(&b);
        ask(&mut b, 0, json!({ "do": "new", "at": [0, 1, 3, 3] })).unwrap();
        ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["월"], "vals": [["금액", "sum"]] })).unwrap();
        let o = info(&mut b, [2, 0]);
        assert_eq!(o["items"]["월"].as_array().unwrap().len(), 2, "{o}");
        ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["월"], "vals": [["금액", "sum"]], "off": { "월": [o["items"]["월"][0]] } })).unwrap();
        ask(&mut b, 0, json!({ "do": "refresh", "at": [2, 0] })).unwrap();
        assert_eq!(seen(&b).last().unwrap(), "총합계|3");
    }

    #[test]
    fn errors_dates_and_odd_headers_are_handled() {
        let mut b = start();
        for (r, c, t) in [(1, 3, "=1/0"), (1, 1, "2024-03-02"), (2, 1, "2024-01-05"), (3, 1, "2024-01-05"), (4, 1, "TRUE")] { put(&mut b, 0, r, c, t).unwrap(); }
        ask(&mut b, 0, json!({ "do": "new", "at": [0, 0, 6, 3] })).unwrap();
        ask(&mut b, 0, json!({ "do": "set", "at": [2, 0], "rows": ["월"], "vals": [["금액", "sum"], ["금액", "count"]] })).unwrap();
        let l = seen(&b);
        assert!(l.iter().any(|x| x.contains("#DIV/0!")) && l.last().unwrap().starts_with("총합계|#DIV/0!|"), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("TRUE|")), "{l:?}");
        // 머리글이 비면 만들지 않는다.
        let n = b.sheets.len();
        put(&mut b, 1, 0, 2, "").unwrap();
        assert!(ask(&mut b, 1, json!({ "do": "new", "at": [0, 0, 6, 3] })).unwrap_err().contains("C열의 머리글"));
        assert_eq!(b.sheets.len(), n);
    }
}
