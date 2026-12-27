import os, sys, tempfile
import psutil, bench

def main():
    sys.stdout.reconfigure(encoding="utf-8")
    os.makedirs(bench.OUT, exist_ok=True)
    old, new = map(os.path.abspath, sys.argv[1:3])
    stats = os.path.abspath("stats.txt")
    os.environ["STATS"] = stats
    with tempfile.TemporaryDirectory() as d:
        files = bench.make(d)
        for i in (4, 8, 10):
            for t in ("", "o", "on", "old"):
                os.environ["TRY"] = t
                rows = []
                for _ in range(3):
                    def then(cpu):
                        me = [p for p in psutil.process_iter(["name"]) if p.info["name"] in ("betterms-native.exe", "betterms.exe")][0]
                        def snap():
                            try: s = [int(n) for n in open(stats).read().split()]
                            except Exception: s = [0] * 4
                            return {x.id: x.user_time + x.system_time for x in me.threads()}, s
                        a, s = snap()
                        c = bench.scroll(cpu)
                        b, e = snap()
                        top = sorted((round(b[k] - a.get(k, 0), 2) for k in b), reverse=True)[:7]
                        return c, top, [y - x for x, y in zip(s, e)]
                    rows.append(bench.run(old if t == "old" else new, files[i], "try", then)[4])
                c, top, s = sorted(rows)[1]
                print(f"측정: {os.path.basename(files[i])} [{t}] CPU {[round(r[0], 2) for r in rows]} 실별 {top} 장면 {s[0]} 그리기 {s[2] / 1000:.0f}ms 그림 {s[3] / 1000:.0f}ms", flush=True)
main()
