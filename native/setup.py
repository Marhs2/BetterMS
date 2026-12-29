"""설치 프로그램으로 설치하고, 연결된 명령으로 문서를 열고, 지운 뒤 남은 것이 없는지 본다. Windows CI에서만 돌린다: python setup.py 설치프로그램.exe
준비: pip install psutil pillow pypdf"""
import os, subprocess, sys, time, winreg
import psutil
from bench import OUT, SAMPLES, run

NAME, ID = "Papertab", "BetterMS Native"
HOME = os.path.join(os.environ["LOCALAPPDATA"], ID)
EXE = os.path.join(HOME, "betterms-native.exe")
LINK = os.path.join(os.environ["APPDATA"], r"Microsoft\Windows\Start Menu\Programs", NAME + ".lnk")
KEYS = [r"Software\Microsoft\Windows\CurrentVersion\Uninstall" + "\\" + ID, r"Software\Classes\BetterMS.Native"]


def value(key, name=""):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def listed():
    return [e for e in ("docx", "xlsx", "pptx", "hwp", "hwpx", "pdf") if value(rf"Software\Classes\.{e}\OpenWithProgids", "BetterMS.Native") is not None]


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    os.makedirs(OUT, exist_ok=True)
    setup = os.path.abspath(sys.argv[1])
    code = subprocess.run([setup, "/S"], timeout=120).returncode
    command = value(KEYS[1] + r"\shell\open\command")
    print(f"설치: 끝값 {code}, 크기 {os.path.getsize(setup) / 2**20:.1f}MB, 파일 {sorted(os.listdir(HOME))}, 바로 가기 {os.path.exists(LINK)}, 연결 {listed()}, 명령 {command}, 버전 {value(KEYS[0], 'DisplayVersion')}", flush=True)
    assert code == 0 and command == f'"{EXE}" "%1"' and len(listed()) == 6 and os.path.exists(LINK)
    info = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Item '{EXE}').VersionInfo.FileDescription; Add-Type -AssemblyName System.Drawing; $b = [Drawing.Icon]::ExtractAssociatedIcon('{EXE}').ToBitmap(); $b.Save('{os.path.abspath(OUT)}\\icon.png')"], capture_output=True, text=True).stdout.strip()
    runtime = b"vcruntime140" in open(EXE, "rb").read().lower()
    print(f"설치: 이름 {info}, VC++ 런타임이 따로 필요함 {runtime}", flush=True)

    def busy(_):
        """열려 있을 때는 덮어쓰지 않고 멈춰야 한다."""
        print(f"설치: 열려 있을 때 끝값 {subprocess.run([setup, '/S'], timeout=60).returncode}", flush=True)

    run(EXE, os.path.join(SAMPLES, "매출.xlsx"), "setup", busy)

    def mine():
        return [p for p in psutil.process_iter(["exe"]) if (p.info["exe"] or "").lower() == EXE.lower()]

    # 앱이 스스로 바꿀 때처럼: 켜진 채로 부르면 끝나기를 기다렸다가 설치하고 다시 켠다.
    old = subprocess.Popen([EXE])
    time.sleep(4)
    again = subprocess.Popen([setup, "/S", "/RUN"])
    time.sleep(3)
    waited = again.poll() is None
    old.kill()
    code = again.wait(60)
    time.sleep(3)
    new = [p for p in mine() if p.pid != old.pid]
    print(f"설치: 바꾸기 끝값 {code}, 기다림 {waited}, 다시 켜짐 {len(new)}", flush=True)
    for p in mine(): p.kill()
    time.sleep(1)
    assert code == 0 and waited and new

    # 앱을 끌 때처럼: 끝나기를 기다렸다가 바꾸기만 하고 다시 켜지 않는다. 쓰던 파일 자리에 표시를 남겨 정말 바뀌는지 본다.
    with open(EXE, "ab") as f: f.write(b"old")
    size, old = os.path.getsize(EXE), subprocess.Popen([EXE])
    time.sleep(4)
    again = subprocess.Popen([setup, "/S", "/WAIT"])
    time.sleep(3)
    waited = again.poll() is None
    old.kill()
    code = again.wait(60)
    time.sleep(3)
    print(f"설치: 끌 때 바꾸기 끝값 {code}, 기다림 {waited}, 바뀜 {size - os.path.getsize(EXE)}, 다시 켜짐 {len(mine())}, 파일 {sorted(os.listdir(HOME))}", flush=True)
    assert code == 0 and waited and size - os.path.getsize(EXE) == 3 and not mine() and not os.path.exists(EXE + ".new")
    subprocess.run([os.path.join(HOME, "uninstall.exe"), "/S"], timeout=60)
    # 지우는 프로그램은 자기를 임시 폴더로 옮겨 다시 실행하고 바로 끝난다.
    until = time.time() + 30
    while time.time() < until and (os.path.exists(HOME) or value(KEYS[0], "DisplayName")):
        time.sleep(0.5)
    left = [p for p in (HOME, LINK) if os.path.exists(p)] + [k for k in KEYS if value(k) is not None or value(k, "DisplayName")] + listed()
    print(f"설치: 지운 뒤 남은 것 {left}", flush=True)
    sys.exit(bool(left) or runtime or info != NAME)
