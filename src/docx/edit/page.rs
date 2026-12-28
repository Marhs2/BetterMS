//! 용지와 여백, 머리글과 바닥글, 쪽 번호

use super::*;

/// 정해진 차례. 어기면 Word가 파일이 손상되었다고 한다.
const SECT: [&str; 22] = [
    "headerReference", "footerReference", "footnotePr", "endnotePr", "type", "pgSz", "pgMar", "paperSrc", "pgBorders", "lnNumType", "pgNumType", "cols", "formProt", "vAlign", "noEndnote", "titlePg", "textDirection",
    "bidi", "rtlGutter", "docGrid", "printerSettings", "sectPrChange",
];
/// 머리글 파트의 문단은 `(1 + 번호) << PART`부터 센다. 본문은 0부터다.
pub(in crate::docx) const PART: u32 = 24;

/// 머리글이나 바닥글 파트의 문단이 시작하는 번호. 이름이 같은 번호를 가리키는 것이 또 있으면 고칠 수 없다.
pub(in crate::docx) fn band_base(rels: &Rels, path: &str) -> Option<u32> {
    let key = |p: &str| {
        let stem = p.rsplit('/').next()?.split('.').next()?.to_lowercase();
        let n = stem[stem.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].parse::<u32>().unwrap_or(0);
        (n < 120).then_some((1 + n * 2 + stem.starts_with("foot") as u32) << PART)
    };
    let mine = key(path)?;
    let twin = rels.values().any(|r| matches!(r.kind.as_str(), "header" | "footer") && r.target != path && key(&r.target) == Some(mine));
    (!twin).then_some(mine)
}

fn name(foot: bool) -> &'static str { if foot { "footer" } else { "header" } }
/// 쪽 번호 필드가 든 문단
fn numbered(p: &Node) -> bool {
    let own = |i: String| i.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("PAGE"));
    match p.name() {
        "fldSimple" => p.a("instr").is_some_and(own),
        "instrText" => own(p.kids.iter().map(|k| plain(&k.open)).collect()),
        _ => p.kids.iter().any(numbered),
    }
}
/// 쪽 번호와 그 둘레의 글(`- 1 -`, `1 / 10쪽`)뿐인 문단
fn only_number(p: &Node) -> bool {
    fn said(n: &Node, o: &mut String) { if n.name() == "t" { n.kids.iter().for_each(|k| *o += &plain(&k.open)) } else if !matches!(n.name(), "drawing" | "pict") { n.kids.iter().for_each(|k| said(k, o)) } else { *o += "그림" } }
    let mut t = String::new();
    said(p, &mut t);
    let words = t.to_lowercase();
    words.split(|c: char| !c.is_alphabetic()).all(|w| matches!(w, "" | "page" | "of" | "쪽" | "페이지" | "총" | "중"))
}

impl Word {
    /// 고칠 파트로 옮긴다. `no`는 밖에서 부르는 문단 번호다.
    pub(super) fn enter(&mut self, no: usize) -> Res<()> {
        let base = no >> PART << PART;
        let on = if base == 0 { self.main.clone() } else {
            let rels = self.pkg.rels(&self.main);
            let l: Vec<&Rel> = rels.values().filter(|r| matches!(r.kind.as_str(), "header" | "footer") && !r.external).collect();
            l.iter().find(|r| band_base(&rels, &r.target) == Some(base as u32)).ok_or(ODD)?.target.clone()
        };
        if on != self.on { self.paras = None }
        (self.on, self.base) = (on, base);
        self.ready()
    }

    /// 구역의 설정들. 바뀌기 전의 것을 적어 둔 것은 뺀다.
    fn sects(&mut self) -> Res<Vec<Place>> {
        let l = places(self.text(), "sectPr")?;
        if l.iter().any(|p| p.inside.is_none()) { return Ok(l.into_iter().filter(|p| p.inside.is_none()).collect()) }
        let t = self.text();
        let at = t.rfind("</").and_then(|i| t[..i].rfind("</")).ok_or(ODD)?;
        let pre = t[at + 2..].split_once(':').map_or(String::new(), |p| format!("{}:", p.0));
        let new = [&t[..at], &format!("<{pre}sectPr></{pre}sectPr>"), &t[at..]].concat();
        self.pkg.parts.insert(self.on.clone(), new);
        places(self.text(), "sectPr")
    }
    fn sect(&self, p: Place) -> Res<Node> { tree(&self.text()[p.a..p.b])?.pop().ok_or(ODD.into()) }
    /// 문단이 든 구역의 설정
    fn sect_of(&mut self, at: Pos) -> Res<(Place, Node)> {
        let from = self.paras().get(at.0).ok_or(ODD)?.a;
        let l = self.sects()?;
        let spot = *l.iter().find(|p| p.a > from).or(l.last()).ok_or(ODD)?;
        Ok((spot, self.sect(spot)?))
    }
    fn strict(&self) -> Res<()> {
        if self.text().contains("purl.oclc.org/ooxml/wordprocessingml") { return Err("엄격한 형식(Strict)의 파일에는 머리글을 넣을 수 없습니다. Word에서 보통 문서로 저장해 주세요.".into()) }
        Ok(())
    }

    /// 커서가 든 구역의 용지. 크기와 여백은 px이고, 적지 않은 것은 그대로 둔다.
    pub(super) fn paper(&mut self, at: Pos, ask: &Value) -> Res<()> {
        let (spot, mut s) = self.sect_of(at)?;
        let pre = s.pre();
        let read = |s: &Node, n: &str, k: &str, d: f64| s.c(n).and_then(|n| n.a(k)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
        let mut size = [read(&s, "pgSz", "w", 11906.0), read(&s, "pgSz", "h", 16838.0)];
        // 위, 아래, 왼쪽, 오른쪽
        let mut edge = ["top", "bottom", "left", "right"].map(|k| read(&s, "pgMar", k, 1440.0));
        let wide = size[0] > size[1];
        if let Some([w, h]) = ask["size"].as_array().and_then(|l| Some([l.first()?.as_f64()?, l.get(1)?.as_f64()?])) {
            let (a, b) = ((w.min(h) * 15.0).round(), (w.max(h) * 15.0).round());
            size = if wide { [b, a] } else { [a, b] };
        }
        if let Some(on) = ask["wide"].as_bool().filter(|on| *on != wide) {
            size.swap(0, 1);
            // Word처럼 여백도 종이와 함께 돌린다.
            let [t, b, l, r] = edge;
            edge = if on { [r, l, t, b] } else { [l, r, b, t] };
        }
        for (i, k) in ["mt", "mb", "ml", "mr"].iter().enumerate() {
            if let Some(v) = ask[*k].as_f64() { edge[i] = (v * 15.0).round() }
        }
        if size.iter().any(|v| !(1440.0..=31680.0).contains(v)) || edge.iter().any(|v| v.abs() > 31680.0) || edge[2] < 0.0 || edge[3] < 0.0 || edge[0].abs() + edge[1].abs() > size[1] - 720.0 || edge[2] + edge[3] > size[0] - 720.0 {
            return Err("여백이 용지보다 큽니다.".into());
        }
        let mut put = |name: &str, blank: &str, l: &[(&str, String)]| {
            let mut n = s.c(name).cloned().unwrap_or_else(|| node(&format!("<{pre}{name}{blank}/>")));
            for (k, v) in l { n.open = with_attr(&n.open, &format!("{pre}{k}"), v) }
            s.set(&SECT, name, Some(n));
        };
        let turn = if size[0] > size[1] { "landscape" } else { "portrait" };
        put("pgSz", "", &[("w", size[0].to_string()), ("h", size[1].to_string()), ("orient", turn.into())]);
        let [t, b, l, r] = edge.map(|v| v.to_string());
        put("pgMar", &format!(" {pre}header=\"720\" {pre}footer=\"720\" {pre}gutter=\"0\""), &[("top", t), ("bottom", b), ("left", l), ("right", r)]);
        self.swap_text(spot.a, spot.b, &[s]);
        Ok(())
    }

    /// 첫 쪽의 머리글과 바닥글을 따로 둘지 정한다.
    pub(super) fn first_page(&mut self, at: Pos, on: bool) -> Res<()> {
        let (spot, mut s) = self.sect_of(at)?;
        let new = on.then(|| node(&format!("<{}titlePg/>", s.pre())));
        s.set(&SECT, "titlePg", new);
        self.swap_text(spot.a, spot.b, &[s]);
        Ok(())
    }

    /// 문서가 쓰는 머리글(`foot`이면 바닥글) 파트들
    fn bands(&mut self, foot: bool, kinds: &[&str]) -> Res<Vec<String>> {
        let rels = self.pkg.rels(&self.main);
        let mut o: Vec<String> = vec![];
        for p in self.sects()? {
            for r in self.sect(p)?.kids.iter().filter(|k| k.name() == format!("{}Reference", name(foot)) && k.a("type").is_none_or(|t| kinds.contains(&t.as_str()))) {
                let Some(t) = r.a("id").and_then(|i| rels.get(&i)).map(|r| r.target.clone()) else { continue };
                if !o.contains(&t) { o.push(t) }
            }
        }
        Ok(o)
    }

    /// 머리글이나 바닥글을 만든다. 첫 구역에 두면 뒤의 구역도 따른다. 만든 파트의 이름을 돌려준다.
    fn new_band(&mut self, foot: bool, kind: &str) -> Res<String> {
        self.strict()?;
        let spot = *self.sects()?.first().ok_or(ODD)?;
        let had = self.styles().cs("style").find(|s| s.a("type") == Some("paragraph") && s.val("name").is_some_and(|n| n.eq_ignore_ascii_case(name(foot)))).and_then(|s| s.a("styleId")).map(esc);
        let look = had.map_or(String::new(), |s| format!("<w:pPr><w:pStyle w:val=\"{s}\"/></w:pPr>"));
        let dir = self.main.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
        let path = self.pkg.fresh(&format!("{dir}{}", name(foot)), "xml");
        let root = if foot { "ftr" } else { "hdr" };
        let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{root} xmlns:w=\"{0}\" xmlns:r=\"{REL}\"><w:p>{look}</w:p></w:{root}>", look::W);
        self.pkg.born(&path, text, &format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{}+xml", name(foot)))?;
        let main = self.main.clone();
        let id = self.pkg.link(&main, &path, &format!("{REL}/{}", name(foot)), false)?;
        let mut s = self.sect(spot)?;
        let pre = s.pre();
        let at = s.kids.iter().rposition(|k| k.name().ends_with("erReference")).map_or(0, |i| i + 1);
        s.hold().insert(at, node(&format!("<{pre}{}Reference xmlns:r=\"{REL}\" {pre}type=\"{kind}\" r:id=\"{id}\"/>", name(foot))));
        self.swap_text(spot.a, spot.b, &[s]);
        Ok(path)
    }

    /// 없는 머리글을 만들고 그 처음으로 간다.
    pub(super) fn band(&mut self, ask: &Value) -> Res<[Pos; 2]> {
        let (foot, kind) = (ask["foot"] == true, ask["kind"].as_str().filter(|k| ["default", "first", "even"].contains(k)).unwrap_or("default"));
        let l = self.bands(foot, &[kind])?;
        let path = match l.into_iter().next() { Some(p) => p, None => self.new_band(foot, kind)? };
        let rels = self.pkg.rels(&self.main);
        self.enter(band_base(&rels, &path).ok_or(ODD)? as usize)?;
        Ok([(0, 0); 2])
    }

    /// 쪽 번호를 `bottom-center` 같은 곳에 둔다. 빈 글이면 뺀다.
    pub(super) fn number(&mut self, to: &str) -> Res<()> {
        let mut mixed = false;
        for part in [self.bands(false, &["default", "first", "even"])?, self.bands(true, &["default", "first", "even"])?].concat() {
            let mut t = self.pkg.text(&part).ok_or(ODD)?;
            for p in places(&t, "p")?.into_iter().rev() {
                let Some(mut n) = tree(&t[p.a..p.b])?.pop().filter(numbered) else { continue };
                if !only_number(&n) { mixed = true; continue }
                n.kids.retain(|k| k.name() == "pPr");
                let mut o = String::new();
                n.write(&mut o);
                t.replace_range(p.a..p.b, &o);
            }
            self.pkg.parts.insert(part, t);
        }
        if mixed { return Err("쪽 번호가 다른 글과 함께 적혀 있습니다. 머리글이나 바닥글을 두 번 눌러 그 자리에서 고쳐 주세요.".into()) }
        let Some((y, x)) = to.split_once('-') else { return Ok(()) };
        let foot = y == "bottom";
        let mut l = self.bands(foot, &["default", "even"])?;
        if self.bands(foot, &["default"])?.is_empty() { l.push(self.new_band(foot, "default")?) }
        for part in l {
            let t = self.pkg.text(&part).ok_or(ODD)?;
            let end = t.rfind("</").ok_or(ODD)?;
            let pre = t[end + 2..].split_once(':').map_or(String::new(), |p| format!("{}:", p.0));
            let field = node(&format!("<{pre}fldSimple {pre}instr=\" PAGE \"><{pre}r><{pre}t>1</{pre}t></{pre}r></{pre}fldSimple>"));
            // 비어 있는 끝 문단이 있으면 거기에 적는다.
            let last = places(&t, "p")?.into_iter().rfind(|p| p.inside.is_none() && p.home == root(&t)).filter(|p| tree(&t[p.a..p.b]).is_ok_and(|n| n.iter().all(|n| n.kids.iter().all(|k| k.name() == "pPr"))));
            let mut p = match last { Some(p) => tree(&t[p.a..p.b])?.pop().ok_or(ODD)?, None => node(&format!("<{pre}p/>")) };
            look::ppr(&mut p).set(&look::PPR, "jc", Some(node(&format!("<{pre}jc {pre}val=\"{}\"/>", if ["left", "right"].contains(&x) { x } else { "center" }))));
            p.hold().push(field);
            let mut o = String::new();
            p.write(&mut o);
            let (a, b) = last.map_or((end, end), |p| (p.a, p.b));
            self.pkg.parts.insert(part, [&t[..a], &o, &t[b..]].concat());
        }
        Ok(())
    }

    /// 커서 자리에 쪽마다 바뀌는 번호를 넣는다: `PAGE`, `NUMPAGES`
    pub(super) fn field(&mut self, at: [Pos; 2], what: &str) -> Res<Pos> {
        if !matches!(what, "PAGE" | "NUMPAGES") { return Err(ODD.into()) }
        let (no, off) = self.replace(at, "", &Value::Null)?;
        self.paras = Some(places(self.text(), "p")?);
        let mut p = self.para(no)?;
        let pre = p.pre();
        put_text(&mut p, off, "\u{fffc}", false, &json!({}));
        let b = p.bits().into_iter().find(|b| b.from == off && b.to > off && b.run).ok_or(ODD)?;
        let run = p.at_mut(&b.path);
        let mut inner = run.clone();
        inner.kids.retain(|k| k.name() == "rPr");
        inner.hold().push(node(&format!("<{pre}t>1</{pre}t>")));
        let mut field = node(&format!("<{pre}fldSimple {pre}instr=\" {what} \"></{pre}fldSimple>"));
        field.kids.push(inner);
        *run = field;
        let spot = self.paras()[no];
        self.swap_text(spot.a, spot.b, &[p]);
        Ok((no, off + 1))
    }
}

/// 맨 바깥 요소가 시작하는 자리
fn root(t: &str) -> usize {
    let mut i = 0;
    while let Some(at) = t[i..].find('<').map(|n| i + n) {
        if !t[at + 1..].starts_with(['?', '!']) { return at }
        i = at + 1;
    }
    0
}
