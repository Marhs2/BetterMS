"""문서를 "Microsoft Print to PDF"로 인쇄해 쪽 수와 글을 확인한다. Windows CI에서만 돌린다: python print.py 시제품.exe
준비: pip install psutil pillow pypdf"""
import os, subprocess, sys, time
from PIL import ImageGrab
from pypdf import PdfReader
from bench import OUT, SAMPLES, keys, run, write


def check(pdf, pages, wide, words):
    r = PdfReader(pdf)
    text = "".join(p.extract_text() for p in r.pages)
    flat = "".join(text.split())
    b = r.pages[0].mediabox
    turned = (b.width > b.height) != (r.pages[0].rotation % 180 == 90)
    missing = [w for w in words if w not in flat]
    print(f"인쇄: {os.path.basename(pdf)} {len(r.pages)}쪽 {float(b.width):.0f}x{float(b.height):.0f} 회전 {r.pages[0].rotation} {os.path.getsize(pdf) >> 10}KB 빠진 말 {missing}", flush=True)
    return (not pages or len(r.pages) == pages) and turned == wide and not missing


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    os.makedirs(OUT, exist_ok=True)
    exe, ok = os.path.abspath(sys.argv[1]), True
    # 창 없이 찍을 때는 프린터의 기본 방향(세로)을 그대로 쓴다. PDF 문서는 쪽을 그림으로 찍어 글이 없다.
    for name, pages, words in (("매출.xlsx", 0, ["지점"]), ("보고서.docx", 5, ["2026년하반기운영보고", "2/5"]), ("공문.hwpx", 0, ["가람시도서관운영안내"]), ("발표.pptx", 5, []), ("보고서.pdf", 5, [])):
        out = os.path.abspath(f"{OUT}/인쇄-{name}.pdf")
        t = time.time()
        r = subprocess.run([exe, "--print", out, os.path.join(SAMPLES, name)], timeout=120, capture_output=True)
        print(f"인쇄: {name} {time.time() - t:.1f}초 끝값 {r.returncode} {r.stderr.decode('utf-8', 'replace').strip()}", flush=True)
        ok &= r.returncode == 0 and check(out, pages, False, words)

    out = os.path.abspath(f"{OUT}/인쇄 창으로.pdf")

    def dialog(_):
        """Ctrl+P로 인쇄 창을 열고, 저장할 자리를 적는다. 슬라이드는 가로로 나와야 한다."""
        keys(0x11, 0x50)
        time.sleep(4)
        ImageGrab.grab().save(f"{OUT}/print-1.png")
        keys(0x0D)
        time.sleep(4)
        ImageGrab.grab().save(f"{OUT}/print-2.png")
        write(out)
        keys(0x0D)
        time.sleep(8)

    run(exe, os.path.join(SAMPLES, "발표.pptx"), "print-3", dialog)
    ok &= os.path.exists(out) and check(out, 5, True, [])
    sys.exit(not ok)
