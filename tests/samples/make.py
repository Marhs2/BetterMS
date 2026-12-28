"""샘플 문서 생성기. pip install python-docx openpyxl python-pptx pillow
이름을 주면 그것만 만든다: python make.py hwpx
"옛 …" 파일은 매출.xlsx, 보고서.docx, 발표.pptx를 LibreOffice에서 옛 형식으로 저장한 것이다
(soffice --headless --convert-to xls). 발표는 크기를 줄이려고 미리 보기 그림을 뺐다."""
import io, datetime, pathlib, sys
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
    """발표 기능: 단계별로 보이기, 전환, 노트, 메모, 구역, 숨긴 슬라이드, 링크, 영상과 소리. ffmpeg가 필요하다."""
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
        test = ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-f", "lavfi", "-i", "sine=440:duration=2"]
        subprocess.run([*test, "-c:v", "wmv2", "-b:v", "60k", "-c:a", "wmav2", "-b:a", "32k", str(d / "a.wmv")], check=True)
        # Windows에서 재생을 확인할 때 a.webm 자리에 넣는다. (native/play.py)
        subprocess.run([*test, "-c:v", "libx264", "-profile:v", "baseline", "-pix_fmt", "yuv420p", "-b:v", "40k", "-c:a", "aac", "-b:a", "32k", "-movflags", "+faststart", str(HERE / "영상.mp4")], check=True)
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

def hwpx():
    import zipfile
    from html import escape
    W = 42520  # 글이 놓이는 너비 (1/7200인치)
    ns = " ".join(f'xmlns:{k}="http://www.hancom.co.kr/hwpml/2011/{v}"' for k, v in (("hp", "paragraph"), ("hs", "section"), ("hc", "core"), ("hh", "head")))
    top = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    seven = lambda tag, v: f"<hh:{tag} " + " ".join(f'{l}="{v}"' for l in "hangul latin hanja japanese other symbol user".split()) + "/>"
    # 글자 모양: (글꼴, 크기, 색, 굵게, 자간, 더하는 것)
    chars = [(0, 1100, "#000000", 0, 0, ""), (0, 2200, "#1F3864", 1, 0, ""), (0, 1100, "#000000", 1, 0, ""), (1, 1000, "#000000", 0, -5, ""), (1, 1000, "#FFFFFF", 1, 0, ""),
             (1, 900, "#666666", 0, 0, ""), (0, 1100, "#0000FF", 0, 0, '<hh:underline type="BOTTOM" shape="SOLID" color="#0000FF"/>'), (1, 1300, "#1F3864", 1, 0, ""), (0, 1100, "#C00000", 0, 0, '<hh:strikeout shape="SOLID" color="#C00000"/>')]
    charx = "".join(f'<hh:charPr id="{i}" height="{h}" textColor="{c}" shadeColor="none" useFontSpace="0" symMark="NONE" borderFillIDRef="1">{seven("fontRef", f)}{seven("ratio", 100)}{seven("spacing", g)}{seven("relSz", 100)}{seven("offset", 0)}{"<hh:bold/>" * b}{x}</hh:charPr>'
                    for i, (f, h, c, b, g, x) in enumerate(chars))
    # 문단 모양: (정렬, 왼쪽, 첫 줄, 위, 아래, 줄 간격, 머리)
    paras = [("JUSTIFY", 0, 0, 0, 0, 160, ""), ("CENTER", 0, 0, 600, 600, 160, ""), ("CENTER", 0, 0, 0, 0, 130, ""), ("LEFT", 0, 0, 0, 0, 130, ""), ("RIGHT", 0, 0, 0, 0, 130, ""),
             ("JUSTIFY", 0, 0, 400, 100, 160, '<hh:heading type="OUTLINE" idRef="1" level="0"/>'), ("JUSTIFY", 1000, 0, 0, 0, 160, '<hh:heading type="OUTLINE" idRef="1" level="1"/>'),
             ("JUSTIFY", 2000, 0, 0, 0, 160, '<hh:heading type="BULLET" idRef="1" level="0"/>'), ("DISTRIBUTE_SPACE", 0, 0, 0, 0, 160, ""), ("JUSTIFY", 0, 1000, 300, 0, 160, "")]
    parax = "".join(f'<hh:paraPr id="{i}" tabPrIDRef="0"><hh:align horizontal="{a}" vertical="BASELINE"/>{h}<hh:breakSetting breakLatinWord="KEEP_WORD" breakNonLatinWord="KEEP_WORD" widowOrphan="0" keepWithNext="0" keepLines="0" pageBreakBefore="0"/><hh:margin>'
                    + "".join(f'<hc:{k} value="{v}" unit="HWPUNIT"/>' for k, v in (("intent", f), ("left", l), ("right", 0), ("prev", b), ("next", n))) + f'</hh:margin><hh:lineSpacing type="PERCENT" value="{ls}" unit="HWPUNIT"/><hh:border borderFillIDRef="1"/></hh:paraPr>'
                    for i, (a, l, f, b, n, ls, h) in enumerate(paras))
    # 테두리: (왼쪽·오른쪽·위·아래, 배경)
    def fill(i, sides, bg):
        line = "".join(f'<hh:{k}Border type="{t}" width="{w} mm" color="{c}"/>' for k, (t, w, c) in zip(("left", "right", "top", "bottom"), sides))
        return f'<hh:borderFill id="{i}">{line}' + (f'<hc:fillBrush><hc:winBrush faceColor="{bg}" hatchColor="none" alpha="0"/></hc:fillBrush>' if bg else "") + "</hh:borderFill>"
    none, thin, thick = ("NONE", .1, "#000000"), ("SOLID", .12, "#7F7F7F"), ("SOLID", .5, "#1F3864")
    fills = "".join(fill(i + 1, s, b) for i, (s, b) in enumerate((([none] * 4, ""), ([thin] * 4, ""), ([thin] * 4, "#1F3864"), ([thin] * 4, "#E8EEF7"), ([none, none, none, thick], ""), ([("DOUBLE_SLIM", .5, "#1F3864")] * 4, "#FFF8E5"))))
    fonts = "".join(f'<hh:fontface lang="{l}"><hh:font id="0" face="함초롬바탕" type="TTF"/><hh:font id="1" face="함초롬돋움" type="TTF"/></hh:fontface>' for l in "HANGUL LATIN HANJA JAPANESE OTHER SYMBOL USER".split())
    num = '<hh:numbering id="1" start="1"><hh:paraHead start="1" level="1" align="LEFT" useInstWidth="1" autoIndent="1" textOffset="50" numFormat="DIGIT">^1.</hh:paraHead><hh:paraHead start="1" level="2" align="LEFT" useInstWidth="1" autoIndent="1" textOffset="50" numFormat="HANGUL_SYLLABLE">^2.</hh:paraHead></hh:numbering>'
    head = (f'{top}<hh:head {ns} version="1.5" secCnt="2"><hh:beginNum page="1" footnote="1" endnote="1" pic="1" tbl="1" equation="1"/><hh:refList><hh:fontfaces>{fonts}</hh:fontfaces><hh:borderFills>{fills}</hh:borderFills>'
            f'<hh:charProperties>{charx}</hh:charProperties><hh:tabProperties><hh:tabPr id="0" autoTabLeft="0" autoTabRight="0"/></hh:tabProperties><hh:numberings>{num}</hh:numberings><hh:bullets><hh:bullet id="1" char="❍" useImage="0"><hh:paraHead level="0" align="LEFT" useInstWidth="1" autoIndent="1" textOffset="50" numFormat="DIGIT"/></hh:bullet></hh:bullets>'
            f'<hh:paraProperties>{parax}</hh:paraProperties><hh:styles><hh:style id="0" type="PARA" name="바탕글" engName="Normal" paraPrIDRef="0" charPrIDRef="0"/></hh:styles></hh:refList></hh:head>')

    t = lambda s, c=0: f'<hp:run charPrIDRef="{c}"><hp:t>{escape(s)}</hp:t></hp:run>'
    x = lambda s, c=0: f'<hp:run charPrIDRef="{c}">{s}</hp:run>'
    p = lambda *runs, pr=0, brk=0: f'<hp:p paraPrIDRef="{pr}" styleIDRef="0" pageBreak="{brk}" columnBreak="0">{"".join(runs)}</hp:p>'
    sub = lambda *ps, v="CENTER": f'<hp:subList textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="{v}">{"".join(ps)}</hp:subList>'
    def box(w, h, inline=1, wrap="TOP_AND_BOTTOM", x=0, y=0, rel="PARA"):
        return f'<hp:sz width="{w}" widthRelTo="ABSOLUTE" height="{h}" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="{inline}" vertRelTo="{rel}" horzRelTo="{"COLUMN" if rel == "PARA" else rel}" vertAlign="TOP" horzAlign="LEFT" vertOffset="{y}" horzOffset="{x}"/><hp:outMargin left="0" right="0" top="0" bottom="0"/>'
    def table(widths, rows, h=1700, head=1, split="CELL"):
        """줄마다 (글, 테두리, 글자, 문단[, 칸 병합, 줄 병합]). 병합에 덮인 칸은 None이다."""
        o = []
        for r, row in enumerate(rows):
            tds = "".join(f'<hp:tc header="{int(r < head)}" hasMargin="0" borderFillIDRef="{b}">{sub(p(t(s, c), pr=pr))}<hp:cellAddr colAddr="{i}" rowAddr="{r}"/><hp:cellSpan colSpan="{cs}" rowSpan="{rs}"/><hp:cellSz width="{sum(widths[i:i + cs])}" height="{h * rs}"/><hp:cellMargin left="510" right="510" top="141" bottom="141"/></hp:tc>'
                          for i, cell in enumerate(row) if cell for s, b, c, pr, cs, rs in [(*cell, 1, 1)[:6]])
            o.append(f"<hp:tr>{tds}</hp:tr>")
        return f'<hp:tbl pageBreak="{split}" repeatHeader="{head}" rowCnt="{len(rows)}" colCnt="{len(widths)}" cellSpacing="0" borderFillIDRef="2">{box(sum(widths), h * len(rows))}<hp:inMargin left="510" right="510" top="141" bottom="141"/>{"".join(o)}</hp:tbl>'
    def sec(paper, extra="", hide=0):
        w, h = paper
        return (f'<hp:run charPrIDRef="0"><hp:secPr textDirection="HORIZONTAL" tabStop="8000" outlineShapeIDRef="1"><hp:startNum page="0"/><hp:visibility hideFirstHeader="{hide}" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL" hideFirstPageNum="0"/>'
                f'<hp:pagePr landscape="WIDELY" width="{w}" height="{h}"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr></hp:secPr><hp:ctrl><hp:colPr type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl>{extra}</hp:run>')
    ctrl = lambda s: f"<hp:ctrl>{s}</hp:ctrl>"
    header = ctrl(f'<hp:header applyPageType="BOTH">{sub(p(t("가람시 도서관 운영 안내", 5), pr=4), v="TOP")}</hp:header>') + ctrl('<hp:pageNum pos="BOTTOM_CENTER" formatType="DIGIT" sideChar="-"/>')
    note = ctrl(f'<hp:footNote number="1" suffixChar="41">{sub(p(t("시범 운영 결과는 다음 달에 따로 알린다.", 5)))}</hp:footNote>')
    link = ctrl('<hp:fieldBegin id="7" type="HYPERLINK"><hp:parameters cnt="1"><hp:stringParam name="Command">https\\://example.com/library;1;0;0;</hp:stringParam></hp:parameters></hp:fieldBegin>')
    L, C, H = lambda s, *m: (s, 2, 3, 3, *m), lambda s, *m: (s, 2, 3, 2, *m), lambda s, *m: (s, 4, 3, 2, *m)
    pic = (f'<hp:pic id="1" numberingType="PICTURE">{box(16000, 9000)}<hp:orgSz width="16000" height="9000"/><hp:curSz width="16000" height="9000"/><hp:renderingInfo><hc:transMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/></hp:renderingInfo>'
           '<hp:imgClip left="0" right="36000" top="0" bottom="20250"/><hp:imgDim dimwidth="36000" dimheight="20250"/><hc:img binaryItemIDRef="image1" bright="0" contrast="0" effect="REAL_PIC" alpha="0"/></hp:pic>')
    memo = (f'<hp:rect id="2" ratio="20">{box(14000, 5200, 0, "IN_FRONT_OF_TEXT", 28000, 8200)}<hp:orgSz width="14000" height="5200"/><hp:curSz width="14000" height="5200"/><hp:lineShape color="#C55A11" width="71" style="SOLID"/><hc:fillBrush><hc:winBrush faceColor="#FFF2CC" hatchColor="none" alpha="0"/></hc:fillBrush>'
            f'<hp:drawText lastWidth="14000"><hp:textMargin left="283" right="283" top="283" bottom="283"/>{sub(p(t("담당: 자료운영팀", 3), pr=2), p(t("내선 1234", 3), pr=2))}</hp:drawText></hp:rect>').replace('<hp:rect id="2"', '<hp:rect id="2" textWrap="IN_FRONT_OF_TEXT"')
    body = "평일 이용 시간을 두 시간 늘리고, 주말에는 어린이 자료실을 따로 연다. 이용자가 몰리는 시간에는 안내 창구를 하나 더 두어 기다리는 시간을 줄인다. "
    days = [("월", "정기 휴관", "-"), ("화", "종합 자료실", "09:00~22:00"), ("수", "종합 자료실", "09:00~22:00"), ("목", "디지털실", "10:00~21:00"), ("금", "어린이 자료실", "09:00~18:00")]
    s0 = [p(sec((59528, 84186), header, 1), t("도서관 이용 시간 변경 안내", 1), pr=1),
          p(x(table([7000, 14260, 7000, 14260], [[H("받는 곳"), L("각 읍면동 주민센터"), H("보낸 곳"), L("가람시 도서관")], [H("날짜"), L("2026. 11. 13."), H("쪽수"), L("4쪽")], [H("제목"), L("2027년 이용 시간 변경과 좌석 예약 시작", 3, 1), None, None]], head=0)), pr=2),
          p(t("바뀌는 내용", 7), pr=5), p(t(body * 2), x(note), t(" 자세한 내용은 "), x(link), t("누리집", 6), x(ctrl('<hp:fieldEnd beginIDRef="7"/>')), t("에서 볼 수 있다."), pr=9),
          p(t("이용 시간", 2), t(": 평일 밤 10시까지"), pr=6), p(t("좌석 예약", 2), t(": 전화와 누리집 "), t("방문 접수", 8), pr=6), p(t("종합 자료실 120석, 디지털실 40석"), pr=7), p(t("예약한 자리는 30분 동안 비워 둔다"), pr=7),
          p(t("요일별 운영", 7), pr=5),
          p(x(table([6000, 16520, 12000, 8000], [[(s, 3, 4, 2) for s in ("요일", "여는 곳", "시간", "비고")]] + [[C(d), L(w), C(h), C("시범 운영", 1, 5) if i == 0 else None] for i, (d, w, h) in enumerate(days)])), pr=2),
          p(t("이용률 계산", 7), pr=5), p(t("이용률은 "), x(f'<hp:equation baseUnit="1100" textColor="#000000" version="Equation Version 60">{box(9000, 2600)}<hp:script>{{이용 좌석}} over {{전체 좌석}} times 100</hp:script></hp:equation>'), t(" 으로 구한다.")),
          p(t("균 등 하 게 벌 린 줄"), pr=8), p(x(memo), t(body * 2), pr=9),
          p(t("지점별 좌석", 7), pr=5, brk=1),
          p(x(table([5000, 15520, 11000, 11000], [[(s, 3, 4, 2) for s in ("번호", "지점", "좌석", "콘센트")]] + [[C(str(i)), L(f"{'가나다라마바사아자차카타파하'[i % 14]}람 작은도서관 {i}호점"), (f"{40 + i * 7 % 90}", 2, 3, 4), (f"{10 + i * 3 % 40}", 2, 3, 4)] for i in range(1, 46)])), pr=2)]
    s1 = [p(sec((59528, 84186)).replace("WIDELY", "NARROWLY"), t("붙임. 지점 위치", 1), pr=1), p(x(pic), pr=2), p(t("그림 1. 가람시 도서관 전경", 5), pr=2),
          p(x(f'<hp:rect id="3" textWrap="TOP_AND_BOTTOM">{box(30000, 4000)}<hp:lineShape color="#1F3864" width="56" style="SOLID"/><hp:drawText lastWidth="30000"><hp:textMargin left="283" right="283" top="283" bottom="283"/>{sub(p(t("글상자 속의 글도 찾을 수 있다", 2), pr=2))}</hp:drawText></hp:rect>'), pr=2)]
    wrap = lambda ps: f'{top}<hs:sec {ns}>{"".join(ps)}</hs:sec>'
    item = "".join(f'<opf:item id="{i}" href="{h}" media-type="{m}"/>' for i, h, m in (("header", "Contents/header.xml", "application/xml"), ("image1", "BinData/image1.png", "image/png"), ("section0", "Contents/section0.xml", "application/xml"), ("section1", "Contents/section1.xml", "application/xml")))
    hpf = (f'{top}<opf:package xmlns:opf="http://www.idpf.org/2007/opf/"><opf:metadata><opf:title>도서관 이용 시간 변경 안내</opf:title><opf:language>ko</opf:language><opf:meta name="creator" content="text">자료운영팀</opf:meta><opf:meta name="CreatedDate" content="text">2026-11-13T01:00:00Z</opf:meta></opf:metadata>'
           f'<opf:manifest>{item}</opf:manifest><opf:spine><opf:itemref idref="header"/><opf:itemref idref="section0"/><opf:itemref idref="section1"/></opf:spine></opf:package>')
    files = {"mimetype": "application/hwp+zip", "version.xml": f'{top}<hv:HCFVersion xmlns:hv="http://www.hancom.co.kr/hwpml/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="1" buildNumber="0" xmlVersion="1.5"/>',
             "META-INF/container.xml": f'{top}<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container"><ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></ocf:rootfiles></ocf:container>',
             "Contents/content.hpf": hpf, "Contents/header.xml": head, "Contents/section0.xml": wrap(s0), "Contents/section1.xml": wrap(s1), "BinData/image1.png": picture().read()}
    with zipfile.ZipFile(HERE / "공문.hwpx", "w", zipfile.ZIP_DEFLATED) as z:
        for n, b in files.items(): z.writestr(zipfile.ZipInfo(n, (2026, 11, 13, 10, 0, 0)), b, zipfile.ZIP_STORED if n == "mimetype" else zipfile.ZIP_DEFLATED)

for f in sys.argv[1:] or ("docx", "xlsx", "pptx", "sheet", "deck", "review", "hwpx"): globals()[f]()
