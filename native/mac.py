"""맥 앱을 띄워 열기, 단축키, 복사, 인쇄, 끝내기를 확인한다. 맥 CI에서만 돌린다: python3 mac.py BetterMS.app
화면은 내려받지 않아도 볼 수 있게 작은 JPEG을 base64로 로그에 적는다.
준비: pip install pypdf"""
import base64, json, os, subprocess, sys, tempfile, time
from pypdf import PdfReader

SAMPLES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests", "samples")
DATA = os.path.expanduser("~/Library/Application Support/com.betterms.viewer")
NAME = "betterms-native"
bad = []


def sh(*a, **k): return subprocess.run(a, capture_output=True, text=True, timeout=120, **k)
def check(what, ok, more=""):
    print(f"{'좋음' if ok else '틀림'}: {what} {more}", flush=True)
    if not ok: bad.append(what)
def pids(): return sh("pgrep", "-x", NAME).stdout.split()
def shot(name):
    p = os.path.join(tempfile.gettempdir(), "shot.jpg")
    r = sh("screencapture", "-x", "-t", "jpg", p)
    if r.returncode: return print("화면을 찍지 못했습니다", r.stderr)
    sh("sips", "-Z", "1200", "-s", "formatOptions", "45", p)
    b = base64.b64encode(open(p, "rb").read()).decode()
    print(f"SHOT {name} {len(b)}")
    for i in range(0, len(b), 4000): print("B64 " + b[i:i + 4000])
def key(k, *mods):
    act = f"key code {k}" if isinstance(k, int) else f'keystroke "{k}"'
    using = f" using {{{', '.join(m + ' down' for m in mods)}}}" if mods else ""
    r = sh("osascript", "-e", f'tell application "System Events" to {act}{using}')
    if r.returncode: print("키를 보내지 못했습니다:", r.stderr.strip())
    time.sleep(1.2)
def open_(*names):
    r = sh("open", "-a", app, *[os.path.join(SAMPLES, n) for n in names])
    if r.returncode: print(r.stderr)


app = os.path.abspath(sys.argv[1])
exe = os.path.join(app, "Contents/MacOS", NAME)
with tempfile.TemporaryDirectory() as d:
    for name, pages, words in (("매출.xlsx", 0, ["지점"]), ("보고서.docx", 5, ["2026년하반기운영보고", "2/5"]), ("공문.hwpx", 0, ["가람시도서관운영안내"]), ("발표.pptx", 5, []), ("보고서.pdf", 5, [])):
        out, t = os.path.join(d, name + ".pdf"), time.time()
        r = sh(exe, "--print", out, os.path.join(SAMPLES, name))
        if r.returncode or not os.path.exists(out): check(f"PDF로 저장 {name}", False, r.stderr[-600:]); continue
        pdf = PdfReader(out)
        flat = "".join("".join(p.extract_text() for p in pdf.pages).split())
        lost, b = [w for w in words if w not in flat], pdf.pages[0].mediabox
        check(f"PDF로 저장 {name}", (not pages or len(pdf.pages) == pages) and not lost, f"{len(pdf.pages)}쪽 {float(b.width):.0f}x{float(b.height):.0f} {os.path.getsize(out) >> 10}KB {time.time() - t:.1f}초 빠진 말 {lost}")
    # 맥의 PDF 그리개로 그려 글자가 바로 서 있는지 눈으로 본다.
    for name in ("보고서.docx", "매출.xlsx"):
        if os.path.exists(os.path.join(d, name + ".pdf")):
            sh("sips", "-s", "format", "jpeg", "-Z", "900", "-s", "formatOptions", "45", os.path.join(d, name + ".pdf"), "--out", os.path.join(d, "p.jpg"))
            b = base64.b64encode(open(os.path.join(d, "p.jpg"), "rb").read()).decode()
            print(f"SHOT 인쇄-{name} {len(b)}")
            for i in range(0, len(b), 4000): print("B64 " + b[i:i + 4000])

open_("매출.xlsx")
time.sleep(8)
check("Finder처럼 열기", len(pids()) == 1)
shot("1-시트")
key("a", "command"); key("c", "command")
text, kinds = sh("pbpaste").stdout, sh("osascript", "-e", "clipboard info").stdout
check("⌘C로 표 복사", "지점" in text and "HTML" in kinds, f"{len(text)}자 {kinds.strip()[:120]}")
open_("보고서.docx", "공문.hwpx", "발표.pptx", "보고서.pdf")
time.sleep(5)
check("더 연 문서는 같은 창의 탭으로", len(pids()) == 1)
shot("2-탭들")
key("2", "command"); shot("3-워드")
key("3", "command"); shot("4-한글")
key("4", "command"); shot("5-발표")
key("k", "command"); shot("6-검색"); key(53)
key("p", "command"); time.sleep(4); shot("7-인쇄 창"); key(53); time.sleep(1)
if pids(): print("메모리(문서 다섯):", int(sh("ps", "-o", "rss=", "-p", pids()[0]).stdout or 0) >> 10, "MB")
key(48, "control"); shot("8-다음 탭")
key("q", "command"); time.sleep(2)
check("⌘Q로 끝내기", not pids())
saved = os.path.join(DATA, "native.json")
r = json.load(open(saved)) if os.path.exists(saved) else {}
check("최근 문서와 보던 자리 저장", len(r.get("docs", [])) == 5 and any(x.get("at") for x in r["docs"]), str(os.listdir(DATA) if os.path.isdir(DATA) else None))
for f in sorted(os.listdir(p) if os.path.isdir(p := os.path.expanduser("~/Library/Logs/DiagnosticReports")) else []):
    if NAME in f: check("멈춤 없이 돌기", False, open(os.path.join(p, f)).read()[:6000])
sys.exit(bool(bad))
