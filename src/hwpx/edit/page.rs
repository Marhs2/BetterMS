//! 용지와 여백, 머리말과 꼬리말, 쪽 번호

use super::*;

/// px를 한글 단위로. 1/7200인치다.
fn unit(v: f64) -> f64 { (v * 75.0).round() }

impl Hwpx {
    /// 문단이 든 구역의 설정(`secPr`)이 놓인 곳
    fn setup(&self, no: u32) -> Res<(u32, Place, Node)> {
        let at = self.place(no)?.a;
        let l = places(self.text(no >> SEC), "secPr")?;
        // 구역의 설정은 그 구역의 첫 문단에 있다.
        let p = *l.iter().rfind(|p| p.a <= at).or(l.first()).ok_or("이 문서에는 용지 설정이 없습니다.")?;
        Ok((no >> SEC, p, tree(&self.text(no >> SEC)[p.a..p.b])?.pop().ok_or(ODD)?))
    }

    /// 커서가 든 구역의 용지. 크기와 여백은 px이고, 적지 않은 것은 그대로 둔다.
    pub(super) fn paper(&mut self, at: Pos, ask: &Value) -> Res<()> {
        let (sec, spot, mut s) = self.setup(at.0)?;
        let p = s.c_mut("pagePr").ok_or(ODD)?;
        let read = |n: Option<&Node>, k: &str| n.and_then(|n| n.a(k)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let mut size = [read(Some(p), "width"), read(Some(p), "height")];
        // 눕힌 종이도 크기는 세운 대로 적는다.
        let mut wide = p.a("landscape").as_deref() == Some("NARROWLY");
        if let Some([w, h]) = ask["size"].as_array().and_then(|l| Some([l.first()?.as_f64()?, l.get(1)?.as_f64()?])) {
            wide |= size[0] > size[1];
            size = [unit(w.min(h)), unit(w.max(h))];
        }
        if let Some(on) = ask["wide"].as_bool() {
            if size[0] > size[1] { size.swap(0, 1) }
            wide = on;
        }
        let keys = [("top", "mt"), ("bottom", "mb"), ("left", "ml"), ("right", "mr")];
        let edge = keys.map(|(k, a)| ask[a].as_f64().map_or(read(p.c("margin"), k), unit));
        let hold = ["header", "footer", "gutter"].map(|k| read(p.c("margin"), k));
        let [w, h] = if wide { [size[1], size[0]] } else { size };
        if size.iter().any(|v| !(7200.0..=158_400.0).contains(v)) || edge.iter().any(|v| *v < 0.0) || edge[0] + edge[1] + hold[0] + hold[1] > h - 3600.0 || edge[2] + edge[3] + hold[2] > w - 3600.0 {
            return Err("여백이 용지보다 큽니다.".into());
        }
        for (k, v) in [("landscape", if wide { "NARROWLY".to_string() } else { "WIDELY".into() }), ("width", size[0].to_string()), ("height", size[1].to_string())] { p.open = with_attr(&p.open, k, &v) }
        let pre = p.pre();
        if p.c("margin").is_none() { p.hold().push(node(&format!("<{pre}margin header=\"0\" footer=\"0\" gutter=\"0\"/>"))) }
        let m = p.c_mut("margin").ok_or(ODD)?;
        for ((k, _), v) in keys.iter().zip(edge) { m.open = with_attr(&m.open, k, &v.to_string()) }
        self.swap(sec, spot.a, spot.b, vec![s]);
        Ok(())
    }

    /// 첫 쪽에서 머리말과 꼬리말, 쪽 번호를 감출지 정한다.
    pub(super) fn first_page(&mut self, at: Pos, hide: bool) -> Res<()> {
        let (sec, spot, mut s) = self.setup(at.0)?;
        let v = s.c_mut("visibility").ok_or(ODD)?;
        for k in ["hideFirstHeader", "hideFirstFooter", "hideFirstPageNum"] { v.open = with_attr(&v.open, k, if hide { "1" } else { "0" }) }
        self.swap(sec, spot.a, spot.b, vec![s]);
        Ok(())
    }

    /// 첫 구역의 요소 이름 앞에 붙는 것
    fn pre0(&self) -> Res<String> {
        let p = self.place(0)?;
        Ok(Node { open: self.text(0)[p.a..p.b].into(), ..Node::default() }.pre())
    }
    /// 첫 구역의 첫 문단에서 구역과 단의 설정 바로 뒤에 `new`를 넣는다.
    fn plant(&mut self, new: &str) -> Res<()> {
        self.count(0)?;
        let first = self.place(0)?;
        let mut p = tree(&self.text(0)[first.a..first.b])?.pop().ok_or(ODD)?;
        let pre = p.pre();
        if p.c("run").is_none() { p.hold().push(node(&format!("<{pre}run charPrIDRef=\"0\"></{pre}run>"))) }
        let run = p.kids.iter().position(|k| k.name() == "run" && k.c("secPr").is_some()).or(p.kids.iter().position(|k| k.name() == "run")).ok_or(ODD)?;
        let run = &mut p.kids[run];
        let at = run.kids.iter().rposition(|k| k.name() == "secPr" || k.name() == "ctrl" && k.c("colPr").is_some()).map_or(0, |i| i + 1);
        run.hold().insert(at, node(&format!("<{pre}ctrl>{new}</{pre}ctrl>")));
        self.swap(0, first.a, first.b, vec![p]);
        self.count(0)
    }

    /// 없는 머리말이나 꼬리말을 만들고 그 처음으로 간다.
    pub(super) fn band(&mut self, ask: &Value) -> Res<[Pos; 2]> {
        let (foot, even) = (ask["foot"] == true, ask["kind"] == "even");
        let name = if foot { "footer" } else { "header" };
        let mut had = vec![];
        for s in 0..self.parts.len() {
            self.count(s)?;
            for p in places(self.text(s as u32), name)? {
                let kind = tag(self.text(s as u32), p.a).and_then(|t| crate::raw::attr(t.attrs, "applyPageType").map(String::from)).unwrap_or("BOTH".into());
                had.push((s as u32, p, kind));
            }
        }
        let fits = |k: &str| k == "BOTH" || (k == "EVEN") == even;
        if ask["kind"] == "first" && !had.is_empty() { return Err("첫 쪽에는 감추도록 되어 있습니다. [첫 쪽 다르게]를 끄거나 다음 쪽에서 고쳐 주세요.".into()) }
        if let Some((s, p, _)) = had.iter().find(|h| fits(&h.2)) {
            let i = self.list(*s).iter().position(|q| q.a > p.a && q.b < p.b).ok_or(ODD)?;
            return Ok([(s << SEC | i as u32, 0); 2]);
        }
        let style = self.head()?.called(if foot { "꼬리말" } else { "머리말" })?;
        let look = |k: &str| style.as_ref().and_then(|s| s.a(k)).unwrap_or("0".into());
        let pre = self.pre0()?;
        // 이미 홀수나 짝수 쪽의 것이 있으면 나머지 쪽의 것을 만든다.
        let kind = if had.is_empty() { "BOTH" } else if even { "EVEN" } else { "ODD" };
        self.plant(&format!(
            "<{pre}{name} id=\"{}\" applyPageType=\"{kind}\"><{pre}subList id=\"\" textDirection=\"HORIZONTAL\" lineWrap=\"BREAK\" vertAlign=\"TOP\" linkListIDRef=\"0\" linkListNextIDRef=\"0\" textWidth=\"0\" textHeight=\"0\" hasTextRef=\"0\" hasNumRef=\"0\"><{pre}p id=\"0\" paraPrIDRef=\"{}\" styleIDRef=\"{}\" pageBreak=\"0\" columnBreak=\"0\" merged=\"0\"><{pre}run charPrIDRef=\"{}\"></{pre}run></{pre}p></{pre}subList></{pre}{name}>",
            some_id(), look("paraPrIDRef"), look("id"), look("charPrIDRef")))?;
        let new = places(self.text(0), name)?;
        let p = new.iter().find(|p| self.text(0)[p.a..p.b].contains(&format!("applyPageType=\"{kind}\""))).ok_or(ODD)?;
        let i = self.list(0).iter().position(|q| q.a > p.a && q.b < p.b).ok_or(ODD)?;
        Ok([(i as u32, 0); 2])
    }

    /// 쪽 번호를 `bottom-center` 같은 곳에 둔다. 빈 글이면 뺀다. 문단의 수는 그대로다.
    pub(super) fn number(&mut self, to: &str) -> Res<()> {
        for s in 0..self.parts.len() {
            self.take(&self.parts[s].clone())?;
            let mut t = self.text(s as u32).to_string();
            for p in places(&t, "ctrl")?.into_iter().rev() {
                let mut n = tree(&t[p.a..p.b])?.pop().ok_or(ODD)?;
                if n.c("pageNum").is_none() { continue }
                n.kids.retain(|k| k.name() != "pageNum");
                let mut o = String::new();
                if n.kids.iter().any(|k| !k.name().is_empty()) { n.write(&mut o) }
                t.replace_range(p.a..p.b, &o);
            }
            self.pkg.parts.insert(self.parts[s].clone(), t);
            self.count(s)?;
        }
        if to.is_empty() { return Ok(()) }
        let pos = to.to_uppercase().replace('-', "_");
        if !["TOP_LEFT", "TOP_CENTER", "TOP_RIGHT", "BOTTOM_LEFT", "BOTTOM_CENTER", "BOTTOM_RIGHT"].contains(&pos.as_str()) { return Err(ODD.into()) }
        let pre = self.pre0()?;
        self.plant(&format!("<{pre}pageNum pos=\"{pos}\" formatType=\"DIGIT\" sideChar=\"\"/>"))
    }

    /// 커서 자리에 쪽마다 바뀌는 번호를 넣는다: `PAGE`, `NUMPAGES`
    pub(super) fn field(&mut self, at: [Pos; 2], what: &str) -> Res<Pos> {
        let kind = match what { "PAGE" => "PAGE", "NUMPAGES" => "TOTAL_PAGE", _ => return Err(ODD.into()) };
        let (no, off) = self.replace(at, "", &Value::Null)?;
        self.count((no >> SEC) as usize)?;
        let mut p = self.para(no)?;
        let pre = p.pre();
        p.put(off, "\u{fffc}", false, None);
        let mut n = 0;
        let b = p.bits.iter_mut().find(|b| { n += b.size; b.size > 0 && n > off }).ok_or(ODD)?;
        (b.t, b.node) = (None, node(&format!("<{pre}ctrl><{pre}autoNum num=\"1\" numType=\"{kind}\"><{pre}autoNumFormat type=\"DIGIT\" userChar=\"\" prefixChar=\"\" suffixChar=\"\" supscript=\"0\"/></{pre}autoNum></{pre}ctrl>")));
        let spot = self.place(no)?;
        self.swap(no >> SEC, spot.a, spot.b, vec![p.node()]);
        Ok((no, off + 1))
    }
}
