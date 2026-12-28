//! 슬라이드 넣고 빼고 옮기기, 파트 복사와 저장할 때 버릴 파트 고르기

use super::shape::Sheet;
use super::*;
use crate::raw::append;
use std::collections::{HashMap, HashSet};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// 마스터에 적힌 차례대로 레이아웃의 (파트, 이름)
pub(super) fn layouts(pkg: &Package, main: &str) -> Vec<(String, String)> {
    let list = |part: &str, tag: &str| -> Vec<String> {
        let rels = pkg.rels(part);
        pkg.xml(part).iter().flat_map(|x| x.c(tag)).flat_map(|l| &l.kids).filter_map(|k| Some(rels.get(k.a("r:id")?)?.target.clone())).collect()
    };
    let all = list(main, "sldMasterIdLst").into_iter().flat_map(|m| list(&m, "sldLayoutIdLst"));
    all.map(|p| { let name = pkg.xml(&p).and_then(|x| Some(x.c("cSld")?.a("name")?.to_string())).unwrap_or_default(); (p, name) }).collect()
}

/// 이 파트가 가리키는 것들이 가리키는 것까지, 파일에서 닿을 수 있는 모든 파트
fn reach(pkg: &Package) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut left = vec![String::new()];
    while let Some(p) = left.pop() {
        if seen.insert(p.clone()) {
            left.extend(pkg.rels(&p).into_values().filter(|r| !r.external).map(|r| r.target));
        }
    }
    seen
}

/// 지운 슬라이드처럼 이제 아무도 가리키지 않는 파트들. 처음부터 그랬던 것은 그대로 둔다. (함께 바뀌는 파트, 뺄 파트)
pub(super) fn orphans(pkg: &Package) -> Res<(HashMap<String, String>, Vec<String>)> {
    let now = reach(pkg);
    let mut first = pkg.snap();
    first.parts.clear();
    let old = reach(&first);
    let had: HashSet<String> = first.list().into_iter().filter(|p| !first.blobs.contains_key(p)).collect();
    let mut drop: Vec<String> = pkg.list().into_iter().filter(|p| !now.contains(p) && (old.contains(p) || !had.contains(p)) && !p.ends_with(".rels") && p != "[Content_Types].xml").collect();
    drop.extend(drop.clone().iter().map(|p| rels_path(p)));
    let mut new = HashMap::new();
    if !drop.is_empty() {
        let mut t = tree(&pkg.text("[Content_Types].xml").ok_or(ODD)?)?;
        for k in &mut t {
            k.kids.retain(|o| !(o.name() == "Override" && o.a("PartName").is_some_and(|n| drop.iter().any(|d| n.trim_start_matches('/').eq_ignore_ascii_case(d)))));
        }
        let mut o = String::new();
        t.iter().for_each(|n| n.write(&mut o));
        new.insert("[Content_Types].xml".into(), o);
    }
    Ok((new, drop))
}

/// 차례대로 적힌 슬라이드들: (목록에서의 자리, 고유 번호, 파트, 관계 번호)
fn listed(pres: &mut Node, rels: &Rels) -> Vec<(usize, String, String, String)> {
    let Some(l) = pres.c("sldIdLst") else { return vec![] };
    l.kids.iter().enumerate().filter(|k| k.1.name() == "sldId").filter_map(|(i, k)| {
        let r = rid(k)?;
        Some((i, id(k), rels.get(&r)?.target.clone(), r))
    }).collect()
}
/// `sldId`에는 `id`와 `r:id`가 함께 있다.
fn id(k: &Node) -> String {
    crate::raw::tag(&k.open, 0).and_then(|t| crate::raw::attr(t.attrs, "id")).unwrap_or("").into()
}
fn rid(k: &Node) -> Option<String> {
    let t = crate::raw::tag(&k.open, 0)?;
    t.attrs.split_ascii_whitespace().find_map(|a| { let (n, _) = a.split_once('=')?; n.ends_with(":id").then(|| crate::raw::attr(t.attrs, n).map(String::from))? })
}

impl Deck {
    /// 보이는 차례대로 슬라이드의 파트들. `pptx::open`이 세는 것과 같다.
    pub(super) fn paths(&self) -> Res<Vec<String>> {
        let mut s = Sheet::read(&self.pkg.text(&self.main).ok_or(ODD)?)?;
        Ok(listed(s.root()?, &self.pkg.rels(&self.main)).into_iter().map(|l| l.2).collect())
    }

    /// 아직 없는 이름
    pub(super) fn fresh(&self, stem: &str, ext: &str) -> String {
        let all: HashSet<String> = self.pkg.list().into_iter().map(|p| p.to_lowercase()).collect();
        // 지운 파트의 이름도 되돌리면 다시 쓰이므로 피한다.
        (1..).map(|n| format!("{stem}{n}.{ext}")).find(|p| !all.contains(&p.to_lowercase()) && !self.pkg.parts.contains_key(p)).unwrap()
    }

    /// 확장자의 종류를 적어 둔다.
    pub(super) fn typed(&mut self, ext: &str, mime: &str) -> Res<()> {
        const TYPES: &str = "[Content_Types].xml";
        let t = self.pkg.text(TYPES).ok_or(ODD)?;
        let had = parse_xml(&t)?.cs("Default").any(|d| d.a("Extension").is_some_and(|e| e.eq_ignore_ascii_case(ext)));
        if !had {
            self.pkg.parts.insert(TYPES.into(), append(&t, "Default", &format!("Extension=\"{ext}\" ContentType=\"{mime}\""))?);
        }
        Ok(())
    }

    /// (번호, 가리키는 것, 종류의 온 이름, 바깥 주소인지)
    pub(super) fn rels_of(&self, part: &str) -> Vec<(String, String, String, bool)> {
        let map = self.pkg.rels(part);
        let x = self.pkg.xml(&rels_path(part)).unwrap_or_default();
        let mut l: Vec<_> = map.into_iter().filter_map(|(k, r)| {
            let kind = x.cs("Relationship").find(|e| e.a("Id") == Some(&k))?.a("Type")?.to_string();
            Some((k, r.target, kind, r.external))
        }).collect();
        l.sort();
        l
    }

    /// `from`이 `to`를 가리키게 하고 그 번호를 돌려준다. 이미 가리키면 그것을 쓴다.
    pub(super) fn link(&mut self, from: &str, to: &str, kind: &str, outer: bool) -> Res<String> {
        let had = self.rels_of(from);
        if let Some(r) = had.iter().find(|r| r.1 == to && r.2 == kind && r.3 == outer) {
            return Ok(r.0.clone());
        }
        let id = (1..).map(|n| format!("rId{n}")).find(|n| !had.iter().any(|h| h.0 == *n)).unwrap();
        let rels = self.pkg.text(&rels_path(from)).unwrap_or_else(|| format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{}\"></Relationships>", "http://schemas.openxmlformats.org/package/2006/relationships"));
        let target = if outer { format!("{}\" TargetMode=\"External", esc(to)) } else { format!("/{}", esc(to)) };
        self.pkg.parts.insert(rels_path(from), append(&rels, "Relationship", &format!("Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\""))?);
        Ok(id)
    }

    /// 새 파트를 넣고 종류를 `like`와 같게 적는다.
    fn born(&mut self, path: &str, text: String, mime: &str) -> Res<()> {
        let t = self.pkg.text("[Content_Types].xml").ok_or(ODD)?;
        self.pkg.parts.insert("[Content_Types].xml".into(), append(&t, "Override", &format!("PartName=\"/{}\" ContentType=\"{mime}\"", esc(path)))?);
        self.pkg.parts.insert(path.into(), text);
        Ok(())
    }

    /// 도형이 가리키는 파트를 하나 더 만든다. 차트는 저마다 제 파트가 있어야 하고, 그림처럼 바뀌지 않는 것은 같이 쓴다.
    pub(super) fn copied(&mut self, part: &str) -> Res<String> {
        let kind = self.rels_kind(part);
        if !matches!(kind.as_str(), "chart" | "chartEx" | "package" | "oleObject" | "diagramData" | "diagramDrawing" | "chartStyle" | "chartColorStyle" | "chartUserShapes") {
            return Ok(part.into());
        }
        let (stem, ext) = part.rsplit_once('.').ok_or(ODD)?;
        let path = self.fresh(&format!("{}_", stem.trim_end_matches(|c: char| c.is_ascii_digit())), ext);
        if ext != "xml" {
            let b = self.pkg.read(part).ok_or(ODD)?;
            self.pkg.blobs.insert(path.clone(), b.into());
            let types = parse_xml(&self.pkg.text("[Content_Types].xml").ok_or(ODD)?)?;
            let own = types.cs("Override").find(|o| o.a("PartName").is_some_and(|n| n.trim_start_matches('/') == part)).and_then(|o| o.a("ContentType")).map(String::from);
            if let Some(m) = own {
                let t = self.pkg.text("[Content_Types].xml").ok_or(ODD)?;
                self.pkg.parts.insert("[Content_Types].xml".into(), append(&t, "Override", &format!("PartName=\"/{}\" ContentType=\"{m}\"", esc(&path)))?);
            }
            return Ok(path);
        }
        let (text, mime) = (self.pkg.text(part).ok_or(ODD)?, self.mime(part)?);
        self.born(&path, text, &mime)?;
        self.follow(part, &path, &[])?;
        Ok(path)
    }
    /// 이 파트를 가리키는 관계의 종류
    fn rels_kind(&self, part: &str) -> String {
        // 파트가 놓인 폴더와 종류로 안다. 가리키는 쪽을 다 뒤지지 않아도 된다.
        let types = self.mime(part).unwrap_or_default();
        let ends = [("drawingml.chart+xml", "chart"), ("chartex+xml", "chartEx"), ("diagramData+xml", "diagramData"), ("diagramDrawing+xml", "diagramDrawing"), ("chartstyle+xml", "chartStyle"), ("chartcolorstyle+xml", "chartColorStyle"), ("chartshapes+xml", "chartUserShapes")];
        if let Some(k) = ends.iter().find(|e| types.ends_with(e.0)) { return k.1.into() }
        if part.contains("/embeddings/") { "package".into() } else { String::new() }
    }
    fn mime(&self, part: &str) -> Res<String> {
        let x = parse_xml(&self.pkg.text("[Content_Types].xml").ok_or(ODD)?)?;
        let own = x.cs("Override").find(|o| o.a("PartName").is_some_and(|n| n.trim_start_matches('/').eq_ignore_ascii_case(part)));
        let ext = part.rsplit('.').next().unwrap_or("");
        let own = own.or_else(|| x.cs("Default").find(|d| d.a("Extension").is_some_and(|e| e.eq_ignore_ascii_case(ext))));
        own.and_then(|o| o.a("ContentType")).map(String::from).ok_or(ODD.into())
    }
    /// `part`의 관계를 새 파트 `path`에 옮겨 적는다. `swap`에 든 것은 다른 파트를 가리키게 하고, 빈 이름이면 뺀다.
    fn follow(&mut self, part: &str, path: &str, swap: &[(String, String)]) -> Res<()> {
        let mut l = String::new();
        for (id, target, kind, outer) in self.rels_of(part) {
            let to = match swap.iter().find(|s| s.0 == target) {
                Some(s) if s.1.is_empty() => continue,
                Some(s) => s.1.clone(),
                None if outer => target.clone(),
                None => self.copied(&target)?,
            };
            l += &if outer { format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"{}\" TargetMode=\"External\"/>", esc(&kind), esc(&to)) } else { format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"/{}\"/>", esc(&kind), esc(&to)) };
        }
        if !l.is_empty() {
            self.pkg.parts.insert(rels_path(path), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{l}</Relationships>"));
        }
        Ok(())
    }

    /// 슬라이드를 하나 더 만든다. 발표자 노트도 따라가고 메모는 두고 간다.
    fn twin(&mut self, from: &str) -> Res<String> {
        let path = self.fresh("ppt/slides/slide", "xml");
        let (text, mime) = (self.pkg.text(from).ok_or(ODD)?, self.mime(from)?);
        self.born(&path, text, &mime)?;
        let mut swap = vec![];
        for (_, target, kind, _) in self.rels_of(from) {
            if kind.ends_with("/comments") || kind.ends_with("/slide") && target == from { swap.push((target, if kind.ends_with("/slide") { path.clone() } else { String::new() })) } else if kind.ends_with("/notesSlide") {
                let new = self.fresh("ppt/notesSlides/notesSlide", "xml");
                let (t, m) = (self.pkg.text(&target).ok_or(ODD)?, self.mime(&target)?);
                self.born(&new, t, &m)?;
                self.follow(&target, &new, &[(from.to_string(), path.clone())])?;
                swap.push((target, new));
            }
        }
        self.follow(from, &path, &swap)?;
        Ok(path)
    }

    /// 레이아웃의 자리표시자를 비워 둔 새 슬라이드
    fn blank(&mut self, layout: &str) -> Res<String> {
        let x = parse_xml(&self.pkg.text(layout).ok_or(ODD)?)?;
        let mut o = String::new();
        let mut id = 1;
        for sp in x.at("cSld/spTree").iter().flat_map(|t| &t.kids) {
            let Some(p) = super::super::ph(sp).filter(|p| !matches!(p.a("type"), Some("dt" | "ftr" | "sldNum" | "hdr"))) else { continue };
            id += 1;
            let name = sp.kids.iter().find_map(|k| k.c("cNvPr")?.a("name")).unwrap_or("자리");
            let attrs: String = ["type", "orient", "sz", "idx"].iter().filter_map(|a| Some(format!(" {a}=\"{}\"", esc(p.a(a)?)))).collect();
            o += &format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph{attrs}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></p:txBody></p:sp>", esc(name));
        }
        let path = self.fresh("ppt/slides/slide", "xml");
        self.born(&path, format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{o}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
        ), "application/vnd.openxmlformats-officedocument.presentationml.slide+xml")?;
        self.link(&path, layout, &format!("{REL}/slideLayout"), false)?;
        Ok(path)
    }

    /// `{ do, at, … }`. `at`은 슬라이드의 차례
    pub(super) fn slides(&mut self, ask: &Value) -> Res<(Value, Value)> {
        let at = ask["at"].as_u64().unwrap_or(0) as usize;
        let main = self.main.clone();
        self.hold(&main)?;
        let mut s = Sheet::read(&self.pkg.parts[&main])?;
        let r = s.r.clone();
        let list = listed(s.root()?, &self.pkg.rels(&main));
        let here = list.get(at).cloned();
        let look = |n: usize| json!({ "slide": n, "shapes": [] });
        let mut to = at;
        match ask["do"].as_str().unwrap_or("") {
            way @ ("add" | "copy") => {
                let path = if way == "copy" { self.twin(&here.clone().ok_or(ODD)?.2)? } else {
                    let now = here.as_ref().and_then(|h| rel_of(&self.pkg.rels(&h.2), "slideLayout").map(String::from));
                    let kind = |p: &str| self.pkg.xml(p).and_then(|x| x.a("type").map(String::from)).unwrap_or_default();
                    let picked = ask["layout"].as_u64().and_then(|n| self.layouts.get(n as usize)).map(|l| l.0.clone());
                    // 제목 슬라이드 다음에는 PowerPoint처럼 제목과 내용이 있는 것을 놓는다.
                    let next = || now.clone().filter(|n| kind(n) != "title").or_else(|| self.layouts.iter().find(|l| kind(&l.0) == "obj").or(self.layouts.first()).map(|l| l.0.clone())).or(now.clone());
                    let layout = picked.or_else(next).ok_or("이 문서에는 레이아웃이 없어 새 슬라이드를 만들 수 없습니다.")?;
                    self.blank(&layout)?
                };
                let rel = self.link(&main, &path, &format!("{REL}/slide"), false)?;
                let root = s.root()?;
                let top = list.iter().filter_map(|l| l.1.parse::<u64>().ok()).max().unwrap_or(255).max(255) + 1;
                let pre = root.pre();
                let new = node(&format!("<{pre}sldId id=\"{top}\" {r}id=\"{rel}\"/>"));
                if root.c("sldIdLst").is_none() {
                    let i = root.kids.iter().rposition(|k| matches!(k.name(), "sldMasterIdLst" | "notesMasterIdLst" | "handoutMasterIdLst")).map_or(0, |i| i + 1);
                    root.hold().insert(i, node(&format!("<{pre}sldIdLst></{pre}sldIdLst>")));
                }
                let l = root.c_mut("sldIdLst").unwrap();
                let (i, near) = here.map_or((l.kids.len(), None), |h| (h.0 + 1, Some(h.1)));
                l.hold().insert(i, new);
                section(root, None, Some((top.to_string(), near)));
                to = if list.is_empty() { 0 } else { at + 1 };
            }
            "del" => {
                let h = here.ok_or(ODD)?;
                if list.len() == 1 { return Err("슬라이드가 하나는 있어야 합니다.".into()) }
                let root = s.root()?;
                root.c_mut("sldIdLst").unwrap().kids.remove(h.0);
                section(root, Some(&h.1), None);
                fn shows(n: &mut Node, id: &str) {
                    n.kids.retain(|k| !(k.name() == "sld" && rid(k).as_deref() == Some(id)));
                    n.kids.iter_mut().for_each(|k| shows(k, id));
                }
                if let Some(c) = root.c_mut("custShowLst") { shows(c, &h.3) }
                // 같은 슬라이드를 두 번 적은 파일이면 파트는 남긴다.
                if !list.iter().enumerate().any(|(i, l)| i != at && l.2 == h.2) {
                    self.unlink(&main, &[h.3.clone()])?;
                    for l in list.iter().filter(|l| l.2 != h.2) {
                        let ids: Vec<String> = self.rels_of(&l.2).into_iter().filter(|r| r.1 == h.2 && !r.3).map(|r| r.0).collect();
                        if ids.is_empty() { continue }
                        self.hold(&l.2)?;
                        let mut p = Sheet::read(&self.pkg.parts[&l.2])?;
                        fn off(n: &mut Node, ids: &[String]) {
                            n.kids.retain(|k| !(matches!(k.name(), "hlinkClick" | "hlinkHover" | "hlinkMouseOver") && k.a("id").is_some_and(|i| ids.contains(&i))));
                            n.kids.iter_mut().for_each(|k| off(k, ids));
                        }
                        off(p.root()?, &ids);
                        self.pkg.parts.insert(l.2.clone(), p.text());
                        self.unlink(&l.2, &ids)?;
                    }
                }
                to = at.min(list.len() - 2);
            }
            "move" => {
                let h = here.ok_or(ODD)?;
                to = (ask["to"].as_u64().ok_or(ODD)? as usize).min(list.len() - 1);
                let root = s.root()?;
                let l = &mut root.c_mut("sldIdLst").unwrap().kids;
                let k = l.remove(h.0);
                let rest: Vec<&(usize, String, String, String)> = list.iter().filter(|l| l.0 != h.0).collect();
                let spot = |l: &(usize, String, String, String)| l.0 - (l.0 > h.0) as usize;
                l.insert(rest.get(to).map_or_else(|| rest.last().map_or(0, |l| spot(l) + 1), |l| spot(l)), k);
                // 구역은 앞 슬라이드를 따른다. 구역의 첫 슬라이드 앞에 놓으면 그 구역에 든다.
                let near = if to > at { rest.get(to - 1) } else { rest.get(to.wrapping_sub(1)) }.map(|l| l.1.clone());
                section(root, Some(&h.1), Some((h.1.clone(), near)));
            }
            "hide" => {
                let path = here.ok_or(ODD)?.2;
                self.hold(&path)?;
                let mut p = Sheet::read(&self.pkg.parts[&path])?;
                let root = p.root()?;
                root.open = if ask["on"] == true { with_attr(&root.open, "show", "0") } else { without_attr(&root.open, "show") };
                self.pkg.parts.insert(path, p.text());
            }
            _ => return Err("알 수 없는 고치기입니다.".into()),
        }
        self.pkg.parts.insert(main, s.text());
        Ok((look(at), look(to)))
    }

    fn unlink(&mut self, part: &str, ids: &[String]) -> Res<()> {
        let mut t = tree(&self.pkg.text(&rels_path(part)).ok_or(ODD)?)?;
        t.iter_mut().for_each(|k| k.kids.retain(|r| !r.a("Id").is_some_and(|i| ids.contains(&i))));
        let mut o = String::new();
        t.iter().for_each(|n| n.write(&mut o));
        self.pkg.parts.insert(rels_path(part), o);
        Ok(())
    }
}

/// 구역 목록에서 `out`을 빼고 `new`를 그 앞 슬라이드 뒤에 넣는다. 앞 슬라이드가 없으면 맨 앞이다.
fn section(root: &mut Node, out: Option<&str>, new: Option<(String, Option<String>)>) {
    fn lists<'a>(n: &'a mut Node, o: &mut Vec<&'a mut Node>) {
        for k in &mut n.kids {
            if k.name() == "section" { if let Some(l) = k.c_mut("sldIdLst") { o.push(l) } } else { lists(k, o) }
        }
    }
    let Some(ext) = root.c_mut("extLst") else { return };
    let mut l = vec![];
    lists(ext, &mut l);
    if let Some(o) = out { l.iter_mut().for_each(|s| s.kids.retain(|k| id(k) != o)) }
    let Some((new, near)) = new else { return };
    let spot = near.and_then(|n| l.iter().enumerate().find_map(|(i, s)| Some((i, s.kids.iter().position(|k| id(k) == n)? + 1)))).unwrap_or((0, 0));
    if let Some(s) = l.get_mut(spot.0) {
        let pre = s.pre();
        s.hold().insert(spot.1, node(&format!("<{pre}sldId id=\"{new}\"/>")));
    }
}
