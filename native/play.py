"""발표 화면에서 영상이 정말 움직이는지 화면의 점으로, 복사한 표에 서식이 있는지 클립보드로 확인한다. Windows CI에서만 돌린다: python play.py 시제품.exe
준비: pip install psutil pillow pypdf"""
import base64, ctypes, io, os, subprocess, sys, tempfile, time, zipfile
from PIL import ImageChops, ImageGrab, ImageStat
from bench import OUT, SAMPLES, keys, run


def film(d):
    """발표연습.pptx의 WebM 자리에 MP4를 넣는다. WebM 디코더는 Windows Server에 없다."""
    out = os.path.join(d, "영상.pptx")
    with zipfile.ZipFile(os.path.join(SAMPLES, "발표연습.pptx")) as a, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for n in a.namelist():
            body = open(os.path.join(SAMPLES, "영상.mp4"), "rb").read() if n.endswith(".webm") else a.read(n)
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
        for _ in range(8):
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
        with open(os.path.join(d, "log"), "w+b") as log:
            run(os.path.abspath(sys.argv[1]), film(d), "play", watch, log)
            log.seek(0)
            print("재생: 앱이 남긴 말", log.read().decode("utf-8", "replace").split("\n"), flush=True)
    run(os.path.abspath(sys.argv[1]), os.path.join(SAMPLES, "매출.xlsx"), "copy", copy)
    sys.exit("<table" not in copied[0] or "지점" not in copied[1] or any(n < 2 for n in moved.values()) or len(moved) < 3)
