//! 서식: 글자 모양, 문단 모양, 스타일, 글머리 기호와 번호. 한글은 모양마다 번호를 매겨 머리 파일에 모아 두므로, 바뀐 모양을 더하고 그 번호를 적는다.

use super::*;

const CHAR: [&str; 15] = ["fontRef", "ratio", "spacing", "relSz", "offset", "italic", "bold", "underline", "strikeout", "outline", "shadow", "emboss", "engrave", "supscript", "subscript"];
const PARA: [&str; 8] = ["align", "heading", "breakSetting", "autoSpacing", "switch", "margin", "lineSpacing", "border"];
/// 번호 수준마다의 모양
const FORMS: [(&str, &str); 7] = [("DIGIT", "^1."), ("HANGUL_SYLLABLE", "^2."), ("DIGIT", "^3)"), ("HANGUL_SYLLABLE", "^4)"), ("DIGIT", "(^5)"), ("HANGUL_SYLLABLE", "(^6)"), ("CIRCLED_DIGIT", "^7")];
/// 한 번에 들여 쓰는 길이
const STEP: f64 = 1000.0;

pub(super) struct Head {
    all: Vec<Node>,
    /// 여백 값이 두 배로 적힌 옛 판
    pub(super) old: bool,
    dirty: bool,
    seen: HashMap<(String, String), String>,
}

/// `xmlns`가 `end`로 끝나는 것의 앞붙이
pub(super) fn prefix(root: &str, end: &str) -> Option<String> {
    let t = tag(root, 0)?;
    t.attrs.split_whitespace().find(|a| a.trim_end_matches(['"', '\'']).ends_with(end)).and_then(|a| Some(format!("{}:", a.strip_prefix("xmlns:")?.split_once('=')?.0)))
}

impl Head {
    pub(super) fn new(text: &str, old: bool) -> Res<Head> {
        Ok(Head { all: tree(text)?, old, dirty: false, seen: HashMap::new() })
    }
    /// 바뀌었으면 다시 적은 글
    pub(super) fn text(&self) -> Option<String> {
        self.dirty.then(|| {
            let mut o = String::new();
            self.all.iter().for_each(|n| n.write(&mut o));
            o
        })
    }
    pub(super) fn root(&mut self) -> Res<&mut Node> {
        self.all.iter_mut().find(|n| n.name() == "head").ok_or(ODD.into())
    }
    /// `refList`에 든 목록. 없으면 만든다.
    pub(super) fn list(&mut self, name: &str) -> Res<&mut Node> {
        let r = self.root()?.c_mut("refList").ok_or(ODD)?;
        if r.c(name).is_none() {
            let pre = r.pre();
            r.set(&["fontfaces", "borderFills", "charProperties", "tabProperties", "numberings", "bullets", "paraProperties", "styles"], name, Some(node(&format!("<{pre}{name} itemCnt=\"0\"></{pre}{name}>"))));
        }
        r.c_mut(name).ok_or(ODD.into())
    }
    pub(super) fn find(&mut self, list: &str, id: &str) -> Res<Option<Node>> {
        Ok(self.list(list)?.kids.iter().find(|k| k.a("id").as_deref() == Some(id)).cloned())
    }
    /// 링크의 색을 입은 글자 모양인지
    pub(super) fn blue(&mut self, id: &str) -> Res<bool> { Ok(self.find("charProperties", id)?.and_then(|c| c.a("textColor")).is_some_and(|c| crate::parts::is_blue(&c))) }
    /// 목록에서 똑같은 것을 찾고, 없으면 더해 그 번호를 돌려준다.
    pub(super) fn add(&mut self, list: &str, new: Node) -> Res<String> {
        let l = self.list(list)?;
        let show = |n: &Node| { let mut o = String::new(); Node { open: with_attr(&n.open, "id", ""), ..n.clone() }.write(&mut o); o };
        let want = show(&new);
        if let Some(id) = l.kids.iter().filter(|k| k.name() == new.name() && k.kids.len() == new.kids.len()).find(|k| show(k) == want).and_then(|k| k.a("id")) { return Ok(id) }
        self.push(list, new)
    }
    pub(super) fn push(&mut self, list: &str, new: Node) -> Res<String> {
        let l = self.list(list)?;
        let id = l.kids.iter().filter_map(|k| k.a("id")?.parse::<u32>().ok()).max().map_or(0, |n| n + 1).max((list != "charProperties" && list != "paraProperties") as u32).to_string();
        l.hold().push(Node { open: with_attr(&new.open, "id", &id), ..new });
        let n = l.kids.iter().filter(|k| !k.name().is_empty()).count().to_string();
        l.open = with_attr(&l.open, "itemCnt", &n);
        self.dirty = true;
        Ok(id)
    }

    // ───────────── 글자 ─────────────

    /// 글자 모양 `base`에 `set`을 입힌 모양의 번호. 서식을 지울 때는 스타일의 글자 모양으로 돌아간다.
    pub(super) fn dress(&mut self, base: &str, style: &str, set: &Value) -> Res<String> {
        let clear = set["clear"] == true;
        let base = self.style(style).filter(|_| clear).and_then(|s| s.a("charPrIDRef")).unwrap_or(base.into());
        let key = (base, set.to_string());
        if let Some(id) = self.seen.get(&key) { return Ok(id.clone()) }
        let own = self.find("charProperties", &key.0)?;
        let mut c = match own.clone() { Some(c) => c, None => self.list("charProperties")?.kids.iter().find(|k| k.name() == "charPr").cloned().ok_or(ODD)? };
        let pre = c.pre();
        let one = |s: String| Some(node(&format!("<{pre}{s}/>")));
        if let Some(c6) = set["color"].as_str() {
            let hex = Some(c6).filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or("000000");
            c.open = with_attr(&c.open, "textColor", &format!("#{}", hex.to_uppercase()));
        }
        if let Some(n) = set["size"].as_f64() { c.open = with_attr(&c.open, "height", &((n * 100.0).round().clamp(100.0, 409600.0) as i64).to_string()) }
        if set["mark"].is_string() && c.a("shadeColor").is_some_and(|s| s != "none") { c.open = with_attr(&c.open, "shadeColor", "none") }
        for (k, name) in [("b", "bold"), ("i", "italic")] {
            if let Some(on) = set[k].as_bool() { c.set(&CHAR, name, if on { one(name.into()) } else { None }) }
        }
        let ink = c.a("textColor").filter(|t| t.starts_with('#')).unwrap_or("#000000".into());
        if let Some(on) = set["u"].as_bool() { c.set(&CHAR, "underline", one(format!("underline type=\"{}\" shape=\"SOLID\" color=\"{ink}\"", if on { "BOTTOM" } else { "NONE" }))) }
        if let Some(on) = set["strike"].as_bool() { c.set(&CHAR, "strikeout", one(format!("strikeout shape=\"{}\" color=\"{ink}\"", if on { "SOLID" } else { "NONE" }))) }
        if let Some(u) = set["up"].as_str() {
            for (k, name) in [("super", "supscript"), ("sub", "subscript")] { c.set(&CHAR, name, if u == k { one(name.into()) } else { None }) }
        }
        if let Some(f) = set["font"].as_str().map(str::trim).filter(|f| !f.is_empty()) {
            let mut r = c.c("fontRef").cloned().unwrap_or_else(|| node(&format!("<{pre}fontRef/>")));
            for (lang, id) in self.font(f)? { r.open = with_attr(&r.open, &lang, &id) }
            c.set(&CHAR, "fontRef", Some(r));
        }
        let id = if own.as_ref() == Some(&c) { key.0.clone() } else { self.add("charProperties", c)? };
        self.seen.insert(key, id.clone());
        Ok(id)
    }
    /// 언어마다 그 글꼴의 번호. 없으면 더한다.
    pub(super) fn font(&mut self, name: &str) -> Res<Vec<(String, String)>> {
        let (mut o, mut new) = (vec![], false);
        for l in self.list("fontfaces")?.kids.iter_mut().filter(|k| k.name() == "fontface") {
            let Some(lang) = l.a("lang") else { continue };
            let old = l.kids.iter().find(|f| f.a("face").as_deref() == Some(name)).and_then(|f| f.a("id"));
            let id = old.unwrap_or_else(|| {
                let id = l.kids.iter().filter_map(|f| f.a("id")?.parse::<u32>().ok()).max().map_or(0, |n| n + 1).to_string();
                let pre = l.pre();
                l.hold().push(node(&format!("<{pre}font id=\"{id}\" face=\"{}\" type=\"TTF\" isEmbedded=\"0\"/>", esc(name))));
                let n = l.kids.iter().filter(|f| f.name() == "font").count().to_string();
                l.open = with_attr(&l.open, "fontCnt", &n);
                new = true;
                id
            });
            o.push((lang.to_lowercase(), id));
        }
        self.dirty |= new;
        Ok(o)
    }

    // ───────────── 문단 ─────────────

    pub(super) fn style(&mut self, id: &str) -> Option<Node> {
        self.find("styles", id).ok()?
    }
    /// 이름이 `name`인 스타일. 없을 수도 있다.
    pub(super) fn called(&mut self, name: &str) -> Res<Option<Node>> {
        Ok(self.list("styles")?.kids.iter().find(|s| s.name() == "style" && s.a("name").as_deref() == Some(name)).cloned())
    }
    /// 이름으로 찾은 문단 스타일. 이름이 없으면 바탕이 되는 첫 스타일
    pub(super) fn named(&mut self, name: &str) -> Res<Node> {
        let mut l = self.list("styles")?.kids.iter().filter(|s| s.name() == "style" && s.a("type").as_deref() != Some("CHAR"));
        (if name.is_empty() { l.next() } else { l.find(|s| s.a("name").as_deref() == Some(name)) }).cloned().ok_or(format!("이 문서에 '{name}' 스타일이 없습니다."))
    }
    /// 문단 모양의 (목록 종류, 목록 번호)
    fn listed(&mut self, shape: &str) -> Res<(String, String)> {
        let h = self.find("paraProperties", shape)?.and_then(|p| p.c("heading").cloned()).unwrap_or_default();
        Ok((h.a("type").unwrap_or("NONE".into()), h.a("idRef").unwrap_or("0".into())))
    }

    /// 문단 모양 `base`에 `set`을 입힌 모양의 번호. `list`는 글머리 기호나 번호의 (종류, 번호)
    pub(super) fn shape(&mut self, base: &str, set: &Value, list: Option<&(&str, String)>) -> Res<String> {
        let key = (format!("p{base}"), format!("{set}{list:?}"));
        if let Some(id) = self.seen.get(&key) { return Ok(id.clone()) }
        let core = prefix(&self.root()?.open.clone(), "/core").unwrap_or("hc:".into());
        let own = self.find("paraProperties", base)?;
        let mut p = match own.clone() { Some(p) => p, None => self.list("paraProperties")?.kids.iter().find(|k| k.name() == "paraPr").cloned().ok_or(ODD)? };
        let pre = p.pre();
        if let Some(a) = set["align"].as_str().and_then(|a| Some(match a { "left" => "LEFT", "center" => "CENTER", "right" => "RIGHT", "both" => "JUSTIFY", _ => return None })) {
            let old = p.c("align").map_or(format!("<{pre}align horizontal=\"\" vertical=\"BASELINE\"/>"), |a| a.open.clone());
            p.set(&PARA, "align", Some(node(&with_attr(&old, "horizontal", a))));
        }
        let head = |kind: &str, id: &str, level: i64| Some(node(&format!("<{pre}heading type=\"{kind}\" idRef=\"{id}\" level=\"{level}\"/>")));
        let level = |p: &Node| p.c("heading").and_then(|h| h.a("level")).and_then(|l| l.parse::<i64>().ok()).unwrap_or(0);
        let kind = |p: &Node| p.c("heading").and_then(|h| h.a("type")).filter(|t| t != "NONE");
        if let Some((k, id)) = list {
            let l = if kind(&p).is_some_and(|k| k != "OUTLINE") { level(&p) } else { 0 };
            p.set(&PARA, "heading", head(k, id, l));
        } else if set["list"] == false && kind(&p).is_some() {
            p.set(&PARA, "heading", head("NONE", "0", 0));
        }
        let mut space: Vec<(&str, f64, bool)> = [("before", "prev"), ("after", "next")].iter().filter_map(|(k, n)| Some((*n, set[*k].as_f64().filter(|v| (0.0..=1000.0).contains(v))? * 100.0, false))).collect();
        if let Some(d) = set["indent"].as_i64() {
            space.push(("left", d.signum() as f64 * STEP, true));
            if let Some(k) = kind(&p).filter(|k| k != "OUTLINE") {
                let (id, l) = (p.c("heading").and_then(|h| h.a("idRef")).unwrap_or_default(), level(&p) + d.signum());
                p.set(&PARA, "heading", head(&k, &id, l.clamp(0, 6)));
            }
        }
        if !space.is_empty() {
            if !has(&p, "margin") { p.set(&PARA, "margin", Some(node(&format!("<{pre}margin></{pre}margin>")))) }
            each_of(&mut p, "margin", self.old, &mut |m, k| for (name, v, more) in &space {
                let was = m.c(name).and_then(|n| n.a("value")).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let v = if *more { (was + v * k).clamp(0.0, 40.0 * STEP * k) } else { v * k };
                let old = m.c(name).map_or(format!("<{core}{name} value=\"0\" unit=\"HWPUNIT\"/>"), |n| n.open.clone());
                m.set(&["intent", "left", "right", "prev", "next"], name, Some(node(&with_attr(&old, "value", &(v.round() as i64).to_string()))));
            });
        }
        if let Some(v) = set["line"].as_f64().filter(|v| (0.1..=10.0).contains(v)) {
            if !has(&p, "lineSpacing") { p.set(&PARA, "lineSpacing", Some(node(&format!("<{pre}lineSpacing type=\"PERCENT\" value=\"160\" unit=\"HWPUNIT\"/>")))) }
            each_of(&mut p, "lineSpacing", false, &mut |l, _| l.open = with_attr(&with_attr(&l.open, "type", "PERCENT"), "value", &((v * 100.0).round() as i64).to_string()));
        }
        let id = if own.as_ref() == Some(&p) { base.into() } else { self.add("paraProperties", p)? };
        self.seen.insert(key, id.clone());
        Ok(id)
    }

    /// 쓸 글머리 기호나 새 번호 목록의 번호
    pub(super) fn mark(&mut self, bullet: bool) -> Res<String> {
        let pre = self.root()?.pre();
        let para = |attrs: &str, text: &str| format!("<{pre}paraHead {attrs} align=\"LEFT\" useInstWidth=\"{}\" autoIndent=\"1\" widthAdjust=\"0\" textOffsetType=\"PERCENT\" textOffset=\"50\" {text}</{pre}paraHead>", !bullet as u8);
        const NONE: &str = "charPrIDRef=\"4294967295\" checkable=\"0\"";
        if bullet {
            let old = self.list("bullets")?.kids.iter().find(|b| b.a("useImage").is_none_or(|v| v == "0") && b.a("char").is_some_and(|c| !c.is_empty())).and_then(|b| b.a("id"));
            if let Some(id) = old { return Ok(id) }
            return self.push("bullets", node(&format!("<{pre}bullet id=\"\" char=\"●\" useImage=\"0\">{}</{pre}bullet>", para("level=\"0\"", &format!("numFormat=\"DIGIT\" {NONE}>")))));
        }
        let levels: String = FORMS.iter().enumerate().map(|(i, (f, t))| para(&format!("start=\"1\" level=\"{}\"", i + 1), &format!("numFormat=\"{f}\" {NONE}>{t}"))).collect();
        // 같은 목록이 있어도 새로 만들어야 1부터 센다.
        self.push("numberings", node(&format!("<{pre}numbering id=\"\" start=\"0\">{levels}</{pre}numbering>")))
    }
}

fn has(p: &Node, name: &str) -> bool {
    p.kids.iter().any(|k| k.name() == name || matches!(k.name(), "switch" | "case" | "default") && has(k, name))
}
/// 판마다 따로 적힌 값을 모두 고친다. `f`가 받는 수는 값을 적을 때 곱할 배수다.
pub(super) fn each_of(p: &mut Node, name: &str, twice: bool, f: &mut dyn FnMut(&mut Node, f64)) {
    for k in &mut p.kids {
        if k.name() == name { f(k, if twice { 2.0 } else { 1.0 }) } else if matches!(k.name(), "switch" | "case" | "default") { let d = k.name() == "default"; each_of(k, name, twice || d, f) }
    }
}

impl Hwpx {
    pub(super) fn look(&mut self, at: [Pos; 2], set: &Value) -> Res<[Pos; 2]> {
        let mark = set["mark"].as_str().or((set["clear"] == true).then_some(""));
        self.each(at, &mut |me, p, a, b| {
            let (style, all) = (p.style(), p.size());
            let mut n = 0;
            // 글을 다 골랐으면 자리가 없는 것까지 바꾼다. 빈 문단에 이어 쓸 글이 이것을 따른다.
            let hit: Vec<usize> = (0..p.bits.len()).filter(|i| { let from = n; n += p.bits[*i].size; if p.bits[*i].size > 0 { a <= from && from < b } else { a < from && from < b || a == 0 && b >= all } }).collect();
            let mut new: HashMap<usize, usize> = HashMap::new();
            for i in hit {
                let run = p.bits[i].run;
                if let std::collections::hash_map::Entry::Vacant(e) = new.entry(run) {
                    let (old, id) = (p.look(i), me.head()?.dress(&p.look(i), &style, set)?);
                    e.insert(if old == id { run } else { p.run(run, &id) });
                }
                p.bits[i].run = new[&run];
            }
            if let Some(m) = mark { p.pen(a, b, m) }
            Ok(())
        })?;
        Ok(at)
    }

    /// 바로 위가 같은 목록이면 이어 갈 번호
    pub(super) fn above(&mut self, id: u32, kind: &str) -> Res<Option<String>> {
        let (me, sec) = (self.place(id)?, id >> SEC);
        let up = (0..id & ((1 << SEC) - 1)).rev().map(|i| self.list(sec)[i as usize]).find(|p| p.home == me.home);
        let up = up.and_then(|p| { let t = &self.text(sec)[p.a..p.b]; Node { open: t[..tag(t, 0)?.end].into(), ..Node::default() }.a("paraPrIDRef") });
        Ok(match up { Some(s) => Some(self.head()?.listed(&s)?).filter(|l| l.0 == kind).map(|l| l.1), None => None })
    }

    pub(super) fn shape(&mut self, at: [Pos; 2], set: &Value) -> Res<[Pos; 2]> {
        let style = match set["style"].as_str() { Some(s) => Some(self.head()?.named(s)?), None => None };
        let list = match set["list"].as_str() {
            Some(k) => {
                let kind = if k == "bullet" { "BULLET" } else { "NUMBER" };
                Some((kind, match self.above(at[0].0, kind)? { Some(l) => l, None => self.head()?.mark(k == "bullet")? }))
            }
            None => None,
        };
        self.each(at, &mut |me, p, _, _| {
            if let Some(s) = &style { p.wear(s) }
            let old = p.a("paraPrIDRef").unwrap_or("0".into());
            let new = me.head()?.shape(&old, set, list.as_ref())?;
            if new != old { p.open = with_attr(&p.open, "paraPrIDRef", &new) }
            Ok(())
        })?;
        Ok(at)
    }
}
