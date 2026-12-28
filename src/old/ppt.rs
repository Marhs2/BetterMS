//! 옛 PowerPoint(97~2003) 문서를 pptx의 파트로 바꾼다.
//! 옛 마스터 하나와 색표 하나가 새 마스터와 테마 하나가 되고, 제목 마스터는 그 아래의 레이아웃이 된다.

use super::art::{self, named, Album, Box4, Host, Ink, Shape};
use super::*;
use std::collections::HashMap;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const HUES: [&str; 8] = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "hlink", "folHlink"];
const NUMBERS: [&str; 30] = ["alphaLcPeriod", "alphaUcPeriod", "arabicParenR", "arabicPeriod", "romanLcParenBoth", "romanLcParenR", "romanLcPeriod", "romanUcPeriod", "alphaLcParenBoth", "alphaLcParenR", "alphaUcParenBoth", "alphaUcParenR", "arabicParenBoth", "arabicPlain", "romanUcParenBoth", "romanUcParenR", "ea1ChsPlain", "ea1ChsPeriod", "circleNumDbPlain", "circleNumWdWhitePlain", "circleNumWdBlackPlain", "ea1ChtPlain", "ea1ChtPeriod", "arabic1Minus", "arabic2Minus", "hebrew2Minus", "ea1JpnKorPlain", "ea1JpnKorPeriod", "arabicDbPlain", "arabicDbPeriod"];
const TREE: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;

/// 1인치를 576으로 세는 자리
fn emu(v: i64) -> i64 { v * 3175 / 2 }

/// 문단 꾸밈. `on`의 비트가 켜진 것만 정한 것이다.
#[derive(Default, Clone)]
struct Pf { on: u32, flags: u16, mark: u16, font: u16, size: i16, color: u32, align: u16, line: i16, before: i16, after: i16, left: i16, first: i16, tab: i16, tabs: Vec<(i16, u16)>, up: u16 }
#[derive(Default, Clone)]
struct Cf { on: u32, style: u16, font: u16, ea: u16, ansi: u16, sym: u16, size: i16, color: u32, lift: i16 }

/// 차례대로 읽는 자리
struct Tape<'a>(&'a [u8], usize);
impl Tape<'_> {
    fn two(&mut self) -> u16 { self.1 += 2; u16_at(self.0, self.1 - 2) }
    fn four(&mut self) -> u32 { self.1 += 4; u32_at(self.0, self.1 - 4) }
    fn more(&self) -> bool { self.1 + 4 <= self.0.len() }
    fn pf(&mut self) -> Pf {
        let on = self.four();
        let mut p = Pf { on, ..Pf::default() };
        if on & 0xf != 0 { p.flags = self.two() }
        if on & 0x80 != 0 { p.mark = self.two() }
        if on & 0x10 != 0 { p.font = self.two() }
        if on & 0x40 != 0 { p.size = self.two() as i16 }
        if on & 0x20 != 0 { p.color = self.four() }
        if on & 0x800 != 0 { p.align = self.two() }
        if on & 0x1000 != 0 { p.line = self.two() as i16 }
        if on & 0x2000 != 0 { p.before = self.two() as i16 }
        if on & 0x4000 != 0 { p.after = self.two() as i16 }
        if on & 0x100 != 0 { p.left = self.two() as i16 }
        if on & 0x400 != 0 { p.first = self.two() as i16 }
        if on & 0x8000 != 0 { p.tab = self.two() as i16 }
        if on & 0x10_0000 != 0 { p.tabs = self.tabs() }
        if on & 0x1_0000 != 0 { p.up = self.two() }
        if on & 0xe_0000 != 0 { self.two(); }
        if on & 0x20_0000 != 0 { self.two(); }
        p
    }
    fn tabs(&mut self) -> Vec<(i16, u16)> { let n = self.two(); (0..n).map_while(|_| self.more().then(|| (self.two() as i16, self.two()))).collect() }
    fn cf(&mut self) -> Cf {
        let on = self.four();
        let mut c = Cf { on, ..Cf::default() };
        if on & 0x3eb7 != 0 { c.style = self.two() }
        if on & 0x1_0000 != 0 { c.font = self.two() }
        if on & 0x20_0000 != 0 { c.ea = self.two() }
        if on & 0x40_0000 != 0 { c.ansi = self.two() }
        if on & 0x80_0000 != 0 { c.sym = self.two() }
        if on & 0x2_0000 != 0 { c.size = self.two() as i16 }
        if on & 0x4_0000 != 0 { c.color = self.four() }
        if on & 0x8_0000 != 0 { c.lift = self.two() as i16 }
        c
    }
}

type Styles = [Vec<(Pf, Cf)>; 9];
/// 글 종류 하나의 다섯 단계
fn levels(r: &Rec) -> Vec<(Pf, Cf)> {
    let mut t = Tape(r.body, 0);
    let n = t.two().min(5);
    (0..n).map_while(|_| { if !t.more() { return None } if r.inst >= 5 { t.two(); } Some((t.pf(), t.cf())) }).collect()
}

/// 새 마스터 하나: 옛 마스터, 색표, 그 아래의 레이아웃(제목 마스터이면 그 번호)
struct Master { from: u32, hues: [u32; 8], layouts: Vec<Option<u32>> }

struct Show<'a> {
    b: &'a [u8], seats: HashMap<u32, u32>, fonts: Vec<String>, webs: HashMap<u32, (String, String)>, usual: Shape<'a>, other: Vec<(Pf, Cf)>,
    /// 슬라이드의 번호 → 차례
    order: HashMap<u32, usize>,
    /// 지금 쓰는 장의 글 스타일과, 개체 틀의 글이 따로 적힌 것
    styles: Styles, outline: Vec<Vec<Rec<'a>>>, marks: Vec<Vec<Option<(u16, u16)>>>,
    /// 날짜, 머리글, 바닥글 자리에 들어갈 글
    say: [Option<String>; 3], no: usize, on_slide: bool,
    album: Album<'a>, pack: Pack, links: Links, id: usize,
}
impl Host for Show<'_> {
    fn scheme(&self, i: u8) -> Ink { Ink::Scheme(HUES[(i & 7) as usize]) }
    fn pic(&mut self, i: u32) -> Option<String> { let n = self.album.get(i, &mut self.pack)?; Some(self.links.add("image", &format!("../media/{}", n.rsplit('/').next()?))) }
}

pub fn convert(o: &Ole, password: Option<&str>) -> Res<(Vec<u8>, bool)> {
    let Some(b) = o.read("PowerPoint Document") else { return Err(if o.has("PP40") || o.has("PP97_DUALSTORAGE") { "PowerPoint 95 이전 형식은 열 수 없습니다. PowerPoint나 LibreOffice에서 .pptx로 저장해 주세요." } else { "PowerPoint 문서가 아니거나 손상된 파일입니다." }.into()) };
    let user = o.read("Current User").unwrap_or_default();
    // shortcut: 암호가 걸린 .ppt는 풀지 않는다. 시험할 파일을 만들 수 없다.
    let _ = password;
    if u32_at(&user, 12) == 0xf3d1_c4df { return Err("암호가 걸린 .ppt는 열 수 없습니다. PowerPoint에서 암호를 풀거나 .pptx로 저장해 주세요.".into()) }
    let pics = o.read("Pictures").unwrap_or_default();

    // 고칠 때마다 뒤에 덧붙이므로 마지막 저장부터 거슬러 올라가며 자리를 모은다.
    let (mut seats, mut main) = (HashMap::new(), None);
    let mut at = u32_at(&user, 16) as usize;
    let mut edits = vec![];
    while let Some(e) = recs(cut(&b, at, usize::MAX)).next().filter(|e| e.kind == 0xff5 && edits.len() < 4096) {
        main = main.or(Some(u32_at(e.body, 16)));
        edits.push(u32_at(e.body, 12) as usize);
        let next = u32_at(e.body, 8) as usize;
        if next == 0 || next >= at { break }
        at = next;
    }
    let lists: Vec<&[u8]> = if edits.is_empty() { main = recs(&b).filter(|r| r.kind == 0xff5).last().map(|e| u32_at(e.body, 16)); recs(&b).filter(|r| r.kind == 0x1772).map(|r| r.body).collect::<Vec<_>>().into_iter().rev().collect() } else { edits.into_iter().filter_map(|at| recs(cut(&b, at, usize::MAX)).next()).filter(|r| r.kind == 0x1772).map(|r| r.body).collect() };
    for l in lists {
        let mut t = Tape(l, 0);
        while t.more() { let h = t.four(); for i in 0..h >> 20 { if !t.more() { break } let at = t.four(); seats.entry((h & 0xf_ffff) + i).or_insert(at); } }
    }
    let seat = |id: u32| recs(cut(&b, *seats.get(&id)? as usize, usize::MAX)).next();
    let doc = main.and_then(seat).filter(|r| r.kind == 0x3e8).or_else(|| recs(&b).filter(|r| r.kind == 0x3e8).last()).ok_or(crypt::BROKEN)?;
    write(&b, &pics, doc, seats, &Info::read(o)).map(|b| (b, false))
}

fn write<'a>(b: &'a [u8], pics: &'a [u8], doc: Rec<'a>, seats: HashMap<u32, u32>, info: &Info) -> Res<Vec<u8>> {
    let head = doc.find(0x3e9).map_or(&[][..], |r| r.body);
    let env = doc.find(0x3f2);
    let dgg = doc.find(0x40b).map_or(&[][..], |r| r.body);
    let mut fonts = vec![];
    for r in env.and_then(|e| e.find(0x7d5)).iter().flat_map(|l| l.kids()).filter(|r| r.kind == 0xfb7) { let i = r.inst as usize; if fonts.len() <= i { fonts.resize(i + 1, String::new()) } fonts[i] = wide(cut(r.body, 0, 64)).split('\0').next().unwrap_or("").to_string(); }
    let mut webs = HashMap::new();
    for l in doc.find(0x409).iter().flat_map(|l| l.kids()).filter(|r| r.kind == 0xfd7) {
        let said = |n: u16| l.kids().find(|r| r.kind == 0xfba && r.inst == n).map_or(String::new(), |r| wide(r.body));
        if let Some(id) = l.find(0xfd3) { webs.insert(u32_at(id.body, 0), (said(1), said(3))); }
    }
    // 목록: 0 슬라이드, 1 마스터, 2 노트. 낱낱의 뒤에 개체 틀의 글이 이어진다.
    let list = |n: u16| {
        let mut l: Vec<(u32, u32, Vec<Rec<'a>>)> = vec![];
        for r in doc.kids().filter(|r| r.kind == 0xff0 && r.inst == n).flat_map(|r| r.kids()) {
            if r.kind == 0x3f3 { l.push((u32_at(r.body, 0), u32_at(r.body, 12), vec![])) } else if let Some(s) = l.last_mut() { s.2.push(r) }
        }
        l
    };
    let slides = list(0);
    let (masters, notes): (HashMap<u32, u32>, HashMap<u32, u32>) = (list(1).into_iter().map(|m| (m.1, m.0)).collect(), list(2).into_iter().map(|m| (m.1, m.0)).collect());
    let mut s = Show {
        b, seats, fonts, webs, usual: recs(dgg).find(|r| r.kind == 0xf000).map(|r| art::shape(r.body)).unwrap_or_default(), other: env.iter().flat_map(|e| e.kids()).find(|r| r.kind == 0xfa3 && r.inst == 4).map(|r| levels(&r)).unwrap_or_default(),
        order: slides.iter().enumerate().map(|(i, s)| (s.1, i)).collect(), styles: Default::default(), outline: vec![], marks: vec![], say: Default::default(), no: 0, on_slide: false,
        album: Album::new(dgg, pics, "ppt"), pack: Pack::new(), links: Links::default(), id: 1,
    };
    // 개체 틀의 번호 목록은 문서에 모아 둔다: (슬라이드, 차례대로의 글)
    let mut numbered: HashMap<u32, Vec<Vec<Option<(u16, u16)>>>> = HashMap::new();
    if let Some(l) = doc.find(0x7d0).and_then(|l| nine(l.body)).and_then(|b| recs(b).find(|r| r.kind == 0xfae)) {
        let mut id = 0;
        for r in l.kids() { if r.kind == 0xfaf { id = u32_at(r.body, 0) } else if r.kind == 0xfac { let l = numbered.entry(id).or_default(); let i = r.inst as usize; if i < 64 { if l.len() <= i { l.resize(i + 1, vec![]) } l[i] = numbers(r.body) } } }
    }

    // 슬라이드마다 쓸 마스터와 레이아웃을 먼저 정한다.
    let main = masters.values().copied().find(|m| s.seat(*m).is_some_and(|r| r.kind == 0x3f8));
    let mut all: Vec<Master> = vec![];
    let mut plan = vec![];
    for (seat, _, _) in &slides {
        let Some(r) = s.seat(*seat).filter(|r| r.kind == 0x3ee) else { plan.push(None); continue };
        let a = r.find(0x3ef).map_or(&[][..], |a| a.body);
        let near = masters.get(&u32_at(a, 12)).copied().filter(|m| s.seat(*m).is_some());
        let title = near.filter(|m| s.seat(*m).is_some_and(|r| r.kind == 0x3ee));
        let top = title.and_then(|t| masters.get(&u32_at(s.seat(t)?.find(0x3ef)?.body, 12)).copied()).or(near.filter(|_| title.is_none())).or(main).unwrap_or(u32::MAX);
        let hues = |r: Option<Rec>| r.and_then(|r| r.kids().find(|k| k.kind == 0x7f0 && k.inst == 1)).map(|k| std::array::from_fn(|i| u32_at(k.body, i * 4) & 0xff_ffff));
        let own = u16_at(a, 20) & 2 == 0;
        let hues = hues(Some(r)).filter(|_| own).or_else(|| hues(title.and_then(|t| s.seat(t)))).or_else(|| hues(s.seat(top))).unwrap_or([0xff_ffff, 0, 0x80_8080, 0, 0xe3_e0bb, 0x99_3333, 0x99_9900, 0x00_cc99]);
        let m = all.iter().position(|m| m.from == top && m.hues == hues).unwrap_or_else(|| { all.push(Master { from: top, hues, layouts: vec![None] }); all.len() - 1 });
        let l = all[m].layouts.iter().position(|l| *l == title).unwrap_or_else(|| { all[m].layouts.push(title); all[m].layouts.len() - 1 });
        plan.push(Some((m, l)));
    }
    if all.is_empty() { return Err("슬라이드가 없는 프레젠테이션입니다.".into()) }

    let mut top = Links::default();
    let (mut ids, mut next) = (String::new(), 2_147_483_648u32);
    let mut first = 0;
    let mut firsts = vec![];
    for (i, m) in all.iter().enumerate() {
        firsts.push(first);
        s.theme(&format!("ppt/theme/theme{}.xml", i + 1), &m.hues)?;
        s.styles = s.read_styles(m.from);
        s.links = Links::default();
        let _ = write!(ids, "<p:sldMasterId id=\"{next}\" r:id=\"{}\"/>", top.add("slideMaster", &format!("slideMasters/slideMaster{}.xml", i + 1)));
        next += 1;
        let mut own = String::new();
        for k in 0..m.layouts.len() { let _ = write!(own, "<p:sldLayoutId id=\"{next}\" r:id=\"{}\"/>", s.links.add("slideLayout", &format!("../slideLayouts/slideLayout{}.xml", first + k + 1))); next += 1; }
        s.links.add("theme", &format!("../theme/theme{}.xml", i + 1));
        let (bg, tree) = s.sheet(s.seat(m.from));
        let bg = if bg.is_empty() { "<p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>".into() } else { bg };
        let style = |s: &Show, n: usize, tag: &str| format!("<p:{tag}>{}</p:{tag}>", s.list(if n == 4 && s.styles[4].is_empty() { &s.other } else { &s.styles[n] }));
        let x = format!("<p:sldMaster {NS}><p:cSld>{bg}<p:spTree>{TREE}{tree}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst>{own}</p:sldLayoutIdLst><p:txStyles>{}{}{}</p:txStyles></p:sldMaster>", style(&s, 0, "titleStyle"), style(&s, 1, "bodyStyle"), style(&s, 4, "otherStyle"));
        let links = std::mem::take(&mut s.links);
        s.pack.part(&format!("ppt/slideMasters/slideMaster{}.xml", i + 1), "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml", &x, &links)?;
        for (k, title) in m.layouts.iter().enumerate() {
            s.links = Links::default();
            s.links.add("slideMaster", &format!("../slideMasters/slideMaster{}.xml", i + 1));
            let (bg, tree) = match title { Some(t) => s.sheet(s.seat(*t)), None => (String::new(), s.frames(m.from)) };
            // 제목 마스터는 보통 마스터의 그림을 보이지 않는다.
            let x = format!("<p:sldLayout {NS} type=\"{}\" preserve=\"1\"{}><p:cSld name=\"{}\">{bg}<p:spTree>{TREE}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>", if title.is_some() { "title" } else { "obj" }, if title.is_some() { " showMasterSp=\"0\"" } else { "" }, if title.is_some() { "제목 슬라이드" } else { "제목 및 내용" });
            let links = std::mem::take(&mut s.links);
            s.pack.part(&format!("ppt/slideLayouts/slideLayout{}.xml", first + k + 1), "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml", &x, &links)?;
        }
        first += m.layouts.len();
    }

    // 노트 마스터는 노트가 있을 때만 만든다.
    let (mut noted, mut list) = (String::new(), String::new());
    let feet = doc.kids().find(|r| r.kind == 0xfd9 && r.inst == 3);
    let note_master = u32_at(head, 24);
    for (i, ((seat, id, outline), plan)) in slides.iter().zip(&plan).enumerate() {
        // 읽지 못한 슬라이드도 자리를 지킨다.
        let (m, l) = plan.unwrap_or((0, 0));
        let r = s.seat(*seat).filter(|_| plan.is_some());
        let a = r.and_then(|r| r.find(0x3ef)).map_or(&[][..], |a| a.body);
        s.styles = s.read_styles(all[m].from);
        s.links = Links::default();
        s.links.add("slideLayout", &format!("../slideLayouts/slideLayout{}.xml", firsts[m] + l + 1));
        s.outline = outline.iter().fold(vec![], |mut l: Vec<Vec<Rec>>, r| { if r.kind == 0xf9f { l.push(vec![]) } if let Some(t) = l.last_mut() { t.push(*r) } l });
        s.marks = numbered.remove(id).unwrap_or_default();
        (s.no, s.on_slide) = (i + 1, true);
        let foot = r.and_then(|r| r.kids().find(|r| r.kind == 0xfd9)).or(feet);
        let flags = foot.and_then(|f| f.find(0xfda)).map_or(0, |a| u16_at(a.body, 2));
        let said = |n: u16| foot.and_then(|f| f.kids().find(|r| r.kind == 0xfba && r.inst == n)).map(|r| wide(r.body));
        s.say = [if flags & 4 != 0 { said(0) } else { None }, said(1), said(2)];
        let flag = u16_at(a, 20);
        let (mut bg, mut tree) = s.sheet(r);
        if flag & 4 != 0 { bg.clear() }
        // 날짜, 바닥글, 쪽 번호는 마스터에만 있고 슬라이드마다 켜고 끈다.
        let from = all[m].layouts[l].unwrap_or(all[m].from);
        for sh in s.shapes(from) {
            let kind = holder(&sh);
            let on = match kind { 7 => flags & 1 != 0 && (flags & 2 != 0 || s.say[0].is_some()), 8 => flags & 8 != 0, 9 => flags & 32 != 0 && s.say[2].is_some(), _ => false };
            let tag = holder_tag(kind).unwrap_or("");
            if on && !tree.contains(&format!("<p:ph {tag}")) { tree += &s.shape(&sh, None, 0) }
        }
        let show = r.and_then(|r| r.find(0x3f9)).map_or(&[][..], |r| r.body);
        let notes = notes.get(&u32_at(a, 16)).copied().filter(|_| u32_at(a, 16) != 0).and_then(|n| s.seat(n)).filter(|n| n.kind == 0x3f0);
        if notes.is_some() { s.links.add("notesSlide", &format!("../notesSlides/notesSlide{}.xml", i + 1)); }
        let x = format!("<p:sld {NS}{}{}><p:cSld>{bg}<p:spTree>{TREE}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{}</p:sld>", if u16_at(show, 10) & 4 != 0 { " show=\"0\"" } else { "" }, if r.is_some() && flag & 1 == 0 { " showMasterSp=\"0\"" } else { "" }, change(show));
        let links = std::mem::take(&mut s.links);
        s.pack.part(&format!("ppt/slides/slide{}.xml", i + 1), "application/vnd.openxmlformats-officedocument.presentationml.slide+xml", &x, &links)?;
        let _ = write!(list, "<p:sldId id=\"{}\" r:id=\"{}\"/>", 256 + i, top.add("slide", &format!("slides/slide{}.xml", i + 1)));
        if let Some(n) = notes {
            if noted.is_empty() {
                noted = format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"{}\"/></p:notesMasterIdLst>", top.add("notesMaster", "notesMasters/notesMaster1.xml"));
                s.theme(&format!("ppt/theme/theme{}.xml", all.len() + 1), &all[0].hues)?;
                s.on_slide = false;
                s.links.add("theme", &format!("../theme/theme{}.xml", all.len() + 1));
                let (_, tree) = s.sheet(s.seat(note_master).filter(|r| r.kind == 0x3f0));
                let x = format!("<p:notesMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}{tree}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:notesStyle>{}</p:notesStyle></p:notesMaster>", s.list(&s.styles[2]));
                let links = std::mem::take(&mut s.links);
                s.pack.part("ppt/notesMasters/notesMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml", &x, &links)?;
            }
            s.links = Links::default();
            s.links.add("notesMaster", "../notesMasters/notesMaster1.xml");
            s.links.add("slide", &format!("../slides/slide{}.xml", i + 1));
            s.outline.clear();
            s.marks.clear();
            s.on_slide = true;
            let (_, tree) = s.sheet(Some(n));
            let links = std::mem::take(&mut s.links);
            s.pack.part(&format!("ppt/notesSlides/notesSlide{}.xml", i + 1), "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml", &format!("<p:notes {NS}><p:cSld><p:spTree>{TREE}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"), &links)?;
        }
    }
    top.add("theme", "theme/theme1.xml");
    let size = |at: usize, usual: [i64; 2]| { let v = [i32_at(head, at) as i64, i32_at(head, at + 4) as i64]; if v.iter().all(|v| (576..=32_256).contains(v)) { v } else { usual } };
    let ([w, h], [nw, nh]) = (size(0, [5760, 4320]), size(8, [4320, 5760]));
    let start = u16_at(head, 32);
    let x = format!("<p:presentation {NS}{} saveSubsetFonts=\"1\"><p:sldMasterIdLst>{ids}</p:sldMasterIdLst>{noted}<p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"{}\" cy=\"{}\"/><p:defaultTextStyle>{}</p:defaultTextStyle></p:presentation>", if start != 1 && head.len() >= 34 { format!(" firstSlideNum=\"{}\"", start.min(9999)) } else { String::new() }, emu(w), emu(h), emu(nw), emu(nh), s.list(&s.other));
    s.pack.part("ppt/presentation.xml", "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml", &x, &top)?;
    s.pack.finish("ppt/presentation.xml", info)
}

/// 화면 전환과 저절로 넘어가는 때
fn change(b: &[u8]) -> String {
    if b.len() < 12 { return String::new() }
    let (way, kind, flags) = (b[8], b[9], u16_at(b, 10));
    let side = ["l", "u", "r", "d", "lu", "ru", "ld", "rd"].get(way as usize).copied().unwrap_or("l");
    let x = match kind { 0 if way == 1 => "<p:cut thruBlk=\"1\"/>".into(), 1 => "<p:random/>".into(), 2 => format!("<p:blinds dir=\"{}\"/>", if way == 0 { "vert" } else { "horz" }), 4 => format!("<p:cover dir=\"{side}\"/>"), 5 => "<p:dissolve/>".into(), 6 => "<p:fade thruBlk=\"1\"/>".into(), 7 => format!("<p:pull dir=\"{side}\"/>"), 10 if way < 4 => format!("<p:wipe dir=\"{side}\"/>"), 20 if way < 4 => format!("<p:push dir=\"{side}\"/>"), 23 => "<p:fade/>".into(), 27 => "<p:circle/>".into(), _ => String::new() };
    let auto = flags & 0x400 != 0;
    if x.is_empty() && !auto { return x }
    format!("<p:transition spd=\"{}\"{}{}>{x}</p:transition>", ["slow", "med", "fast"].get(u8_at(b, 12) as usize).unwrap_or(&"fast"), if flags & 1 == 0 { " advClick=\"0\"" } else { "" }, if auto { format!(" advTm=\"{}\"", i32_at(b, 0).clamp(0, 86_399_000)) } else { String::new() })
}

/// 2000판이 덧붙인 정보
fn nine(b: &[u8]) -> Option<&[u8]> {
    let tags = recs(b).filter(|r| r.kind == 0x1388).flat_map(|r| r.kids()).filter(|r| r.kind == 0x138a);
    tags.filter(|t| t.find(0xfba).is_some_and(|n| wide(n.body) == "___PPT9")).find_map(|t| t.find(0x138b)).map(|r| r.body)
}
/// 문단 번호: (모양, 시작)
fn numbers(b: &[u8]) -> Vec<Option<(u16, u16)>> {
    let mut t = Tape(b, 0);
    let mut o = vec![];
    while t.more() && o.len() < 4096 {
        let m = t.four();
        if m & 0x80_0000 != 0 { t.two(); }
        let on = m & 0x200_0000 != 0 && t.two() != 0;
        let how = (m & 0x100_0000 != 0).then(|| (t.two(), t.two()));
        o.push(if on { Some(how.unwrap_or((3, 1))) } else { None });
        if t.four() & 0x10_0000 != 0 { t.four(); }
        let m = t.four();
        for k in [1, 2, 4, 0x40] { if m & k != 0 { t.two(); } }
        if m & 0x20 != 0 { t.four(); }
        if m & 0x200 != 0 { let n = t.four(); t.1 = t.1.saturating_add((n as usize).saturating_mul(4)); }
    }
    o
}

/// 개체 틀의 종류. 아니면 0
fn holder(s: &Shape) -> u8 { s.data.and_then(|d| recs(d).find(|r| r.kind == 0xbc3)).map_or(0, |r| u8_at(r.body, 4)) }
fn holder_tag(kind: u8) -> Option<&'static str> {
    Some(match kind { 1 | 13 => "type=\"title\"", 3 | 15 => "type=\"ctrTitle\"", 2 | 14 | 6 | 12 => "type=\"body\"", 4 | 16 => "type=\"subTitle\"", 5 | 11 => "type=\"sldImg\"", 7 => "type=\"dt\"", 8 => "type=\"sldNum\"", 9 => "type=\"ftr\"", 10 => "type=\"hdr\"", 17 => "type=\"title\" orient=\"vert\"", 18 => "type=\"body\" orient=\"vert\"", 19 | 25 => "type=\"obj\"", 20 => "type=\"chart\"", 21 => "type=\"tbl\"", 22 => "type=\"clipArt\"", 23 => "type=\"dgm\"", 24 => "type=\"media\"", 26 => "type=\"pic\"", _ => return None })
}

impl<'a> Show<'a> {
    fn seat(&self, id: u32) -> Option<Rec<'a>> { recs(cut(self.b, *self.seats.get(&id)? as usize, usize::MAX)).next() }
    fn read_styles(&self, master: u32) -> Styles {
        let mut s = Styles::default();
        for r in self.seat(master).iter().flat_map(|r| r.kids()).filter(|r| r.kind == 0xfa3) { if let Some(l) = s.get_mut(r.inst as usize) { *l = levels(&r) } }
        s
    }
    /// 글 종류와 단계의 바탕
    fn base(&self, kind: usize, level: usize) -> Pf {
        let from = match kind { 5 | 7 | 8 => 1, 6 => 0, k => k };
        let l = self.styles.get(from).filter(|l| !l.is_empty()).unwrap_or(&self.other);
        let mut p = l.get(level).or(l.last()).map_or(Pf::default(), |l| l.0.clone());
        if let Some((o, _)) = self.styles.get(kind).filter(|_| kind != from).and_then(|l| l.get(level)) {
            for (bit, set) in [(0x80, 0), (0x100, 1), (0x400, 2)] { if o.on & bit != 0 { match set { 0 => p.mark = o.mark, 1 => p.left = o.left, _ => p.first = o.first } } }
        }
        p
    }

    fn theme(&mut self, name: &str, h: &[u32; 8]) -> Res<()> {
        let c = |i: usize| format!("<a:srgbClr val=\"{:02X}{:02X}{:02X}\"/>", h[i] & 255, h[i] >> 8 & 255, h[i] >> 16 & 255);
        let l: String = [("dk1", 1), ("lt1", 0), ("dk2", 3), ("lt2", 2), ("accent1", 4), ("accent2", 5), ("accent3", 6), ("accent4", 7), ("accent5", 4), ("accent6", 5), ("hlink", 6), ("folHlink", 7)].iter().map(|(n, i)| format!("<a:{n}>{}</a:{n}>", c(*i))).collect();
        let font = self.fonts.first().filter(|f| !f.is_empty()).map_or("맑은 고딕".into(), |f| esc(f));
        let fonts = format!("<a:latin typeface=\"{font}\"/><a:ea typeface=\"{font}\"/><a:cs typeface=\"\"/>");
        let (f, n, e) = ("<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>".repeat(3), "<a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln>".repeat(3), "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3));
        self.pack.part(name, "application/vnd.openxmlformats-officedocument.theme+xml", &format!("<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Office\"><a:themeElements><a:clrScheme name=\"Office\">{l}</a:clrScheme><a:fontScheme name=\"Office\"><a:majorFont>{fonts}</a:majorFont><a:minorFont>{fonts}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Office\"><a:fillStyleLst>{f}</a:fillStyleLst><a:lnStyleLst>{n}</a:lnStyleLst><a:effectStyleLst>{e}</a:effectStyleLst><a:bgFillStyleLst>{f}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"), &Links::default())
    }

    // ───────────── 글 ─────────────

    fn hue(&self, c: u32) -> Ink { if c >> 24 < 8 { Ink::Scheme(HUES[(c >> 24) as usize]) } else { art::rgb(c) } }
    fn font(&self, i: u16) -> Option<String> { self.fonts.get(i as usize).filter(|f| !f.is_empty()).map(|f| esc(f)) }
    fn cf(&self, c: &Cf, tag: &str, link: &str) -> String {
        let mut o = format!("<a:{tag}{}", if tag == "defRPr" { "" } else { " lang=\"ko-KR\"" });
        if c.on & 0x2_0000 != 0 && (1..=4000).contains(&c.size) { let _ = write!(o, " sz=\"{}\"", c.size as i32 * 100); }
        for (bit, name, yes, no) in [(1, "b", "1", "0"), (2, "i", "1", "0"), (4, "u", "sng", "none")] { if c.on & bit != 0 { let _ = write!(o, " {name}=\"{}\"", if c.style as u32 & bit != 0 { yes } else { no }); } }
        if c.on & 0x8_0000 != 0 { let _ = write!(o, " baseline=\"{}\"", c.lift.clamp(-100, 100) as i32 * 1000); }
        o.push('>');
        if c.on & 0x4_0000 != 0 { o += &self.hue(c.color).fill() }
        if c.on & 0x10 != 0 && c.style & 0x10 != 0 { o += "<a:effectLst><a:outerShdw dist=\"25400\" dir=\"2700000\" algn=\"tl\"><a:schemeClr val=\"bg2\"/></a:outerShdw></a:effectLst>" }
        let pick = |on: u32, i: u16| if c.on & on != 0 { self.font(i) } else { None };
        let main = pick(0x1_0000, c.font);
        for (tag, f) in [("latin", main.clone().or(pick(0x40_0000, c.ansi))), ("ea", pick(0x20_0000, c.ea).or(main)), ("sym", pick(0x80_0000, c.sym))] { if let Some(f) = f { let _ = write!(o, "<a:{tag} typeface=\"{f}\"/>"); } }
        format!("{o}{link}</a:{tag}>")
    }
    /// `tail`: 문단 꾸밈의 끝에 올 것(글자의 바탕), `number`: 번호 매기기
    fn pf(&self, p: &Pf, tag: &str, attrs: &str, base: &Pf, number: Option<(u16, u16)>, tail: &str) -> String {
        let mut o = format!("<a:{tag}{attrs}");
        if p.on & 0x500 != 0 {
            let (l, f) = (if p.on & 0x100 != 0 { p.left } else { base.left }, if p.on & 0x400 != 0 { p.first } else { base.first });
            let _ = write!(o, " marL=\"{}\" indent=\"{}\"", emu(l.max(0) as i64), emu(f as i64 - l as i64));
        }
        if p.on & 0x800 != 0 { let _ = write!(o, " algn=\"{}\"", ["l", "ctr", "r", "just", "dist", "thaiDist", "justLow"].get(p.align as usize).unwrap_or(&"l")); }
        if p.on & 0x8000 != 0 { let _ = write!(o, " defTabSz=\"{}\"", emu(p.tab.max(0) as i64)); }
        if p.on & 0x1_0000 != 0 { let _ = write!(o, " fontAlgn=\"{}\"", ["base", "t", "ctr", "b"].get(p.up as usize).unwrap_or(&"base")); }
        o.push('>');
        for (bit, tag, v) in [(0x1000, "lnSpc", p.line), (0x2000, "spcBef", p.before), (0x4000, "spcAft", p.after)] {
            if p.on & bit != 0 { let _ = write!(o, "<a:{tag}>{}</a:{tag}>", if v >= 0 { format!("<a:spcPct val=\"{}\"/>", v as i32 * 1000) } else { format!("<a:spcPts val=\"{}\"/>", -(v as i32) * 25 / 2) }); }
        }
        let (has, on) = (|b: u32| p.on & b != 0 && p.flags as u32 & b != 0, p.on & 1 == 0 || p.flags & 1 != 0);
        if !on && number.is_none() { o += "<a:buNone/>" } else {
            if has(4) && p.on & 0x20 != 0 { let _ = write!(o, "<a:buClr>{}</a:buClr>", self.hue(p.color).xml("")); } else if p.on & 4 != 0 { o += "<a:buClrTx/>" }
            if has(8) && p.on & 0x40 != 0 { if (25..=400).contains(&p.size) { let _ = write!(o, "<a:buSzPct val=\"{}\"/>", p.size as i32 * 1000); } else if p.size < 0 { let _ = write!(o, "<a:buSzPts val=\"{}\"/>", (-(p.size as i32)).min(4000) * 100); } }
            match self.font(p.font) { Some(f) if has(2) && p.on & 0x10 != 0 => { let _ = write!(o, "<a:buFont typeface=\"{f}\"/>"); } _ => if p.on & 2 != 0 && p.flags & 2 == 0 { o += "<a:buFontTx/>" } }
            if let Some((how, from)) = number { let _ = write!(o, "<a:buAutoNum type=\"{}\"{}/>", NUMBERS.get(how as usize).unwrap_or(&"arabicPeriod"), if from > 1 { format!(" startAt=\"{}\"", from.min(32767)) } else { String::new() }); }
            else if p.on & 0x81 != 0 { let c = if p.on & 0x80 != 0 { p.mark } else { base.mark }; let _ = write!(o, "<a:buChar char=\"{}\"/>", esc(&char::from_u32(c as u32).filter(|c| !c.is_control()).unwrap_or('•').to_string())); }
        }
        if !p.tabs.is_empty() { let _ = write!(o, "<a:tabLst>{}</a:tabLst>", p.tabs.iter().take(32).map(|(at, k)| format!("<a:tab pos=\"{}\" algn=\"{}\"/>", emu(*at as i64), ["l", "ctr", "r", "dec"].get(*k as usize).unwrap_or(&"l"))).collect::<String>()); }
        format!("{o}{tail}</a:{tag}>")
    }
    fn list(&self, l: &[(Pf, Cf)]) -> String { l.iter().enumerate().map(|(i, (p, c))| self.pf(p, &format!("lvl{}pPr", i + 1), "", &Pf::default(), None, &self.cf(c, "defRPr", ""))).collect() }

    /// 누르면 할 일
    fn act(&mut self, b: &[u8]) -> String {
        let (id, act, jump) = (u32_at(b, 4), u8_at(b, 8), u8_at(b, 10));
        if act == 3 || act == 4 && !self.webs.contains_key(&id) {
            let to = match jump { 1 => "nextslide", 2 => "previousslide", 3 => "firstslide", 4 => "lastslide", 5 => "lastslideviewed", 6 => "endshow", _ => return String::new() };
            return format!("<a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump={to}\"/>");
        }
        let Some((to, part)) = self.webs.get(&id).cloned() else { return String::new() };
        // 문서 안의 슬라이드는 "번호,차례,제목"으로 적는다.
        if let Some(i) = Some(&part).filter(|_| to.is_empty() || part.matches(',').count() > 1).and_then(|p| p.split(',').next()?.parse().ok()).and_then(|id: u32| self.order.get(&id)) {
            return format!("<a:hlinkClick r:id=\"{}\" action=\"ppaction://hlinksldjump\"/>", self.links.add("slide", &format!("slide{}.xml", i + 1)));
        }
        let to = if part.is_empty() || to.contains('#') { to } else { format!("{to}#{part}") };
        if to.is_empty() { return String::new() }
        format!("<a:hlinkClick r:id=\"{}\"/>", self.links.web(&to))
    }

    /// 글 상자 하나의 문단들과 글 종류
    fn text(&mut self, b: &'a [u8], marks: Vec<Option<(u16, u16)>>) -> (String, usize) {
        let mut l: Vec<Rec<'a>> = recs(b).collect();
        let mut marks = marks;
        if let Some(i) = l.iter().find(|r| r.kind == 0xf9e).map(|r| u32_at(r.body, 0) as usize) {
            if let Some(o) = self.outline.get(i) { l.extend(o.iter().copied()) }
            if marks.is_empty() { marks = self.marks.get(i).cloned().unwrap_or_default() }
        }
        let get = |k: u16| l.iter().find(|r| r.kind == k).map(|r| r.body);
        let kind = get(0xf9f).map_or(4, |b| u32_at(b, 0) as usize).min(8);
        let text: Vec<u16> = match (get(0xfa0), get(0xfa8)) { (Some(b), _) => b.chunks_exact(2).map(|c| u16_at(c, 0)).collect(), (_, Some(b)) => b.iter().map(|c| *c as u16).collect(), _ => vec![] };
        let (mut ps, mut cs): (Vec<(usize, u16, Pf)>, Vec<(usize, Cf)>) = (vec![], vec![]);
        if let Some(b) = get(0xfa1) {
            let mut t = Tape(b, 0);
            let mut at = 0;
            while at <= text.len() && t.more() { let n = t.four() as usize; at = at.saturating_add(n.max(1)); let lv = t.two(); ps.push((at, lv, t.pf())); }
            at = 0;
            while at <= text.len() && t.more() { at = at.saturating_add((t.four() as usize).max(1)); cs.push((at, t.cf())); }
        } else if let Some(b) = get(0xfa2) {
            let mut at = 0usize;
            for c in b.chunks_exact(6) { at = at.saturating_add((u32_at(c, 0) as usize).max(1)); ps.push((at, u16_at(c, 4), Pf::default())) }
        }
        // 눈금자가 정한 단계마다의 여백
        let mut rule = [[None; 2]; 5];
        let (mut tab, mut tabs) = (None, vec![]);
        if let Some(b) = get(0xfa6) {
            let mut t = Tape(b, 0);
            let f = t.four();
            if f & 2 != 0 { t.two(); }
            if f & 1 != 0 { tab = Some(t.two() as i16) }
            if f & 4 != 0 { tabs = t.tabs() }
            for (i, r) in rule.iter_mut().enumerate() { if f >> (3 + i) & 1 != 0 { r[0] = Some(t.two() as i16) } if f >> (8 + i) & 1 != 0 { r[1] = Some(t.two() as i16) } }
        }
        // 글 속의 링크와, 글자 하나를 대신하는 것(쪽 번호, 날짜, 바닥글)
        let mut webs: Vec<(usize, usize, String)> = vec![];
        let mut last = None;
        for r in &l { match r.kind { 0xff2 if r.inst == 0 => last = r.find(0xff3), 0xfdf => if let Some(a) = last.take() { let x = self.act(a.body); if !x.is_empty() { webs.push((u32_at(r.body, 0) as usize, u32_at(r.body, 4) as usize, x)) } }, _ => {} } }
        let marks_at: HashMap<usize, u16> = l.iter().filter(|r| matches!(r.kind, 0xfd8 | 0xff7..=0xffa | 0x1015)).map(|r| (u32_at(r.body, 0) as usize, r.kind)).collect();

        let mut cuts: Vec<usize> = cs.iter().map(|c| c.0).chain(webs.iter().flat_map(|w| [w.0, w.1])).chain(marks_at.keys().flat_map(|k| [*k, k + 1])).collect();
        cuts.sort_unstable();
        let mut o = String::new();
        let mut from = 0;
        while from <= text.len() && o.len() < MAX_OUT {
            let end = text[from..].iter().position(|c| *c == 13).map_or(text.len(), |i| from + i);
            // 글의 끝에 붙은 문단 끝은 새 문단이 아니다.
            if from == text.len() && from > 0 && kind != 4 && text[from - 1] == 13 { break }
            let run = &ps.get(ps.partition_point(|p| p.0 <= from)).cloned().unwrap_or_default();
            let level = (run.1 as usize).min(4);
            let mut p = run.2.clone();
            for (k, bit) in [(0, 0x100), (1, 0x400)] { if let Some(v) = rule[level][k].filter(|_| p.on & bit == 0) { p.on |= bit; if k == 0 { p.left = v } else { p.first = v } } }
            if let Some(t) = tab.filter(|_| p.on & 0x8000 == 0) { p.on |= 0x8000; p.tab = t }
            if p.tabs.is_empty() { p.tabs = tabs.clone() }
            let style = |at: usize| cs.get(cs.partition_point(|c| c.0 <= at)).map(|c| c.1.clone()).unwrap_or_default();
            let number = marks.get((style(from).style >> 10 & 15) as usize).copied().flatten();
            let base = self.base(kind, level);
            o += "<a:p>";
            let pr = self.pf(&p, "pPr", &if level > 0 { format!(" lvl=\"{level}\"") } else { String::new() }, &base, number, "");
            if pr != "<a:pPr></a:pPr>" { o += &pr }
            let mut at = from;
            while at < end {
                let next = cuts.get(cuts.partition_point(|c| *c <= at)).copied().unwrap_or(end).min(end);
                let c = style(at);
                let web = webs.iter().find(|w| w.0 <= at && at < w.1).map_or("", |w| &w.2);
                let rpr = self.cf(&c, "rPr", web);
                let run = |o: &mut String, t: &[u16]| if !t.is_empty() { let _ = write!(o, "<a:r>{rpr}<a:t>{}</a:t></a:r>", esc(&String::from_utf16_lossy(t).replace(|c: char| c.is_control() && c != '\t', ""))); };
                if let Some(k) = marks_at.get(&at) {
                    self.id += 1;
                    let field = |kind: &str, t: &str| format!("<a:fld id=\"{{B6F15528-21DE-4FAA-801E-{:012X}}}\" type=\"{kind}\">{rpr}<a:t>{}</a:t></a:fld>", self.id, esc(t));
                    let said = match k { 0xfd8 => field("slidenum", &if self.on_slide { self.no.to_string() } else { "‹#›".into() }), 0xffa => self.say[2].clone().unwrap_or_default(), 0xff9 => self.say[1].clone().unwrap_or_default(), _ => match &self.say[0] { Some(t) => t.clone(), None => field("datetime1", &today()) } };
                    if said.starts_with("<a:fld") { o += &said } else { run(&mut o, &said.encode_utf16().collect::<Vec<_>>()) }
                } else {
                    for (i, t) in text[at..next].split(|c| *c == 11).enumerate() { if i > 0 { let _ = write!(o, "<a:br>{rpr}</a:br>"); } run(&mut o, t) }
                }
                at = next;
            }
            if from == end { o += &self.cf(&style(from), "endParaRPr", "") }
            o += "</a:p>";
            from = end + 1;
        }
        if o.is_empty() { o += "<a:p><a:endParaRPr lang=\"ko-KR\"/></a:p>" }
        (o, kind)
    }

    // ───────────── 도형 ─────────────

    fn shapes(&self, seat: u32) -> Vec<Shape<'a>> { self.seat(seat).and_then(|r| r.find(0x40c)).map_or(vec![], |r| art::drawing(r.body).1) }
    /// 새 슬라이드를 만들 때 쓸 제목과 본문 틀
    fn frames(&mut self, seat: u32) -> String {
        self.shapes(seat).iter().filter(|s| matches!(holder(s), 1 | 2)).map(|s| {
            self.id += 1;
            let ph = if holder(s) == 1 { "type=\"title\"" } else { "type=\"body\" idx=\"1\"" };
            format!("<p:sp><p:nvSpPr>{}/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></p:txBody></p:sp>", named(s, "p:cNvPr", self.id, "개체 틀"))
        }).collect()
    }
    /// 한 장의 바탕과 도형들
    fn sheet(&mut self, r: Option<Rec<'a>>) -> (String, String) {
        self.id = 1;
        let Some(d) = r.and_then(|r| r.find(0x40c)) else { return Default::default() };
        let (back, l) = art::drawing(d.body);
        let bg = back.filter(|b| b.filled()).map_or(String::new(), |b| format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", b.fill(self)));
        let mut body = 0;
        let mut o = String::new();
        for s in &l {
            if matches!(holder(s), 2 | 6 | 12 | 14 | 18..=26 | 4 | 16) { body += 1 }
            o += &self.shape(s, None, body);
            if o.len() > MAX_OUT { break }
        }
        (bg, o)
    }
    /// `at`: 묶음 안에서의 자리, `idx`: 본문 틀의 차례
    fn shape(&mut self, sh: &Shape<'a>, at: Option<Box4>, idx: usize) -> String {
        if sh.gone() { return String::new() }
        let a = sh.anchor;
        let b = at.or_else(|| if a.len() >= 16 { let v = |i| emu(i32_at(a, i) as i64); Some([v(4), v(0), v(8) - v(4), v(12) - v(0)]) } else if a.len() >= 8 { let v = |i| emu(i16_at(a, i) as i64); Some([v(2), v(0), v(4) - v(2), v(6) - v(0)]) } else { None }).unwrap_or([0; 4]);
        self.id += 1;
        let id = self.id;
        let click = sh.data.and_then(|d| recs(d).find(|r| r.kind == 0xff2 && r.inst == 0)).and_then(|r| r.find(0xff3)).map_or(String::new(), |r| self.act(r.body));
        let head = |s: &Shape, usual: &str| { let n = named(s, "p:cNvPr", id, usual); if click.is_empty() { n + "/>" } else { format!("{n}>{click}</p:cNvPr>") } };
        if !sh.kids.is_empty() {
            if let Some(t) = self.table(sh, b, id) { return t }
            let kids: String = sh.kids.iter().map(|k| self.shape(k, Some(k.child.unwrap_or(b)), 0)).collect();
            return format!("<p:grpSp><p:nvGrpSpPr>{}<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{}</p:grpSpPr>{kids}</p:grpSp>", head(sh, "묶음"), sh.xfrm("a:xfrm", b));
        }
        let kind = holder(sh);
        let ph = holder_tag(kind);
        let seat = ph.map_or(String::new(), |t| format!("<p:ph {t}{}/>", match kind { 1 | 3 | 5 | 11 | 13 | 15 | 17 => String::new(), 7..=10 => format!(" idx=\"{}\"", kind as usize + 3), _ => format!(" idx=\"{}\"", idx.max(1)) }));
        // 개체 틀이 정하지 않은 것은 마스터를 따르고, 나머지는 문서의 바탕을 따른다.
        let s = sh.over(Some(&self.usual).filter(|_| ph.is_none()));
        if let Some(r) = sh.num(0x104).filter(|i| *i > 0).and_then(|i| Host::pic(self, i)) {
            return format!("<p:pic><p:nvPicPr>{}<p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr>{seat}</p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed=\"{r}\"/>{}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{}</p:spPr></p:pic>", head(sh, "그림"), sh.crop(), sh.xfrm("a:xfrm", b), if sh.on(0x1ff, 8) == Some(true) { s.line(self) } else { String::new() });
        }
        if sh.is_line() && sh.text.is_none() { return format!("<p:cxnSp><p:nvCxnSpPr>{}<p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{}</p:spPr></p:cxnSp>", head(sh, "선"), s.look(b, self)) }
        let look = if ph.is_some() {
            let (fill, line) = ([0x180, 0x181, 0x1bf].iter().any(|i| sh.num(*i).is_some()), [0x1c0, 0x1ff].iter().any(|i| sh.num(*i).is_some()));
            format!("{}{}{}{}", if b == [0; 4] { String::new() } else { sh.xfrm("a:xfrm", b) }, "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", if fill { sh.fill(self) } else { String::new() }, if line { sh.line(self) } else { String::new() })
        } else { s.look(b, self) };
        let marks = sh.data.and_then(nine).and_then(|b| recs(b).find(|r| r.kind == 0xfac)).map_or(vec![], |r| numbers(r.body));
        let (text, t) = match (sh.text, sh.art_text()) {
            (Some(t), _) => self.text(t, marks),
            (_, Some((t, f))) => {
                // 글자 도형은 상자를 채우는 크기의 글로 쓴다.
                let l: Vec<&str> = t.split(['\r', '\n']).filter(|t| !t.is_empty()).collect();
                let wide = l.iter().map(|t| t.chars().map(|c| if c.is_ascii() { 0.55 } else { 1.0 }).sum::<f64>()).fold(1.0, f64::max);
                let size = ((b[3] as f64 / l.len().max(1) as f64 / 1.2).min(b[2] as f64 / wide) / 127.0).clamp(100.0, 40_000.0);
                let font = f.map_or(String::new(), |f| format!("<a:latin typeface=\"{0}\"/><a:ea typeface=\"{0}\"/>", esc(&f)));
                let fill = s.fill(self);
                let l = l.iter().map(|t| format!("<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"ko-KR\" sz=\"{size:.0}\">{fill}{font}</a:rPr><a:t>{}</a:t></a:r></a:p>", esc(t))).collect::<String>();
                let look = format!("{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>", sh.xfrm("a:xfrm", b));
                return format!("<p:sp><p:nvSpPr>{}<p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr>{look}</p:spPr><p:txBody><a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" anchor=\"ctr\"/><a:lstStyle/>{l}</p:txBody></p:sp>", head(sh, "글자 도형"));
            }
            _ => (String::new(), 4),
        };
        // 부제목이나 반쪽 본문처럼 따로 정한 글 종류는 틀에 적어 둔다.
        let list = if ph.is_some() && matches!(t, 5..=8) { self.list(&self.styles[t]) } else { String::new() };
        let body = if text.is_empty() && ph.is_none() { String::new() } else { format!("<p:txBody>{}<a:lstStyle>{list}</a:lstStyle>{}</p:txBody>", if ph.is_some() && self.on_slide { sh.body(false) } else { s.body(true) }, if text.is_empty() { "<a:p><a:endParaRPr lang=\"ko-KR\"/></a:p>" } else { &text }) };
        format!("<p:sp><p:nvSpPr>{}<p:cNvSpPr{}{}<p:nvPr>{seat}</p:nvPr></p:nvSpPr><p:spPr>{look}</p:spPr>{body}</p:sp>", head(sh, if ph.is_some() { "개체 틀" } else if sh.kind == 202 { "글 상자" } else { "도형" }), if sh.kind == 202 && ph.is_none() { " txBox=\"1\"" } else { "" }, if ph.is_some() { "><a:spLocks noGrp=\"1\"/></p:cNvSpPr>" } else { "/>" })
    }

    /// 표는 칸과 선을 묶은 것으로 적혀 있다.
    fn table(&mut self, g: &Shape<'a>, b: Box4, id: usize) -> Option<String> {
        if g.num(0x39f)? & 1 == 0 { return None }
        let at = g.group?;
        let cells: Vec<(&Shape, Box4)> = g.kids.iter().filter(|k| !k.is_line() && !k.gone()).filter_map(|k| Some((k, k.child?))).collect();
        let edge = |i: usize| { let mut l: Vec<i64> = cells.iter().flat_map(|(_, c)| [c[i], c[i] + c[i + 2]]).collect(); l.sort_unstable(); l.dedup(); l };
        let (xs, ys) = (edge(0), edge(1));
        let (cols, rows) = (xs.len().checked_sub(1)?, ys.len().checked_sub(1)?);
        if cols == 0 || rows == 0 || cols > 75 || rows > 500 || at[2] <= 0 || at[3] <= 0 { return None }
        let mut grid: Vec<Option<(usize, usize, usize)>> = vec![None; cols * rows];
        for (n, (_, c)) in cells.iter().enumerate() {
            let slot = |l: &[i64], v: i64| l.binary_search(&v).ok();
            let (x0, x1, y0, y1) = (slot(&xs, c[0])?, slot(&xs, c[0] + c[2])?, slot(&ys, c[1])?, slot(&ys, c[1] + c[3])?);
            for y in y0..y1 { for x in x0..x1 { let s = &mut grid[y * cols + x]; if s.is_some() { return None } *s = Some((n, x - x0, y - y0)) } }
        }
        let lines: Vec<(Box4, String)> = g.kids.iter().filter(|k| k.is_line() && !k.gone()).filter_map(|k| { Some((k.child?, k.over(Some(&self.usual)).line(self))) }).collect();
        let scale = |v: i64, i: usize| v * b[i + 2] / at[i + 2];
        let mut o = format!("<p:graphicFrame><p:nvGraphicFramePr>{}/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>{}</a:tblGrid>", named(g, "p:cNvPr", id, "표"), b[0], b[1], b[2], b[3], xs.windows(2).map(|w| format!("<a:gridCol w=\"{}\"/>", scale(w[1] - w[0], 0))).collect::<String>());
        for y in 0..rows {
            let _ = write!(o, "<a:tr h=\"{}\">", scale(ys[y + 1] - ys[y], 1));
            for x in 0..cols {
                let blank = "<a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></a:txBody>";
                let Some((n, dx, dy)) = grid[y * cols + x] else { let _ = write!(o, "<a:tc>{blank}<a:tcPr/></a:tc>"); continue };
                let (k, c) = cells[n];
                let (w, h) = (xs.iter().filter(|v| **v > c[0] && **v <= c[0] + c[2]).count(), ys.iter().filter(|v| **v > c[1] && **v <= c[1] + c[3]).count());
                let _ = write!(o, "<a:tc{}{}{}{}>", if w > 1 && dx == 0 { format!(" gridSpan=\"{w}\"") } else { String::new() }, if h > 1 && dy == 0 { format!(" rowSpan=\"{h}\"") } else { String::new() }, if dx > 0 { " hMerge=\"1\"" } else { "" }, if dy > 0 { " vMerge=\"1\"" } else { "" });
                if dx == 0 && dy == 0 { let t = k.text.map_or(String::new(), |t| self.text(t, vec![]).0); if t.is_empty() { o += blank } else { let _ = write!(o, "<a:txBody><a:bodyPr/><a:lstStyle/>{t}</a:txBody>"); } } else { o += blank }
                let s = k.over(Some(&self.usual));
                let m = |id: u16, usual: u32| s.num(id).unwrap_or(usual).min(20_116_800);
                let _ = write!(o, "<a:tcPr marL=\"{}\" marR=\"{}\" marT=\"{}\" marB=\"{}\" anchor=\"{}\">", m(0x81, 91_440), m(0x83, 91_440), m(0x82, 45_720), m(0x84, 45_720), match s.num(0x87).unwrap_or(0) { 1 | 4 => "ctr", 2 | 5 => "b", _ => "t" });
                // 칸의 한 변을 덮는 선이 그 변의 테두리다.
                for (tag, up, v) in [("lnL", true, xs[x]), ("lnR", true, xs[x + 1]), ("lnT", false, ys[y]), ("lnB", false, ys[y + 1])] {
                    let (i, a, z) = if up { (0, ys[y], ys[y + 1]) } else { (1, xs[x], xs[x + 1]) };
                    let inner = if up { dx > 0 && tag == "lnL" || dx + 1 < w && tag == "lnR" } else { dy > 0 && tag == "lnT" || dy + 1 < h && tag == "lnB" };
                    let l = lines.iter().rev().find(|(b, _)| b[i] == v && b[i + 2] == 0 && b[1 - i] <= a && b[1 - i] + b[3 - i] >= z).filter(|_| !inner);
                    o += &l.map_or(format!("<a:{tag}><a:noFill/></a:{tag}>"), |l| l.1.replace("<a:ln", &format!("<a:{tag}")).replace("</a:ln>", &format!("</a:{tag}>")));
                }
                o += &s.fill(self);
                o += "</a:tcPr></a:tc>";
            }
            o += "</a:tr>";
        }
        Some(o + "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>")
    }
}

fn today() -> String {
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) as i64;
    let (y, m, d) = crate::numfmt::civil(day + 25_569, false);
    format!("{y:04}-{m:02}-{d:02}")
}
