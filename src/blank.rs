//! 새 문서의 빈 파일. Office와 한글이 새 문서에 쓰는 용지와 글꼴을 따른다.

use crate::ooxml::{esc, Res};
use std::io::{Cursor, Write};

const TOP: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const FONT: &str = "맑은 고딕";

pub fn file(ext: &str) -> Res<Vec<u8>> {
    match ext {
        "docx" => zip(docx()),
        "xlsx" => zip(xlsx()),
        "pptx" => zip(pptx()),
        "hwpx" => zip(hwpx()),
        _ => Err(format!("새로 만들 수 없는 형식입니다: .{ext}")),
    }
}

type Part = (String, String);

fn zip(parts: Vec<Part>) -> Res<Vec<u8>> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in parts {
        // 한글은 맨 앞의 mimetype이 눌리지 않아야 제 파일로 안다.
        let how = if name == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        z.start_file(name, zip::write::SimpleFileOptions::default().compression_method(how)).map_err(|e| e.to_string())?;
        z.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// 차례대로 rId1, rId2, …
fn rels(list: &[(&str, &str)]) -> String {
    let l: String = list.iter().enumerate().map(|(i, (kind, to))| format!(r#"<Relationship Id="rId{}" Type="{OFFICE}/{kind}" Target="{to}"/>"#, i + 1)).collect();
    format!(r#"{TOP}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{l}</Relationships>"#)
}

/// `list`: (파트, 종류). 종류는 앞뒤의 같은 말을 뺀 것이다.
fn types(list: &[(&str, &str)]) -> String {
    let l: String = list.iter().map(|(p, t)| format!(r#"<Override PartName="/{p}" ContentType="application/vnd.openxmlformats-officedocument.{t}+xml"/>"#)).collect();
    format!(r#"{TOP}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{l}</Types>"#)
}

fn own(l: Vec<(&str, String)>) -> Vec<Part> { l.into_iter().map(|(n, t)| (n.into(), t)).collect() }

fn theme() -> String {
    let colors: String = [("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "4472C4"), ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")]
        .iter().map(|(n, c)| format!(r#"<a:{n}><a:srgbClr val="{c}"/></a:{n}>"#)).collect();
    let font = |n: &str| format!(r#"<a:{n}><a:latin typeface="{FONT}"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hang" typeface="{FONT}"/></a:{n}>"#);
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let line: String = [6350, 12700, 19050].iter().map(|w| format!(r#"<a:ln w="{w}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#)).collect();
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(r#"{TOP}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>{colors}</a:clrScheme><a:fontScheme name="Office">{}{}</a:fontScheme><a:fmtScheme name="Office"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{line}</a:lnStyleLst><a:effectStyleLst>{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#, font("majorFont"), font("minorFont"))
}

fn docx() -> Vec<Part> {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    own(vec![
        ("[Content_Types].xml", types(&[("word/document.xml", "wordprocessingml.document.main"), ("word/styles.xml", "wordprocessingml.styles"), ("word/settings.xml", "wordprocessingml.settings"), ("word/theme/theme1.xml", "theme")])),
        ("_rels/.rels", rels(&[("officeDocument", "word/document.xml")])),
        ("word/_rels/document.xml.rels", rels(&[("styles", "styles.xml"), ("settings", "settings.xml"), ("theme", "theme/theme1.xml")])),
        ("word/document.xml", format!(r#"{TOP}<w:document {w} xmlns:r="{OFFICE}"><w:body><w:p/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1701" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/><w:cols w:space="425"/><w:docGrid w:linePitch="360"/></w:sectPr></w:body></w:document>"#)),
        ("word/styles.xml", format!(r#"{TOP}<w:styles {w}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/><w:kern w:val="2"/><w:sz w:val="20"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:eastAsia="ko-KR" w:bidi="ar-SA"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/><w:jc w:val="both"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/><w:qFormat/><w:pPr><w:widowControl w:val="0"/><w:wordWrap w:val="0"/><w:autoSpaceDE w:val="0"/><w:autoSpaceDN w:val="0"/></w:pPr></w:style><w:style w:type="character" w:default="1" w:styleId="a0"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/><w:unhideWhenUsed/></w:style><w:style w:type="table" w:default="1" w:styleId="a1"><w:name w:val="Normal Table"/><w:uiPriority w:val="99"/><w:semiHidden/><w:unhideWhenUsed/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style><w:style w:type="numbering" w:default="1" w:styleId="a2"><w:name w:val="No List"/><w:uiPriority w:val="99"/><w:semiHidden/><w:unhideWhenUsed/></w:style></w:styles>"#)),
        // 이 값이 없으면 Word가 옛 문서로 보고 호환 모드로 연다.
        ("word/settings.xml", format!(r#"{TOP}<w:settings {w}><w:defaultTabStop w:val="800"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat><w:themeFontLang w:val="en-US" w:eastAsia="ko-KR"/></w:settings>"#)),
        ("word/theme/theme1.xml", theme()),
    ])
}

fn xlsx() -> Vec<Part> {
    let x = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    own(vec![
        ("[Content_Types].xml", types(&[("xl/workbook.xml", "spreadsheetml.sheet.main"), ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"), ("xl/styles.xml", "spreadsheetml.styles"), ("xl/theme/theme1.xml", "theme")])),
        ("_rels/.rels", rels(&[("officeDocument", "xl/workbook.xml")])),
        ("xl/_rels/workbook.xml.rels", rels(&[("worksheet", "worksheets/sheet1.xml"), ("styles", "styles.xml"), ("theme", "theme/theme1.xml")])),
        ("xl/workbook.xml", format!(r#"{TOP}<workbook {x} xmlns:r="{OFFICE}"><bookViews><workbookView xWindow="0" yWindow="0" windowWidth="28800" windowHeight="12000"/></bookViews><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/worksheets/sheet1.xml", format!(r#"{TOP}<worksheet {x}><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="16.5"/><sheetData/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#)),
        ("xl/styles.xml", format!(r#"{TOP}<styleSheet {x}><fonts count="1"><font><sz val="11"/><color theme="1"/><name val="{FONT}"/><family val="2"/><charset val="129"/><scheme val="minor"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment vertical="center"/></xf></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"><alignment vertical="center"/></xf></cellXfs><cellStyles count="1"><cellStyle name="표준" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/><tableStyles count="0" defaultTableStyle="TableStyleMedium2" defaultPivotStyle="PivotStyleLight16"/></styleSheet>"#)),
        ("xl/theme/theme1.xml", theme()),
    ])
}

/// 글이 들어갈 자리: (이름, 종류와 번호, 자리, 안내하는 말, 글 모양)
type Seat = (&'static str, &'static str, Option<[u32; 4]>, &'static str, &'static str);

fn tree(seats: &[Seat]) -> String {
    let l: String = seats.iter().enumerate().map(|(i, (name, ph, at, say, look))| {
        let at = at.map_or(String::new(), |[x, y, w, h]| format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#));
        let said = if say.is_empty() { r#"<a:endParaRPr lang="ko-KR"/>"#.into() } else { format!(r#"<a:r><a:rPr lang="ko-KR"/><a:t>{say}</a:t></a:r>"#) };
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{at}</p:spPr><p:txBody>{look}<a:p>{said}</a:p></p:txBody></p:sp>"#, i + 2)
    }).collect();
    format!(r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{l}</p:spTree>"#)
}

fn pptx() -> Vec<Part> {
    let p = format!(r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{OFFICE}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#);
    const PLAIN: &str = "<a:bodyPr/><a:lstStyle/>";
    const TITLE: &str = "마스터 제목 스타일 편집";
    const BODY: &str = "마스터 텍스트 스타일을 편집하려면 클릭";
    let title: Seat = ("제목 1", r#"type="title""#, None, TITLE, PLAIN);
    let layouts: [(&str, &str, Vec<Seat>); 5] = [
        ("title", "제목 슬라이드", vec![
            ("제목 1", r#"type="ctrTitle""#, Some([1524000, 1122363, 9144000, 2387600]), TITLE, r#"<a:bodyPr anchor="b"/><a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="6000"/></a:lvl1pPr></a:lstStyle>"#),
            ("부제목 2", r#"type="subTitle" idx="1""#, Some([1524000, 3602038, 9144000, 1655762]), "클릭하여 마스터 부제목 스타일 편집", r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr sz="2400"/></a:lvl1pPr></a:lstStyle>"#),
        ]),
        ("obj", "제목 및 내용", vec![title, ("내용 개체 틀 2", r#"idx="1""#, None, BODY, PLAIN)]),
        ("twoObj", "콘텐츠 2개", vec![title, ("내용 개체 틀 2", r#"sz="half" idx="1""#, Some([838200, 1825625, 5181600, 4351338]), BODY, PLAIN), ("내용 개체 틀 3", r#"sz="half" idx="2""#, Some([6172200, 1825625, 5181600, 4351338]), BODY, PLAIN)]),
        ("titleOnly", "제목만", vec![title]),
        ("blank", "빈 화면", vec![]),
    ];
    let n = layouts.len();
    let master = tree(&[
        ("제목 개체 틀 1", r#"type="title""#, Some([838200, 365125, 10515600, 1325563]), TITLE, r#"<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="ctr"><a:normAutofit/></a:bodyPr><a:lstStyle/>"#),
        ("텍스트 개체 틀 2", r#"type="body" idx="1""#, Some([838200, 1825625, 10515600, 4351338]), BODY, r#"<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"><a:normAutofit/></a:bodyPr><a:lstStyle/>"#),
    ]).replace("</p:spPr>", r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>"#);
    let font = |f: &str, size: u32| format!(r#"<a:defRPr sz="{size}" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+{f}-lt"/><a:ea typeface="+{f}-ea"/><a:cs typeface="+{f}-cs"/></a:defRPr>"#);
    let levels: String = [2800, 2400, 2000, 1800, 1800, 1800, 1800, 1800, 1800].iter().enumerate().map(|(i, s)| format!(r#"<a:lvl{0}pPr marL="{1}" indent="-228600" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="1" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPts val="{2}"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="•"/>{3}</a:lvl{0}pPr>"#, i + 1, 228600 + i * 457200, if i == 0 { 1000 } else { 500 }, font("mn", *s))).collect();
    let other: String = (0..9).map(|i| format!(r#"<a:lvl{0}pPr marL="{1}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="1" hangingPunct="1">{2}</a:lvl{0}pPr>"#, i + 1, i * 457200, font("mn", 1800))).collect();
    let ids: String = (0..n).map(|i| format!(r#"<p:sldLayoutId id="{}" r:id="rId{}"/>"#, 2147483649u32 + i as u32, i + 1)).collect();
    let files: Vec<String> = (1..=n).map(|i| format!("ppt/slideLayouts/slideLayout{i}.xml")).collect();
    let mut kinds = vec![("ppt/presentation.xml", "presentationml.presentation.main"), ("ppt/slideMasters/slideMaster1.xml", "presentationml.slideMaster"), ("ppt/slides/slide1.xml", "presentationml.slide"), ("ppt/theme/theme1.xml", "theme")];
    kinds.extend(files.iter().map(|f| (f.as_str(), "presentationml.slideLayout")));
    let near: Vec<String> = (1..=n).map(|i| format!("../slideLayouts/slideLayout{i}.xml")).collect();
    let mut links: Vec<_> = near.iter().map(|f| ("slideLayout", f.as_str())).collect();
    links.push(("theme", "../theme/theme1.xml"));
    let first = tree(&[("제목 1", r#"type="ctrTitle""#, None, "", PLAIN), ("부제목 2", r#"type="subTitle" idx="1""#, None, "", PLAIN)]);
    let map = "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>";
    let mut out = own(vec![
        ("[Content_Types].xml", types(&kinds)),
        ("_rels/.rels", rels(&[("officeDocument", "ppt/presentation.xml")])),
        ("ppt/_rels/presentation.xml.rels", rels(&[("slideMaster", "slideMasters/slideMaster1.xml"), ("slide", "slides/slide1.xml"), ("theme", "theme/theme1.xml")])),
        ("ppt/presentation.xml", format!(r#"{TOP}<p:presentation {p} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle>{other}</p:defaultTextStyle></p:presentation>"#)),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&links)),
        ("ppt/slideMasters/slideMaster1.xml", format!(r#"{TOP}<p:sldMaster {p}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>{master}</p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst>{ids}</p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="1" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPct val="0"/></a:spcBef><a:buNone/>{}</a:lvl1pPr></p:titleStyle><p:bodyStyle>{levels}</p:bodyStyle><p:otherStyle>{other}</p:otherStyle></p:txStyles></p:sldMaster>"#, font("mj", 4400))),
        ("ppt/slides/_rels/slide1.xml.rels", rels(&[("slideLayout", "../slideLayouts/slideLayout1.xml")])),
        ("ppt/slides/slide1.xml", format!(r#"{TOP}<p:sld {p}><p:cSld>{first}</p:cSld>{map}</p:sld>"#)),
        ("ppt/theme/theme1.xml", theme()),
    ]);
    for (f, (kind, name, seats)) in files.iter().zip(&layouts) {
        out.push((crate::ooxml::rels_path(f), rels(&[("slideMaster", "../slideMasters/slideMaster1.xml")])));
        out.push((f.clone(), format!(r#"{TOP}<p:sldLayout {p} type="{kind}" preserve="1"><p:cSld name="{}">{}</p:cSld>{map}</p:sldLayout>"#, esc(name), tree(seats))));
    }
    out
}

fn hwpx() -> Vec<Part> {
    const HOST: &str = "http://www.hancom.co.kr/hwpml";
    let ns = [("ha", "2011/app"), ("hp", "2011/paragraph"), ("hp10", "2016/paragraph"), ("hs", "2011/section"), ("hc", "2011/core"), ("hh", "2011/head"), ("hhs", "2011/history"), ("hm", "2011/master-page")].map(|(k, v)| format!(r#"xmlns:{k}="{HOST}/{v}""#)).join(" ");
    let ns = format!(r#"{ns} xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf/""#);
    let langs = ["HANGUL", "LATIN", "HANJA", "JAPANESE", "OTHER", "SYMBOL", "USER"];
    let seven = |tag: &str, v: i32| format!("<hh:{tag} {}/>", langs.map(|l| format!(r#"{}="{v}""#, l.to_lowercase())).join(" "));
    let fonts: String = langs.map(|l| format!(r#"<hh:fontface lang="{l}" fontCnt="2"><hh:font id="0" face="함초롬돋움" type="TTF" isEmbedded="0"/><hh:font id="1" face="함초롬바탕" type="TTF" isEmbedded="0"/></hh:fontface>"#)).concat();
    let none = ["left", "right", "top", "bottom"].map(|s| format!(r##"<hh:{s}Border type="NONE" width="0.1 mm" color="#000000"/>"##)).concat();
    let border = |id: u32, fill: &str| format!(r##"<hh:borderFill id="{id}" threeD="0" shadow="0" centerLine="NONE" breakCellSeparateLine="0"><hh:slash type="NONE" Crooked="0" isCounter="0"/><hh:backSlash type="NONE" Crooked="0" isCounter="0"/>{none}<hh:diagonal type="SOLID" width="0.1 mm" color="#000000"/>{fill}</hh:borderFill>"##);
    let borders = border(1, "") + &border(2, r##"<hc:fillBrush><hc:winBrush faceColor="none" hatchColor="#999999" alpha="0"/></hc:fillBrush>"##);
    // 0은 본문, 1은 쪽 번호와 머리말
    let chars: String = [(1000, 1), (900, 0)].iter().enumerate().map(|(i, (h, f))| format!(r##"<hh:charPr id="{i}" height="{h}" textColor="#000000" shadeColor="none" useFontSpace="0" useKerning="0" symMark="NONE" borderFillIDRef="2">{}{}{}{}{}<hh:underline type="NONE" shape="SOLID" color="#000000"/><hh:strikeout shape="NONE" color="#000000"/><hh:outline type="NONE"/><hh:shadow type="NONE" color="#C0C0C0" offsetX="10" offsetY="10"/></hh:charPr>"##, seven("fontRef", *f), seven("ratio", 100), seven("spacing", 0), seven("relSz", 100), seven("offset", 0))).collect();
    // 0은 바탕글, 1은 본문, 2부터는 개요 1~7. 개요는 한 단계마다 1000씩 들어간다.
    let para = |i: u32| {
        let (left, head) = match i { 0 => (0, r#"type="NONE" idRef="0" level="0""#.to_string()), 1 => (1500, r#"type="NONE" idRef="0" level="0""#.into()), i => ((i - 1) * 1000, format!(r#"type="OUTLINE" idRef="0" level="{}""#, i - 2)) };
        let at = [("intent", 0), ("left", left), ("right", 0), ("prev", 0), ("next", 0)].map(|(k, v)| format!(r#"<hc:{k} value="{v}" unit="HWPUNIT"/>"#)).concat();
        format!(r#"<hh:paraPr id="{i}" tabPrIDRef="{}" condense="0" fontLineHeight="0" snapToGrid="1" suppressLineNumbers="0" checked="0"><hh:align horizontal="JUSTIFY" vertical="BASELINE"/><hh:heading {head}/><hh:breakSetting breakLatinWord="KEEP_WORD" breakNonLatinWord="BREAK_WORD" widowOrphan="0" keepWithNext="0" keepLines="0" pageBreakBefore="0" lineWrap="BREAK"/><hh:autoSpacing eAsianEng="0" eAsianNum="0"/><hh:margin>{at}</hh:margin><hh:lineSpacing type="PERCENT" value="160" unit="HWPUNIT"/><hh:border borderFillIDRef="2" offsetLeft="0" offsetRight="0" offsetTop="0" offsetBottom="0" connect="0" ignoreMargin="0"/></hh:paraPr>"#, (i > 1) as u8)
    };
    let paras: String = (0..9).map(para).collect();
    let styles: String = (0..9).map(|i| {
        let (name, eng) = match i { 0 => ("바탕글".into(), "Normal".into()), 1 => ("본문".into(), "Body".into()), i => (format!("개요 {}", i - 1), format!("Outline {}", i - 1)) };
        format!(r#"<hh:style id="{i}" type="PARA" name="{name}" engName="{eng}" paraPrIDRef="{i}" charPrIDRef="0" nextStyleIDRef="{i}" langID="1042" lockForm="0"/>"#)
    }).collect();
    let heads: String = [("DIGIT", "^1."), ("HANGUL_SYLLABLE", "^2."), ("DIGIT", "^3)"), ("HANGUL_SYLLABLE", "^4)"), ("DIGIT", "(^5)"), ("HANGUL_SYLLABLE", "(^6)"), ("CIRCLED_DIGIT", "^7")].iter().enumerate()
        .map(|(i, (f, t))| format!(r#"<hh:paraHead start="1" level="{}" align="LEFT" useInstWidth="1" autoIndent="1" widthAdjust="0" textOffsetType="PERCENT" textOffset="50" numFormat="{f}" charPrIDRef="4294967295" checkable="0">{t}</hh:paraHead>"#, i + 1)).collect();
    let note = |tag: &str, length: &str, between: u32, place: &str| format!(r##"<hp:{tag}><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="{length}" type="SOLID" width="0.12 mm" color="#000000"/><hp:noteSpacing betweenNotes="{between}" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="{place}" beneathText="0"/></hp:{tag}>"##);
    let edges = ["BOTH", "EVEN", "ODD"].map(|t| format!(r#"<hp:pageBorderFill type="{t}" borderFillIDRef="1" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER"><hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill>"#)).concat();
    let foot = note("footNotePr", "-1", 283, "EACH_COLUMN") + &note("endNotePr", "14692344", 0, "END_OF_DOCUMENT");
    own(vec![
        ("mimetype", "application/hwp+zip".into()),
        ("version.xml", format!(r#"{TOP}<hv:HCFVersion xmlns:hv="{HOST}/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="1" buildNumber="0" os="1" xmlVersion="1.5" application="BetterMS" appVersion="{}"/>"#, env!("CARGO_PKG_VERSION"))),
        ("META-INF/container.xml", format!(r#"{TOP}<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf"><ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></ocf:rootfiles></ocf:container>"#)),
        ("META-INF/manifest.xml", format!(r#"{TOP}<odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>"#)),
        ("settings.xml", format!(r#"{TOP}<ha:HWPApplicationSetting xmlns:ha="{HOST}/2011/app"><ha:CaretPosition listIDRef="0" paraIDRef="0" pos="0"/></ha:HWPApplicationSetting>"#)),
        ("Contents/content.hpf", format!(r#"{TOP}<opf:package {ns} version="" unique-identifier="" id=""><opf:metadata><opf:title/><opf:language>ko</opf:language></opf:metadata><opf:manifest><opf:item id="header" href="Contents/header.xml" media-type="application/xml"/><opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/><opf:item id="settings" href="settings.xml" media-type="application/xml"/></opf:manifest><opf:spine><opf:itemref idref="header" linear="yes"/><opf:itemref idref="section0" linear="yes"/></opf:spine></opf:package>"#)),
        ("Contents/header.xml", format!(r#"{TOP}<hh:head {ns} version="1.5" secCnt="1"><hh:beginNum page="1" footnote="1" endnote="1" pic="1" tbl="1" equation="1"/><hh:refList><hh:fontfaces itemCnt="7">{fonts}</hh:fontfaces><hh:borderFills itemCnt="2">{borders}</hh:borderFills><hh:charProperties itemCnt="2">{chars}</hh:charProperties><hh:tabProperties itemCnt="2"><hh:tabPr id="0" autoTabLeft="0" autoTabRight="0"/><hh:tabPr id="1" autoTabLeft="1" autoTabRight="0"/></hh:tabProperties><hh:numberings itemCnt="1"><hh:numbering id="1" start="0">{heads}</hh:numbering></hh:numberings><hh:paraProperties itemCnt="9">{paras}</hh:paraProperties><hh:styles itemCnt="9">{styles}</hh:styles></hh:refList><hh:compatibleDocument targetProgram="HWP201X"><hh:layoutCompatibility/></hh:compatibleDocument><hh:docOption><hh:linkinfo path="" pageInherit="0" footnoteInherit="0"/></hh:docOption></hh:head>"#)),
        ("Contents/section0.xml", format!(r#"{TOP}<hs:sec {ns}><hp:p id="0" paraPrIDRef="0" styleIDRef="0" pageBreak="0" columnBreak="0" merged="0"><hp:run charPrIDRef="0"><hp:secPr id="" textDirection="HORIZONTAL" spaceColumns="1134" tabStop="8000" tabStopVal="4000" tabStopUnit="HWPUNIT" outlineShapeIDRef="1" memoShapeIDRef="0" textVerticalWidthHead="0" masterPageCnt="0"><hp:grid lineGrid="0" charGrid="0" wonggojiFormat="0"/><hp:startNum pageStartsOn="BOTH" page="0" pic="0" tbl="0" equation="0"/><hp:visibility hideFirstHeader="0" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL" hideFirstPageNum="0" hideFirstEmptyLine="0" showLineNumber="0"/><hp:lineNumberShape restartType="0" countBy="0" distance="0" startNumber="0"/><hp:pagePr landscape="WIDELY" width="59528" height="84186" gutterType="LEFT_ONLY"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr>{foot}{edges}</hp:secPr><hp:ctrl><hp:colPr id="" type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl></hp:run><hp:run charPrIDRef="0"><hp:t/></hp:run></hp:p></hs:sec>"#)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    #[test]
    fn new_files_open_and_save() {
        // BLANK=폴더 로 만든 파일을 남겨 규격 검사기에 넣는다.
        let keep = std::env::var("BLANK").ok();
        let dir = keep.clone().map_or(std::env::temp_dir().join(format!("betterms-blank-{}", std::process::id())), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        let ask = |to: &str, v: Value| -> Value { serde_json::from_slice(&crate::handle(to, v.to_string().as_bytes()).body).unwrap() };
        for (ext, edit) in [
            ("docx", json!({ "at": [[0, 0], [0, 0]], "text": "새 글" })),
            ("hwpx", json!({ "at": [[0, 0], [0, 0]], "text": "새 글" })),
            ("xlsx", json!({ "sheet": 0, "cells": [[0, 0, "새 글"]] })),
            ("pptx", json!({ "slide": 0, "at": [[0, 0], [0, 0]], "text": "새 글" })),
        ] {
            let name = format!("새 문서.{ext}");
            let d = ask("/api/open", json!({ "path": name, "blank": true, "seats": true }));
            assert_eq!((&d["name"], &d["stamp"]), (&json!(name), &Value::Null));
            let to = dir.join(&name);
            ask("/api/save", json!({ "id": d["id"], "path": dir.join(format!("빈.{ext}")) }));
            let r = ask("/api/edit", { let mut e = edit; e["id"] = d["id"].clone(); e });
            assert_eq!(r["dirty"], true, "{r}");
            assert!(ask("/api/save", json!({ "id": d["id"], "path": to }))["stamp"].is_array());
            let mut again = ask("/api/open", json!({ "path": to, "seats": true })).to_string();
            if ext == "xlsx" { again = String::from_utf8_lossy(&crate::handle("/api/sheet", json!({ "id": serde_json::from_str::<Value>(&again).unwrap()["id"], "sheet": 0 }).to_string().as_bytes()).body).into_owned() }
            assert!(again.contains("새 글"), "{ext}: {again}");
        }
        if keep.is_none() { std::fs::remove_dir_all(dir).unwrap() }
    }

    #[test]
    fn pictures_sit_in_the_text() {
        let keep = std::env::var("BLANK").ok();
        let dir = keep.clone().map_or(std::env::temp_dir().join(format!("betterms-pic-{}", std::process::id())), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        let ask = |to: &str, v: Value| -> Value { serde_json::from_slice(&crate::handle(to, v.to_string().as_bytes()).body).unwrap() };
        let png = dir.join("p.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
        for ext in ["docx", "hwpx"] {
            let id = ask("/api/open", json!({ "path": format!("새 문서.{ext}"), "blank": true, "seats": true }))["id"].clone();
            let edit = |v: Value| { let mut v = v; v["id"] = id.clone(); ask("/api/edit", v) };
            edit(json!({ "at": [[0, 0], [0, 0]], "text": "가다나" }));
            // 고른 글을 바꾸고, 쪽보다 크면 줄인다.
            let pic = |at: Value, size: Value| edit(json!({ "at": at, "pic": png, "size": size }));
            assert_eq!(pic(json!([[0, 1], [0, 2]]), json!([100, 50]))["at"], json!([[0, 2], [0, 2]]));
            assert_eq!(pic(json!([[0, 3], [0, 3]]), json!([1000, 4000]))["at"], json!([[0, 4], [0, 4]]));
            let look = |name: &str| {
                let to = dir.join(format!("{name}.{ext}"));
                ask("/api/save", json!({ "id": id, "path": to, "copy": true }));
                let t = ask("/api/open", json!({ "path": to, "seats": true })).to_string();
                let z = zip::ZipArchive::new(std::fs::File::open(&to).unwrap()).unwrap();
                (t, z.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.ends_with(".png"))).count())
            };
            let (t, n) = look("그림");
            assert_eq!((t.matches("class=\\\"im\\\"").count(), n), (2, 2), "{t}");
            assert!(t.contains("data-o=\\\"0,1,1\\\"") && t.contains("width:100"), "{t}");
            // 되돌린 그림은 파일에 남지 않는다.
            for _ in 0..2 { ask("/api/undo", json!({ "id": id })); }
            assert_eq!((look("되돌림").0.matches("class=\\\"im\\\"").count(), look("되돌림").1), (0, 0));
            for _ in 0..2 { ask("/api/undo", json!({ "id": id, "again": true })); }
            assert_eq!(look("다시").1, 2);
            // 크기를 바꿔도 고른 채다. 그림이 아니면 고치지 않는다.
            let at = json!([[0, 1], [0, 2]]);
            assert_eq!(edit(json!({ "at": at, "grow": [200, 80] }))["at"], at);
            assert!(look("키움").0.contains("width:200") && look("키움").0.contains("height:80"), "{}", look("키움").0);
            assert!(edit(json!({ "at": [[0, 0], [0, 1]], "grow": [200, 80] }))["error"].is_string());
            assert!(edit(json!({ "at": [[0, 0], [0, 0]], "pic": dir.join("없음"), "size": [1, 1] }))["error"].is_string());
        }
        if keep.is_none() { std::fs::remove_dir_all(dir).unwrap() }
    }

    #[test]
    fn links_come_and_go() {
        let keep = std::env::var("BLANK").ok();
        let dir = keep.clone().map_or(std::env::temp_dir().join(format!("betterms-link-{}", std::process::id())), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        let ask = |to: &str, v: Value| -> Value { serde_json::from_slice(&crate::handle(to, v.to_string().as_bytes()).body).unwrap() };
        for ext in ["docx", "hwpx", "pptx"] {
            let id = ask("/api/open", json!({ "path": format!("새 문서.{ext}"), "blank": true, "seats": true }))["id"].clone();
            let edit = |v: Value| { let mut v = v; v["id"] = id.clone(); ask("/api/edit", v) };
            // 링크마다 (주소, 글)
            let look = |name: &str| -> Vec<(String, String)> {
                let to = dir.join(format!("{name}.{ext}"));
                ask("/api/save", json!({ "id": id, "path": to, "copy": true }));
                let t = ask("/api/open", json!({ "path": to, "seats": true })).to_string().replace("\\\"", "\"");
                t.split("<a ").skip(1).map(|a| (a.split("href=\"").nth(1).unwrap().split('"').next().unwrap().into(), { let mut o = String::new(); let mut on = false; for c in a.split("</a>").next().unwrap().chars() { match c { '>' => on = true, '<' => on = false, c if on => o.push(c), _ => {} } } o })).collect()
            };
            let one = |u: &str, t: &str| vec![(u.to_string(), t.to_string())];
            edit(json!({ "at": [[0, 0], [0, 0]], "text": "가나다라" }));
            let at = edit(json!({ "at": [[0, 1], [0, 3]], "link": "a.kr/?x=1;2&y" }))["at"].clone();
            assert_eq!(look("걸기"), one("https://a.kr/?x=1;2&amp;y", "나다"), "{ext}");
            // 고치면 앞의 주소는 파일에 남지 않는다.
            let at = edit(json!({ "at": at, "link": "me@b.kr" }))["at"].clone();
            assert_eq!(look("고치기"), one("mailto:me@b.kr", "나다"), "{ext}");
            let z = std::fs::File::open(dir.join(format!("고치기.{ext}"))).unwrap();
            let mut z = zip::ZipArchive::new(z).unwrap();
            for i in 0..z.len() { let mut t = vec![]; std::io::Read::read_to_end(&mut z.by_index(i).unwrap(), &mut t).unwrap(); assert!(!String::from_utf8_lossy(&t).contains("a.kr/"), "{ext}") }
            for bad in ["javascript:alert(1)", "file:///c:/a.exe", "\\\\host\\a", "a b", ""] { assert!(edit(json!({ "at": at, "link": bad }))["error"].is_string(), "{ext} {bad}") }
            let at = edit(json!({ "at": at, "link": null }))["at"].clone();
            assert_eq!((look("빼기"), &at), (vec![], &json!([[0, 1], [0, 3]])), "{ext}");
            ask("/api/undo", json!({ "id": id }));
            assert_eq!(look("되돌림").len(), 1, "{ext}");
            ask("/api/undo", json!({ "id": id, "again": true }));
            // 고른 글이 없으면 주소가 글이 되고, 이어 쓴 글은 링크가 아니다.
            let at = edit(json!({ "at": [[0, 4], [0, 4]], "link": "http://c.kr" }))["at"].clone();
            edit(json!({ "at": at, "text": "마" }));
            assert_eq!(look("새로"), one("http://c.kr", "http://c.kr"), "{ext}");
        }
        if keep.is_none() { std::fs::remove_dir_all(dir).unwrap() }
    }
}
