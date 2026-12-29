"""Papertab과 LibreOffice를 같은 파일로 번갈아 잰다: 켜라고 한 때부터 내용이 화면에 뜰 때까지, 그리고 다 연 뒤의 메모리."""
import ctypes, glob, os, shutil, subprocess, sys, tempfile, time
sys.path.insert(0, "native")
import psutil
from PIL import ImageChops, ImageGrab
import bench

PAPER, OFFICE = sys.argv[1], r"C:\Program Files\LibreOffice\program\soffice.exe"
PROF, KEEP = r"C:\lo\p", r"C:\lo\keep"
SET = '''<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="FirstRun" oor:op="fuse"><value>false</value></prop></item>
</oor:items>'''


def titles(pids):
    out = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def each(h, _):
        pid, text = ctypes.c_ulong(), ctypes.create_unicode_buffer(300)
        h = ctypes.c_void_p(h)
        ctypes.windll.user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        ctypes.windll.user32.GetWindowTextW(h, text, 300)
        if pid.value in pids and ctypes.windll.user32.IsWindowVisible(h):
            out.append((text.value, h))
        return True

    ctypes.windll.user32.EnumWindows(each, None)
    return out


def look():
    im = ImageGrab.grab().convert("L")
    w, h = im.size
    return im.crop((w // 5, h * 3 // 10, w * 4 // 5, h * 17 // 20))


def same(a, b):
    d = ImageChops.difference(a, b).histogram()
    return sum(d[40:]) < 0.003 * a.width * a.height


def cmd(who, f):
    if who == "Papertab":
        return [PAPER, f]
    return [OFFICE, "--norestore", "--nologo", "-env:UserInstallation=file:///C:/lo/p", f]


def ink(im):
    return 100 * sum(im.histogram()[:160]) / (im.width * im.height)


def run(who, f, shot=None, polite=False, tell=False):
    if who != "Papertab" and os.path.isdir(KEEP):
        shutil.rmtree(PROF, ignore_errors=True)
        shutil.copytree(KEEP, PROF)
    for l in glob.glob(os.path.join(glob.escape(os.path.dirname(f)), ".~lock*")):
        os.remove(l)
    stem = os.path.splitext(os.path.basename(f))[0]
    t = time.time()
    p = psutil.Process(subprocess.Popen(cmd(who, f)).pid)
    frames, ready, used, idle, still = [], False, 0, t, t
    while True:
        at = time.time()
        im = look()
        if not frames or not same(frames[-1][1], im):
            still = at
        frames.append((at, im))
        tree = bench.tree(p)
        ready = ready or any(stem in x for x, _ in titles({q.pid for q in tree}))
        now = bench.total(p, lambda q: sum(q.cpu_times()[:2]))
        if now - used > 0.03:
            used, idle = now, at
        if ready and at - still > 3 and at - idle > 2:
            break
        if at - t > 90:
            print("LOOK 시간 넘김", who, stem, ready)
            break
        time.sleep(0.02)
    last, shown = frames[-1][1], frames[-1][0]
    for at, im in reversed(frames):
        if not same(im, last):
            break
        shown = at
    if tell:
        # 화면이 바뀐 때마다: 시각, 짙은 점의 비율, 마지막 화면과 같은지
        line, was = [], None
        for at, im in frames:
            if was is None or not same(was, im):
                line.append(f"{at - t:.2f}초 {ink(im):.1f}%{' =끝' if same(im, last) else ''}")
                was = im
        print("LOOK 흐름", who, stem, " > ".join(line[:14] + ["…"] * (len(line) > 14) + line[14:][-3:]), "| 창", [x for x, _ in titles({q.pid for q in bench.tree(p)}) if x], flush=True)
    mb = bench.total(p, lambda q: q.memory_info().private) >> 20
    if shot:
        ImageGrab.grab().save(f"shots/{shot}.png")
    if polite:
        for _, h in titles({q.pid for q in bench.tree(p)}):
            ctypes.windll.user32.PostMessageW(h, 0x10, 0, 0)
        time.sleep(5)
    for q in bench.tree(p)[::-1]:
        try:
            q.kill()
        except psutil.Error:
            pass
    time.sleep(1)
    return shown - t, mb, idle - t, len(frames) / (frames[-1][0] - t)


sys.stdout.reconfigure(encoding="utf-8")
os.makedirs("shots", exist_ok=True)
os.makedirs(PROF + r"\user")
open(PROF + r"\user\registrymodifications.xcu", "w", encoding="utf-8").write(SET)
print("LOOK 컴퓨터", psutil.cpu_count(), "코어", psutil.virtual_memory().total >> 30, "GB", sys.getwindowsversion(), flush=True)
print("LOOK LibreOffice", subprocess.run([OFFICE.replace(".exe", ".com"), "--version"], capture_output=True, text=True).stdout.strip(), flush=True)
with tempfile.TemporaryDirectory() as d:
    files = bench.make(d)
    mine = []
    for f in files:  # 견본도 한곳에 두어 잠금 파일이 저장소에 남지 않게 한다
        to = os.path.join(d, os.path.basename(f))
        if f != to:
            shutil.copy(f, to)
        mine.append(to)
    sheet, cells, csv, word, words, gong, gongs, show, shows, pdf, pdfs = mine
    run("LibreOffice", sheet, "warm-lo1", True)
    run("LibreOffice", word, "warm-lo2", True)
    shutil.copytree(PROF, KEEP)
    run("Papertab", sheet, "warm-p")
    # 진짜 Excel처럼 글자를 한곳에 모아 두는(sharedStrings) 50만 칸
    import xlsxwriter
    real = os.path.join(d, "진짜50만칸.xlsx")
    book = xlsxwriter.Workbook(real)
    page = book.add_worksheet("자료")
    city = ["서울", "부산", "대구", "인천", "광주"]
    for r in range(50000):
        for c in range(10):
            page.write(r, c, (r + 1) * (c + 3) % 9973 if c % 2 else f"{city[(r + c) % 5]} {r}")
    book.close()
    for f in [sheet, cells, word, words, show, shows]:
        for w in ("Papertab", "LibreOffice"):
            run(w, f, None, False, True)
    got = {"Papertab": [], "LibreOffice": []}
    for n in range(5):
        for w in list(got)[:: 1 if n % 2 else -1]:
            got[w].append(run(w, real, None, False, n == 4))
    for w in got:
        m = lambda k: sorted(g[k] for g in got[w])
        print(f"LOOK {os.path.basename(real)} | {w} | 화면 {m(0)[2]:.2f}초 ({m(0)[0]:.2f}~{m(0)[4]:.2f}) | 메모리 {m(1)[2]}MB ({m(1)[0]}~{m(1)[4]}) | CPU가 쉴 때까지 {m(2)[2]:.2f}초", flush=True)
