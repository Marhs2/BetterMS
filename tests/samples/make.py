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

def sheet():
    """시트 화면 시험용: 필터, 숨은 것들, 메모와 답글, 인쇄 설정, 행을 따라다니는 사진, 두 줄 머리글"""
    import zipfile
    from openpyxl import Workbook
    from openpyxl.comments import Comment
    from openpyxl.drawing.image import Image as Pic
    from openpyxl.styles import Font, PatternFill, Alignment, Border, Side
    from openpyxl.chart import BarChart, Reference
    from openpyxl.worksheet.filters import FilterColumn, Filters
    wb = Workbook(); ws = wb.active; ws.title = "주문"; ws.sheet_properties.tabColor = "C00000"
    ws["A1"] = "주문 목록"; ws["A1"].font = Font(size=16, bold=True)
    head = ["주문번호", "고객", "지역", "상품", "수량", "금액", "비율", "메모", "담당"]
    for i, h in enumerate(head, 1):
        c = ws.cell(3, i, h); c.font = Font(bold=True); c.fill = PatternFill("solid", fgColor="E2EFDA"); c.border = Border(bottom=Side(style="thin", color="000000"))
    area, item = ["서울", "부산", "대전", "광주", "인천"], ["의자", "책상", "선반", "조명"]
    for r in range(240):
        q = 1 + r * 7 % 23
        for i, (v, f) in enumerate(((f"{r + 1:05}", "@"), (f"고객{r * 31 % 240 + 1}", None), (area[r % 5], None), (item[r * 3 % 4], None), (q, "#,##0"), (q * (12000 + r % 9 * 1500), '"₩"#,##0'), (q / 23, "0.0%"), ("배송 전에 전화로 시간을 확인하고 경비실에 맡기지 말 것" if r % 40 == 5 else None, None), ("김하늘" if r % 2 else "이바다", None)), 1):
            c = ws.cell(4 + r, i, v)
            if f: c.number_format = f
    ws["F5"].font = Font(color="C00000", bold=True)
    ws["B4"].comment = Comment("박지훈:\n주소가 바뀌었는지 확인", "박지훈"); ws["E6"].comment = Comment("[스레드 댓글] 새 Excel에서 여세요", "tc")
    ws.freeze_panes = "B4"; ws.column_dimensions["A"].width = 11; ws.column_dimensions["F"].width = 12; ws.column_dimensions["I"].hidden = True
    for r in (10, 11, 12): ws.row_dimensions[r].hidden = True
    ws.page_setup.orientation = "landscape"; ws.page_setup.paperSize = 9; ws.print_title_rows = "3:3"; ws.print_area = "A1:H243"
    w = wb.create_sheet("걸러진 표"); w.sheet_properties.tabColor = "0070C0"
    for r in [("지점", "매출")] + [(area[i % 5], 100 + i) for i in range(20)]: w.append(r)
    w.auto_filter.ref = "A1:B21"; w.auto_filter.filterColumn.append(FilterColumn(colId=0, filters=Filters(filter=["서울"])))
    for i in range(20):
        if i % 5: w.row_dimensions[i + 2].hidden = True
    w["D1"] = "주문 시트로"; w["D1"].hyperlink = "#'주문'!C20"
    m = wb.create_sheet("두 줄 머리글")
    for r in (("구분", "상반기", None, "하반기", None), (None, "1분기", "2분기", "3분기", "4분기"), ("서울", 4, 3, 2, 1), (None, 5, 6, 7, 8), ("부산", 9, 8, 7, 6)): m.append(r)
    for x in ("A1:A2", "B1:C1", "D1:E1", "A3:A4"): m.merge_cells(x)
    m["G3"] = "합친 칸이 많은 표에서도\n줄이 바뀐 글은 높이를 맞춘다"; m["G3"].alignment = Alignment(wrap_text=True); m.column_dimensions["G"].width = 26
    p = wb.create_sheet("상품"); p.append(("사진", "상품", "가격"))
    for i, (n, won, color) in enumerate((("파랑", 300, "#1f5fd0"), ("초록", 100, "#0e7a48"), ("주황", 200, "#c4461d"))):
        p.append((None, n, won)); p.row_dimensions[i + 2].height = 45
        b = io.BytesIO(); Image.new("RGB", (60, 50), color).save(b, "PNG"); b.seek(0); g = Pic(b); g.anchor = f"A{i + 2}"; p.add_image(g)
    ch = BarChart(); ch.title = "가격"; ch.add_data(Reference(p, min_col=3, min_row=1, max_row=4), titles_from_data=True); ch.set_categories(Reference(p, min_col=2, min_row=2, max_row=4)); ch.height, ch.width = 7, 12; p.add_chart(ch, "E2")
    wb.create_sheet("계산").sheet_state = "hidden"; wb["계산"]["A1"] = "숨은 시트의 값"
    wb.create_sheet("설정").sheet_state = "veryHidden"; wb["설정"]["A1"] = "완전히 숨긴 값"
    b = io.BytesIO(); wb.save(b)
    # openpyxl은 답글이 이어지는 메모를 쓰지 못해 ZIP에 직접 넣는다.
    tc, who = "{11111111-1111-1111-1111-111111111111}", ["{AAAAAAAA-0000-0000-0000-000000000001}", "{AAAAAAAA-0000-0000-0000-000000000002}"]
    ns = 'xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"'
    add = {
        "xl/persons/person.xml": f'<personList {ns}><person displayName="최유진" id="{who[0]}"/><person displayName="정민호" id="{who[1]}"/></personList>',
        "xl/threadedComments/threadedComment1.xml": f'<ThreadedComments {ns}><threadedComment ref="E6" dT="2026-03-02T09:12:00.00" personId="{who[0]}" id="{tc}"><text>수량이 맞나요?</text></threadedComment><threadedComment ref="E6" dT="2026-03-02T10:40:00.00" personId="{who[1]}" id="{tc.replace("1111}", "2222}")}" parentId="{tc}"><text>네, 전화로 확인했습니다.</text></threadedComment></ThreadedComments>',
    }
    rel = "http://schemas.microsoft.com/office/2017/10/relationships/"
    with zipfile.ZipFile(b) as a, zipfile.ZipFile(HERE / "시트.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            t = a.read(n)
            if n == "xl/worksheets/_rels/sheet1.xml.rels": t = t.replace(b"</Relationships>", f'<Relationship Id="tc1" Type="{rel}threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>'.encode())
            if n == "xl/_rels/workbook.xml.rels": t = t.replace(b"</Relationships>", f'<Relationship Id="pp1" Type="{rel}person" Target="persons/person.xml"/></Relationships>'.encode())
            if n == "[Content_Types].xml": t = t.replace(b"</Types>", b'<Override PartName="/xl/persons/person.xml" ContentType="application/vnd.ms-excel.person+xml"/><Override PartName="/xl/threadedComments/threadedComment1.xml" ContentType="application/vnd.ms-excel.threadedcomments+xml"/></Types>')
            z.writestr(n, t)
        for n, t in add.items(): z.writestr(n, '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' + t)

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

def deck():
    """발표 기능: 단계별로 보이기, 전환, 노트, 의견, 구역, 숨긴 슬라이드, 링크, 영상과 소리. ffmpeg가 필요하다."""
    import math, struct, subprocess, tempfile, wave
    from lxml import etree
    from pptx import Presentation
    from pptx.util import Inches, Pt
    from pptx.dml.color import RGBColor
    from pptx.enum.shapes import MSO_SHAPE as M
    from pptx.opc.package import Part
    from pptx.opc.packuri import PackURI
    from pptx.oxml import parse_xml
    P, A, R = ("http://schemas.openxmlformats.org/" + x for x in ("presentationml/2006/main", "drawingml/2006/main", "officeDocument/2006/relationships"))
    NS = f'xmlns:p="{P}" xmlns:a="{A}" xmlns:r="{R}"'
    p = Presentation(); p.slide_width, p.slide_height = Inches(13.333), Inches(7.5)
    def add(title, notes="", layout=5):
        s = p.slides.add_slide(p.slide_layouts[layout]); s.shapes.title.text = title
        if notes: s.notes_slide.notes_text_frame.text = notes
        return s
    def box(s, x, y, t, color="1F5FD0", w=2.6, h=1.2):
        b = s.shapes.add_shape(M.ROUNDED_RECTANGLE, Inches(x), Inches(y), Inches(w), Inches(h)); b.text_frame.text = t
        b.fill.solid(); b.fill.fore_color.rgb = RGBColor.from_string(color); b.line.fill.background(); return b
    def fx(sh, cls, preset, node="clickEffect", para=None, sub=0, body="", dur=400):
        txt = "" if para is None else f'<p:txEl><p:pRg st="{para}" end="{para}"/></p:txEl>'
        tgt = f'<p:tgtEl><p:spTgt spid="{sh.shape_id}">{txt}</p:spTgt></p:tgtEl>'
        body = body.replace("TGT", tgt) or f'<p:set><p:cBhvr><p:cTn dur="1" fill="hold"/>{tgt}</p:cBhvr></p:set><p:animEffect filter="fade"><p:cBhvr><p:cTn dur="{dur}"/>{tgt}</p:cBhvr></p:animEffect>'
        return f'<p:par><p:cTn presetID="{preset}" presetClass="{cls}" presetSubtype="{sub}" fill="hold" nodeType="{node}"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>{body}</p:childTnLst></p:cTn></p:par>'
    def timing(s, *steps):
        wrap = lambda x: f'<p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>{x}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>'
        s._element.append(parse_xml(f'<p:timing {NS}><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{"".join(map(wrap, steps))}</p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>'))
    def transition(s, xml): s._element.append(parse_xml(f'<p:transition {NS}>{xml}</p:transition>'))
    def click(sh, action, rid=""): sh._element.xpath(".//p:cNvPr")[0].append(parse_xml(f'<a:hlinkClick {NS} r:id="{rid}" action="{action}"/>'))

    one = add("발표 연습", "첫인사를 하고 오늘 다룰 세 가지를 말한다.\n질문은 끝에 받는다.")
    two = add("오늘 다룰 것", "하나씩 눌러 보인다. 두 번째 항목에서 지난달 숫자를 말한다.", 1); transition(two, '<p:push dir="l"/>')
    tf = two.placeholders[1].text_frame; tf.text = "첫째 항목"
    for t in ("둘째 항목", "셋째 항목"): tf.add_paragraph().text = t
    b = two.placeholders[1]
    timing(two, fx(b, "entr", 10, para=0), fx(b, "entr", 22, para=1, sub=8), fx(b, "entr", 2, para=2, sub=4))
    three = add("움직이는 도형"); transition(three, "<p:fade/>")
    q, w, e = box(three, 1, 2.4, "저절로"), box(three, 5, 2.4, "사라짐", "C4461D"), box(three, 9, 2.4, "옮겨 감", "0E7A48")
    move = '<p:animMotion path="M 0 0 L 0 0.3" pathEditMode="relative"><p:cBhvr><p:cTn dur="500"/>TGT</p:cBhvr></p:animMotion>'
    timing(three, fx(q, "entr", 1, "afterEffect"), fx(w, "exit", 10) + fx(e, "path", 42, "withEffect", body=move), fx(q, "emph", 6))
    four = add("예비 자료", "질문이 나오면 보인다."); four._element.set("show", "0")
    five = add("영상과 소리", "\n".join(f"{i}번째 줄. 노트가 길면 이 칸 안에서 스크롤된다." for i in range(1, 25)))
    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d)
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-c:v", "libvpx", "-b:v", "40k", str(d / "a.webm")], check=True)
        with wave.open(str(d / "a.wav"), "wb") as f:
            f.setnchannels(1); f.setsampwidth(2); f.setframerate(8000)
            f.writeframes(b"".join(struct.pack("<h", int(6000 * math.sin(i / 8000 * 440 * 2 * math.pi))) for i in range(8000)))
        (d / "a.wmv").write_bytes(b"\x30\x26\xb2\x75" + bytes(60))
        five.shapes.add_movie(str(d / "a.webm"), Inches(.8), Inches(1.7), Inches(6.4), Inches(3.6), picture(), "video/webm")
        s = five.shapes.add_movie(str(d / "a.wav"), Inches(8.4), Inches(1.9), Inches(1), Inches(1), picture(), "audio/wav")
        v = s._element.xpath(".//a:videoFile")[0]; v.tag = v.tag.replace("videoFile", "audioFile")
        five.shapes.add_movie(str(d / "a.wmv"), Inches(8), Inches(4), Inches(4.2), Inches(2), picture(), "video/x-ms-wmv")
    for t in five._element.findall(f"{{{P}}}timing"): five._element.remove(t)
    six = add("마지막 슬라이드")

    go = box(one, 1, 3, "예비 자료로"); click(go, "ppaction://hlinksldjump", one.part.relate_to(four.part, R + "/slide"))
    click(box(one, 5, 3, "다음으로", "0E7A48"), "ppaction://hlinkshowjump?jump=nextslide")
    t = one.shapes.add_textbox(Inches(1), Inches(5), Inches(8), Inches(.6)).text_frame; r = t.paragraphs[0].add_run(); r.text = "example.com 열기"; r.font.size = Pt(24); r.hyperlink.address = "https://example.com/"
    click(box(six, 1, 3, "처음으로"), "ppaction://hlinkshowjump?jump=firstslide"); click(box(six, 5, 3, "발표 끝내기", "C4461D"), "ppaction://hlinkshowjump?jump=endshow")

    def part(owner, name, rel, xml):
        x = Part(PackURI(name), "application/xml", p.part.package, ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' + xml).encode()); owner.relate_to(x, rel)
    part(p.part, "/ppt/commentAuthors.xml", R + "/commentAuthors", f'<p:cmAuthorLst {NS}><p:cmAuthor id="0" name="김하늘" initials="김" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>')
    part(six.part, "/ppt/comments/comment1.xml", R + "/comments", f'<p:cmLst {NS}><p:cm authorId="0" dt="2026-11-03T09:20:00.000" idx="1"><p:pos x="10" y="10"/><p:text>끝맺는 말을 더 짧게</p:text></p:cm></p:cmLst>')
    M8, MR = 'xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main"', "http://schemas.microsoft.com/office/2018/10/relationships"
    body = lambda t: f"<p188:txBody><a:bodyPr/><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p188:txBody>"
    part(p.part, "/ppt/authors.xml", MR + "/authors", f'<p188:authorLst {M8}><p188:author id="{{A1}}" name="박서준" initials="박" userId="x" providerId="None"/></p188:authorLst>')
    part(two.part, "/ppt/comments/modernComment_1.xml", MR + "/comments", f'<p188:cmLst {NS} {M8}><p188:cm id="{{C1}}" authorId="{{A1}}" created="2026-11-04T01:00:00.000"><p188:replyLst><p188:reply id="{{C2}}" authorId="{{A1}}" created="2026-11-04T02:00:00.000">{body("둘째 항목으로 옮겼습니다")}</p188:reply></p188:replyLst>{body("순서를 바꾸면 어떨까요?")}</p188:cm></p188:cmLst>')
    ids = [i.get("id") for i in p.part._element.sldIdLst]
    sec = lambda name, l: f'<p14:section name="{name}" id="{{{name}}}"><p14:sldIdLst>{"".join(f"""<p14:sldId id="{i}"/>""" for i in l)}</p14:sldIdLst></p14:section>'
    p.part._element.append(parse_xml(f'<p:extLst {NS}><p:ext uri="{{521415D9-36F7-43E2-AB2F-B90AF26B5E84}}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">{sec("도입", ids[:2])}{sec("본론", ids[2:])}</p14:sectionLst></p:ext></p:extLst>'))
    p.save(HERE / "발표연습.pptx")

docx(); xlsx(); pptx(); sheet(); deck()
