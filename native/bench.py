"""시제품과 지금 앱(WebView2)을 같은 파일로 재고 화면을 찍는다. Windows를 어두운 모드로 바꾸므로 CI에서만 돌린다: python bench.py 지금앱.exe 시제품.exe
준비: pip install psutil pillow pypdf"""
import ctypes, os, subprocess, sys, tempfile, time, zipfile
import psutil
from PIL import ImageGrab
from pypdf import PdfWriter

SAMPLES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests", "samples")
OUT = "shots"


def make(d):
    city = ["서울", "부산", "대구", "인천", "광주"]
    csv = os.path.join(d, "50MB.csv")
    with open(csv, "w", encoding="utf-8", newline="") as f:
        n = 0
        while f.tell() < 50 << 20:
            f.write("".join(f"{i},2026-01-{i % 28 + 1:02},{city[i % 5]},담당자{i % 97},{i * 37 % 1000},{i * 1300 % 99000}\n" for i in range(n, n + 10000)))
            n += 10000
    xlsx = os.path.join(d, "50만칸.xlsx")
    rows = "".join("<row r=\"%d\">%s</row>" % (r, "".join(f'<c r="{chr(65 + c)}{r}"><v>{r * (c + 3) % 9973}</v></c>' if c % 2 else f'<c r="{chr(65 + c)}{r}" t="inlineStr"><is><t>{city[(r + c) % 5]} {r}</t></is></c>' for c in range(10))) for r in range(1, 50001))
    with zipfile.ZipFile(xlsx, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>')
        z.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        z.writestr("xl/workbook.xml", '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="자료" sheetId="1" r:id="r1"/></sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>')
        z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>')
    # 보고서의 본문을 60번 이어 240쪽쯤으로 늘린다.
    report, long = os.path.join(SAMPLES, "보고서.docx"), os.path.join(d, "긴 보고서.docx")
    with zipfile.ZipFile(report) as a, zipfile.ZipFile(long, "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            body = a.read(n)
            if n == "word/document.xml":
                i, j = body.index(b"<w:body>") + 8, body.rindex(b"<w:sectPr")
                body = body[:i] + body[i:j] * 60 + body[j:]
            z.writestr(n, body)
    # 공문도 60번 이어 200쪽 남짓으로 늘린다.
    gong, longer = os.path.join(SAMPLES, "공문.hwpx"), os.path.join(d, "긴 공문.hwpx")
    with zipfile.ZipFile(gong) as a, zipfile.ZipFile(longer, "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            body = a.read(n)
            if n == "Contents/section0.xml":
                i, j = body.index(b"<hp:p"), body.rindex(b"</hs:sec>")
                body = body[:i] + body[i:j] * 60 + body[j:]
            z.writestr(n, body)
    # 발표의 슬라이드 다섯 장을 30번 되풀이해 150장으로 늘린다.
    show, shows = os.path.join(SAMPLES, "발표.pptx"), os.path.join(d, "긴 발표.pptx")
    with zipfile.ZipFile(show) as a, zipfile.ZipFile(shows, "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            body = a.read(n)
            if n == "ppt/presentation.xml":
                i, j = body.index(b"<p:sldId "), body.index(b"</p:sldIdLst>")
                body = body[:i] + body[i:j] * 30 + body[j:]
            z.writestr(n, body)
    # 보고서 PDF의 다섯 쪽을 60번 이어 300쪽으로 늘린다.
    pdf, pdfs = os.path.join(SAMPLES, "보고서.pdf"), os.path.join(d, "긴 보고서.pdf")
    w = PdfWriter()
    for _ in range(60):
        w.append(pdf)
    w.write(pdfs)
    return [os.path.join(SAMPLES, "매출.xlsx"), xlsx, csv, report, long, gong, longer, show, shows, pdf, pdfs]


def tree(p):
    """프로그램과 그것이 띄운 WebView2까지"""
    try:
        return [p, *p.children(recursive=True)]
    except psutil.Error:
        return []


def total(p, f):
    n = 0
    for q in tree(p):
        try:
            n += f(q)
        except psutil.Error:
            pass
    return n


def titled(pids):
    """그 프로그램의 창 제목에 문서 이름이 올랐는지"""
    found = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def each(h, _):
        pid, text = ctypes.c_ulong(), ctypes.create_unicode_buffer(300)
        ctypes.windll.user32.GetWindowThreadProcessId(ctypes.c_void_p(h), ctypes.byref(pid))
        ctypes.windll.user32.GetWindowTextW(ctypes.c_void_p(h), text, 300)
        if pid.value in pids and text.value.endswith((" - BetterMS", " - Papertab")):
            found.append(h)
        return True

    ctypes.windll.user32.EnumWindows(each, None)
    return bool(found)


def run(exe, file, shot, then=None, log=None):
    t = time.time()
    p = psutil.Process(subprocess.Popen([exe, file], stderr=log).pid)
    used, last, peak = 0, t, 0
    # 문서 이름이 창 제목에 오르고 1.5초 동안 CPU를 거의 쓰지 않으면 다 열린 것이다. 두 앱에 같은 잣대를 쓴다.
    ready = False
    while not ready or time.time() - last < 1.5:
        assert time.time() - t < 90, f"{file}이 열리지 않았다"
        time.sleep(0.05)
        assert p.is_running(), f"{exe}가 꺼졌다"
        now = total(p, lambda q: sum(q.cpu_times()[:2]))
        peak = max(peak, total(p, lambda q: q.memory_info().private))
        if not ready and titled({q.pid for q in tree(p)}):
            ready, last = True, time.time()
        if now - used > 0.03:
            used, last = now, time.time()
    private = total(p, lambda q: q.memory_info().private)
    shown = then(lambda: total(p, lambda q: sum(q.cpu_times()[:2]))) if then else None
    ImageGrab.grab().save(f"{OUT}/{shot}.png")
    for q in tree(p)[::-1]:
        try:
            q.kill()
        except psutil.Error:
            pass
    time.sleep(1)
    return last - t, private >> 20, peak >> 20, used, shown


def keys(*codes):
    for up in (0, 2):
        for c in codes[:: -1 if up else 1]:
            ctypes.windll.user32.keybd_event(c, 0, up, 0)
    time.sleep(0.4)


def scroll(cpu):
    """마우스 휠을 3초 동안 굴리며 쓴 CPU(초)"""
    w, h = ImageGrab.grab().size
    ctypes.windll.user32.SetCursorPos(w // 2, h // 2)
    a = cpu()
    for _ in range(100):
        ctypes.windll.user32.mouse_event(0x800, 0, 0, -120, 0)
        time.sleep(0.03)
    return cpu() - a


def write(text):
    """글자를 자판 대신 유니코드로 보낸다."""

    class Key(ctypes.Structure):
        _fields_ = [("type", ctypes.c_ulong), ("pad", ctypes.c_ulong), ("vk", ctypes.c_ushort), ("scan", ctypes.c_ushort), ("flags", ctypes.c_ulong), ("time", ctypes.c_ulong), ("extra", ctypes.c_void_p), ("rest", ctypes.c_ulong * 2)]

    for ch in text:
        for flags in (4, 6):
            k = Key(1, 0, 0, ord(ch), flags, 0, None)
            ctypes.windll.user32.SendInput(1, ctypes.byref(k), ctypes.sizeof(k))


def search(_):
    """Ctrl+F를 누르고 '서울'을 친다."""
    keys(0x11, 0x46)
    write("서울")
    time.sleep(1.5)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    os.makedirs(OUT, exist_ok=True)
    old, new = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory() as d:
        files = make(d)
        run(old, files[0], "warm")  # 첫 실행은 WebView2가 프로필을 새로 만든다
        run(new, files[0], "warm")
        for i, f in enumerate(files):
            for name, exe in (("webview2", old), ("native", new)):
                got = sorted(run(exe, f, f"{i}-{name}") for _ in range(3))
                s, mb, peak, cpu, _ = got[1]
                print(f"측정: {os.path.basename(f)} {name}: 열기 {s:.2f}초, 메모리 {mb}MB (여는 동안 {peak}MB), CPU {cpu:.2f}초", flush=True)
        for i in (2, 4, 6, 8, 10):
            for name, exe in (("webview2", old), ("native", new)):
                print(f"측정: {os.path.basename(files[i])} {name}: 3초 스크롤에 CPU {run(exe, files[i], f'{i}-scroll-{name}', scroll)[4]:.2f}초", flush=True)
        run(new, files[0], "search", search)
        subprocess.run(["reg", "add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "/v", "AppsUseLightTheme", "/t", "REG_DWORD", "/d", "0", "/f"], check=True, capture_output=True)
        run(new, files[0], "dark-sheet", search)
        run(new, files[3], "dark-word", lambda _: (keys(0x22), keys(0x22)))
        run(new, files[9], "dark-pdf", lambda _: keys(0x22))

        def tabs(_):
            """여러 문서를 탭으로 열고, 처음 화면까지 찍는다."""
            for n in (1, 2, 3):
                keys(0x11, 0x54)
                for _ in range(n + 1):
                    keys(0x28)
                keys(0x0D)
            time.sleep(2)
            ImageGrab.grab().save(f"{OUT}/dark-tabs.png")
            keys(0x11, 0x54)
            time.sleep(1.5)
        run(new, files[0], "dark-home", tabs)
    print(f"측정: exe 지금 앱 {os.path.getsize(old) / 2**20:.1f}MB, 시제품 {os.path.getsize(new) / 2**20:.1f}MB")
