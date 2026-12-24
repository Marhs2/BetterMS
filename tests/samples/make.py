"""샘플 문서 생성기. pip install python-docx openpyxl python-pptx pillow
이름을 주면 그것만 만든다: python make.py hwpx"""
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

for f in sys.argv[1:] or ("docx", "xlsx", "pptx", "hwpx"): globals()[f]()
