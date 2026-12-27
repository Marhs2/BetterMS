"""발표 화면에서 영상이 정말 움직이는지 화면의 점으로, 복사한 표에 서식이 있는지 클립보드로 확인한다. Windows CI에서만 돌린다: python play.py 시제품.exe
준비: pip install psutil pillow pypdf"""
import base64, ctypes, io, os, subprocess, sys, tempfile, time, zipfile
from PIL import ImageChops, ImageGrab, ImageStat
from bench import OUT, SAMPLES, keys, run


QUIET = base64.b64decode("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")


def film(d, quiet=False):
    """발표연습.pptx의 WebM 자리에 MP4를 넣는다. WebM 디코더는 Windows Server에 없다."""
    out = os.path.join(d, f"영상{quiet}.pptx")
    with zipfile.ZipFile(os.path.join(SAMPLES, "발표연습.pptx")) as a, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            body = (QUIET if quiet else open(os.path.join(SAMPLES, "영상.mp4"), "rb").read()) if n.endswith(".webm") else a.read(n)
            if n.endswith((".xml", ".rels")):
                body = body.replace(b".webm", b".mp4").replace(b'"webm"', b'"mp4"').replace(b"video/webm", b"video/mp4")
            z.writestr(n.replace(".webm", ".mp4"), body)
    return out


# 13.333x7.5인치 슬라이드에서의 자리(인치)와 확인할 차례. 소리는 조작 막대의 시간 줄이 움직이는지 본다.
PLACES = {"MP4": (.8, 1.7, 6.4, 3.6), "WMV": (8, 4, 4.2, 2), "WAV": (8.4, 1.9, 1, 1)}
moved = {}


def watch(_):
    keys(0x74)
    time.sleep(1.5)
    keys(0x35)
    keys(0x0D)
    time.sleep(1.5)
    W, H = ImageGrab.grab().size
    z = min(W / (40 / 3), H / 7.5)
    x0, y0 = (W - z * 40 / 3) / 2, (H - z * 7.5) / 2
    for name, (x, y, w, h) in PLACES.items():
        box = [int(n) for n in (x0 + x * z, y0 + y * z, x0 + (x + w) * z, y0 + (y + h) * z)]
        if name == "WAV":
            box = [(box[0] + box[2]) // 2 - 150, box[3] + 6, (box[0] + box[2]) // 2 + 150, box[3] + 46]
        spot = ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2 if name != "WAV" else box[1] - 40)
        still = ImageGrab.grab(box)
        ctypes.windll.user32.SetCursorPos(*spot)
        time.sleep(0.3)
        for f in (2, 4):
            ctypes.windll.user32.mouse_event(f, 0, 0, 0, 0)
        shots = []
        for _ in range(60):
            time.sleep(0.2)
            shots.append(ImageGrab.grab(box))
        far = lambda a, b: sum(ImageStat.Stat(ImageChops.difference(a.convert("RGB"), b.convert("RGB"))).mean) / 3
        steps = [far(a, b) for a, b in zip(shots, shots[1:])]
        moved[name] = sum(s > 0.05 for s in steps)
        shot = ImageGrab.grab()
        shot.save(f"{OUT}/play-{name}.png")
        # 로그만 보고도 무엇이 보였는지 알 수 있게 작은 그림을 남긴다.
        small = io.BytesIO()
        shot.convert("RGB").resize((400, 400 * H // W)).save(small, "WEBP", quality=50)
        print(f"그림: {name} {base64.b64encode(small.getvalue()).decode()}", flush=True)
        print(f"재생: {name} 처음 그림과 다른 정도 {far(still, shots[2]):.1f}, 0.2초마다 바뀐 정도 {' '.join(f'{s:.2f}' for s in steps)}", flush=True)


copied = []


def copy(_):
    """모두 골라 복사하고 클립보드의 HTML과 글을 읽는다."""
    keys(0x11, 0x41)
    keys(0x11, 0x43)
    time.sleep(1)
    for kind in ("Html", "UnicodeText"):
        r = subprocess.run(["powershell", "-NoProfile", "-Command", f"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -TextFormatType {kind} | Out-String -Width 9999999"], capture_output=True, timeout=30)
        copied.append(r.stdout.decode("utf-8", "replace"))
    html, text = copied
    print(f"복사: HTML {len(html)}자, 칸 {html.count('<td')}개, 배경색 {html.count('background:')}개, 테두리 {html.count('border-')}개, 글 {len(text)}자", flush=True)
    print("복사:", html[:420].replace("\r\n", " "), "|", text[:80].replace("\r\n", " / "), flush=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    os.makedirs(OUT, exist_ok=True)
    with tempfile.TemporaryDirectory() as d:
        for quiet in (False, True):
            with open(os.path.join(d, "log"), "w+b") as log:
                run(os.path.abspath(sys.argv[1]), film(d, quiet), "play", watch, log)
                log.seek(0)
                for l in log.read().decode("utf-8", "replace").split("\n"):
                    print("재생: 말", quiet, l, flush=True)
    run(os.path.abspath(sys.argv[1]), os.path.join(SAMPLES, "매출.xlsx"), "copy", copy)
    sys.exit("<table" not in copied[0] or "지점" not in copied[1] or any(n < 2 for n in moved.values()) or len(moved) < 3)
