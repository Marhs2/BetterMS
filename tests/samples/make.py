"""샘플 문서 생성기. pip install python-docx openpyxl python-pptx pillow"""
import io, datetime, pathlib
from PIL import Image, ImageDraw

HERE = pathlib.Path(__file__).parent

def picture():
    im = Image.new("RGB", (480, 270), "#dfeaf7"); d = ImageDraw.Draw(im)
    d.polygon([(0, 270), (150, 90), (260, 220), (350, 130), (480, 270)], fill="#1f5fd0"); d.ellipse((370, 30, 430, 90), fill="#f2b33d")
    b = io.BytesIO(); im.save(b, "PNG"); b.seek(0); return b

def docx():
    from docx import Document
    from docx.shared import Pt, Cm, RGBColor
    from docx.enum.text import WD_ALIGN_PARAGRAPH, WD_TAB_ALIGNMENT, WD_TAB_LEADER
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn
    d = Document()
    st = d.styles["Normal"]; st.font.name = "맑은 고딕"; st.font.size = Pt(10.5)
    st.element.rPr.rFonts.set(qn("w:eastAsia"), "맑은 고딕")
    s = d.sections[0]; s.page_width, s.page_height = Cm(21), Cm(29.7)
    s.header.paragraphs[0].text = "2026년 하반기 운영 보고"
    f = s.footer.paragraphs[0]; f.alignment = WD_ALIGN_PARAGRAPH.CENTER
    def field(p, instr):
        for t, x in (("begin", None), (None, instr), ("separate", None), ("txt", "9"), ("end", None)):
            r = p.add_run()._r
            if t == "txt": e = OxmlElement("w:t"); e.text = x
            elif t: e = OxmlElement("w:fldChar"); e.set(qn("w:fldCharType"), t)
            else: e = OxmlElement("w:instrText"); e.text = x
            r.append(e)
    field(f, "PAGE"); f.add_run(" / "); field(f, "NUMPAGES")
    d.add_heading("하반기 운영 보고서", 0)
    p = d.add_paragraph("이 문서는 "); p.add_run("굵게").bold = True; p.add_run(", "); p.add_run("기울임").italic = True
    p.add_run(", "); r = p.add_run("빨간 밑줄"); r.underline = True; r.font.color.rgb = RGBColor(0xC0, 0, 0)
    p.add_run(" 서식과 H"); r = p.add_run("2"); r.font.subscript = True; p.add_run("O, x"); r = p.add_run("2"); r.font.superscript = True; p.add_run(" 를 담고 있다.")
    for t, n in (("1. 개요", 1), ("2. 분기별 실적", 2), ("3. 다음 단계", 4)):
        p = d.add_paragraph(t + "\t" + str(n)); p.paragraph_format.tab_stops.add_tab_stop(Cm(14.6), WD_TAB_ALIGNMENT.RIGHT, WD_TAB_LEADER.DOTS)
    d.add_heading("개요", 1)
    body = "창고 세 곳의 입출고 기록을 하나로 합치면서 재고 차이를 찾는 데 걸리던 시간이 줄었다. 이전에는 지점마다 다른 양식을 썼기 때문에 월말마다 담당자가 숫자를 옮겨 적어야 했다. 지금은 같은 표를 함께 쓴다. "
    for i in range(4): d.add_paragraph(body * 3).alignment = WD_ALIGN_PARAGRAPH.JUSTIFY
    for t in ("입고 기록 통합", "출고 승인 절차 정리", "월말 점검 자동화"): d.add_paragraph(t, style="List Bullet")
    for t in ("담당자 지정", "양식 배포", "교육"): d.add_paragraph(t, style="List Number")
    d.add_picture(picture(), width=Cm(9)); d.paragraphs[-1].alignment = WD_ALIGN_PARAGRAPH.CENTER
    d.add_heading("분기별 실적", 1)
    t = d.add_table(rows=1, cols=4); t.style = "Light Grid Accent 1"
    for c, x in zip(t.rows[0].cells, ("지점", "3분기", "4분기", "증감")): c.text = x
    for row in (("서울", "1,240", "1,385", "+145"), ("부산", "980", "1,012", "+32"), ("광주", "610", "588", "-22")):
        for c, x in zip(t.add_row().cells, row): c.text = x
    m = d.add_table(rows=3, cols=3); m.style = "Table Grid"
    m.cell(0, 0).merge(m.cell(0, 1)).text = "가로 병합"; m.cell(1, 0).merge(m.cell(2, 0)).text = "세로 병합"; m.cell(2, 2).text = "끝"
    d.add_heading("세부 내용", 2)
    for i in range(9): d.add_paragraph(body * 3)
    d.add_page_break()
    d.add_heading("다음 단계", 1); d.add_paragraph("쪽 나누기 뒤의 문단이다.")
    d.save(HERE / "보고서.docx")

def xlsx():
    from openpyxl import Workbook
    from openpyxl.styles import Font, PatternFill, Alignment, Border, Side
    from openpyxl.chart import BarChart, LineChart, PieChart, Reference
    from openpyxl.worksheet.table import Table, TableStyleInfo
    from openpyxl.formatting.rule import ColorScaleRule, DataBarRule, CellIsRule
    wb = Workbook(); ws = wb.active; ws.title = "매출"
    ws.merge_cells("A1:F1"); ws["A1"] = "2026년 지점별 매출"; ws["A1"].font = Font(name="맑은 고딕", size=16, bold=True, color="FFFFFF")
    ws["A1"].fill = PatternFill("solid", fgColor="0E7A48"); ws["A1"].alignment = Alignment(horizontal="center", vertical="center"); ws.row_dimensions[1].height = 32
    head = ["날짜", "지점", "수량", "단가", "금액", "달성률"]
    thin = Side(style="thin", color="888888")
    for i, h in enumerate(head, 1):
        c = ws.cell(2, i, h); c.font = Font(bold=True); c.fill = PatternFill("solid", fgColor="DDEFE5"); c.border = Border(bottom=thin, top=thin); c.alignment = Alignment(horizontal="center")
    shops = ["서울", "부산", "광주", "대전"]
    for r in range(3, 403):
        q, u = 40 + (r * 37) % 160, 1200 + (r * 53) % 900
        for i, (v, f) in enumerate(((datetime.date(2026, 1, 1) + datetime.timedelta(r - 3), "yyyy-mm-dd"), (shops[r % 4], None), (q, "#,##0"), (u, '"₩"#,##0'), (q * u, '"₩"#,##0'), (q / 160, "0.0%")), 1):
            c = ws.cell(r, i, v)
            if f: c.number_format = f
    ws.freeze_panes = "B3"
    for c, w in zip("ABCDEF", (12.5, 9, 9, 11, 14, 10)): ws.column_dimensions[c].width = w
    ws.conditional_formatting.add("C3:C402", DataBarRule("min", None, "max", None, "63BE7B"))
    ws.conditional_formatting.add("F3:F402", ColorScaleRule(start_type="min", start_color="F8696B", mid_type="percentile", mid_value=50, mid_color="FFEB84", end_type="max", end_color="63BE7B"))
    ws.conditional_formatting.add("E3:E402", CellIsRule(operator="greaterThan", formula=["300000"], font=Font(color="9C0006", bold=True)))
    w2 = wb.create_sheet("분기 요약")
    rows = [("분기", "서울", "부산", "광주"), ("1분기", 420, 310, 180), ("2분기", 515, 295, 240), ("3분기", 480, 360, 265), ("4분기", 610, 402, 251)]
    for r in rows: w2.append(r)
    t = Table(displayName="요약", ref="A1:D5"); t.tableStyleInfo = TableStyleInfo(name="TableStyleMedium7", showRowStripes=True); w2.add_table(t)
    data, cats = Reference(w2, min_col=2, max_col=4, min_row=1, max_row=5), Reference(w2, min_col=1, min_row=2, max_row=5)
    for cls, at, title in ((BarChart, "F1", "분기별 매출"), (LineChart, "F17", "추세")):
        c = cls(); c.title = title; c.add_data(data, titles_from_data=True); c.set_categories(cats); c.height, c.width = 7.5, 14; w2.add_chart(c, at)
    p = PieChart(); p.title = "서울 분기 비중"; p.add_data(Reference(w2, min_col=2, min_row=1, max_row=5), titles_from_data=True); p.set_categories(cats); p.height, p.width = 7.5, 11; w2.add_chart(p, "O1")
    w2["A8"] = "긴 글자는 옆 칸이 비어 있으면 넘쳐서 보인다"; w2["A9"] = "잘리는 긴 글자입니다"; w2["B9"] = 1
    w2["A10"] = "줄바꿈이 켜진 셀은 칸 안에서 줄을 바꾼다"; w2["A10"].alignment = Alignment(wrap_text=True, vertical="top"); w2.row_dimensions[10].height = 66
    w2["A11"] = "=SUM(B2:B5)"
    wb.save(HERE / "매출.xlsx")

def pptx():
    from pptx import Presentation
    from pptx.util import Inches, Pt, Emu
    from pptx.dml.color import RGBColor
    from pptx.enum.shapes import MSO_SHAPE as M, MSO_CONNECTOR
    from pptx.enum.text import PP_ALIGN, MSO_ANCHOR
    from pptx.chart.data import CategoryChartData
    from pptx.enum.chart import XL_CHART_TYPE as X, XL_LEGEND_POSITION
    p = Presentation(); p.slide_width, p.slide_height = Inches(13.333), Inches(7.5)
    blank = p.slide_layouts[6]
    def text(s, x, y, w, h, t, size=20, bold=False, color="222222", align=None):
        b = s.shapes.add_textbox(Inches(x), Inches(y), Inches(w), Inches(h)); f = b.text_frame; f.word_wrap = True; f.text = t
        r = f.paragraphs[0].runs[0]; r.font.size, r.font.bold, r.font.color.rgb = Pt(size), bold, RGBColor.from_string(color)
        if align: f.paragraphs[0].alignment = align
        return b
    s = p.slides.add_slide(blank); f = s.background.fill; f.gradient(); f.gradient_angle = 45
    f.gradient_stops[0].color.rgb, f.gradient_stops[1].color.rgb = RGBColor(0xC4, 0x46, 0x1D), RGBColor(0x5A, 0x1A, 0x2E)
    text(s, 1, 2.6, 11, 1.4, "2027 제품 계획", 54, True, "FFFFFF"); text(s, 1, 4, 11, .8, "제품팀 정기 발표", 24, False, "FFE3D6")
    s = p.slides.add_slide(p.slide_layouts[1]); s.shapes.title.text = "이번 분기에 할 일"
    tf = s.placeholders[1].text_frame; tf.text = "검색 속도 개선"
    for t, l in (("색인 구조 교체", 1), ("응답 시간 측정", 1), ("모바일 화면 정리", 0), ("결제 오류 안내 문구 수정", 0)):
        q = tf.add_paragraph(); q.text, q.level = t, l
    s = p.slides.add_slide(blank); text(s, .6, .4, 12, .8, "도형", 32, True)
    kinds = (M.ROUNDED_RECTANGLE, M.OVAL, M.CHEVRON, M.HEXAGON, M.STAR_5_POINT, M.CLOUD, M.HEART, M.RIGHT_ARROW, M.CAN, M.CUBE, M.DONUT, M.GEAR_6)
    for i, k in enumerate(kinds):
        a = s.shapes.add_shape(k, Inches(.7 + i % 6 * 2.05), Inches(1.5 + i // 6 * 2.1), Inches(1.7), Inches(1.5)); a.fill.solid(); a.fill.fore_color.rgb = RGBColor.from_string(("C4461D", "1F5FD0", "0E7A48")[i % 3]); a.line.fill.background()
        a.text_frame.text = str(i + 1)
    c = s.shapes.add_connector(MSO_CONNECTOR.STRAIGHT, Inches(1), Inches(6.4), Inches(12), Inches(6.4)); c.line.width = Pt(3)
    from lxml import etree
    ln = c.line._get_or_add_ln(); etree.SubElement(ln, "{http://schemas.openxmlformats.org/drawingml/2006/main}tailEnd", type="triangle")
    s = p.slides.add_slide(blank); text(s, .6, .4, 12, .8, "실적", 32, True)
    cd = CategoryChartData(); cd.categories = ["1분기", "2분기", "3분기", "4분기"]; cd.add_series("온라인", (42, 51, 48, 66)); cd.add_series("매장", (31, 29, 36, 40))
    ch = s.shapes.add_chart(X.COLUMN_CLUSTERED, Inches(.6), Inches(1.4), Inches(6), Inches(5.4), cd).chart; ch.has_legend = True; ch.legend.position = XL_LEGEND_POSITION.BOTTOM; ch.legend.include_in_layout = False
    g = CategoryChartData(); g.categories = ["국내", "일본", "미국"]; g.add_series("비중", (.52, .28, .2))
    ch = s.shapes.add_chart(X.DOUGHNUT, Inches(7), Inches(1.4), Inches(5.6), Inches(3), g).chart; ch.plots[0].has_data_labels = True; ch.plots[0].data_labels.show_percentage = True; ch.plots[0].data_labels.show_value = False
    t = s.shapes.add_table(3, 3, Inches(7), Inches(4.7), Inches(5.6), Inches(1.8)).table
    for r, row in enumerate((("지역", "목표", "실적"), ("국내", "100", "112"), ("일본", "60", "54"))):
        for c_, v in enumerate(row): t.cell(r, c_).text = v
    s = p.slides.add_slide(blank); pic = s.shapes.add_picture(picture(), Inches(0), Inches(0), Inches(7.2), Inches(7.5)); pic.crop_left, pic.crop_right = .2, .26
    text(s, 7.8, 2.6, 5, 1, "감사합니다", 44, True); b = text(s, 7.8, 3.8, 5, 1, "질문은 메일로 받습니다", 20); b.rotation = -3
    p.save(HERE / "발표.pptx")

def review():
    """검토.docx: 바뀐 곳, 메모, 각주, 목차, 가로 구역. python-docx가 못 만드는 것이 많아 XML을 직접 적는다."""
    import zipfile
    W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml"'
    kim, lee = 'w:author="김민수" w:date="2026-03-04T15:10:00Z"', 'w:author="이서연" w:date="2026-03-02T09:30:00Z"'
    ids = iter(range(900, 9999))
    r = lambda t, pr="", tag="t": f'<w:r>{f"<w:rPr>{pr}</w:rPr>" if pr else ""}<w:{tag} xml:space="preserve">{t}</w:{tag}></w:r>'
    ins = lambda t, who=kim, tag="ins": f'<w:{tag} w:id="{next(ids)}" {who}>{r(t)}</w:{tag}>'
    cut = lambda t, who=kim, tag="del": f'<w:{tag} w:id="{next(ids)}" {who}>{r(t, tag="delText")}</w:{tag}>'
    p = lambda body, style="", pr="", mark="": f'<w:p><w:pPr>{f'<w:pStyle w:val="{style}"/>' if style else ""}{pr}{f"<w:rPr>{mark}</w:rPr>" if mark else ""}</w:pPr>{body}</w:p>'
    num = '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>'
    gone = lambda who=lee: f'<w:del w:id="{next(ids)}" {who}/>'
    open_, shut = lambda i: f'<w:commentRangeStart w:id="{i}"/>', lambda i: f'<w:commentRangeEnd w:id="{i}"/><w:r><w:commentReference w:id="{i}"/></w:r>'
    fld = lambda instr, body: f'<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instr} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{body}<w:r><w:fldChar w:fldCharType="end"/></w:r>'
    mark = lambda n, i: f'<w:bookmarkStart w:id="{i}" w:name="{n}"/><w:bookmarkEnd w:id="{i}"/>'
    text = "을은 갑이 정한 일정에 맞추어 작업 결과를 제출하고, 갑은 받은 날부터 영업일 닷새 안에 확인한 결과를 알려 준다. 확인이 늦어지면 그만큼 다음 일정도 함께 미룬다. "
    cell = lambda c, w=2800, fill="": f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{f'<w:shd w:val="clear" w:fill="{fill}"/>' if fill else ""}</w:tcPr>{p(c)}</w:tc>'
    row = lambda cs, pr="", fill="": f'<w:tr><w:trPr>{pr}</w:trPr>{"".join(cell(c, fill=fill) for c in cs)}</w:tr>'
    toc = lambda t, n, to: p(f'<w:hyperlink w:anchor="{to}">{r(t)}<w:r><w:tab/></w:r>{fld(f"PAGEREF {to} " + chr(92) + "h", r(str(n)))}</w:hyperlink>', pr='<w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9026"/></w:tabs>')
    note = lambda kind, i: f'<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{kind}Reference w:id="{i}"/></w:r>'
    body = [
        p(r("용역 계약서"), "Title"),
        toc("계약의 범위", 1, "_Toc1"), toc("대금과 지급", 2, "_Toc2"), toc("일정표", 4, "_Toc3"),
        p(mark("_Toc1", 1) + r("계약의 범위"), "H1"),
        p(r("갑은 을에게 ") + open_(0) + cut("홈페이지") + ins("예약 시스템") + r(" 개발을 맡기고") + shut(0) + r(", 을은 이를 맡는다.") + note("footnote", 1) + r(" 자세한 내용은 ") + fld("HYPERLINK " + chr(92) + 'l "_Toc3"', r("일정표", '<w:color w:val="0563C1"/><w:u w:val="single"/>')) + r("를 따른다.")),
        p(r("첫째, 화면 설계"), pr=num), p(cut("둘째, 서버 이전", lee), pr=num, mark=gone()), p(r("셋째, 시험 운영"), pr=num),
        p(r("작업 장소는 따로 정하지 않는다. ") + r("다만 보안이 필요한 자료는 갑의 사무실에서만 본다.", f'<w:b/><w:rPrChange w:id="{next(ids)}" {lee}><w:rPr/></w:rPrChange>')),
        p(cut("옮긴 문장은 여기에 있었다.", kim, "moveFrom")),
        p(r("앞 문단의 끝을 지웠다. "), mark=gone()), p(r("그래서 두 문단이 이어진다.")),
        *(p(r(text * 3), pr='<w:jc w:val="both"/>') for _ in range(7)),
        p(mark("_Toc2", 2) + r("대금과 지급"), "H1"),
        open_(1) + p(r("대금은 모두 ") + cut("3,000만 원") + ins("3,400만 원") + r("이며 두 번에 나누어 준다.") + note("endnote", 1) + shut(1)),
        p(ins("옮긴 문장은 여기에 있었다.", kim, "moveTo")), p(ins("늦게 주면 하루에 1,000분의 1을 더한다.", lee), mark=f'<w:ins w:id="{next(ids)}" {lee}/>'),
        '<w:tbl><w:tblPr><w:tblW w:w="8400" w:type="dxa"/><w:tblBorders>' + "".join(f'<w:{s} w:val="single" w:sz="4" w:color="808080"/>' for s in ("top", "left", "bottom", "right", "insideH", "insideV")) + '</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="2800"/><w:gridCol w:w="2800"/><w:gridCol w:w="2800"/></w:tblGrid>'
        + row([r(x, '<w:color w:val="FFFFFF"/>') for x in ("구분", "날짜", "금액")], fill="1F3864") + row(map(r, ("착수금", "3월", "1,000만 원"))) + row([cut(x, lee) for x in ("중도금", "5월", "1,000만 원")], f'<w:del w:id="{next(ids)}" {lee}/>') + row([ins(x, lee) for x in ("잔금", "7월", "2,400만 원")], f'<w:ins w:id="{next(ids)}" {lee}/>') + '</w:tbl>',
        p(r("노란 배경", '<w:highlight w:val="yellow"/>') + r(", ") + r("짙은 남색 글자", '<w:color w:val="1F3864"/>') + r(", ") + r("옅은 회색 글자", '<w:color w:val="BFBFBF"/>') + r("와 ") + r("빨간 글자", '<w:color w:val="C00000"/>') + r("를 함께 쓴다.")),
        *(p(r(text * 3)) for _ in range(6)),
        p(r("지급이 끝나면 영수증을 준다.") + note("footnote", 2), pr='<w:sectPr><w:headerReference w:type="default" r:id="rId7"/><w:footerReference w:type="default" r:id="rId8"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720"/></w:sectPr>'),
        p(mark("_Toc3", 3) + r("일정표"), "H1"), p(open_(2) + r("이 쪽은 가로 방향이다.") + shut(2)),
    ]
    parts = {
        "document": f'<w:document {W}><w:body>{"".join(body)}<w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720"/></w:sectPr></w:body></w:document>',
        "styles": f'<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="맑은 고딕" w:eastAsia="맑은 고딕"/><w:sz w:val="21"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="300" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="N"/><w:style w:type="paragraph" w:styleId="Title"><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="H1"><w:pPr><w:keepNext/><w:spacing w:before="360"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:color w:val="1F3864"/><w:sz w:val="30"/></w:rPr></w:style></w:styles>',
        "numbering": f'<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>',
        "footnotes": f'<w:footnotes {W}><w:footnote w:id="1">{p(r("예약 시스템은 전화 예약을 옮겨 적는 화면까지 포함한다."))}</w:footnote><w:footnote w:id="2">{p(r("영수증은 전자 문서로 줄 수 있다."))}</w:footnote></w:footnotes>',
        "endnotes": f'<w:endnotes {W}><w:endnote w:id="1">{p(r("부가가치세는 따로 계산한다."))}</w:endnote></w:endnotes>',
        "comments": f'<w:comments {W}>' + "".join(f'<w:comment w:id="{i}" {who} w:initials="x"><w:p w14:paraId="{k}">{r(t)}</w:p></w:comment>' for i, who, k, t in ((0, lee, "0A", "범위가 넓어졌으니 견적을 다시 받아야 합니다."), (5, kim, "0B", "어제 다시 받아 대금에 반영했습니다."), (1, kim, "0C", "부가세를 포함한 금액인가요?"), (2, lee, "0D", "달력은 다음 회의에서 정합니다."))) + '</w:comments>',
        "commentsExtended": f'<w15:commentsEx {W}><w15:commentEx w15:paraId="0A" w15:done="0"/><w15:commentEx w15:paraId="0B" w15:paraIdParent="0A" w15:done="0"/><w15:commentEx w15:paraId="0C" w15:done="1"/></w15:commentsEx>',
        "header1": f'<w:hdr {W}>{p(r("용역 계약서 ") + cut("초안") + ins("검토본"))}</w:hdr>',
        "footer1": f'<w:ftr {W}>{p(fld("PAGE", r("1")), pr=chr(60) + "w:jc w:val=" + chr(34) + "center" + chr(34) + "/>")}</w:ftr>',
    }
    kinds = {n: n.rstrip("1") for n in parts}
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
    order = ["styles", "numbering", "footnotes", "endnotes", "comments", "commentsExtended", "header1", "footer1"]
    with zipfile.ZipFile(HERE / "검토.docx", "w", zipfile.ZIP_DEFLATED) as z:
        def put(name, x): z.writestr(zipfile.ZipInfo(name, (2026, 3, 4, 9, 30, 0)), '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' + x, zipfile.ZIP_DEFLATED)
        put("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>' + "".join(f'<Override PartName="/word/{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{"document.main" if n == "document" else kinds[n]}+xml"/>' for n in parts) + '</Types>')
        put("_rels/.rels", f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}officeDocument" Target="word/document.xml"/></Relationships>')
        put("word/_rels/document.xml.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + "".join(f'<Relationship Id="rId{i}" Type="{"http://schemas.microsoft.com/office/2011/relationships/" if n == "commentsExtended" else rel}{kinds[n]}" Target="{n}.xml"/>' for i, n in enumerate(order, 1)) + '</Relationships>')
        for n, x in parts.items(): put(f"word/{n}.xml", x)

docx(); xlsx(); pptx(); review()
