//! 발표자 노트: 달라진 글만 고치고, 노트가 없는 슬라이드에는 새로 만든다.

use super::shape::Sheet;
use super::*;
use crate::parts::REL;

const MIME: &str = "application/vnd.openxmlformats-officedocument";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const ROOT: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";
const EMPTY: &str = "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></p:txBody>";

fn spaces() -> String {
    format!("xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"")
}
/// 노트의 글이 든 자리인지
fn seat(sp: &Node) -> Option<&Node> {
    let ph = sp.kids.iter().filter(|k| k.name().starts_with("nv")).find_map(|k| k.c("nvPr")?.c("ph"))?;
    (sp.name() == "sp" && matches!(ph.a("type").as_deref().unwrap_or("body"), "body" | "subTitle" | "obj")).then_some(ph)
}

/// 보이는 글을 이루는 조각과 그 앞의 자리, 글의 끝. `pptx::notes`가 잇는 것과 같아야 한다. 문단의 끝은 줄바꿈 하나다.
fn units(t: &str) -> Res<(Vec<(String, Pos)>, Option<Pos>)> {
    #[derive(Default)]
    struct Out { n: usize, l: Vec<(String, Pos)>, end: Option<Pos> }
    fn go(n: &Node, on: bool, o: &mut Out) {
        match n.name() {
            "sp" => return n.kids.iter().for_each(|k| go(k, on && seat(n).is_some() && k.name() == "txBody", o)),
            "AlternateContent" => return n.kids.iter().for_each(|k| go(k, on && k.name() == "Choice", o)),
            "p" => {}
            _ => return n.kids.iter().for_each(|k| go(k, on, o)),
        }
        o.n += 1;
        if !on { return }
        let p = o.n - 1;
        if let Some(e) = o.end { o.l.push(("\n".into(), e)) }
        let mut at = 0;
        for k in &n.kids {
            match k.name() {
                "r" => for c in letters(&said(k)) { o.l.push((crate::raw::plain(c), (p, at))); at += 1 },
                "br" => o.l.push(("\n".into(), (p, at))),
                "fld" => o.l.push((crate::raw::plain(&said(k)), (p, at))),
                "m" => o.l.push(("[수식]".into(), (p, at))),
                _ => {}
            }
            if k.name() != "r" { at += room(k) }
        }
        o.end = Some((p, at));
    }
    let mut o = Out::default();
    tree(t)?.iter().find(|k| !k.name().is_empty()).and_then(|r| r.c("cSld")).iter().for_each(|c| go(c, true, &mut o));
    Ok((o.l, o.end))
}

impl Deck {
    /// `{ slide, text }`
    pub(super) fn notes(&mut self, ask: &Value) -> Res<(Value, Value)> {
        let no = ask["slide"].as_u64().ok_or(ODD)? as usize;
        let slide = self.paths()?.into_iter().nth(no).ok_or(ODD)?;
        let at = json!({ "slide": no, "shapes": [] });
        let text = clean(ask["text"].as_str().ok_or(ODD)?).replace(['\u{b}', '\u{c}'], "\n");
        let had = rel_of(&self.pkg.rels(&slide), "notesSlide").map(String::from);
        if had.is_none() && text.trim().is_empty() { return Ok((at.clone(), at)) }
        let path = match had { Some(p) => p, None => self.leaf(&slide)? };
        self.hold(&path)?;
        let (mut l, mut end) = units(&self.pkg.parts[&path])?;
        if end.is_none() {
            self.seated(&path)?;
            (l, end) = units(&self.pkg.parts[&path])?;
        }
        let end = end.ok_or(ODD)?;
        // 앞뒤로 같은 곳은 두고 가운데만 바꿔 서식을 지킨다.
        let (mut i, mut j, mut rest) = (0, l.len(), text.as_str());
        while let Some(r) = l.get(i).and_then(|u| rest.strip_prefix(u.0.as_str())) { (rest, i) = (r, i + 1) }
        while let Some(r) = l[i..j].last().and_then(|u| rest.strip_suffix(u.0.as_str())) { (rest, j) = (r, j - 1) }
        if i == j && rest.is_empty() { return Ok((at.clone(), at)) }
        let of = |k: usize| l.get(k).map_or(end, |u| u.1);
        let raw = self.pkg.parts.remove(&path).ok_or(ODD)?;
        let mut t = Text { list: places(&raw, "p")?, t: raw };
        if t.list.len() <= end.0 { return Err(ODD.into()) }
        t.replace([of(i), of(j)], rest, &Value::Null)?;
        places(&t.t, "p")?;
        self.pkg.parts.insert(path, t.t);
        Ok((at.clone(), at))
    }

    /// 노트에 글 자리가 없으면 만든다.
    fn seated(&mut self, path: &str) -> Res<()> {
        let mut s = Sheet::read(&self.pkg.parts[path])?;
        let body = s.say(EMPTY);
        let mut had = vec![];
        crate::parts::ids(s.floor()?, &mut had);
        let new = s.say(&format!("<p:sp>{}<p:spPr/>{EMPTY}</p:sp>", named(had.iter().max().unwrap_or(&1) + 1, "노트", "<a:spLocks noGrp=\"1\"/>", "type=\"body\" idx=\"1\"")));
        let floor = s.floor()?;
        match floor.kids.iter_mut().find(|k| seat(k).is_some()) {
            Some(sp) => sp.set(&["nvSpPr", "spPr", "style", "txBody", "extLst"], "txBody", Some(body)),
            None => { let i = floor.kids.iter().position(|k| k.name() == "extLst").unwrap_or(floor.kids.len()); floor.hold().insert(i, new) }
        }
        self.pkg.parts.insert(path.into(), s.text());
        Ok(())
    }

    /// 빈 노트를 만들어 슬라이드에 잇는다.
    fn leaf(&mut self, slide: &str) -> Res<String> {
        let master = self.notes_master()?;
        // 번호와 크기는 마스터의 것을 따른다.
        let mut m = Sheet::read(&self.pkg.text(&master).ok_or(ODD)?)?;
        let ph = |kind: &str, n: &Node| -> Option<String> {
            let p = n.kids.iter().find_map(|k| k.kids.iter().find_map(|k| k.c("nvPr")?.c("ph").filter(|p| p.a("type").as_deref() == Some(kind))))?;
            Some(["type", "sz", "idx"].iter().filter_map(|a| Some(format!("{a}=\"{}\" ", esc(&p.a(a)?)))).collect())
        };
        let floor = m.floor()?;
        let (pic, body) = (ph("sldImg", floor).unwrap_or("type=\"sldImg\"".into()), ph("body", floor).unwrap_or("type=\"body\" idx=\"1\"".into()));
        let path = self.pkg.fresh("ppt/notesSlides/notesSlide", "xml");
        self.pkg.born(&path, format!(
            "{HEAD}<p:notes {}><p:cSld><p:spTree>{ROOT}<p:sp>{}<p:spPr/></p:sp><p:sp>{}<p:spPr/>{EMPTY}</p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>",
            spaces(), named(2, "슬라이드 그림", "<a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/>", pic.trim()), named(3, "노트", "<a:spLocks noGrp=\"1\"/>", body.trim())
        ), &format!("{MIME}.presentationml.notesSlide+xml"))?;
        self.pkg.link(&path, &master, &format!("{REL}/notesMaster"), false)?;
        self.pkg.link(&path, slide, &format!("{REL}/slide"), false)?;
        self.pkg.link(slide, &path, &format!("{REL}/notesSlide"), false)?;
        Ok(path)
    }

    /// 노트의 마스터. 없으면 PowerPoint의 기본 모양으로 만든다.
    fn notes_master(&mut self) -> Res<String> {
        let main = self.main.clone();
        let rels = self.pkg.rels(&main);
        if let Some(m) = rel_of(&rels, "notesMaster") { return Ok(m.into()) }
        self.hold(&main)?;
        let mut s = Sheet::read(&self.pkg.parts[&main])?;
        let of = |n: Option<&Node>, a: &str, or: f64| n.and_then(|n| n.a(a)?.parse().ok()).filter(|v: &f64| *v > 0.0).unwrap_or(or);
        let root = s.root()?;
        let (page, wide) = (root.c("notesSz"), root.c("sldSz"));
        let (w, h) = (of(page, "cx", 6_858_000.0), of(page, "cy", 9_144_000.0));
        let rate = of(wide, "cy", 6_858_000.0) / of(wide, "cx", 12_192_000.0);
        // 슬라이드 그림은 쪽 위쪽의 상자에 비율대로 넣는다.
        let pw = (w * 0.8).min(h * 0.375 / rate);
        let area = |x: f64, y: f64, w: f64, h: f64| format!("<a:xfrm><a:off x=\"{x:.0}\" y=\"{y:.0}\"/><a:ext cx=\"{w:.0}\" cy=\"{h:.0}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
        let level = |n: usize| format!("<a:lvl{}pPr marL=\"{}\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" latinLnBrk=\"1\" hangingPunct=\"1\"><a:defRPr sz=\"1200\" kern=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl{}pPr>", n + 1, n * 457_200, n + 1);
        let path = self.pkg.fresh("ppt/notesMasters/notesMaster", "xml");
        self.pkg.born(&path, format!(
            "{HEAD}<p:notesMaster {}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>{ROOT}<p:sp>{}<p:spPr>{}<a:noFill/><a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp><p:sp>{}<p:spPr>{}</p:spPr><p:txBody><a:bodyPr vert=\"horz\" lIns=\"91440\" tIns=\"45720\" rIns=\"91440\" bIns=\"45720\" rtlCol=\"0\"/><a:lstStyle/><a:p><a:pPr lvl=\"0\"/><a:r><a:rPr lang=\"ko-KR\"/><a:t>마스터 텍스트 스타일을 편집하려면 클릭</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:notesStyle>{}</p:notesStyle></p:notesMaster>",
            spaces(),
            named(2, "슬라이드 그림", "<a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/>", "type=\"sldImg\" idx=\"2\""), area((w - pw) / 2.0, h * 0.075, pw, pw * rate),
            named(3, "노트", "<a:spLocks noGrp=\"1\"/>", "type=\"body\" sz=\"quarter\" idx=\"3\""), area(w * 0.1, h * 0.475, w * 0.8, h * 0.45),
            (0..9).map(level).collect::<String>()
        ), &format!("{MIME}.presentationml.notesMaster+xml"))?;
        // 테마는 마스터마다 따로 있어야 한다.
        let look = rel_of(&rels, "slideMaster").and_then(|m| rel_of(&self.pkg.rels(m), "theme").map(String::from)).ok_or(ODD)?;
        let theme = self.pkg.fresh("ppt/theme/theme", "xml");
        self.pkg.born(&theme, self.pkg.text(&look).ok_or(ODD)?, &format!("{MIME}.theme+xml"))?;
        self.pkg.follow(&look, &theme, &[])?;
        self.pkg.link(&path, &theme, &format!("{REL}/theme"), false)?;
        let id = self.pkg.link(&main, &path, &format!("{REL}/notesMaster"), false)?;
        let new = s.say(&format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"{id}\"/></p:notesMasterIdLst>"));
        s.root()?.set(&["sldMasterIdLst", "notesMasterIdLst", "handoutMasterIdLst", "sldIdLst", "sldSz", "notesSz"], "notesMasterIdLst", Some(new));
        self.pkg.parts.insert(main, s.text());
        Ok(path)
    }
}

fn named(id: u64, name: &str, lock: &str, ph: &str) -> String {
    format!("<p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr>{lock}</p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr>")
}
